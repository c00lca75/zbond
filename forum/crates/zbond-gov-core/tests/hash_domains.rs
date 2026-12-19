//! Personalization (hash domain) audit for the whole workspace.
//!
//! Why it exists: `hash::personal` accepts at most 16 bytes and panics on a longer domain, and a renamed domain is
//! silently a *different hash* (every message id, every block hash and every stored record changes). The ZBOND
//! rebrand renamed crates, paths, binaries and environment variables, and it must not rename the domains that are
//! already on the wire. Both properties are checked statically here, without running the code:
//!
//!   1. every literal handed to a BLAKE2b personalization helper (`h`, `h_parts`, `h512_parts`, `hq`, `hq_parts`,
//!      `personal`) fits in 16 bytes, and no over-long `const` domain is passed to one of them;
//!   2. the set of `ZKF_` domains (the historical, pre-rename names) is pinned, and the Python reference model uses
//!      no domain that Rust does not have.
//!
//! `escrow-seal` has its own `h_esc`/`hq_esc`, which hash domain ‖ input (not a BLAKE2b personalization), so their
//! long tags are fine and are only part of the pinned name set.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// BLAKE2b personalization is 16 bytes; `hash::personal` rejects longer ones at run time.
const MAX: usize = 16;

/// The BLAKE2b personalization entry points of the workspace.
const HELPERS: [&str; 6] = [
    "h(",
    "h_parts(",
    "h512_parts(",
    "hq(",
    "hq_parts(",
    "personal(",
];

#[derive(Debug)]
struct Domain {
    line: usize,
    name: String,
    /// Passed to a helper directly (a BLAKE2b personalization) rather than kept in a `const`.
    direct: bool,
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_sources(&p, out);
        } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
            out.push(p);
        }
    }
}

fn crate_sources(root: &Path) -> Vec<PathBuf> {
    let mut srcs = Vec::new();
    for c in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        rust_sources(&c.path().join("src"), &mut srcs);
    }
    srcs.sort();
    srcs
}

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'0' => {
                    out.push(0);
                    i += 2;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                b'"' => {
                    out.push(b'"');
                    i += 2;
                }
                b'x' if i + 3 < b.len() => match u8::from_str_radix(&s[i + 2..i + 4], 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 4;
                    }
                    Err(_) => {
                        out.push(b'\\');
                        i += 1;
                    }
                },
                _ => {
                    out.push(b'\\');
                    i += 1;
                }
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The literal starting at the first `"` of `rest`, if it ends on the same logical step.
fn literal(rest: &str) -> Option<(String, usize)> {
    let at = rest.find('"')?;
    let tail = &rest[at + 1..];
    let end = tail.find('"')?;
    let consumed = at + 1 + end + 1;
    Some((unescape(&tail[..end]), consumed))
}

/// Domains in one source text. The literal may sit on the next line (`h(\n  "ZKF_...",`), so the scan walks over
/// whitespace and a `b` prefix; anything else means the first argument is a variable or `format!`, which is skipped.
fn domains_in(text: &str) -> Vec<Domain> {
    // Unit tests use deliberately invalid domains (`#[should_panic] fn long_domain_forbidden`) and two-letter
    // samples; the audit is about the code that ships, and tests conventionally sit at the end of the file.
    let end = text
        .lines()
        .position(|l| l.trim() == "#[cfg(test)]")
        .unwrap_or(usize::MAX);
    let code: String = text
        .lines()
        .take(end)
        .map(|l| {
            if l.trim_start().starts_with("//") {
                ""
            } else {
                l
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut found: Vec<Domain> = Vec::new();
    for m in HELPERS {
        let mut from = 0;
        while let Some(i) = code[from..].find(m) {
            let at = from + i;
            // `h(` must start a call: not the tail of an identifier (`hash(`, `path(`, `finish(`)
            if let Some(prev) = code[..at].chars().next_back() {
                if prev.is_alphanumeric() || prev == '_' {
                    from = at + 1;
                    continue;
                }
            }
            let mut rest = &code[at + m.len()..];
            // `h(b"ZKF_...")`: a byte-string literal. A variable or `format!` as the first argument is not a
            // personalization we can read here.
            let trimmed = rest.trim_start();
            if let Some(r) = trimmed.strip_prefix('b') {
                if r.starts_with('"') {
                    rest = r;
                } else {
                    rest = trimmed;
                }
            } else {
                rest = trimmed;
            }
            if !rest.starts_with('"') {
                from = at + m.len();
                continue;
            }
            if let Some((name, consumed)) = literal(rest) {
                found.push(Domain {
                    line: 1 + code[..at].matches('\n').count(),
                    name,
                    direct: true,
                });
                from = code.len() - rest.len() + consumed;
            } else {
                from = at + m.len();
            }
        }
    }
    // Domains kept in constants: `const DOM_CTX: &str = "ZKF_..."`, `const X: &[u8] = b"ZKF_..."`.
    for (no, line) in code.lines().enumerate() {
        let t = line.trim_start();
        if !(t.starts_with("const ") || t.starts_with("pub const ")) {
            continue;
        }
        if !(t.contains(": &str") || t.contains(": &'static str") || t.contains(": &[u8]")) {
            continue;
        }
        let Some(eq) = t.find('=') else { continue };
        let rest = t[eq + 1..].trim_start();
        let rest = match rest.strip_prefix('b') {
            Some(r) if r.starts_with('"') => r,
            _ => rest,
        };
        if !rest.starts_with('"') {
            continue;
        }
        if let Some((name, _)) = literal(rest) {
            found.push(Domain {
                line: no + 1,
                name,
                direct: false,
            });
        }
    }
    found
}

fn read_text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// A literal that is a hash domain rather than data: it has an underscore or a letter that hex does not use
/// (escrow-seal's `h(b"0100…")` decodes a hex string and is not a personalization).
fn domain_like(s: &str) -> bool {
    s.contains('_')
        || s.bytes()
            .any(|b| b.is_ascii_alphabetic() && !matches!(b.to_ascii_lowercase(), b'a'..=b'f'))
}

fn name(d: &Domain) -> &str {
    // `ZKF_EscrowH_v1\0\0` is already zero-padded to 16 bytes: the name is the part before the NULs.
    d.name.trim_end_matches('\u{0}')
}

#[test]
fn every_personalization_fits_16_bytes() {
    let root = crate_sources_root();
    let srcs = crate_sources(&root);
    assert!(
        srcs.len() > 20,
        "the source scan found only {} files",
        srcs.len()
    );

    let mut too_long = Vec::new();
    let mut n = 0;
    for p in &srcs {
        let text = read_text(p);
        for d in domains_in(&text) {
            n += 1;
            if d.direct && domain_like(&d.name) && d.name.len() > MAX {
                too_long.push(format!(
                    "{}:{}: \"{}\" is {} bytes",
                    p.strip_prefix(&root).unwrap().display(),
                    d.line,
                    d.name,
                    d.name.len()
                ));
            }
        }
    }
    assert!(n > 50, "the source scan found only {n} personalizations");
    assert!(
        too_long.is_empty(),
        "{} personalization(s) are longer than the {MAX} bytes BLAKE2b allows; a renamed demo domain is silently \
         a different hash and `hash::personal` panics at run time:\n{}",
        too_long.len(),
        too_long.join("\n")
    );

    // A long domain is only legitimate where it is the *input* of a hash (escrow-seal's `h_esc`), never as a
    // BLAKE2b personalization. This is the part that a `const` would otherwise hide from the check above.
    let mut bad_consts = Vec::new();
    for p in &srcs {
        let text = read_text(p);
        let krate = p
            .strip_prefix(root.join("crates"))
            .unwrap()
            .components()
            .next()
            .unwrap()
            .as_os_str()
            .to_string_lossy()
            .into_owned();
        for d in domains_in(&text) {
            if d.direct || d.name.len() <= MAX || !name(&d).starts_with("ZKF_") {
                continue;
            }
            let n = name(&d);
            let mut own = Vec::new();
            rust_sources(&root.join("crates").join(&krate).join("src"), &mut own);
            let crate_text: String = own.iter().map(|q| read_text(q)).collect();
            for helper in HELPERS {
                if crate_text.contains(&format!("{helper}{n}")) {
                    bad_consts.push(format!(
                        "{}:{}: \"{n}\" is {} bytes and is passed to {helper}",
                        p.strip_prefix(&root).unwrap().display(),
                        d.line,
                        d.name.len()
                    ));
                }
            }
        }
    }
    assert!(
        bad_consts.is_empty(),
        "over-long domain constant(s) used as a BLAKE2b personalization:\n{}",
        bad_consts.join("\n")
    );
}

fn crate_sources_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn cryptographic_domains_keep_their_zkf_names() {
    let root = crate_sources_root();
    let mut rust: BTreeMap<String, usize> = BTreeMap::new();
    for p in &crate_sources(&root) {
        for d in domains_in(&read_text(p)) {
            if name(&d).starts_with("ZKF_") {
                rust.insert(name(&d).to_string(), d.name.len());
            }
        }
    }
    // Pinned list: a hash domain is a wire format. Renaming one silently invalidates every stored hash, message id
    // and on-chain record, so it must be a deliberate decision (+ vectors + the Python model), not part of a
    // rebrand. Adding a domain means adding it here and to the Python model in the same change.
    const PINNED: &[&str] = &[
        "ZKF_Anchor_v1",
        "ZKF_ArbPoll_v1",
        "ZKF_BallotPf_v1",
        "ZKF_BlockCert_v1",
        "ZKF_ChainId_v1",
        "ZKF_Change_v1",
        "ZKF_DcAddr_v1",
        "ZKF_DcAnchor_v1",
        "ZKF_DcDemo_v1",
        "ZKF_DcDiscl_v1",
        "ZKF_DcEscDkg_v1",
        "ZKF_DcEscInv_v1",
        "ZKF_DcEscLink_v1",
        "ZKF_DcEscPczt_v1",
        "ZKF_DcHsSig_v1",
        "ZKF_DcHsTr_v1",
        "ZKF_DcMsgSig_v1",
        "ZKF_DcProfile_v1",
        "ZKF_DcRepCard_v1",
        "ZKF_DcTerms_v1",
        "ZKF_DemoEvid_v1",
        "ZKF_EscArbLot_v1",
        "ZKF_EscArbLot_v2",
        "ZKF_EscEvid_v1",
        "ZKF_EscrowArbFee_v1",
        "ZKF_EscrowArbiterKey_v1",
        "ZKF_EscrowCollateral_v1",
        "ZKF_EscrowCompensate_v1",
        "ZKF_EscrowDeposit_v1",
        "ZKF_EscrowDkgCommit_v1",
        "ZKF_EscrowDkgFvk_v1",
        "ZKF_EscrowDkgNonce_v1",
        "ZKF_EscrowDkgPok_v1",
        "ZKF_EscrowH_v1",
        "ZKF_EscrowRefund_v1",
        "ZKF_EscrowRelease_v1",
        "ZKF_EscrowRuling_v1",
        "ZKF_EscrowRuling_v2",
        "ZKF_EscrowSealedCtx_v1",
        "ZKF_EscrowSealedDkg_v1",
        "ZKF_EscrowSetup_v1",
        "ZKF_FeePay_v1",
        "ZKF_Identity_v1",
        "ZKF_LogBlk_v1",
        "ZKF_MsgId_v2",
        "ZKF_MsgList_v1",
        "ZKF_NameCommit",
        "ZKF_NameKey_v1",
        "ZKF_Payout_v1",
        "ZKF_PubJuror_v1",
        "ZKF_RcptAddr_v1",
        "ZKF_SealAd_v1",
        "ZKF_SeatKeys_v1",
        "ZKF_SignerNf_v1",
        "ZKF_SliceBlk_v1",
        "ZKF_SliceRoot_v1",
        "ZKF_SliceSig_v1",
        "ZKF_StakeSecp256",
        "ZKF_TallyPf_v1",
        "ZKF_TxReceipt_v1",
        "ZKF_VoteCmt_v1",
        "ZKF_ZkRep_v0____",
    ];
    let pinned: BTreeSet<String> = PINNED.iter().map(|s| s.to_string()).collect();
    let found: BTreeSet<String> = rust.keys().cloned().collect();
    let added: Vec<&String> = found.difference(&pinned).collect();
    let removed: Vec<&String> = pinned.difference(&found).collect();
    assert!(
        added.is_empty() && removed.is_empty(),
        "the set of ZKF_ domains changed.\nnew: {added:?}\ngone: {removed:?}\n\
         A cryptographic domain is a wire format: renaming it changes every hash. If the change is intended, update \
         the pinned list, the test vectors and the Python reference model together."
    );

    // The independent Python model must not drift from Rust.
    let py = read_text(&root.join("../docs/spec/tools/gov_ref.py"))
        + &read_text(&root.join("../docs/spec/tools/dc_ref.py"));
    let mut py_domains = BTreeSet::new();
    for part in py.split('\'').skip(1).step_by(2) {
        if part.starts_with("ZKF_") {
            py_domains.insert(part.to_string());
        }
    }
    assert!(
        py_domains.len() > 10,
        "the Python scan found only {} domains",
        py_domains.len()
    );
    let missing: Vec<&String> = py_domains.difference(&found).collect();
    assert!(
        missing.is_empty(),
        "the Python reference model uses domains the Rust code does not: {missing:?}"
    );
}
