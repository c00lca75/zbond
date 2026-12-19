//! Журнал подписанта казны: одна подпись на решение (А-9.2 п. 3, §7.3 P10). Общий для мок-пути devnet
//! (дайджест выплаты) и настоящих PCZT (`policy_check`, sighash).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

fn unhex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

fn hex(b: &[u8; 32]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Подписанная трата для повторной подписи после истечения (А-16.2, А-17.6): срок `expiry_height` старой транзакции и
/// хэш множества её настоящих nullifier'ов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpendMeta {
    pub expiry: u64,
    pub nf: [u8; 32],
}

/// Журнал подписанта: `proposal → sighash`, переживает перезапуск (А-9.2 п. 3).
/// Формат файла — строки `hex(proposal) hex(sighash)` или, для PCZT, `hex(proposal) hex(sighash) expiry hex(nf)`;
/// запись дописывается и синхронизируется до выдачи подписи. Для одного предложения допустимы несколько строк, только
/// если все они с одинаковым `nf` (те же входы: в цепочку попадёт не больше одной транзакции) — правило P10′.
pub struct SignerJournal {
    path: Option<PathBuf>,
    signed: BTreeMap<[u8; 32], ([u8; 32], Option<SpendMeta>)>,
}

impl SignerJournal {
    /// Журнал только в памяти (тесты).
    pub fn in_memory() -> Self {
        SignerJournal {
            path: None,
            signed: BTreeMap::new(),
        }
    }

    /// Открывает файл журнала; битая строка — ошибка (не молча пропускается: иначе возможна вторая подпись).
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut signed: BTreeMap<[u8; 32], ([u8; 32], Option<SpendMeta>)> = BTreeMap::new();
        match std::fs::read_to_string(path) {
            Ok(text) => {
                for (n, line) in text.lines().enumerate() {
                    let f: Vec<&str> = line.split(' ').collect();
                    let bad = || format!("line {}: bad record", n + 1);
                    let (Some(p), Some(s)) = (
                        f.first().and_then(|x| unhex32(x)),
                        f.get(1).and_then(|x| unhex32(x)),
                    ) else {
                        return Err(bad());
                    };
                    let meta = match f.len() {
                        2 => None,
                        4 => Some(SpendMeta {
                            expiry: f[2].parse().map_err(|_| bad())?,
                            nf: unhex32(f[3]).ok_or_else(bad)?,
                        }),
                        _ => return Err(bad()),
                    };
                    if let Some((old, om)) = signed.get(&p) {
                        let same_inputs = matches!((om, meta), (Some(a), Some(b)) if a.nf == b.nf);
                        if *old != s && !same_inputs {
                            return Err(format!("line {}: two sighashes for one proposal", n + 1));
                        }
                    }
                    signed.insert(p, (s, meta));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        Ok(SignerJournal {
            path: Some(path.to_path_buf()),
            signed,
        })
    }

    /// Последний подписанный sighash предложения.
    pub fn get(&self, proposal: &[u8; 32]) -> Option<[u8; 32]> {
        self.signed.get(proposal).map(|x| x.0)
    }

    /// P10′ (А-16.2): можно ли подписать для `proposal` трату `sighash` с метаданными `meta` при вершине `zc_tip`.
    /// Да — если ничего не подписано или подписан тот же sighash; другой sighash — только если старая транзакция уже
    /// не может попасть в цепочку (`zc_tip ≥ expiry`: следующий блок выше срока, ZIP-203) **и** новая тратит те же
    /// настоящие входы (тот же `nf`). Тогда в цепочке окажется не больше одной из них.
    pub fn may_sign(
        &self,
        proposal: &[u8; 32],
        sighash: &[u8; 32],
        meta: &SpendMeta,
        zc_tip: u64,
    ) -> bool {
        match self.signed.get(proposal) {
            None => true,
            Some((s, _)) if s == sighash => true,
            Some((_, Some(old))) => old.nf == meta.nf && zc_tip >= old.expiry,
            Some((_, None)) => false,
        }
    }

    /// Записывает подпись (дописывание + fsync) до её выдачи. Повтор той же пары — без записи.
    pub fn record(&mut self, proposal: [u8; 32], sighash: [u8; 32]) -> Result<(), String> {
        self.write(proposal, sighash, None)
    }

    /// Как [`record`](Self::record), с метаданными траты PCZT (для P10′).
    pub fn record_spend(
        &mut self,
        proposal: [u8; 32],
        sighash: [u8; 32],
        meta: SpendMeta,
    ) -> Result<(), String> {
        self.write(proposal, sighash, Some(meta))
    }

    fn write(
        &mut self,
        proposal: [u8; 32],
        sighash: [u8; 32],
        meta: Option<SpendMeta>,
    ) -> Result<(), String> {
        if self.signed.get(&proposal).is_some_and(|x| x.0 == sighash) {
            return Ok(());
        }
        if let Some(path) = &self.path {
            let j = |e: std::io::Error| e.to_string();
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .map_err(j)?;
            match meta {
                None => writeln!(f, "{} {}", hex(&proposal), hex(&sighash)),
                Some(m) => writeln!(
                    f,
                    "{} {} {} {}",
                    hex(&proposal),
                    hex(&sighash),
                    m.expiry,
                    hex(&m.nf)
                ),
            }
            .map_err(j)?;
            f.sync_all().map_err(j)?;
        }
        self.signed.insert(proposal, (sighash, meta));
        Ok(())
    }
}
