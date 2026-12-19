//! Which Zcash network the adapter runs on: the public **testnet**, or a local **regtest** (zebrad + lightwalletd on
//! loopback, NU7/Ironwood active from a configured height), or the **mainnet** when chosen explicitly (D-100: real ZEC,
//! deals capped by `MAINNET_DEAL_CAP_ZAT`; NU7 since 3 543 405, NU8 since 3 685 000).
//!
//! - mainnet: lightwalletd over TLS, `chainName = "main"`, Sapling at 419 200, addresses `u1…`, viewing keys `uview1…`;
//!
//! - testnet: lightwalletd over TLS (+ `HTTPS_PROXY`), `chainName = "test"`, Sapling at 280 000, NU7 at 4 465 026,
//!   addresses `utest1…`, viewing keys `uviewtest1…`;
//! - regtest: lightwalletd over TLS or plain `http://` **on a loopback host only**, `chainName = "regtest"`,
//!   activation heights from configuration (`--regtest-activations`), addresses `uregtest1…`, `uviewregtest1…`.

use zcash_protocol::consensus::{
    BlockHeight, NetworkType, NetworkUpgrade, Parameters, MAIN_NETWORK, TEST_NETWORK,
};
use zcash_protocol::local_consensus::LocalNetwork;

use crate::Error;

/// Network of the adapter (also a `zcash_protocol::consensus::Parameters` for address/key encoding).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZNet {
    /// The Zcash mainnet: real ZEC (D-100). Only when chosen explicitly (`--network main`); deals are capped
    /// ([`crate::MAINNET_DEAL_CAP_ZAT`]).
    Main,
    Test,
    Regtest(LocalNetwork),
}

/// Regtest activation heights used when none are configured: everything through NU7 at height 1, NU8 off (the
/// local zebrad regtest is NU7; enable with `--regtest-activations nu8=H`).
pub fn regtest_default() -> LocalNetwork {
    let one = Some(BlockHeight::from_u32(1));
    LocalNetwork {
        overwinter: one,
        sapling: one,
        blossom: one,
        heartwood: one,
        canopy: one,
        nu5: one,
        nu6: one,
        nu6_1: one,
        nu6_2: one,
        nu6_3: one,
        nu7: one,
        nu8: None,
    }
}

const NAMES: [&str; 12] = [
    "overwinter",
    "sapling",
    "blossom",
    "heartwood",
    "canopy",
    "nu5",
    "nu6",
    "nu6_1",
    "nu6_2",
    "nu6_3",
    "nu7",
    "nu8",
];

fn slots(l: &mut LocalNetwork) -> [&mut Option<BlockHeight>; 12] {
    [
        &mut l.overwinter,
        &mut l.sapling,
        &mut l.blossom,
        &mut l.heartwood,
        &mut l.canopy,
        &mut l.nu5,
        &mut l.nu6,
        &mut l.nu6_1,
        &mut l.nu6_2,
        &mut l.nu6_3,
        &mut l.nu7,
        &mut l.nu8,
    ]
}

/// Parses `name=height,…` (names: overwinter … nu8; `none` = not active) on top of [`regtest_default`].
pub fn parse_regtest_activations(s: &str) -> Result<LocalNetwork, Error> {
    let mut l = regtest_default();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (k, v) = part
            .split_once('=')
            .ok_or_else(|| Error::Other(format!("activation {part:?}: name=height expected")))?;
        let i = NAMES.iter().position(|n| *n == k.trim()).ok_or_else(|| {
            Error::Other(format!(
                "unknown upgrade {k:?} (known: {})",
                NAMES.join(", ")
            ))
        })?;
        let h = match v.trim() {
            "none" => None,
            n => {
                Some(BlockHeight::from_u32(n.parse::<u32>().map_err(|_| {
                    Error::Other(format!("{k}: height expected"))
                })?))
            }
        };
        *slots(&mut l)[i] = h;
    }
    Ok(l)
}

/// `name=height,…` (inverse of [`parse_regtest_activations`]).
pub fn format_activations(l: &LocalNetwork) -> String {
    let mut c = *l;
    NAMES
        .iter()
        .zip(slots(&mut c))
        .map(|(n, h)| {
            format!(
                "{n}={}",
                h.map(|h| u32::from(h).to_string())
                    .unwrap_or_else(|| "none".into())
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

impl ZNet {
    /// From `--network test|regtest` (+ regtest activations).
    pub fn from_args(network: &str, regtest_activations: Option<&str>) -> Result<ZNet, Error> {
        match (network, regtest_activations) {
            ("test", None) => Ok(ZNet::Test),
            ("test", Some(_)) => Err(Error::Other(
                "--regtest-activations is for --network regtest only".into(),
            )),
            ("regtest", a) => Ok(ZNet::Regtest(
                a.map(parse_regtest_activations)
                    .transpose()?
                    .unwrap_or_else(regtest_default),
            )),
            ("main" | "mainnet", None) => Ok(ZNet::Main),
            ("main" | "mainnet", Some(_)) => Err(Error::Other(
                "--regtest-activations is for --network regtest only".into(),
            )),
            (n, _) => Err(Error::Other(format!(
                "unknown network {n:?} (main | test | regtest)"
            ))),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            ZNet::Main => "main",
            ZNet::Test => "test",
            ZNet::Regtest(_) => "regtest",
        }
    }

    /// `GetLightdInfo.chainName` this network must report.
    pub fn chain_name(&self) -> &'static str {
        self.name()
    }

    pub fn nu7_activation(&self) -> Option<u64> {
        self.activation_height(NetworkUpgrade::Nu7).map(u64::from)
    }

    pub fn nu8_activation(&self) -> Option<u64> {
        self.activation_height(NetworkUpgrade::Nu8).map(u64::from)
    }

    /// Required `saplingActivationHeight`: the testnet's, or the configured regtest one (default 1).
    pub fn expected_sapling(&self) -> u64 {
        match self {
            ZNet::Main => crate::lwd::MAINNET_SAPLING_ACTIVATION,
            ZNet::Test => crate::TESTNET_SAPLING_ACTIVATION,
            ZNet::Regtest(l) => l
                .activation_height(NetworkUpgrade::Sapling)
                .map(u64::from)
                .unwrap_or(0),
        }
    }

    pub fn ua_prefix(&self) -> &'static str {
        match self {
            ZNet::Main => "u1",
            ZNet::Test => "utest1",
            ZNet::Regtest(_) => "uregtest1",
        }
    }

    pub fn ufvk_prefix(&self) -> &'static str {
        match self {
            ZNet::Main => "uview1",
            ZNet::Test => "uviewtest1",
            ZNet::Regtest(_) => "uviewregtest1",
        }
    }

    /// Plain-HTTP lightwalletd is allowed only on regtest and only to a loopback host.
    pub fn allows_plain_http(&self, host: &str) -> bool {
        matches!(self, ZNet::Regtest(_))
            && matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1")
    }

    /// JSON form (for `treasury.public.json`).
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            ZNet::Main => serde_json::json!({"network": "main"}),
            ZNet::Test => serde_json::json!({"network": "test"}),
            ZNet::Regtest(l) => {
                serde_json::json!({"network": "regtest", "activations": format_activations(l)})
            }
        }
    }
}

impl Parameters for ZNet {
    fn network_type(&self) -> NetworkType {
        match self {
            ZNet::Main => NetworkType::Main,
            ZNet::Test => NetworkType::Test,
            ZNet::Regtest(_) => NetworkType::Regtest,
        }
    }
    fn activation_height(&self, nu: NetworkUpgrade) -> Option<BlockHeight> {
        match self {
            // ZIP 280: NU8 on the mainnet from 3 685 000 (`zcash_protocol 0.12.0-pre.1` predates that height; the
            // branch id 0x42E13092 is the same). Without it a mainnet transaction would be signed for NU7 and refused.
            ZNet::Main if nu == NetworkUpgrade::Nu8 => {
                Some(BlockHeight::from_u32(crate::NU8_MAINNET_ACTIVATION as u32))
            }
            ZNet::Main => MAIN_NETWORK.activation_height(nu),
            ZNet::Test => TEST_NETWORK.activation_height(nu),
            ZNet::Regtest(l) => l.activation_height(nu),
        }
    }
}

/// Known consensus branch IDs (hex, as lightwalletd prints them) → upgrade name. NU8 (`0x42E13092`, testnet
/// activation 4 726 000) is known from `zcash_protocol 0.12.0-pre.1` on (not to the 0.11 stack).
pub fn branch_name(hex: &str) -> &'static str {
    match hex.to_ascii_lowercase().as_str() {
        "c2d6d0b4" => "NU5",
        "c8e71055" => "NU6",
        "4dec4df0" => "NU6.1",
        "5437f330" => "NU6.2",
        "37a5165b" => "NU6.3",
        crate::NU7_BRANCH_HEX => "NU7",
        crate::NU8_BRANCH_HEX => "NU8",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_and_activations() {
        assert_eq!(ZNet::from_args("test", None).unwrap(), ZNet::Test);
        assert_eq!(ZNet::from_args("main", None).unwrap(), ZNet::Main);
        assert_eq!(ZNet::from_args("mainnet", None).unwrap(), ZNet::Main);
        assert!(ZNet::from_args("main", Some("nu7=1")).is_err());
        assert!(ZNet::from_args("test", Some("nu7=5")).is_err());
        let r = ZNet::from_args("regtest", Some("nu6_3=2, nu7=10")).unwrap();
        assert_eq!(r.nu7_activation(), Some(10));
        assert_eq!(
            r.activation_height(NetworkUpgrade::Nu6_3),
            Some(BlockHeight::from_u32(2))
        );
        assert_eq!(
            r.activation_height(NetworkUpgrade::Nu5),
            Some(BlockHeight::from_u32(1))
        );
        let ZNet::Regtest(l) = r else { unreachable!() };
        assert_eq!(
            parse_regtest_activations(&format_activations(&l)).unwrap(),
            l
        );
        assert!(parse_regtest_activations("nu9=1").is_err());
        assert_eq!(parse_regtest_activations("nu7=none").unwrap().nu7, None);
        assert_eq!(
            ZNet::Test.nu7_activation(),
            Some(crate::NU7_TESTNET_ACTIVATION)
        );
        assert_eq!(
            ZNet::Test.nu8_activation(),
            Some(crate::NU8_TESTNET_ACTIVATION)
        );
        assert_eq!(
            regtest_default().nu8,
            None,
            "local regtest stays NU7 unless nu8=H is configured"
        );
        assert_eq!(
            u32::from(zcash_protocol::consensus::BranchId::Nu8),
            crate::BRANCH_ID_NU8
        );
        assert_eq!(super::branch_name(crate::NU8_BRANCH_HEX), "NU8");
    }

    #[test]
    fn plain_http_only_regtest_loopback() {
        let r = ZNet::Regtest(regtest_default());
        assert!(r.allows_plain_http("127.0.0.1"));
        assert!(r.allows_plain_http("localhost"));
        assert!(!r.allows_plain_http("10.0.0.5"));
        assert!(!r.allows_plain_http("testnet.zec.rocks"));
        assert!(!ZNet::Test.allows_plain_http("127.0.0.1"));
    }
}
