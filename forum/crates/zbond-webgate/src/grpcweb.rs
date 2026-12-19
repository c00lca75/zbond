//! gRPC-web (binary, `application/grpc-web+proto`) → gRPC to lightwalletd, for the six methods zbondd calls
//! (`zbond_testnet::rpc`). Messages are forwarded as bytes (no re-encoding, no inspection); each answer is the data
//! frames + one trailer frame. The browser side checks everything (network gate, linking, txid) as natively.

use bytes::{Buf, BufMut};
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder};
use tonic::transport::Channel;
use tonic::Status;

pub const SVC: &str = "/cash.z.wallet.sdk.rpc.CompactTxStreamer/";
/// The methods the web zbondd uses; `true` = server streaming.
pub const METHODS: &[(&str, bool)] = &[
    ("GetLightdInfo", false),
    ("GetLatestBlock", false),
    ("GetBlockRange", true),
    ("GetTransaction", false),
    ("GetTreeState", false),
    ("SendTransaction", false),
];
pub const MAX_MSG: usize = 4 << 20;
/// Most messages of one streamed answer (a `GetBlockRange` page is ≤ 1000 blocks).
pub const MAX_STREAM: usize = 1001;

#[derive(Clone, Copy, Default)]
pub struct Raw;
pub struct RawEnc;
pub struct RawDec;

impl Encoder for RawEnc {
    type Item = Vec<u8>;
    type Error = Status;
    fn encode(&mut self, item: Vec<u8>, dst: &mut EncodeBuf<'_>) -> Result<(), Status> {
        dst.put_slice(&item);
        Ok(())
    }
}
impl Decoder for RawDec {
    type Item = Vec<u8>;
    type Error = Status;
    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Vec<u8>>, Status> {
        let mut v = vec![0u8; src.remaining()];
        src.copy_to_slice(&mut v);
        Ok(Some(v))
    }
}
impl Codec for Raw {
    type Encode = Vec<u8>;
    type Decode = Vec<u8>;
    type Encoder = RawEnc;
    type Decoder = RawDec;
    fn encoder(&mut self) -> RawEnc {
        RawEnc
    }
    fn decoder(&mut self) -> RawDec {
        RawDec
    }
}

/// The one request message of a gRPC-web body (one uncompressed data frame, nothing after it).
pub fn request_message(body: &[u8]) -> Result<Vec<u8>, String> {
    if body.len() < 5 || body[0] != 0 {
        return Err("expected one uncompressed data frame".into());
    }
    let n = u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
    if n > MAX_MSG || body.len() != 5 + n {
        return Err("bad frame length".into());
    }
    Ok(body[5..].to_vec())
}

/// gRPC-web answer body: data frames, then the trailer frame.
pub fn answer(msgs: &[Vec<u8>], code: i32, message: &str) -> Vec<u8> {
    let mut out = vec![];
    for m in msgs {
        out.push(0);
        out.extend_from_slice(&(m.len() as u32).to_be_bytes());
        out.extend_from_slice(m);
    }
    let msg: String = message
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .take(300)
        .collect();
    let t = format!("grpc-status:{code}\r\ngrpc-message:{msg}\r\n");
    out.push(0x80);
    out.extend_from_slice(&(t.len() as u32).to_be_bytes());
    out.extend_from_slice(t.as_bytes());
    out
}

/// Forwards one call; returns the gRPC-web body (errors become a trailer with their status).
pub async fn forward(ch: Channel, method: &str, streaming: bool, msg: Vec<u8>) -> Vec<u8> {
    let path: http::uri::PathAndQuery = match format!("{SVC}{method}").parse() {
        Ok(p) => p,
        Err(_) => return answer(&[], 12, "bad method"),
    };
    let mut g = tonic::client::Grpc::new(ch)
        .max_decoding_message_size(MAX_MSG)
        .max_encoding_message_size(MAX_MSG);
    if let Err(e) = g.ready().await {
        return answer(&[], 14, &format!("lightwalletd unavailable: {e}"));
    }
    if !streaming {
        return match g.unary(tonic::Request::new(msg), path, Raw).await {
            Ok(r) => answer(&[r.into_inner()], 0, ""),
            Err(s) => answer(&[], s.code() as i32, s.message()),
        };
    }
    match g
        .server_streaming(tonic::Request::new(msg), path, Raw)
        .await
    {
        Err(s) => answer(&[], s.code() as i32, s.message()),
        Ok(r) => {
            let mut st = r.into_inner();
            let mut v = vec![];
            loop {
                match st.message().await {
                    Ok(Some(m)) => {
                        v.push(m);
                        if v.len() > MAX_STREAM {
                            return answer(&[], 8, "too many messages");
                        }
                    }
                    Ok(None) => return answer(&v, 0, ""),
                    Err(s) => return answer(&v, s.code() as i32, s.message()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        assert_eq!(request_message(&[0, 0, 0, 0, 2, 7, 8]).unwrap(), vec![7, 8]);
        assert!(request_message(&[1, 0, 0, 0, 0]).is_err());
        assert!(request_message(&[0, 0, 0, 0, 2, 7]).is_err());
        assert!(request_message(&[0, 0, 0, 0, 1, 7, 8]).is_err());
        let a = answer(&[vec![1, 2]], 3, "bad\nthing");
        assert_eq!(&a[..7], &[0, 0, 0, 0, 2, 1, 2]);
        assert_eq!(a[7], 0x80);
        assert!(String::from_utf8_lossy(&a[12..])
            .starts_with("grpc-status:3\r\ngrpc-message:bad?thing"));
    }
}
