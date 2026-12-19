//! `zbond-signer` — валидатор как подписант (А-15.8, §7.1, §7.3 `50-governance.md`).
//!
//! Подписант **не доверяет статусу ноды**: genesis берёт из своего каталога, журнал блоков забирает у
//! ноды и воспроизводит сам с полной проверкой (`Chain::apply_checked`: сертификаты, подписи, STF, корни,
//! поля Zcash против своего скана). Решения — только по своему состоянию:
//! - `ValidatorConfirm` — если в своём состоянии итог `passed` и окно подтверждения открыто (§7.1);
//! - подпись выплаты казны — если в своём состоянии `PendingSpend.status = 1`, не исполнено, запрос
//!   сборщика совпадает с решением, и в журнале подписанта нет другой подписи по этому решению (§7.3
//!   P1, P2, P6, P10). Дайджест подписант считает сам из своего состояния, а не берёт у сборщика.
//!
//! В devnet казна — мок, поэтому подписывается дайджест `pczt_digest`. Для настоящей PCZT — `check_pczt`
//! (фича `escrow`): тот же воспроизведённый `State` уходит в `zbond_gov_zcash::policy::policy_check`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value as J};
use zbond_gov_core::sig::HybridKey;
use zbond_gov_core::state::MsgId;
use zbond_gov_zcash::journal::SignerJournal;

use crate::api::pczt_digest;
use crate::block::split_log;
use crate::chain::Chain;
use crate::client::Api;
use crate::keys::{self, KeyFile};
use crate::mockzc::MockZcash;
use crate::util::hex32;

/// Что сборщик просит подписать (то, что он показал бы человеку).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayoutRequest {
    pub amount: u64,
    pub to: Vec<u8>,
}

pub struct TreasurySigner {
    pub name: String,
    pub seat: u64,
    key: HybridKey,
    pub chain: Chain,
    zc: MockZcash,
    /// Own real Zcash view (demo dir has `zcash.json`): the signer scans the treasury itself, A-9.1.
    real: Option<crate::zcreal::RealZc>,
    journal: SignerJournal,
    pub journal_path: PathBuf,
}

impl TreasurySigner {
    /// Журнал подписанта: `<demo>/signer-<name>.journal`.
    pub fn open(demo: &Path, name: &str) -> Result<Self, String> {
        let kf = KeyFile::load(demo, name)?;
        let seat = kf
            .seat
            .ok_or_else(|| format!("{name} is not a validator"))?;
        let g = keys::load_genesis(&demo.join("genesis.cbor"))?;
        let journal_path = demo.join(format!("signer-{name}.journal"));
        let journal = SignerJournal::open(&journal_path)
            .map_err(|e| format!("{name}: signer journal: {e}"))?;
        let real = match crate::zcreal::RealSpec::from_demo(demo)? {
            Some(spec) => Some(
                crate::zcreal::open(&spec, &g)
                    .map_err(|e| format!("{name}: own Zcash view: {e}"))?,
            ),
            None => None,
        };
        crate::zcreal::check_mode(&g, real.is_some())?;
        let mut chain = Chain::new(g);
        if let Some(r) = &real {
            chain.obs = zbond_gov_zcash::Observer::new(r.birthday);
        }
        Ok(TreasurySigner {
            name: name.to_string(),
            seat,
            key: kf.key(),
            chain,
            zc: MockZcash::default(),
            real,
            journal,
            journal_path,
        })
    }

    /// Забирает у ноды новые блоки и мок-цепочку Zcash и воспроизводит их сам. Любой непроходящий блок —
    /// ошибка: подписант не подписывает поверх цепочки, которую не смог проверить.
    pub fn sync(&mut self, api: &dyn Api) -> Result<u64, String> {
        loop {
            let from = self.chain.height() + 1;
            let r = api.call("GET", &format!("/blocks?from={from}&limit=200"), None)?;
            let mut log = vec![];
            for b in r["blocks"].as_array().ok_or("blocks")? {
                log.extend(hex::decode(b.as_str().unwrap_or("")).map_err(|e| e.to_string())?);
            }
            if log.is_empty() {
                return Ok(self.chain.height());
            }
            // Снимок Zcash — ПОСЛЕ блоков: он только растёт и покрывает `zc_tip` любого уже выданного блока
            // (иначе лидер успевает выпустить блок с более новой вершиной — ложный TipAhead).
            if self.real.is_none() {
                self.zc = MockZcash::from_json(&api.call("GET", "/zc/chain", None)?)?;
            }
            let ufvk = self.chain.g.treasury_ufvk.clone();
            for b in split_log(&log)? {
                if b.header.height <= self.chain.height() {
                    continue;
                }
                // Реальный Zcash: свой lightwalletd может отставать от лидера на блок-другой (и кэширует вершину
                // `TIP_TTL`). `TipAhead` — «ещё не видно», а не подлог: ждём свою вершину (до ~15 с), не доверяя
                // лидеру. `apply_checked` не меняет состояние при ошибке, повтор безопасен. Остальные ошибки — сразу.
                let mut tries = 0;
                loop {
                    let view = crate::node::view_of(&self.zc, &self.real, &ufvk);
                    match self.chain.apply_checked(b.clone(), Some(&*view)) {
                        Ok(()) => break,
                        Err(e) if self.real.is_some() && e.contains("TipAhead") && tries < 30 => {
                            tries += 1;
                            std::thread::sleep(std::time::Duration::from_millis(500));
                        }
                        Err(e) => {
                            return Err(format!(
                                "{}: own replay REJECTED the node's chain: {e}",
                                self.name
                            ))
                        }
                    }
                }
            }
        }
    }

    /// §7.1: подтверждать только решение, которое прошло в своём пересчёте, пока окно открыто.
    pub fn check_confirm(&self, pid: &MsgId) -> Result<(), String> {
        let st = &self.chain.st;
        let p = st.props.get(pid).ok_or("proposal unknown in own replay")?;
        if p.result != 1 {
            return Err(format!(
                "own replay: proposal result is {} (not passed); refusing to confirm",
                p.result
            ));
        }
        let ps = st.pending.get(pid).ok_or("own replay: no pending spend")?;
        if ps.status != 0 {
            return Err(format!(
                "own replay: pending spend status {} (confirmation window closed)",
                ps.status
            ));
        }
        if ps.confirms.contains(&self.seat) {
            return Err("own replay: already confirmed by this seat".into());
        }
        if st.height + 1 >= ps.not_before {
            return Err("own replay: confirmation window closed (not_before reached)".into());
        }
        Ok(())
    }

    /// §7.3 (мок-казна): подпись выплаты. Возвращает `{seat, ed, ml}` для `/zc/treasury-spend`.
    pub fn sign_payout(&mut self, pid: &MsgId, req: &PayoutRequest) -> Result<J, String> {
        if self.real.is_some() {
            return Err(crate::zcreal::STEP2.into());
        }
        let st = &self.chain.st;
        let ps = st
            .pending
            .get(pid)
            .ok_or("P1: no pending spend in own replay")?;
        if ps.status != 1 || ps.exec_ref.is_some() {
            return Err(format!(
                "P1: own replay says status {} (must be 1, not executed); refusing",
                ps.status
            ));
        }
        if req.amount != ps.amount {
            return Err(format!(
                "P6: collector asks {} zat, decision is {} zat; refusing",
                req.amount, ps.amount
            ));
        }
        if req.to != ps.to {
            return Err("P2: collector's recipient differs from the decision; refusing".into());
        }
        let digest = pczt_digest(&self.chain.cid, pid, ps.amount, &ps.to);
        if self.journal.get(pid).is_some_and(|d| d != digest) {
            return Err(format!(
                "P10: {} already signed a different payout for this proposal (A-9.2); refusing",
                self.name
            ));
        }
        // Запись в журнал (fsync) — до выдачи подписи.
        self.journal
            .record(*pid, digest)
            .map_err(|e| format!("signer journal: {e}"))?;
        use ed25519_dalek::Signer as _;
        use ml_dsa::signature::Signer as _;
        let ed = self.key.ed.sign(&digest).to_bytes();
        let ml = self.key.ml.sign(&digest).encode();
        Ok(
            json!({"seat": self.seat, "ed": hex::encode(ed), "ml": hex::encode(&ml[..]), "digest": hex32(&digest)}),
        )
    }

    /// Real treasury PCZT (feature `testnet`): §7.3 P1–P11 on this seat's own replayed state, its own journal and its
    /// own Zcash view — the treasury FVK from the genesis UFVK, the tip and the consensus branch from its own fresh
    /// lightwalletd connection (the branch must be NU7 or NU8, `zbond_testnet::SUPPORTED_BRANCHES`). Only after `Ok` may the
    /// seat enter FROST round 1; the sighash to sign is the one returned here (computed by the seat).
    #[cfg(feature = "testnet")]
    pub fn approve_real(
        &mut self,
        pid: &MsgId,
        pczt: &pczt::Pczt,
    ) -> Result<zbond_gov_zcash::policy::Approved, String> {
        let r = self.real.as_ref().ok_or("not a real-Zcash signer")?;
        let public = crate::zcreal::step2::public(&r.spec)?;
        let fvk = zbond_testnet::treasury::fvk_from_ufvk(&public.net, &self.chain.g.treasury_ufvk)
            .map_err(|e| e.to_string())?;
        let (tip, branch) = crate::zcreal::step2::own_tip_branch(&r.spec, &public)?;
        if !zbond_testnet::supported_branch(branch) {
            return Err(format!("own lightwalletd reports consensus branch {branch:08x}, not NU7/NU8; refusing to sign"));
        }
        self.check_pczt(pid, pczt, &fvk, crate::zcreal::step2::FEE_MAX, tip, branch)
            .map_err(|e| format!("policy_check refused the PCZT: {e:?} (own Zcash tip {tip})"))
    }

    /// Ключ для подписи `ValidatorConfirm` (только после [`Self::check_confirm`]).
    pub fn key(&self) -> &HybridKey {
        &self.key
    }

    /// Настоящая PCZT: §7.3 целиком по своему воспроизведённому состоянию.
    #[cfg(feature = "escrow")]
    pub fn check_pczt(
        &mut self,
        pid: &MsgId,
        pczt: &pczt::Pczt,
        treasury: &orchard::keys::FullViewingKey,
        fee_max: u64,
        zc_tip: u64,
        branch_id: u32,
    ) -> Result<zbond_gov_zcash::policy::Approved, zbond_gov_zcash::policy::PolicyError> {
        let ctx = zbond_gov_zcash::policy::PolicyCtx {
            chain_id: self.chain.cid,
            st: &self.chain.st,
            treasury,
            fee_max,
            zc_tip,
            branch_id,
            max_expiry_delta: 40,
        };
        zbond_gov_zcash::policy::policy_check(&ctx, pid, pczt, &mut self.journal)
    }
}
