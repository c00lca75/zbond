//! `GET /rate.json`: the USD price of 1 ZEC for the terms dialog's USD → ZEC helper, served from this gateway's cache.
//!
//! The browser never talks to a price service. The gateway polls one on a fixed timer ([`zbond_testnet::price`]),
//! whether or not anyone is pricing a deal, through `--proxy` / `--tor` when set, so the service learns nothing about
//! users. The answer is the same for everyone and carries no deal data. `--price-url URL` picks the source (default
//! CoinGecko; another gateway's `/rate.json` works too), `--no-price-feed` turns it off.

use zbond_testnet::price::Feed;

use crate::Resp;

/// The `/rate.json` answer: the cached rate while it is fresh, else 503.
pub fn answer(feed: &Feed) -> Resp {
    match feed.view() {
        Ok(v) => {
            let mut r = Resp::json(&v);
            r.headers.push(("Cache-Control", "no-store".into()));
            r
        }
        Err(e) => crate::node_error(503, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_a_fresh_rate_and_refuses_none() {
        let f = Feed::new(zbond_testnet::price::DEFAULT_URL).unwrap();
        assert_eq!(answer(&f).status, 503, "nothing fetched yet");
        f.set(
            665.68,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        );
        let r = answer(&f);
        assert_eq!(r.status, 200);
        let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["usd"], 665.68);
        assert_eq!(v["source"], "CoinGecko");
    }
}
