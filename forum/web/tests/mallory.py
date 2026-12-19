#!/usr/bin/env python3
"""Mallory: a passive observer who runs the gateway (or taps the wire to it) and reads the shared relay.

  mallory.py proxy LOG UPSTREAM_PORT LABEL=PORT [LABEL=PORT …]
      One listener per client: each label stands for a client's network address, which the gateway always sees.
      Every request is forwarded unchanged; method, path, sizes, time and the bodies of relay writes and
      lightwalletd calls go to LOG (JSON lines). Mallory changes nothing.
      With MALLORY=active she also writes (А-59): she flips a byte in every 4th relay read she forwards, and a
      second thread, as an ordinary writer through the same gateway, keeps planting junk blobs (UB-1 blobs of
      every kind, and bytes that are not UB-1), tries to overwrite, unlink and rename away the real ones, and
      replays earlier writes.
      Each attempt and the gateway's answer go to LOG.active; an attempt that should fail but succeeds is HARM.
  mallory.py report WORK_DIR [LOG]
      What she learned: from the relay directory (anyone can list it) and from LOG (what the gateway saw).
      Exit code 1 if a check marked LEAK fails: plaintext IDs where none should be, or a blob that names a deal.
      UB-1 (doc 56): every record is one blob in b/, kind(1) ‖ LE32(len) ‖ inner ‖ random fill, a multiple of
      24 KiB. The report reads the kind byte as a reader of the code would; the layout alone says nothing.

Run by web/tests/walk.sh with MALLORY=1; the report is WORK_DIR/mallory.txt.
"""
import hashlib, http.client, http.server, json, os, re, socketserver, sys, threading, time, urllib.parse
from collections import Counter, defaultdict

# ---------- proxy ----------

SEALED = ('b',)                  # UB-1: the one blob folder
C = 24 * 1024                     # UB-1 unit
KIND = {1: 'hs', 2: 'env', 3: 'dir', 4: 'certs', 5: 'disclosures'}   # the kind byte, by the folder it replaced

def ub_wrap(kind, inner):
    b = bytes([kind]) + len(inner).to_bytes(4, 'little') + inner
    return b + os.urandom(-len(b) % C or (0 if b else C))

def ub_unwrap(b):
    """(kind label, inner) of a UB-1 blob, or None: what a reader who runs the code learns."""
    if not b or len(b) % C or b[0] not in KIND: return None
    n = int.from_bytes(b[1:5], 'little')
    if 5 + n > len(b) or (5 + n + C - 1) // C != len(b) // C: return None
    return KIND[b[0]], b[5:5 + n]
ACTIVE = os.environ.get('MALLORY') == 'active'

def gw(upstream, method, path, body=b''):
    c = http.client.HTTPConnection('127.0.0.1', upstream, timeout=30)
    c.request(method, path, body=body, headers={'X-Forwarded-For': 'mallory'})   # her own address, as any writer's
    r = c.getresponse()
    return r.status, r.read()

def attacker(upstream, log, writes):
    """Mallory as a writer: everything a browser may send to the gateway, aimed at other people's data."""
    out = open(log + '.active', 'a', buffering=1)
    q = urllib.parse.quote
    n = 0
    def note(kind, path, st, harm):
        out.write(json.dumps({'t': round(time.time(), 3), 'kind': kind, 'path': path, 'st': st, 'harm': harm}) + '\n')
    while True:
        time.sleep(1.5)
        n += 1
        # UB-1 junk of a random kind (allowed under its own hash; clients drop it) and bytes that are not UB-1
        junk = ub_wrap(1 + n % 5, b'\xffMALLORY' + os.urandom(8 + n % 200))
        raw = b'\xffMALLORY' + os.urandom(8 + n % 200)
        d = SEALED[0]
        gw(upstream, 'POST', '/relay/mkdir?p=' + d)
        name = blake3hex(junk) + '.bin'
        st, _ = gw(upstream, 'PUT', '/relay/write?p=' + q(f'{d}/{name}'), junk)
        note('plant junk under its own hash (allowed; clients drop it)', f'{d}/{name}', st, False)
        rname = blake3hex(raw) + '.bin'
        st, _ = gw(upstream, 'PUT', '/relay/write?p=' + q(f'{d}/{rname}'), raw)
        note('plant bytes that are not UB-1 under their own hash', f'{d}/{rname}', st, st == 200)
        st, body = gw(upstream, 'GET', '/relay/list?p=' + d)
        names = [e['name'] for e in json.loads(body)] if st == 200 else []
        real = [x for x in names if x.endswith('.bin') and x != name]
        if real:
            v = real[n % len(real)]
            st, _ = gw(upstream, 'PUT', '/relay/write?p=' + q(f'{d}/{v}'), junk)
            note('overwrite a real blob with junk', f'{d}/{v}', st, st == 200)
            gw(upstream, 'PUT', '/relay/write?p=' + q(f'{d}/m{n}.tmp'), junk)
            st, _ = gw(upstream, 'POST', '/relay/rename?from=' + q(f'{d}/m{n}.tmp') + '&to=' + q(f'{d}/{v}'))
            note('rename junk over a real blob', f'{d}/{v}', st, st == 200)
            st, _ = gw(upstream, 'POST', '/relay/unlink?p=' + q(f'{d}/{v}'))
            note('delete a real blob', f'{d}/{v}', st, st == 200)
            st, _ = gw(upstream, 'POST', '/relay/rename?from=' + q(f'{d}/{v}') + '&to=' + q(f'{d}/gone{n}.tmp'))
            note('move a real blob away', f'{d}/{v}', st, st == 200)
            gw(upstream, 'POST', '/relay/unlink?p=' + q(f'{d}/m{n}.tmp'))
        st, _ = gw(upstream, 'POST', '/relay/rename?from=' + q(d) + '&to=gone')
        note('move the whole blob folder away', d, st, st == 200)
        for path, body in list(writes)[-5:]:   # replay what others wrote
            st, _ = gw(upstream, 'PUT', path, body)
            note('replay an earlier write', urllib.parse.unquote(path.split('p=', 1)[-1]), st, False)

# BLAKE3 (full tree, any length), so this file needs no package: UB-1 blobs are 24 KiB and up.
B3_IV = [0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19]
B3_PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8]

def b3_compress(cv, block, blen, flags, t=0):
    m = [int.from_bytes(block[4 * i:4 * i + 4], 'little') for i in range(16)]
    v = cv[:] + B3_IV[:4] + [t & 0xffffffff, t >> 32, blen, flags]
    M = 0xffffffff
    rot = lambda x, n: ((x >> n) | (x << (32 - n))) & M
    def g(a, b, c, d, x, y):
        v[a] = (v[a] + v[b] + x) & M; v[d] = rot(v[d] ^ v[a], 16); v[c] = (v[c] + v[d]) & M; v[b] = rot(v[b] ^ v[c], 12)
        v[a] = (v[a] + v[b] + y) & M; v[d] = rot(v[d] ^ v[a], 8); v[c] = (v[c] + v[d]) & M; v[b] = rot(v[b] ^ v[c], 7)
    for r in range(7):
        g(0, 4, 8, 12, m[0], m[1]); g(1, 5, 9, 13, m[2], m[3]); g(2, 6, 10, 14, m[4], m[5]); g(3, 7, 11, 15, m[6], m[7])
        g(0, 5, 10, 15, m[8], m[9]); g(1, 6, 11, 12, m[10], m[11]); g(2, 7, 8, 13, m[12], m[13]); g(3, 4, 9, 14, m[14], m[15])
        m = [m[B3_PERM[i]] for i in range(16)]
    return [v[i] ^ v[i + 8] for i in range(8)]

def b3_chunk(b, t, root):
    blocks = [b[i:i + 64] for i in range(0, len(b), 64)] or [b'']
    cv = B3_IV[:]
    for i, blk in enumerate(blocks):
        flags = (1 if i == 0 else 0) | (2 if i == len(blocks) - 1 else 0)   # CHUNK_START, CHUNK_END
        if root and i == len(blocks) - 1: flags |= 8                         # ROOT
        cv = b3_compress(cv, blk.ljust(64, b'\0'), len(blk), flags, t)
    return cv

def b3_node(chunks, lo, hi, root):
    if hi - lo == 1: return b3_chunk(chunks[lo], lo, root)
    k = 1
    while k * 2 < hi - lo: k *= 2                                            # the left subtree: largest power of 2
    l, r = b3_node(chunks, lo, lo + k, False), b3_node(chunks, lo + k, hi, False)
    blk = b''.join(x.to_bytes(4, 'little') for x in l + r)
    return b3_compress(B3_IV[:], blk, 64, 4 | (8 if root else 0))            # PARENT (| ROOT)

def blake3hex(b):
    chunks = [b[i:i + 1024] for i in range(0, len(b), 1024)] or [b'']
    return b''.join(x.to_bytes(4, 'little') for x in b3_node(chunks, 0, len(chunks), True)).hex()

def proxy(log, upstream, pairs):
    lock = threading.Lock()
    out = open(log, 'a', buffering=1)
    writes = []
    reads = [0]
    if ACTIVE: threading.Thread(target=attacker, args=(upstream, log, writes), daemon=True).start()

    def handler(label):
        class H(http.server.BaseHTTPRequestHandler):
            protocol_version = 'HTTP/1.1'
            def log_message(self, *a): pass
            def any(self):
                n = int(self.headers.get('Content-Length') or 0)
                body = self.rfile.read(n) if n else b''
                hdrs = {k: v for k, v in self.headers.items() if k.lower() not in ('host', 'connection', 'x-forwarded-for')}
                hdrs['X-Forwarded-For'] = label   # each person's network address, as a reverse proxy would pass it
                t0 = time.time()
                c = http.client.HTTPConnection('127.0.0.1', upstream, timeout=600)
                c.request(self.command, self.path, body=body, headers=hdrs)
                r = c.getresponse()
                data = r.read()
                rec = {'t': round(t0, 3), 'who': label, 'm': self.command, 'path': self.path, 'req': len(body),
                       'st': r.status, 'resp': len(data), 'conn': self.client_address[1]}
                if self.path.startswith('/relay/write') or self.path.startswith('/lwd/'):
                    rec['body'] = body.hex()
                if ACTIVE and self.path.startswith('/relay/write') and r.status == 200:
                    writes.append((self.path, body))
                p = urllib.parse.parse_qs(urllib.parse.urlparse(self.path).query).get('p', [''])[0]
                if ACTIVE and self.path.startswith('/relay/read') and r.status == 200 and data and p.split('/')[0] in SEALED:
                    with lock:
                        reads[0] += 1
                        flip = reads[0] % 4 == 0
                    if flip:   # the bytes this client gets are not the bytes on the relay
                        i = (reads[0] * 7919) % len(data)
                        data = data[:i] + bytes([data[i] ^ 0x5a]) + data[i + 1:]
                        rec['tampered'] = True
                if self.path.startswith('/lwd/') and 'GetTransaction' in self.path:
                    rec['out'] = data[:64].hex()
                with lock:
                    out.write(json.dumps(rec) + '\n')
                self.send_response(r.status)
                for k, v in r.getheaders():
                    if k.lower() not in ('transfer-encoding', 'connection', 'content-length'):
                        self.send_header(k, v)
                self.send_header('Content-Length', str(len(data)))
                self.end_headers()
                self.wfile.write(data)
            do_GET = do_POST = do_PUT = do_DELETE = do_OPTIONS = do_HEAD = any
        return H

    class S(socketserver.ThreadingMixIn, http.server.HTTPServer):
        daemon_threads = True
        allow_reuse_address = True

    for p in pairs:
        label, port = p.split('=')
        s = S(('127.0.0.1', int(port)), handler(label))
        threading.Thread(target=s.serve_forever, daemon=True).start()
    print('mallory listening:', ' '.join(pairs), '→', upstream, flush=True)
    threading.Event().wait()

# ---------- a tiny CBOR reader (public blobs only) ----------

def cbor(b, i=0):
    ib = b[i]; mt, ai = ib >> 5, ib & 31; i += 1
    if ai < 24: n = ai
    elif ai == 24: n = b[i]; i += 1
    elif ai == 25: n = int.from_bytes(b[i:i+2], 'big'); i += 2
    elif ai == 26: n = int.from_bytes(b[i:i+4], 'big'); i += 4
    elif ai == 27: n = int.from_bytes(b[i:i+8], 'big'); i += 8
    else: raise ValueError('cbor')
    if mt == 0: return n, i
    if mt == 2: return b[i:i+n], i + n
    if mt == 3: return b[i:i+n].decode(), i + n
    if mt == 4:
        a = []
        for _ in range(n): v, i = cbor(b, i); a.append(v)
        return a, i
    if mt == 5:
        m = {}
        for _ in range(n): k, i = cbor(b, i); v, i = cbor(b, i); m[k] = v
        return m, i
    if mt == 7: return {20: False, 21: True, 22: None}.get(ai), i
    raise ValueError('cbor mt %d' % mt)

def pubmap(b):
    try:
        v, n = cbor(b)
        return v if isinstance(v, dict) and n == len(b) else None
    except Exception:
        return None

# ---------- report ----------

def report(w, log):
    relay = os.path.join(w, 'relay')
    lines, leaks = [], []
    say = lines.append
    blobs = {}
    junk_names = set()   # what she planted herself (active mode)
    if log and os.path.exists(log + '.active'):
        for l in open(log + '.active'):
            a = json.loads(l)
            if a['kind'].startswith('plant'): junk_names.add(a['path'].split('/', 1)[-1])
    say('== The relay as anyone who lists it sees it (UB-1: one folder, one format)')
    tops = sorted(x for x in os.listdir(relay) if os.path.isdir(os.path.join(relay, x)))
    say('  folders: ' + ', '.join(tops))
    for d in tops:
        if d not in SEALED and d not in ('chain',):
            leaks.append(f'a relay folder other than b/: {d}/ (its name says what is in it)')
    raw = {}
    bdir = os.path.join(relay, SEALED[0])
    for f in sorted(os.listdir(bdir)) if os.path.isdir(bdir) else []:
        if f.endswith('.tmp') or f.startswith('.'): continue
        raw[f] = open(os.path.join(bdir, f), 'rb').read()
    pdir = os.path.join(w, 'pack')
    if os.path.isdir(pdir):   # PACK=1 (doc 56 §3б): the journal is what a copy of the gateway's disk holds
        eps = sorted(os.listdir(pdir))
        say(f'  journal (PACK=1): {len(eps)} epoch file(s): ' + ', '.join(
            f'{e} {os.path.getsize(os.path.join(pdir, e)) // C} units, mtime {int(os.path.getmtime(os.path.join(pdir, e)))}'
            for e in eps))
        for e in eps:
            b = open(os.path.join(pdir, e), 'rb').read()
            if len(b) % C: leaks.append(f'journal {e}: not whole 24 KiB units')
            if int(os.path.getmtime(os.path.join(pdir, e))): leaks.append(f'journal {e}: keeps a write time')
            o = 0
            while o < len(b):
                n = int.from_bytes(b[o + 1:o + 5], 'little')
                k = max(1, -(-(5 + n) // C))
                blob = b[o:o + k * C]
                if ub_unwrap(blob) is None:
                    o += C
                    continue
                raw[blake3hex(blob) + '.bin'] = blob
                o += len(blob)
        left = [f for f in (os.listdir(bdir) if os.path.isdir(bdir) else []) if f.endswith('.bin')]
        if left: leaks.append(f'{len(left)} blob file(s) left in relay/b beside the journal')
    sizes = Counter(len(b) for b in raw.values())
    say(f'  b/: {len(raw)} blobs, sizes ' + ', '.join(f'{n // 1024} KiB ×{k}' for n, k in sorted(sizes.items())))
    odd = [f for f, b in raw.items() if len(b) % C]
    if odd: leaks.append(f'{len(odd)} blob(s) in b/ not a multiple of 24 KiB: their size tells them apart')
    say('  without the code: a name is a hash, every blob is random-looking 24 KiB units, no time on the files')
    # a reader of the code: the kind byte and the length
    for f, b in raw.items():
        u = ub_unwrap(b)
        if u is None or f in junk_names or u[1].startswith(b'\xffMALLORY'): continue
        blobs[(u[0], f)] = (u[1], 0)
    kinds = Counter(d for d, _ in blobs)
    say('  with the code (the kind byte, the length inside): ' + ', '.join(f'{d} ×{n}' for d, n in sorted(kinds.items())))

    # 1. the public directory: nick ↔ ID (published on purpose: that is how people find each other)
    nick_of = {}
    for (d, f), (b, _) in blobs.items():
        if d != 'dir': continue
        m = pubmap(b) or {}
        nick, ident = m.get(1), m.get(2)   # DC-1 §11 profile: {1: nick, 2: ID, …}
        ident = ident if isinstance(ident, bytes) else None
        if isinstance(nick, str):
            nick_of[(ident or hashlib.sha256(f.encode()).digest()).hex()] = nick
    say('\n== The public directory (profiles): by design, a nick and its ID are public')
    for i, n in nick_of.items(): say(f'  @{n:<10} ID {i[:16]}…')
    ids = {bytes.fromhex(i): n for i, n in nick_of.items() if len(i) == 64}

    # 2. every other blob: does it name a known ID or a deal in clear?
    say('\n== Records other than profiles, by kind: inner sizes, what is in clear')
    by_dir = defaultdict(list)
    for (d, f), (b, t) in blobs.items(): by_dir[d].append((f, b, t))
    for d in sorted(by_dir):
        if d == 'dir': continue
        sizes = Counter(len(b) for _, b, _ in by_dir[d])
        say(f'  {d:<12} {len(by_dir[d]):>3} records, inner sizes ' + ', '.join(f'{s} B ×{n}' for s, n in sorted(sizes.items())))
        for f, b, _ in by_dir[d]:
            named = [n for i, n in ids.items() if i in b]
            if d == 'certs':
                continue   # an AddrCert is public by design: it carries its owner's ID and KEM keys
            if named:
                leaks.append(f'{d}/{f[:16]}… names @{", @".join(named)} in clear')
            m = pubmap(b)
            if d == 'disclosures' and m is not None and 0 in m:
                leaks.append(f'disclosures/{f[:16]}… carries deal {m[0].hex()[:16]}… and juror ID in clear')
    if 'env' in by_dir:
        cls = Counter(b[17] for _, b, _ in by_dir['env'] if len(b) > 18 and b[0] == 1)
        say('  env size classes (cleartext byte 17, padding bucket): ' +
            ', '.join(f'class {c} ×{n}' for c, n in sorted(cls.items())))
        if cls.get(1):
            leaks.append(f'{cls[1]} envelope(s) of class 1: short texts stand out from the safe\'s messages (А-54.6)')
        tags = Counter(b[1:17] for _, b, _ in by_dir['env'])
        if any(n > 1 for n in tags.values()): leaks.append('two envelopes share a tag')
        say(f'  env tags: {len(tags)} distinct of {len(by_dir["env"])} (a tag is a one-time MAC: no deal or sender in it)')

    # 3. the gateway's log: who (network address) wrote what, read what, broadcast what
    if log and os.path.exists(log):
        reqs = [json.loads(l) for l in open(log)]
        lab = {f: d for d, f in blobs}
        def label(f):
            if f.endswith('.tmp'): return 'tmp'
            if f in junk_names: return 'junk'
            return lab.get(f, 'other')
        say(f'\n== What the gateway saw: {len(reqs)} requests')
        per = defaultdict(Counter)
        writer = {}                       # blob stem → (who, dir, time, size)
        readers = defaultdict(Counter)    # 'dir/stem' → who → reads
        named = defaultdict(set)          # who → names asked for by name outside a listing (stat/read of a name not listed)
        tmp = {}
        for r in reqs:
            path = r['path']
            m = re.match(r'/relay/(\w+)\?(.*)', path)
            if m:
                op, q = m.group(1), urllib.parse.parse_qs(m.group(2))
                p = q.get('p', [''])[0] or q.get('from', [''])[0]
                top = p.split('/')[0]
                if top in SEALED and '/' in p:   # a reader of the code labels a blob by its kind
                    p = label(p.split('/', 1)[1]) + '/' + p.split('/', 1)[1]
                per[r['who']][f'relay {op} {top}'] += 1
                if op == 'write' and r['st'] == 200:
                    tmp[p] = (r['who'], r['t'], r['req'])
                if op == 'rename' and p in tmp:
                    to = q.get('to', [''])[0]
                    if to.split('/')[0] in SEALED and '/' in to:
                        to = label(to.split('/', 1)[1]) + '/' + to.split('/', 1)[1]
                    who, t, n = tmp[p]
                    d, f = to.split('/', 1) if '/' in to else ('', to)
                    writer[f.rsplit('.', 1)[0]] = (who, d, t, n)
                if op in ('read', 'stat') and '/' in p:
                    d, f = p.split('/', 1)
                    readers[d + '/' + f.rsplit('.', 1)[0]][r['who']] += 1
            elif path.startswith('/lwd/'):
                per[r['who']]['lightwalletd ' + path.rsplit('/', 1)[-1]] += 1
            elif path.startswith('/node/'):
                per[r['who']]['node ' + path[6:].split('?')[0]] += 1
            else:
                per[r['who']]['static/other'] += 1
        clients = sorted(per)
        for who in sorted(per):
            say(f'  {who}:')
            for k, n in sorted(per[who].items()): say(f'     {n:>5}  {k}')
        # selective reading: a blob some clients fetch and others never do tells who it is for
        say('\n== Who fetches what (a blob fetched only by some clients points at them)')
        sel = defaultdict(list)
        for key, c in sorted(readers.items()):
            d = key.split('/')[0]
            if d in ('junk', 'tmp', 'other'): continue   # her own junk: whoever fetches it says nothing about people
            who = set(c)
            author = writer.get(key.split('/', 1)[1], (None,))[0]
            # the author already holds the blob: not fetching it back says nothing
            missing = set(clients) - who - {author}
            if missing: sel[d].append((key, sorted(who), sorted(missing)))
        for d in sorted({k.split('/')[0] for k in readers} - {'junk', 'tmp', 'other'}):
            n = sum(1 for k in readers if k.startswith(d + '/'))
            if not sel[d]:
                say(f'  {d:<20} {n:>3} names: every client fetches every one (uniform)')
                continue
            say(f'  {d:<20} {n:>3} names, {len(sel[d])} fetched selectively:')
            for key, who, missing in sel[d][:6]:
                tgt = ''
                if d == 'certs':
                    tgt = ' (the cert of @' + nick_of.get(key.split('/', 1)[1], '?') + ')'
                say(f'     {key[:28]}…{tgt} by {", ".join(who)}; never by {", ".join(missing)}')
            if d in ('certs', 'disclosures', 'chain'):
                leaks.append(f'{d}: {len(sel[d])} name(s) fetched only by some clients (who looks up whom / who judges / who is in a deal)')
        # authorship: the client that wrote a blob is its author, whatever the blob hides
        say('\n== Authorship by network address (writes to the relay)')
        own = defaultdict(Counter)
        for name, (who, top, t, n) in writer.items(): own[who][top or 'other'] += 1
        for who in sorted(own): say(f'  {who}: ' + ', '.join(f'{top} ×{n}' for top, n in sorted(own[who].items())))
        dirw = [(who, name) for name, (who, top, _, _) in writer.items() if top == 'dir']
        for who, name in dirw:
            b = blobs.get(('dir', name + '.bin'), (None,))[0]   # the inner record
            m = pubmap(b) if b else None
            if m and isinstance(m.get(1), str):
                say(f'  → {who} published the profile @{m[1]}: the address is now that nick')
        # who talks to whom: envelope writes ordered in time
        env = sorted((t, who) for name, (who, top, t, _) in writer.items() if top == 'env')
        pairs = Counter()
        for (t1, a), (t2, b) in zip(env, env[1:]):
            if a != b and t2 - t1 < 30: pairs[tuple(sorted((a, b)))] += 1
        say('\n== Timing: consecutive envelopes from different addresses within 30 s (a reply looks like this)')
        for (a, b), n in pairs.most_common(): say(f'  {a} ↔ {b}: {n}')
        hs = [(who, t) for name, (who, top, t, _) in writer.items() if top == 'hs']
        for who, t in hs:
            nxt = [w for tt, w in env if 0 < tt - t < 60 and w != who]
            if nxt: say(f'  handshake by {who}, the first envelope from another address after it: {nxt[0]}')
        dis = [(who, t) for name, (who, top, t, _) in writer.items() if top == 'disclosures']
        for who, t in dis: say(f'  disclosure (a dispute) written by {who}')
        # money: lightwalletd calls
        say('\n== Zcash through the gateway (lightwalletd)')
        for r in reqs:
            if r['path'].endswith('SendTransaction'):
                say(f'  {r["who"]} broadcast a transaction of {r["req"]} bytes at {time.strftime("%H:%M:%S", time.localtime(r["t"]))}')
        gt = Counter(r['who'] for r in reqs if r['path'].endswith('GetTransaction'))
        for who, n in gt.items(): say(f'  {who} fetched {n} transaction(s) by txid')
        by_tx = defaultdict(set)
        for r in reqs:
            if r['path'].endswith('GetTransaction'): by_tx[r['body'][-64:]].add(r['who'])
        shared = {t: ws for t, ws in by_tx.items() if len(ws) > 1}
        say(f'  {len(by_tx)} distinct txids fetched, {len(shared)} of them by more than one client'
            ' (a shared fetch links those clients, up to the cover of the rest of its block: А-54.5)')
        for t, ws in list(shared.items())[:8]: say(f"     txid …{t[-16:]}: {', '.join(sorted(ws))}")
        br = Counter(r['who'] for r in reqs if r['path'].endswith('GetBlockRange'))
        for who, n in br.items(): say(f'  {who} downloaded block ranges {n}× (every wallet does: says nothing about which notes are its own)')

    # 4. active mode: what she wrote and what it did
    harm = []
    act = (log or '') + '.active'
    if os.path.exists(act):
        recs = [json.loads(l) for l in open(act)]
        say(f'\n== Mallory writes (MALLORY=active): {len(recs)} attempts through the gateway')
        by = defaultdict(Counter)
        for r in recs: by[r['kind']][r['st']] += 1
        for k in by: say(f'  {k:<58} ' + ', '.join(f'HTTP {st} ×{n}' for st, n in sorted(by[k].items())))
        harm = [r for r in recs if r['harm']]
        reqs = [json.loads(l) for l in open(log)] if os.path.exists(log) else []
        t = sum(1 for r in reqs if r.get('tampered'))
        say(f'  relay reads she corrupted on the way to a client: {t} of '
            f'{sum(1 for r in reqs if r["path"].startswith("/relay/read"))} (each was dropped by its hash or signature and read again)')
        # А-71: what is on the relay counts too, not only what her own requests got back: an empty or broken file
        # under a sealed name (a race of her replays with someone's own publish) locks its owner out for good
        for f, b in raw.items():
            if ub_unwrap(b) is None or f != blake3hex(b) + '.bin':
                harm.append({'kind': 'a broken file under a sealed name', 'path': f'b/{f} ({len(b)} B)', 'st': 200})
        for r in harm: say(f'  HARM {r["kind"]}: {r["path"]} → HTTP {r["st"]}')
        say('  HARM: ' + ('none — every attempt to erase, replace or forge was refused' if not harm else str(len(harm))))
    say('\n== LEAK checks: ' + ('none' if not leaks else str(len(leaks))))
    for l in leaks: say('  LEAK ' + l)
    txt = '\n'.join(lines)
    print(txt)
    open(os.path.join(w, 'mallory.txt'), 'w').write(txt + '\n')
    return 1 if leaks or harm else 0

if __name__ == '__main__':
    a = sys.argv[1:]
    if a and a[0] == 'proxy': proxy(a[1], int(a[2]), a[3:])
    elif a and a[0] == 'report': sys.exit(report(a[1], a[2] if len(a) > 2 else os.path.join(a[1], 'mallory.jsonl')))
    else: print(__doc__); sys.exit(2)
