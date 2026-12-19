//! А-78: a deal chat never carries a wallet's keys. Whoever reads the chat could take the money: the peer, and in a
//! dispute the arbiter, who sees every message (А-54). The client refuses to send text that looks like a recovery
//! phrase or a private key, and the window that shows a chat to the arbiter names any such message already there.

/// The BIP-39 English word list (2048 words; the standard list, as shipped by the `bip0039` crate, MIT).
const BIP39: &str = include_str!("bip39-english.txt");

/// Consecutive list words that make a recovery phrase (BIP-39 phrases are 12–24 words).
const PHRASE_WORDS: usize = 12;

fn bip39(w: &str) -> bool {
    use std::sync::OnceLock;
    static SET: OnceLock<std::collections::HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        BIP39
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect()
    })
    .contains(w)
}

fn base58(s: &str) -> bool {
    s.bytes()
        .all(|c| c.is_ascii_alphanumeric() && !matches!(c, b'0' | b'O' | b'I' | b'l'))
}

/// What kind of wallet secret `text` holds, if any (a short English name for the user).
pub fn secret_in(text: &str) -> Option<&'static str> {
    // a recovery phrase: 12 or more words of the BIP-39 list in a row (numbering such as "1." or "1)" is skipped)
    let mut run = 0;
    for tok in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        if tok.is_empty() || tok.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if bip39(&tok.to_ascii_lowercase()) {
            run += 1;
            if run >= PHRASE_WORDS {
                return Some("a wallet recovery phrase");
            }
        } else {
            run = 0;
        }
    }
    for tok in text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'' | '`' | '(' | ')'))
    {
        let t = tok.trim_end_matches(['.', ':']);
        let l = t.to_ascii_lowercase();
        // Zcash: Sapling extended spending keys, unified spending keys
        if l.starts_with("secret-extended-key-")
            || l.starts_with("secret-spending-key-")
            || l.starts_with("uskmain1")
            || l.starts_with("usktest1")
        {
            return Some("a Zcash spending key");
        }
        // BIP-32 extended private keys (xprv, tprv, yprv, zprv, …)
        if t.len() >= 100
            && t.len() <= 120
            && base58(t)
            && ["xprv", "tprv", "yprv", "zprv", "uprv", "vprv"]
                .iter()
                .any(|p| t.starts_with(p))
        {
            return Some("an extended private key");
        }
        // WIF private keys (Bitcoin, Zcash transparent): 51–52 base58 characters
        if (t.len() == 51 || t.len() == 52)
            && base58(t)
            && matches!(t.as_bytes()[0], b'5' | b'K' | b'L' | b'c' | b'9')
        {
            return Some("a private key (WIF)");
        }
        // a raw 32-byte key written as 0x + 64 hex (a txid is written without 0x)
        if let Some(h) = t.strip_prefix("0x") {
            if h.len() == 64 && h.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Some("a private key (hex)");
            }
        }
    }
    None
}

/// The refusal a client shows instead of sending.
pub fn refusal(what: &str) -> String {
    format!(
        "Not sent: this looks like {what}. Never put a wallet's keys in a chat: the other side, and in a dispute the \
         arbiter, can read it and take the money. To sell a wallet, sell what is in it: the buyer pays into the safe, \
         you send the coins to the buyer's own address."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_phrases_and_keys_not_chat() {
        let phrase =
            "abandon ability able about above absent absorb abstract absurd abuse access accident";
        assert_eq!(secret_in(phrase), Some("a wallet recovery phrase"));
        let numbered = "here: 1. Abandon 2. ability 3. able 4. about 5. above 6. absent 7. absorb 8. abstract \
                        9. absurd 10. abuse 11. access 12. accident";
        assert_eq!(secret_in(numbered), Some("a wallet recovery phrase"));
        assert_eq!(
            secret_in(&phrase.replace(' ', "\n")),
            Some("a wallet recovery phrase")
        );
        // eleven words, or ordinary sentences, are not a phrase
        assert_eq!(
            secret_in(
                "abandon ability able about above absent absorb abstract absurd abuse access"
            ),
            None
        );
        for ok in [
            "The laptop never arrived and the seller stopped answering.",
            "I will ship it tomorrow morning, please check the tracking number then.",
            "txid 4d3c2b1a00ff4d3c2b1a00ff4d3c2b1a00ff4d3c2b1a00ff4d3c2b1a00ff4d3c",
            "my address utest1g48jte82e5tled9waceu4p53fyktgw7vpyml37pcvawa82fghuwmfupgqj96x4ry8hjp4z78f7cfahh5jtkx4shefl773lyyl56zcqgw",
            "",
        ] {
            assert_eq!(secret_in(ok), None, "{ok}");
        }
        assert_eq!(
            secret_in("key: secret-extended-key-test1qwerty"),
            Some("a Zcash spending key")
        );
        assert_eq!(
            secret_in("5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ"),
            Some("a private key (WIF)")
        );
        assert_eq!(
            secret_in(&format!("0x{}", "ab".repeat(32))),
            Some("a private key (hex)")
        );
        let xprv = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
        assert_eq!(secret_in(xprv), Some("an extended private key"));
    }
}
