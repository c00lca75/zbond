// WASI preview 1 for zbondd-web (D-88, docs/architecture/55-web-only-client.md §2): exactly the calls the engine
// imports (NEEDED, checked at load), over mounts that look like directories to Rust's std::fs:
//   MemFS    — an in-memory tree (`/home`), persisted encrypted by engine.js;
//   RemoteFS — the shared relay over HTTP (`/relay`), close-to-open: a file is fetched on open, written back on
//              close/sync; the relay is untrusted and only ever holds ciphertext and public certificates (invariant 1).
// Anything else is refused with an errno; no path may leave its mount ('..' is resolved inside the mount).

export const E = { SUCCESS: 0, ACCES: 2, BADF: 8, EXIST: 20, INVAL: 28, IO: 29, ISDIR: 31, NOSYS: 52, NOENT: 44, NOTDIR: 54, NOTEMPTY: 55, NOTSUP: 58, XDEV: 75 };
const FT = { CHAR: 2, DIR: 3, FILE: 4 };
const O = { CREAT: 1, DIRECTORY: 2, EXCL: 4, TRUNC: 8 };
const FD_APPEND = 1;

export class WasiError extends Error { constructor(errno) { super('errno ' + errno); this.errno = errno; } }
const fail = (e) => { throw new WasiError(e); };

/** Normalizes a path inside a mount: no leading '/', no '.', '..' never above the mount root. */
export function norm(p) {
  const out = [];
  for (const s of p.split('/')) {
    if (s === '' || s === '.') continue;
    if (s === '..') { if (!out.length) fail(E.ACCES); out.pop(); continue; }
    out.push(s);
  }
  return out.join('/');
}
const parentOf = (p) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');
const baseOf = (p) => p.slice(p.lastIndexOf('/') + 1);

export class MemFS {
  constructor() { this.root = { dir: new Map() }; this.onchange = () => {}; }
  node(p) {
    let n = this.root;
    for (const s of p ? p.split('/') : []) {
      if (!n.dir) return null;
      n = n.dir.get(s);
      if (!n) return null;
    }
    return n;
  }
  dirOf(p) { const d = this.node(parentOf(p)); if (!d) fail(E.NOENT); if (!d.dir) fail(E.NOTDIR); return d; }
  stat(p) { const n = this.node(p); return n ? { type: n.dir ? 'dir' : 'file', size: n.dir ? 0 : n.data.length, mtime: n.mtime || 0 } : null; }
  read(p) { const n = this.node(p); if (!n) fail(E.NOENT); if (n.dir) fail(E.ISDIR); return n.data.slice(); }
  write(p, data) {
    const d = this.dirOf(p); const old = d.dir.get(baseOf(p));
    if (old && old.dir) fail(E.ISDIR);
    d.dir.set(baseOf(p), { data: data.slice(), mtime: Date.now() }); this.onchange();
  }
  list(p) { const n = this.node(p); if (!n) fail(E.NOENT); if (!n.dir) fail(E.NOTDIR); return [...n.dir].map(([name, c]) => ({ name, type: c.dir ? 'dir' : 'file' })); }
  mkdir(p) { const d = this.dirOf(p); if (d.dir.has(baseOf(p))) fail(E.EXIST); d.dir.set(baseOf(p), { dir: new Map(), mtime: Date.now() }); this.onchange(); }
  rename(a, b) {
    const da = this.dirOf(a), db = this.dirOf(b); const n = da.dir.get(baseOf(a)); if (!n) fail(E.NOENT);
    const t = db.dir.get(baseOf(b));
    if (t && t.dir && !(n.dir && t.dir.size === 0)) fail(t.dir.size ? E.NOTEMPTY : E.ISDIR);
    if (t && !t.dir && n.dir) fail(E.NOTDIR);
    da.dir.delete(baseOf(a)); db.dir.set(baseOf(b), n); this.onchange();
  }
  unlink(p) { const d = this.dirOf(p); const n = d.dir.get(baseOf(p)); if (!n) fail(E.NOENT); if (n.dir) fail(E.ISDIR); d.dir.delete(baseOf(p)); this.onchange(); }
  /** An empty directory only, as rmdir(2) (std's remove_dir_all empties it first). */
  rmdir(p) {
    if (!p) fail(E.ACCES);
    const d = this.dirOf(p); const n = d.dir.get(baseOf(p)); if (!n) fail(E.NOENT); if (!n.dir) fail(E.NOTDIR); if (n.dir.size) fail(E.NOTEMPTY);
    d.dir.delete(baseOf(p)); this.onchange();
  }

  /** Snapshot: `u8 type (1 dir, 2 file) | u16 path len | path | u32 len | data` per entry, parents first. */
  serialize() {
    const parts = []; const enc = new TextEncoder();
    const walk = (n, p) => {
      for (const [name, c] of [...n.dir].sort((x, y) => (x[0] < y[0] ? -1 : 1))) {
        const q = p ? p + '/' + name : name; const pb = enc.encode(q);
        const data = c.dir ? new Uint8Array(0) : c.data;
        const h = new Uint8Array(7 + pb.length); const v = new DataView(h.buffer);
        h[0] = c.dir ? 1 : 2; v.setUint16(1, pb.length); h.set(pb, 3); v.setUint32(3 + pb.length, data.length);
        parts.push(h, data);
        if (c.dir) walk(c, q);
      }
    };
    walk(this.root, '');
    const len = parts.reduce((a, b) => a + b.length, 0); const out = new Uint8Array(len); let o = 0;
    for (const x of parts) { out.set(x, o); o += x.length; }
    return out;
  }
  static deserialize(b) {
    const fs = new MemFS(); const dec = new TextDecoder('utf-8', { fatal: true }); const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
    let i = 0;
    while (i < b.length) {
      const t = b[i]; const pl = v.getUint16(i + 1); const p = norm(dec.decode(b.subarray(i + 3, i + 3 + pl)));
      const dl = v.getUint32(i + 3 + pl); const data = b.slice(i + 7 + pl, i + 7 + pl + dl);
      if (data.length !== dl || (t !== 1 && t !== 2) || !p) throw new Error('home snapshot: corrupt');
      if (t === 1) fs.mkdir(p); else fs.write(p, data);
      i += 7 + pl + dl;
    }
    fs.onchange = () => {};
    return fs;
  }
}

/** The relay over HTTP (zbond-webgate `/relay/*`). Synchronous XHR: allowed in workers, keeps Rust synchronous. */
// A blob of the relay folder: named by the hash of its bytes, so it never changes (only an unlink removes it).
const BLOB = /^b\/[0-9a-f]{64}\.bin$/;
/** Blobs fetched at once by one `readmany` (the gateway takes at most 256). */
const READ_AHEAD = 128;

export class RemoteFS {
  constructor(base) {
    this.base = base.replace(/\/$/, ''); this.c = new Map();
    // А-114: zbondd learns the kind of a uniform blob only by reading it (UB-1), so a first sign-in on a device reads
    // every blob of the folder, in listing order. One synchronous round trip each made that minutes, with every other
    // call waiting behind it. Two reads of consecutive listed blobs mark such a scan: the rest is then fetched by
    // `readmany`, READ_AHEAD blobs per round trip. A gateway without `readmany` turns it off for the session.
    this.order = []; this.at = new Map(); this.lastMiss = -2; this.bulk = true;
  }
  // Every call is a synchronous round trip and zbondd polls the same folder many times a second: a listing or stat is
  // reused for a moment, a blob (named by its hash, never rewritten) for the session. A change here drops the rest.
  memo(k, ttl, f) {
    const h = this.c.get(k); const now = Date.now();
    if (h && (ttl === Infinity || now - h.t < ttl)) { if (h.err) throw h.err; return h.v; }
    try { const v = f(); this.c.set(k, { v, t: now }); return v; } catch (e) { if (ttl !== Infinity && e.errno === E.NOENT) this.c.set(k, { err: e, t: now }); throw e; }
  }
  req(method, op, q, body) {
    const x = new XMLHttpRequest();
    const qs = Object.entries(q).map(([k, v]) => k + '=' + encodeURIComponent(v)).join('&');
    x.open(method, `${this.base}/${op}?${qs}`, false);
    x.responseType = 'arraybuffer'; x.timeout = 20000;
    try { x.send(body === undefined ? null : body); } catch (e) { fail(E.IO); }
    const st = x.status;
    if (st === 404) fail(E.NOENT);
    if (st === 409) fail(E.EXIST);
    if (st === 400) fail(E.INVAL);
    if (st === 403) fail(E.ACCES);
    if (st !== 200) fail(E.IO);
    return new Uint8Array(x.response);
  }
  json(op, q) { return JSON.parse(new TextDecoder().decode(this.req('GET', op, q))); }
  stat(p) {
    // zbondd stats every file before it opens it: a listed blob is about to be read: read it now (with the scan's read-ahead) instead of a round trip for its size
    if (BLOB.test(p) && (this.c.has('r' + p) || this.at.has(p.slice(2)))) {
      try { return { type: 'file', size: this.read(p).length, mtime: 0 }; } catch (e) { if (e.errno === E.NOENT) return null; throw e; }
    }
    try { return this.memo('s' + p, 1500, () => this.json('stat', { p })); } catch (e) { if (e.errno === E.NOENT) return null; throw e; }
  }
  read(p) {
    if (!BLOB.test(p)) return this.req('GET', 'read', { p });
    if (!this.c.has('r' + p)) {
      const i = this.at.get(p.slice(2));
      if (i !== undefined) {
        const scan = i === this.lastMiss + 1;
        this.lastMiss = i;
        if (this.bulk && scan) this.readAhead(i);
      }
    }
    return this.memo('r' + p, Infinity, () => this.req('GET', 'read', { p })).slice();
  }
  /** Fetches the listed blobs from index `i` on that are not here yet, in one `readmany` (see the constructor). */
  readAhead(i) {
    const names = [];
    for (let j = i; j < this.order.length && names.length < READ_AHEAD; j++) if (!this.c.has('rb/' + this.order[j])) names.push(this.order[j]);
    if (names.length < 2) return;
    let b;
    try { b = this.req('POST', 'readmany', { p: 'b' }, names.join('\n')); }
    catch (e) { if (e.errno !== E.IO) this.bulk = false; return; }   // an older gateway: one read per blob, as before
    // the answer: per name asked, a 4-byte big-endian length and the bytes, or 0xFFFFFFFF for a blob that is gone
    const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
    const now = Date.now();
    let o = 0;
    for (const n of names) {
      if (o + 4 > b.length) break;
      const len = dv.getUint32(o); o += 4;
      if (len === 0xFFFFFFFF) continue;
      if (o + len > b.length) break;
      this.c.set('rb/' + n, { v: b.slice(o, o + len), t: now });
      o += len;
    }
    // the scan goes on past this batch: its next miss reads ahead again at once
    this.lastMiss = this.at.get(names[names.length - 1]);
  }
  /** Drops what a change can make stale; blobs (named by their bytes) stay, except one that is removed. */
  forget(p) { for (const k of [...this.c.keys()]) if (k[0] !== 'r' || k === 'r' + p) this.c.delete(k); }
  write(p, data) { this.forget(p); this.req('PUT', 'write', { p }, data); }
  list(p) {
    return this.memo('l' + p, 1500, () => {
      const v = this.json('list', { p });
      if (norm(p) === 'b') { this.order = v.map((e) => e.name); this.at = new Map(this.order.map((n, i) => [n, i])); this.lastMiss = -2; }
      return v;
    });
  }
  mkdir(p) { this.forget(p); this.req('POST', 'mkdir', { p }); }
  rename(a, b) { this.forget(a); this.forget(b); this.req('POST', 'rename', { from: a, to: b }); }
  unlink(p) { this.forget(p); this.req('POST', 'unlink', { p }); }
  rmdir() { fail(E.ACCES); }   // the relay keeps its directories (the gateway has no such call)
}

const NEEDED = ['random_get', 'environ_get', 'environ_sizes_get', 'clock_time_get', 'fd_close', 'fd_fdstat_get', 'fd_filestat_get',
  'fd_prestat_get', 'fd_prestat_dir_name', 'fd_read', 'fd_readdir', 'fd_sync', 'fd_write', 'path_create_directory',
  'path_filestat_get', 'path_open', 'path_remove_directory', 'path_rename', 'path_unlink_file', 'proc_exit', 'sched_yield'];

export class Wasi {
  /** mounts: [['/home', fs], ['/relay', fs]]; out(text) receives stdout+stderr. */
  constructor(mounts, out) {
    this.out = out; this.mem = null;
    this.fds = new Map([[0, { tty: true }], [1, { tty: true }], [2, { tty: true }]]);
    let fd = 3;
    for (const [name, fs] of mounts) this.fds.set(fd++, { pre: name, fs, path: '', dir: true });
    this.next = fd; this.ino = 1;
    this.dec = new TextDecoder(); this.lineBuf = '';
  }
  view() { return new DataView(this.mem.buffer); }
  bytes(p, n) { return new Uint8Array(this.mem.buffer, p, n); }
  str(p, n) { return new TextDecoder('utf-8', { fatal: true }).decode(this.bytes(p, n).slice()); }
  fdOf(fd) { const f = this.fds.get(fd); if (!f) fail(E.BADF); return f; }
  at(dirfd, p, n) { const d = this.fdOf(dirfd); if (!d.fs || !d.dir) fail(E.NOTDIR); const rel = norm((d.path ? d.path + '/' : '') + this.str(p, n)); return { fs: d.fs, rel }; }
  writeStat(ptr, st, ino) {
    const v = this.view();
    v.setBigUint64(ptr, 1n, true); v.setBigUint64(ptr + 8, BigInt(ino), true);
    v.setUint8(ptr + 16, st.type === 'dir' ? FT.DIR : st.type === 'file' ? FT.FILE : FT.CHAR);
    for (let k = 17; k < 24; k++) v.setUint8(ptr + k, 0);
    v.setBigUint64(ptr + 24, 1n, true); v.setBigUint64(ptr + 32, BigInt(st.size || 0), true);
    const t = BigInt(st.mtime || 0) * 1000000n;
    v.setBigUint64(ptr + 40, t, true); v.setBigUint64(ptr + 48, t, true); v.setBigUint64(ptr + 56, t, true);
  }
  flush(f) {
    if (f.fs && !f.dir && f.dirty) { f.fs.write(f.path, f.data.subarray(0, f.len)); f.dirty = false; }
  }
  emit(text) {
    this.lineBuf += text;
    let i;
    while ((i = this.lineBuf.indexOf('\n')) >= 0) { this.out(this.lineBuf.slice(0, i)); this.lineBuf = this.lineBuf.slice(i + 1); }
  }

  imports() {
    const w = this;
    const guard = (f) => (...a) => { try { return f(...a) ?? E.SUCCESS; } catch (e) { if (e instanceof WasiError) return e.errno; console.error('wasi', e); return E.IO; } };
    const imp = {
      random_get: guard((p, n) => { for (let o = 0; o < n; o += 65536) crypto.getRandomValues(w.bytes(p + o, Math.min(65536, n - o))); }),
      environ_get: guard(() => {}),
      environ_sizes_get: guard((c, s) => { w.view().setUint32(c, 0, true); w.view().setUint32(s, 0, true); }),
      clock_time_get: guard((id, _prec, out) => {
        const ns = id === 0 ? BigInt(Date.now()) * 1000000n : BigInt(Math.round((performance.timeOrigin + performance.now()) * 1e6));
        w.view().setBigUint64(out, ns, true);
      }),
      fd_close: guard((fd) => { const f = w.fdOf(fd); if (f.pre || f.tty) fail(E.BADF); w.flush(f); w.fds.delete(fd); }),
      fd_sync: guard((fd) => { w.flush(w.fdOf(fd)); }),
      fd_fdstat_get: guard((fd, ptr) => {
        const f = w.fdOf(fd); const v = w.view();
        v.setUint8(ptr, f.tty ? FT.CHAR : f.dir ? FT.DIR : FT.FILE); v.setUint8(ptr + 1, 0);
        v.setUint16(ptr + 2, f.append ? FD_APPEND : 0, true); v.setUint32(ptr + 4, 0, true);
        v.setBigUint64(ptr + 8, 0xffffffffffffffffn, true); v.setBigUint64(ptr + 16, 0xffffffffffffffffn, true);
      }),
      fd_filestat_get: guard((fd, ptr) => {
        const f = w.fdOf(fd);
        if (f.tty) return w.writeStat(ptr, { type: 'char', size: 0 }, 0);
        if (f.dir) return w.writeStat(ptr, { type: 'dir', size: 0 }, f.ino || 0);
        w.writeStat(ptr, { type: 'file', size: f.len, mtime: Date.now() }, f.ino);
      }),
      fd_prestat_get: guard((fd, ptr) => {
        const f = w.fds.get(fd); if (!f || !f.pre) fail(E.BADF);
        w.view().setUint8(ptr, 0); w.view().setUint32(ptr + 4, new TextEncoder().encode(f.pre).length, true);
      }),
      fd_prestat_dir_name: guard((fd, p, n) => {
        const f = w.fds.get(fd); if (!f || !f.pre) fail(E.BADF);
        const b = new TextEncoder().encode(f.pre); if (n < b.length) fail(E.INVAL); w.bytes(p, b.length).set(b);
      }),
      fd_read: guard((fd, iovs, cnt, nread) => {
        const f = w.fdOf(fd); const v = w.view(); let total = 0;
        if (f.tty) { v.setUint32(nread, 0, true); return; }
        if (f.dir) fail(E.ISDIR);
        for (let i = 0; i < cnt; i++) {
          const p = v.getUint32(iovs + 8 * i, true), n = v.getUint32(iovs + 8 * i + 4, true);
          const k = Math.min(n, f.len - f.pos); if (k <= 0) break;
          w.bytes(p, k).set(f.data.subarray(f.pos, f.pos + k)); f.pos += k; total += k;
        }
        v.setUint32(nread, total, true);
      }),
      fd_write: guard((fd, iovs, cnt, nw) => {
        const f = w.fdOf(fd); const v = w.view(); let total = 0;
        for (let i = 0; i < cnt; i++) {
          const p = v.getUint32(iovs + 8 * i, true), n = v.getUint32(iovs + 8 * i + 4, true);
          const chunk = w.bytes(p, n);
          if (f.tty) { w.emit(w.dec.decode(chunk, { stream: true })); total += n; continue; }
          if (f.dir) fail(E.ISDIR);
          if (f.append) f.pos = f.len;
          const need = f.pos + n;
          if (need > f.data.length) { const d = new Uint8Array(Math.max(need, f.data.length * 2, 256)); d.set(f.data.subarray(0, f.len)); f.data = d; }
          f.data.set(chunk, f.pos); f.pos += n; f.len = Math.max(f.len, f.pos); f.dirty = true; total += n;
        }
        v.setUint32(nw, total, true);
      }),
      fd_readdir: guard((fd, buf, len, cookie, used) => {
        const f = w.fdOf(fd); if (!f.dir) fail(E.NOTDIR);
        if (!f.entries || cookie === 0n) f.entries = [{ name: '.', type: 'dir' }, { name: '..', type: 'dir' }, ...f.fs.list(f.path)];
        const v = w.view(); let o = 0;
        for (let i = Number(cookie); i < f.entries.length; i++) {
          const e = f.entries[i]; const nb = new TextEncoder().encode(e.name);
          const h = new Uint8Array(24 + nb.length); const hv = new DataView(h.buffer);
          hv.setBigUint64(0, BigInt(i + 1), true); hv.setBigUint64(8, BigInt(w.ino++), true);
          hv.setUint32(16, nb.length, true); hv.setUint8(20, e.type === 'dir' ? FT.DIR : FT.FILE); h.set(nb, 24);
          const k = Math.min(h.length, len - o); w.bytes(buf + o, k).set(h.subarray(0, k)); o += k;
          if (o >= len) break;
        }
        v.setUint32(used, o, true);
      }),
      path_create_directory: guard((dirfd, p, n) => { const { fs, rel } = w.at(dirfd, p, n); if (!rel) fail(E.EXIST); fs.mkdir(rel); }),
      path_filestat_get: guard((dirfd, _fl, p, n, ptr) => {
        const { fs, rel } = w.at(dirfd, p, n);
        const st = rel ? fs.stat(rel) : { type: 'dir', size: 0 }; if (!st) fail(E.NOENT);
        w.writeStat(ptr, st, w.ino++);
      }),
      path_open: guard((dirfd, _df, p, n, oflags, _rb, _ri, fdflags, out) => {
        const { fs, rel } = w.at(dirfd, p, n);
        const st = rel ? fs.stat(rel) : { type: 'dir' };
        if (st && (oflags & O.CREAT) && (oflags & O.EXCL)) fail(E.EXIST);
        let f;
        if (st && st.type === 'dir') {
          if (oflags & (O.TRUNC)) fail(E.ISDIR);
          f = { fs, path: rel, dir: true, ino: w.ino++ };
        } else {
          if (oflags & O.DIRECTORY) fail(st ? E.NOTDIR : E.NOENT);
          if (!st && !(oflags & O.CREAT)) fail(E.NOENT);
          let data = new Uint8Array(0);
          if (st && !(oflags & O.TRUNC)) data = fs.read(rel);
          f = { fs, path: rel, dir: false, data, len: data.length, pos: 0, append: !!(fdflags & FD_APPEND), ino: w.ino++ };
          if (!st || (oflags & O.TRUNC)) { f.dirty = true; w.flush(f); }   // create / truncate now, as open(2) does
        }
        const fd = w.next++; w.fds.set(fd, f); w.view().setUint32(out, fd, true);
      }),
      path_rename: guard((fa, pa, na, fb, pb, nb) => {
        const a = w.at(fa, pa, na), b = w.at(fb, pb, nb); if (a.fs !== b.fs) fail(E.XDEV); a.fs.rename(a.rel, b.rel);
      }),
      path_unlink_file: guard((dirfd, p, n) => { const { fs, rel } = w.at(dirfd, p, n); fs.unlink(rel); }),
      // std::fs::remove_dir_all (zbondd's sealed DKG drops its temporary dir in the home): empty dirs only
      path_remove_directory: guard((dirfd, p, n) => { const { fs, rel } = w.at(dirfd, p, n); fs.rmdir(rel); }),
      proc_exit: (code) => { throw new Error('ZBOND exited with code ' + code); },
      // one thread in the Worker: there is nothing to yield to (std's spin-wait backoff on wasm32-wasip1)
      sched_yield: () => E.SUCCESS,
    };
    for (const k of NEEDED) if (!imp[k]) throw new Error('wasi: missing ' + k);
    return imp;
  }
}

/** Refuses a module that imports anything this host does not implement (a new import must be reviewed here). */
export function checkImports(module, allowed) {
  for (const i of WebAssembly.Module.imports(module)) {
    const ok = (i.module === 'wasi_snapshot_preview1' && NEEDED.includes(i.name)) || (allowed[i.module] && allowed[i.module].includes(i.name));
    if (!ok) throw new Error(`engine imports ${i.module}.${i.name}, which this runtime does not provide`);
  }
}
