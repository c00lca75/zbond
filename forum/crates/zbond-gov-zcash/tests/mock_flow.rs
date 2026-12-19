//! Наблюдатель казны на моке → заголовок devnet → функция перехода; проверка заголовка валидатором (А-9.1).

use zbond_gov_core::{begin_block, finish_block, Genesis, State};
use zbond_gov_zcash::{HeaderMismatch, MockView, Observer, ZcFields};

fn genesis() -> Genesis {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/spec/test-vectors/50-governance/stf-01-method1.json"
    );
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    Genesis::from_cbor(&hex::decode(v["genesis"].as_str().unwrap()).unwrap()).unwrap()
}

const CONF: u64 = 2; // zc_conf genesis векторов

fn step(st: &mut State, g: &Genesis, f: &ZcFields) -> Result<(), u16> {
    let h = st.height + 1;
    let prev = st.prev_hash;
    begin_block(st, g, h, prev, f.zc_tip, &f.zc_in, &f.zc_spent)?;
    finish_block(st);
    Ok(())
}

#[test]
fn leader_and_validator_agree_and_stf_ingests() {
    let g = genesis();
    let mut st = State::genesis(&g);
    let mut view = MockView::new(100);
    let mut leader = Observer::new(90);
    let mut val = Observer::new(90);

    let donation = view.pay(1_000_000_000, None);
    let fee = view.pay(100_000, Some([7; 32]));
    view.mine(1);
    // ещё не подтверждено: 100 + 2 > 101
    let (f, found) = leader.propose(&view, CONF).unwrap();
    assert!(f.zc_in.is_empty());
    val.check(&view, CONF, &f).unwrap();
    step(&mut st, &g, &f).unwrap();
    leader.accept(&view, CONF, &f, &found);
    val.accept(&view, CONF, &f, &found);

    view.mine(1);
    let (f, found) = leader.propose(&view, CONF).unwrap();
    assert_eq!(f.zc_in.len(), 2);
    assert_eq!(val.check(&view, CONF, &f).unwrap(), found);
    step(&mut st, &g, &f).unwrap();
    leader.accept(&view, CONF, &f, &found);
    val.accept(&view, CONF, &f, &found);
    assert_eq!(st.zc_pool.len(), 2);
    assert_eq!(st.treasury_balance().unwrap(), 1_000_100_000);

    // казна тратит пожертвование; сдача приходит в том же окне скана
    view.spend(&donation);
    let change = view.pay(949_990_000, Some([9; 32]));
    view.mine(2);
    let (f, found) = leader.propose(&view, CONF).unwrap();
    assert_eq!(f.zc_spent, vec![(donation.txid, 0)]);
    assert_eq!(f.zc_in[0].txid, change.txid);
    val.check(&view, CONF, &f).unwrap();
    step(&mut st, &g, &f).unwrap();
    leader.accept(&view, CONF, &f, &found);
    assert_eq!(st.treasury_balance().unwrap(), 100_000 + 949_990_000);
    let _ = fee;
}

#[test]
fn validator_rejects_forged_omitted_and_fake_spent() {
    let mut view = MockView::new(100);
    let leader = Observer::new(90);
    let val = Observer::new(90);
    let real = view.pay(5, None);
    view.mine(3);
    let (f, _) = leader.propose(&view, CONF).unwrap();

    // выдуманный платёж (бесплатный голос)
    let mut forged = f.clone();
    let mut fake = forged.zc_in[0].clone();
    fake.txid[0] ^= 1;
    forged.zc_in.push(fake);
    assert!(matches!(
        val.check(&view, CONF, &forged),
        Err(HeaderMismatch::UnknownOutput(_))
    ));

    // искажённая сумма
    let mut bumped = f.clone();
    bumped.zc_in[0].value = 1_000_000;
    assert!(matches!(
        val.check(&view, CONF, &bumped),
        Err(HeaderMismatch::UnknownOutput(_))
    ));

    // пропуск платежа (цензура)
    let mut omitted = f.clone();
    omitted.zc_in.clear();
    assert!(matches!(
        val.check(&view, CONF, &omitted),
        Err(HeaderMismatch::Omitted(_))
    ));

    // «потрачен», хотя не потрачен
    let mut spent = f.clone();
    spent.zc_spent.push((real.txid, 0));
    assert!(matches!(
        val.check(&view, CONF, &spent),
        Err(HeaderMismatch::NotSpent(_))
    ));

    // tip впереди своего
    let mut ahead = f.clone();
    ahead.zc_tip += 10;
    assert!(matches!(
        val.check(&view, CONF, &ahead),
        Err(HeaderMismatch::TipAhead { .. })
    ));

    val.check(&view, CONF, &f).unwrap();
}
