//! The lightwalletd calls [`crate::lwd::LightwalletdSource`] makes, behind one synchronous type with two transports:
//!
//! - native: tonic gRPC over HTTP/2 (`net::connect`: TLS, proxy tunnel), on a private single-thread tokio runtime;
//! - web build (`wasm32-wasip1`, D-88, `docs/architecture/55-web-only-client.md` §2): gRPC-web over the browser
//!   host's HTTP import (`zbond-host`) to a stateless gRPC-web → gRPC gateway (`zbond-webgate`). Same protobuf messages,
//!   same deadlines and size cap; the gateway sees what lightwalletd sees and holds no keys.
//!
//! Every check on the answers (network gate, page linking, txid, tree heights) stays in `lwd.rs`, shared by both.

use std::time::Duration;

use zcash_client_backend::proto::compact_formats as pb;
use zcash_client_backend::proto::service as svc;

use crate::Error;

/// Deadline of one unary call.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

pub use imp::Rpc;

#[cfg(not(target_os = "wasi"))]
mod imp {
    use super::*;
    use crate::net;
    use crate::network::ZNet;
    use crate::MAX_MESSAGE_BYTES;
    use std::path::Path;
    use svc::compact_tx_streamer_client::CompactTxStreamerClient;
    use tonic::transport::Channel;

    pub struct Rpc {
        rt: tokio::runtime::Runtime,
        client: CompactTxStreamerClient<Channel>,
    }

    fn status(e: tonic::Status) -> Error {
        Error::Transport(format!("gRPC {:?}: {}", e.code(), e.message()))
    }

    impl Rpc {
        pub fn connect(url: &str, ca_file: Option<&Path>, znet: &ZNet) -> Result<Rpc, Error> {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| Error::Other(e.to_string()))?;
            let channel = rt.block_on(net::connect(url, ca_file, znet))?;
            let client = CompactTxStreamerClient::new(channel)
                .max_decoding_message_size(MAX_MESSAGE_BYTES)
                .max_encoding_message_size(MAX_MESSAGE_BYTES);
            Ok(Rpc { rt, client })
        }

        fn unary<T, F, Fut>(&self, what: &str, f: F) -> Result<T, Error>
        where
            F: FnOnce(CompactTxStreamerClient<Channel>) -> Fut,
            Fut: std::future::Future<Output = Result<tonic::Response<T>, tonic::Status>>,
        {
            let c = self.client.clone();
            self.rt
                .block_on(async { tokio::time::timeout(REQUEST_TIMEOUT, f(c)).await })
                .map_err(|_| Error::Transport(format!("{what} timed out")))?
                .map_err(status)
                .map(|r| r.into_inner())
        }

        pub fn lightd_info(&self) -> Result<svc::LightdInfo, Error> {
            self.unary("GetLightdInfo", |mut c| async move {
                c.get_lightd_info(svc::Empty {}).await
            })
        }
        pub fn latest_block(&self) -> Result<svc::BlockId, Error> {
            self.unary("GetLatestBlock", |mut c| async move {
                c.get_latest_block(svc::ChainSpec {}).await
            })
        }
        pub fn transaction(&self, req: svc::TxFilter) -> Result<svc::RawTransaction, Error> {
            self.unary("GetTransaction", |mut c| async move {
                c.get_transaction(req).await
            })
        }
        pub fn tree_state(&self, req: svc::BlockId) -> Result<svc::TreeState, Error> {
            self.unary("GetTreeState", |mut c| async move {
                c.get_tree_state(req).await
            })
        }
        pub fn send_transaction(
            &self,
            req: svc::RawTransaction,
        ) -> Result<svc::SendResponse, Error> {
            self.unary("SendTransaction", |mut c| async move {
                c.send_transaction(req).await
            })
        }
        /// `GetBlockRange`; stops reading after `want + 1` blocks (too many: the caller's page check rejects).
        pub fn block_range(
            &self,
            req: svc::BlockRange,
            want: usize,
            timeout: Duration,
        ) -> Result<Vec<pb::CompactBlock>, Error> {
            let (from, to) = range_of(&req);
            let mut c = self.client.clone();
            self.rt
                .block_on(async {
                    tokio::time::timeout(timeout, async {
                        let mut s = c.get_block_range(req).await?.into_inner();
                        let mut v = Vec::with_capacity(want);
                        while let Some(b) = s.message().await? {
                            v.push(b);
                            if v.len() > want {
                                break;
                            }
                        }
                        Ok::<_, tonic::Status>(v)
                    })
                    .await
                })
                .map_err(|_| Error::Transport(format!("GetBlockRange {from}..={to} timed out")))?
                .map_err(status)
        }
    }
}

#[cfg(target_os = "wasi")]
mod imp {
    use super::*;
    use crate::network::ZNet;
    use crate::MAX_MESSAGE_BYTES;
    use prost::Message;
    use std::path::Path;

    const SVC: &str = "/cash.z.wallet.sdk.rpc.CompactTxStreamer/";

    /// gRPC-web client: `url` = the gateway base (`https://gate.example/lwd`); calls `POST {url}{SVC}{Method}`.
    pub struct Rpc {
        base: String,
    }

    impl Rpc {
        pub fn connect(url: &str, _ca_file: Option<&Path>, _znet: &ZNet) -> Result<Rpc, Error> {
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(Error::Transport(format!(
                    "web build: lightwalletd must be a gRPC-web URL (http(s)://…), got {url:?}"
                )));
            }
            Ok(Rpc {
                base: url.trim_end_matches('/').to_string(),
            })
        }

        fn call<Q: Message, A: Message + Default>(
            &self,
            method: &str,
            req: &Q,
            timeout: Duration,
            max_msgs: usize,
        ) -> Result<Vec<A>, Error> {
            let body = frame(&req.encode_to_vec());
            let url = format!("{}{SVC}{method}", self.base);
            let r = zbond_host::http(
                "POST",
                &url,
                &[
                    ("content-type", "application/grpc-web+proto"),
                    ("x-grpc-web", "1"),
                    ("accept", "application/grpc-web+proto"),
                ],
                &body,
                timeout.as_millis() as u64,
            )
            .map_err(|e| Error::Transport(format!("{method}: {e}")))?;
            if r.status != 200 {
                return Err(Error::Transport(format!("{method}: HTTP {}", r.status)));
            }
            let (msgs, trailer) = parse_frames(&r.body, max_msgs)?;
            // trailers-only answer: grpc-status in the HTTP headers
            let st = trailer
                .as_deref()
                .and_then(|t| trailer_field(t, "grpc-status"))
                .or_else(|| r.header("grpc-status").map(str::to_string));
            match st.as_deref() {
                Some("0") => {}
                Some(code) => {
                    let msg = trailer
                        .as_deref()
                        .and_then(|t| trailer_field(t, "grpc-message"))
                        .or_else(|| r.header("grpc-message").map(str::to_string))
                        .unwrap_or_default();
                    return Err(Error::Transport(format!("gRPC {code}: {msg}")));
                }
                None => return Err(Error::Transport(format!("{method}: no grpc-status"))),
            }
            msgs.iter()
                .map(|m| {
                    A::decode(m.as_slice()).map_err(|e| Error::Malformed(format!("{method}: {e}")))
                })
                .collect()
        }

        fn one<Q: Message, A: Message + Default>(&self, method: &str, req: &Q) -> Result<A, Error> {
            let mut v = self.call::<Q, A>(method, req, REQUEST_TIMEOUT, 1)?;
            match v.len() {
                1 => Ok(v.remove(0)),
                n => Err(Error::Malformed(format!(
                    "{method}: {n} messages for a unary call"
                ))),
            }
        }

        pub fn lightd_info(&self) -> Result<svc::LightdInfo, Error> {
            self.one("GetLightdInfo", &svc::Empty {})
        }
        pub fn latest_block(&self) -> Result<svc::BlockId, Error> {
            self.one("GetLatestBlock", &svc::ChainSpec {})
        }
        pub fn transaction(&self, req: svc::TxFilter) -> Result<svc::RawTransaction, Error> {
            self.one("GetTransaction", &req)
        }
        pub fn tree_state(&self, req: svc::BlockId) -> Result<svc::TreeState, Error> {
            self.one("GetTreeState", &req)
        }
        pub fn send_transaction(
            &self,
            req: svc::RawTransaction,
        ) -> Result<svc::SendResponse, Error> {
            self.one("SendTransaction", &req)
        }
        pub fn block_range(
            &self,
            req: svc::BlockRange,
            want: usize,
            timeout: Duration,
        ) -> Result<Vec<pb::CompactBlock>, Error> {
            let (from, to) = range_of(&req);
            self.call("GetBlockRange", &req, timeout, want + 1)
                .map_err(|e| Error::Transport(format!("GetBlockRange {from}..={to}: {e}")))
        }
    }

    fn frame(msg: &[u8]) -> Vec<u8> {
        let mut v = Vec::with_capacity(5 + msg.len());
        v.push(0);
        v.extend_from_slice(&(msg.len() as u32).to_be_bytes());
        v.extend_from_slice(msg);
        v
    }

    /// gRPC-web body → data messages + trailer block. Refuses compressed frames, frames over the size cap, more than
    /// `max_msgs` messages, data after the trailer, and a truncated frame.
    pub(super) fn parse_frames(
        b: &[u8],
        max_msgs: usize,
    ) -> Result<(Vec<Vec<u8>>, Option<String>), Error> {
        let bad = |m: &str| Error::Malformed(format!("gRPC-web: {m}"));
        let (mut i, mut msgs, mut trailer) = (0usize, vec![], None);
        while i < b.len() {
            if trailer.is_some() {
                return Err(bad("data after trailers"));
            }
            let h = b
                .get(i..i + 5)
                .ok_or_else(|| bad("truncated frame header"))?;
            let n = u32::from_be_bytes([h[1], h[2], h[3], h[4]]) as usize;
            if n > MAX_MESSAGE_BYTES {
                return Err(bad("frame over the size cap"));
            }
            let p = b
                .get(i + 5..i + 5 + n)
                .ok_or_else(|| bad("truncated frame"))?;
            match h[0] {
                0x00 => {
                    if msgs.len() >= max_msgs {
                        return Err(bad("too many messages"));
                    }
                    msgs.push(p.to_vec());
                }
                0x80 => trailer = Some(String::from_utf8_lossy(p).into_owned()),
                _ => return Err(bad("compressed or unknown frame")),
            }
            i += 5 + n;
        }
        Ok((msgs, trailer))
    }

    pub(super) fn trailer_field(t: &str, name: &str) -> Option<String> {
        t.split("\r\n").find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_string())
        })
    }
}

fn range_of(req: &svc::BlockRange) -> (u64, u64) {
    (
        req.start.as_ref().map_or(0, |b| b.height),
        req.end.as_ref().map_or(0, |b| b.height),
    )
}
