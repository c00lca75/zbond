//! Canonical CBOR subset (spec §1.1): deterministic encoding (RFC 8949 §4.2.1) and a strict decoder
//! that accepts only the canonical form.
//!
//! Allowed: uint (major 0), bstr (2), tstr (3, valid UTF-8), definite arrays (4), definite maps (5)
//! with keys either all `uint` (ascending) or all `bstr` of one length (ascending bytes), and the
//! simple values `false`/`true`/`null`. Anything else (negative ints, tags, floats, indefinite
//! lengths, non-minimal heads, unsorted or duplicate keys, trailing bytes) is rejected.

use crate::codes::E_DECODE;

/// Maximum nesting depth accepted by the decoder (defence against stack exhaustion).
pub const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Uint(u64),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Value>),
    /// Map entries. The encoder sorts them canonically; the decoder returns them in canonical order.
    Map(Vec<(Value, Value)>),
    Bool(bool),
    Null,
}

impl Value {
    pub fn bytes(b: &[u8]) -> Value {
        Value::Bytes(b.to_vec())
    }
    pub fn text(s: &str) -> Value {
        Value::Text(s.to_string())
    }
    /// Build a map with `uint` keys.
    pub fn umap(entries: Vec<(u64, Value)>) -> Value {
        Value::Map(
            entries
                .into_iter()
                .map(|(k, v)| (Value::Uint(k), v))
                .collect(),
        )
    }
    pub fn opt_bytes(b: Option<&[u8]>) -> Value {
        match b {
            Some(b) => Value::Bytes(b.to_vec()),
            None => Value::Null,
        }
    }

    pub fn as_uint(&self) -> Option<u64> {
        match self {
            Value::Uint(u) => Some(*u),
            _ => None,
        }
    }
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }
    pub fn as_bytes_n<const N: usize>(&self) -> Option<[u8; N]> {
        match self {
            Value::Bytes(b) if b.len() == N => {
                let mut out = [0u8; N];
                out.copy_from_slice(b);
                Some(out)
            }
            _ => None,
        }
    }
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_map(&self) -> Option<&[(Value, Value)]> {
        match self {
            Value::Map(m) => Some(m),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

fn write_head(out: &mut Vec<u8>, major: u8, n: u64) {
    let mt = major << 5;
    if n < 24 {
        out.push(mt | n as u8);
    } else if n <= 0xFF {
        out.push(mt | 24);
        out.push(n as u8);
    } else if n <= 0xFFFF {
        out.push(mt | 25);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else if n <= 0xFFFF_FFFF {
        out.push(mt | 26);
        out.extend_from_slice(&(n as u32).to_be_bytes());
    } else {
        out.push(mt | 27);
        out.extend_from_slice(&n.to_be_bytes());
    }
}

fn encode_into(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Uint(u) => write_head(out, 0, *u),
        Value::Bytes(b) => {
            write_head(out, 2, b.len() as u64);
            out.extend_from_slice(b);
        }
        Value::Text(s) => {
            write_head(out, 3, s.len() as u64);
            out.extend_from_slice(s.as_bytes());
        }
        Value::Array(a) => {
            write_head(out, 4, a.len() as u64);
            for x in a {
                encode_into(x, out);
            }
        }
        Value::Map(m) => {
            // Canonical order: bytewise order of the encoded keys (RFC 8949 §4.2.1). For uint keys
            // with minimal heads this equals numeric order; for equal-length bstr keys, byte order.
            let mut entries: Vec<(Vec<u8>, &Value)> = m
                .iter()
                .map(|(k, v)| {
                    let mut kb = Vec::new();
                    encode_into(k, &mut kb);
                    (kb, v)
                })
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            write_head(out, 5, entries.len() as u64);
            for (kb, v) in entries {
                out.extend_from_slice(&kb);
                encode_into(v, out);
            }
        }
        Value::Bool(false) => out.push(0xF4),
        Value::Bool(true) => out.push(0xF5),
        Value::Null => out.push(0xF6),
    }
}

/// `canonical(x)`.
pub fn encode(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    encode_into(v, &mut out);
    out
}

struct Decoder<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    fn byte(&mut self) -> Result<u8, u16> {
        let b = *self.buf.get(self.pos).ok_or(E_DECODE)?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: u64) -> Result<&'a [u8], u16> {
        let rem = (self.buf.len() - self.pos) as u64;
        if n > rem {
            return Err(E_DECODE);
        }
        let n = n as usize;
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    /// Reads an argument with minimal-encoding enforcement. `ai` is the additional-info field.
    fn arg(&mut self, ai: u8) -> Result<u64, u16> {
        match ai {
            0..=23 => Ok(ai as u64),
            24 => {
                let v = self.byte()? as u64;
                if v < 24 {
                    return Err(E_DECODE);
                }
                Ok(v)
            }
            25 => {
                let b = self.take(2)?;
                let v = u16::from_be_bytes([b[0], b[1]]) as u64;
                if v <= 0xFF {
                    return Err(E_DECODE);
                }
                Ok(v)
            }
            26 => {
                let b = self.take(4)?;
                let v = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64;
                if v <= 0xFFFF {
                    return Err(E_DECODE);
                }
                Ok(v)
            }
            27 => {
                let b = self.take(8)?;
                let mut a = [0u8; 8];
                a.copy_from_slice(b);
                let v = u64::from_be_bytes(a);
                if v <= 0xFFFF_FFFF {
                    return Err(E_DECODE);
                }
                Ok(v)
            }
            // 28..30 reserved, 31 indefinite length: not allowed.
            _ => Err(E_DECODE),
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, u16> {
        if depth > MAX_DEPTH {
            return Err(E_DECODE);
        }
        let ib = self.byte()?;
        let major = ib >> 5;
        let ai = ib & 0x1F;
        match major {
            0 => Ok(Value::Uint(self.arg(ai)?)),
            2 => {
                let n = self.arg(ai)?;
                Ok(Value::Bytes(self.take(n)?.to_vec()))
            }
            3 => {
                let n = self.arg(ai)?;
                let b = self.take(n)?;
                let s = core::str::from_utf8(b).map_err(|_| E_DECODE)?;
                Ok(Value::Text(s.to_string()))
            }
            4 => {
                let n = self.arg(ai)?;
                // Each item takes at least one byte.
                if n > (self.buf.len() - self.pos) as u64 {
                    return Err(E_DECODE);
                }
                let mut a = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    a.push(self.value(depth + 1)?);
                }
                Ok(Value::Array(a))
            }
            5 => {
                let n = self.arg(ai)?;
                if n.saturating_mul(2) > (self.buf.len() - self.pos) as u64 {
                    return Err(E_DECODE);
                }
                let mut m: Vec<(Value, Value)> = Vec::with_capacity(n as usize);
                let mut prev_key: Option<&'a [u8]> = None;
                let mut bstr_len: Option<usize> = None;
                let mut kind: Option<u8> = None;
                for _ in 0..n {
                    let kstart = self.pos;
                    let k = self.value(depth + 1)?;
                    let kenc = &self.buf[kstart..self.pos];
                    let this_kind = match &k {
                        Value::Uint(_) => 0u8,
                        Value::Bytes(b) => {
                            match bstr_len {
                                None => bstr_len = Some(b.len()),
                                Some(l) if l == b.len() => {}
                                _ => return Err(E_DECODE),
                            }
                            2u8
                        }
                        _ => return Err(E_DECODE),
                    };
                    match kind {
                        None => kind = Some(this_kind),
                        Some(kd) if kd == this_kind => {}
                        _ => return Err(E_DECODE),
                    }
                    if let Some(p) = prev_key {
                        if kenc <= p {
                            return Err(E_DECODE); // unsorted or duplicate
                        }
                    }
                    prev_key = Some(kenc);
                    let v = self.value(depth + 1)?;
                    m.push((k, v));
                }
                Ok(Value::Map(m))
            }
            7 => match ib {
                0xF4 => Ok(Value::Bool(false)),
                0xF5 => Ok(Value::Bool(true)),
                0xF6 => Ok(Value::Null),
                _ => Err(E_DECODE), // undefined, floats, other simple values, break
            },
            // 1: negative ints, 6: tags
            _ => Err(E_DECODE),
        }
    }
}

/// Strict decoder: the whole input must be exactly one canonical item. Errors are `E_DECODE`.
pub fn decode(buf: &[u8]) -> Result<Value, u16> {
    let mut d = Decoder { buf, pos: 0 };
    let v = d.value(0)?;
    if d.pos != buf.len() {
        return Err(E_DECODE);
    }
    Ok(v)
}

/// Helper for strict schema checking of `{ uint => any }` maps: returns the value slots for the
/// requested keys; any key outside `required ∪ optional` or a missing required key is `E_DECODE`.
pub fn umap_fields<'a>(
    v: &'a Value,
    required: &[u64],
    optional: &[u64],
) -> Result<std::collections::BTreeMap<u64, &'a Value>, u16> {
    let m = v.as_map().ok_or(E_DECODE)?;
    let mut out = std::collections::BTreeMap::new();
    for (k, val) in m {
        let k = k.as_uint().ok_or(E_DECODE)?;
        if !required.contains(&k) && !optional.contains(&k) {
            return Err(E_DECODE);
        }
        out.insert(k, val);
    }
    for r in required {
        if !out.contains_key(r) {
            return Err(E_DECODE);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt(v: Value) {
        let e = encode(&v);
        assert_eq!(decode(&e).unwrap(), v);
    }

    #[test]
    fn basics() {
        rt(Value::Uint(0));
        rt(Value::Uint(23));
        rt(Value::Uint(24));
        rt(Value::Uint(u64::MAX));
        rt(Value::bytes(&[1, 2, 3]));
        rt(Value::text("abc"));
        rt(Value::Null);
        rt(Value::Bool(true));
        rt(Value::umap(vec![(0, Value::Uint(1)), (10, Value::Null)]));
        assert_eq!(encode(&Value::umap(vec![])), vec![0xA0]);
        assert_eq!(encode(&Value::Uint(500)), vec![0x19, 0x01, 0xF4]);
    }

    #[test]
    fn encoder_sorts() {
        let v = Value::umap(vec![
            (10, Value::Null),
            (1, Value::Null),
            (300, Value::Null),
        ]);
        let e = encode(&v);
        assert_eq!(
            e,
            vec![0xA3, 0x01, 0xF6, 0x0A, 0xF6, 0x19, 0x01, 0x2C, 0xF6]
        );
    }

    #[test]
    fn rejects() {
        let bad: &[&[u8]] = &[
            &[0x18, 0x05],                   // non-minimal uint
            &[0x19, 0x00, 0x10],             // non-minimal
            &[0x1A, 0x00, 0x00, 0xFF, 0xFF], // non-minimal
            &[0x1B, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF],
            &[0x20],             // negative
            &[0xC0, 0x00],       // tag
            &[0xF9, 0x00, 0x00], // half float
            &[0xFB, 0, 0, 0, 0, 0, 0, 0, 0],
            &[0xF7],                                                 // undefined
            &[0x5F, 0x40, 0xFF],                                     // indefinite bstr
            &[0x9F, 0xFF],                                           // indefinite array
            &[0xBF, 0xFF],                                           // indefinite map
            &[0xA2, 0x01, 0xF6, 0x00, 0xF6],                         // unsorted
            &[0xA2, 0x01, 0xF6, 0x01, 0xF6],                         // duplicate
            &[0xA2, 0x41, 0x01, 0xF6, 0x42, 0x01, 0x02, 0xF6], // bstr keys of different length
            &[0xA2, 0x00, 0xF6, 0x41, 0x01, 0xF6],             // mixed key kinds
            &[0xA1, 0x61, 0x61, 0xF6],                         // text key
            &[0x62, 0xFF, 0xFE],                               // invalid utf-8
            &[0x00, 0x00],                                     // trailing
            &[0x42, 0x01],                                     // truncated
            &[0x9B, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF], // huge length
            &[0xFF],                                           // break
            &[0x1C],                                           // reserved ai
        ];
        for b in bad {
            assert_eq!(decode(b), Err(E_DECODE), "{:02x?}", b);
        }
    }

    #[test]
    fn depth_limit() {
        let mut v = vec![0x81u8; MAX_DEPTH + 2];
        v.push(0x00);
        assert_eq!(decode(&v), Err(E_DECODE));
    }
}
