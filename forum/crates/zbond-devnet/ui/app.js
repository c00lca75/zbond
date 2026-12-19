// ZBOND Explorer: read-only dashboard of the governance devnet (zbond-node, GET /).
// Data: GET /status once a second; GET /block, /block-list and /find-block on demand.
// DOM is built with createElement / createElementNS / textContent / replaceChildren / classList only.
// No HTML parsing sinks, no inline styles, no storage, no cookies, never POSTs (CSP + Trusted Types, А-19).
// Ballot secrecy: a member's choice is never shown. Participation is shown only as it appears in
// /status `ballots` (name keys of ballots on proposals not yet tallied).
'use strict';

(function () {
  var POLL_MS = 1000;
  var ZAT = 100000000;
  var PAGE = 25;
  var SVGNS = 'http://www.w3.org/2000/svg';
  var PHASES = ['Proposed', 'Voting', 'Tally', 'Decided', 'Confirmed', 'Executed'];

  var S = null;          // last /status
  var M = null;          // model derived from S
  var lastText = '';     // raw /status text (skip identical renders)
  var lastHeight = null;
  var current = null;    // mounted view {update(S, M)}
  var routeKey = '';

  // ------------------------------------------------------------------ DOM helpers

  function $(id) { return document.getElementById(id); }

  function add(e, c) {
    if (c === null || c === undefined || c === false) return;
    if (Array.isArray(c)) { c.forEach(function (x) { add(e, x); }); return; }
    e.appendChild(typeof c === 'string' || typeof c === 'number' ? document.createTextNode(String(c)) : c);
  }

  // el('div', 'a b', children | 'text', {attr: value})
  function el(tag, cls, content, attrs) {
    var e = document.createElement(tag);
    if (cls) cls.split(' ').forEach(function (c) { if (c) e.classList.add(c); });
    if (attrs) Object.keys(attrs).forEach(function (k) { if (attrs[k] !== null && attrs[k] !== undefined) e.setAttribute(k, attrs[k]); });
    if (typeof content === 'string' || typeof content === 'number') e.textContent = String(content);
    else add(e, content);
    return e;
  }

  function link(href, cls, content, attrs) {
    var a = el('a', cls, content, attrs);
    a.setAttribute('href', href);
    return a;
  }

  // Inline SVG icon from path data (attributes only; no markup parsing).
  var ICONS = {
    copy: 'M9 9h10v11H9zM5 15V4h10',
    check: 'M5 12.5 10 17l9-10',
    lock: 'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3',
    info: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 7.5v.5',
    doc: 'M6 3h9l4 4v14H6zM14 3v5h5M9 12h7M9 16h7',
    user: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.5 20.5c.8-4 3.7-6.5 7.5-6.5s6.7 2.5 7.5 6.5',
    cube: 'm12 3 8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9',
    vault: 'M3 9.5 12 4l9 5.5M5 10v8M9.5 10v8M14.5 10v8M19 10v8M3 20.5h18',
    chat: 'M4 5h16v11H9l-5 4zM8 9h8M8 12h5',
    search: 'M10.5 18a7.5 7.5 0 1 1 0-15 7.5 7.5 0 0 1 0 15zM16 16l5 5',
    shield: 'M12 3 5 6v5c0 4.5 3 8.3 7 10 4-1.7 7-5.5 7-10V6z',
    left: 'M15 5l-7 7 7 7',
    right: 'M9 5l7 7-7 7'
  };
  function icon(name) {
    var s = document.createElementNS(SVGNS, 'svg');
    s.setAttribute('viewBox', '0 0 24 24');
    s.setAttribute('aria-hidden', 'true');
    s.setAttribute('focusable', 'false');
    var p = document.createElementNS(SVGNS, 'path');
    p.setAttribute('d', ICONS[name] || ICONS.info);
    s.appendChild(p);
    return s;
  }

  // Deterministic 5x5 mirrored identicon from an ID (monochrome).
  function identicon(hex, size) {
    var s = document.createElementNS(SVGNS, 'svg');
    s.setAttribute('viewBox', '0 0 7 7');
    s.setAttribute('aria-hidden', 'true');
    s.setAttribute('class', 'ident ' + (size === 'lg' ? 'ident-lg' : 'ident-sm'));
    s.setAttribute('shape-rendering', 'crispEdges');
    var h = typeof hex === 'string' ? hex : '';
    for (var y = 0; y < 5; y++) {
      for (var x = 0; x < 3; x++) {
        var nib = parseInt(h.charAt(y * 3 + x) || '0', 16);
        if (nib % 2 === 0) continue;
        [x, 4 - x].forEach(function (cx, i) {
          if (i === 1 && cx === x) return;
          var r = document.createElementNS(SVGNS, 'rect');
          r.setAttribute('x', String(cx + 1));
          r.setAttribute('y', String(y + 1));
          r.setAttribute('width', '1');
          r.setAttribute('height', '1');
          s.appendChild(r);
        });
      }
    }
    return s;
  }

  // Replace children of `box`, keeping keyboard focus on the element with the same data-k.
  function swap(box, nodes) {
    var a = document.activeElement;
    var key = a && box.contains(a) && a.dataset ? a.dataset.k : null;
    box.replaceChildren.apply(box, [].concat(nodes).filter(Boolean));
    if (key) {
      var all = box.querySelectorAll('[data-k]');
      for (var i = 0; i < all.length; i++) {
        if (all[i].dataset.k === key) { all[i].focus({ preventScroll: true }); break; }
      }
    }
  }

  function keyed(node, k) { node.dataset.k = k; return node; }

  // ------------------------------------------------------------------ formatting

  // Attacker-controlled strings (titles, nicks, recipients, bodies): show bidi / zero-width / soft
  // hyphen characters as ⟦U+XXXX⟧ (as in zbondd, А-19.4).
  var HIDDEN = /[­؜​-‏‪-‮⁠-⁤⁦-⁩﻿]/g;
  function reveal(v) {
    if (typeof v !== 'string') return v;
    return v.replace(HIDDEN, function (c) { return '⟦U+' + c.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0') + '⟧'; });
  }

  function short(hex, a, b) {
    if (typeof hex !== 'string') return '—';
    a = a || 8; b = b === undefined ? 6 : b;
    return hex.length <= a + b + 1 ? hex : hex.slice(0, a) + '…' + (b ? hex.slice(-b) : '');
  }

  function zec(zat, unit) {
    if (typeof zat !== 'number') return '—';
    var whole = Math.floor(zat / ZAT);
    var frac = String(zat % ZAT);
    while (frac.length < 8) frac = '0' + frac;
    frac = frac.replace(/0+$/, '');
    if (frac.length < 2) frac = (frac + '00').slice(0, 2);
    return whole.toLocaleString('en-US') + '.' + frac + (unit === false ? '' : ' ZEC');
  }

  function int(n) { return typeof n === 'number' ? n.toLocaleString('en-US') : '—'; }
  function plural(n, one, many) { return n + ' ' + (n === 1 ? one : (many || one + 's')); }
  function pct(a, b) { return b > 0 ? Math.round((a / b) * 100) : 0; }

  // ------------------------------------------------------------------ copy + toast

  var toastTimer = null;
  function toast(text) {
    var t = $('toast');
    t.textContent = text;
    t.classList.add('show');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { t.classList.remove('show'); }, 1600);
  }

  function copyBtn(value, label, k) {
    var b = el('button', 'copy', [icon('copy')], { type: 'button', 'aria-label': 'Copy ' + label, title: 'Copy ' + label });
    if (k) keyed(b, 'copy:' + k);
    b.addEventListener('click', function (ev) {
      ev.preventDefault();
      ev.stopPropagation();
      if (!navigator.clipboard || !navigator.clipboard.writeText) { toast('Clipboard is not available here'); return; }
      navigator.clipboard.writeText(String(value)).then(function () {
        b.classList.add('done');
        b.replaceChildren(icon('check'));
        toast('Copied ' + label);
        setTimeout(function () { b.classList.remove('done'); b.replaceChildren(icon('copy')); }, 1200);
      }, function () { toast('Copy failed'); });
    });
    return b;
  }

  // Shortened hash with a copy button; optional link.
  function hashCell(hex, label, opts) {
    opts = opts || {};
    var text = opts.full ? hex : short(hex, opts.a || 8, opts.b === undefined ? 6 : opts.b);
    var inner = opts.href ? link(opts.href, 'mono id-link', text, { title: hex }) : el('span', 'mono' + (opts.dim ? ' muted' : ''), text, { title: hex });
    if (opts.href) keyed(inner, 'a:' + opts.href);
    return el('span', 'copyable', [inner, typeof hex === 'string' ? copyBtn(hex, label, label + hex) : null]);
  }

  // ------------------------------------------------------------------ model

  function categoryOf(p, pend) {
    if (p.result === 0) return 'open';
    if (p.result === 1) return pend && pend.status === 2 ? 'executed' : 'passed';
    return 'rejected';
  }

  function phaseOf(p, pend, h, need) {
    if (p.result === 0) {
      if (h + 1 < p.vote_start) return { idx: 0, stop: false };
      if (h + 1 < p.end) return { idx: 1, stop: false };
      return { idx: 2, stop: false };
    }
    if (p.result !== 1) return { idx: 3, stop: true };
    if (!pend) return { idx: 3, stop: false };
    if (pend.status === 2) return { idx: 5, stop: false };
    if (pend.status === 3) return { idx: 3, stop: true };
    if (pend.status === 1 || pend.confirms.length >= need) return { idx: 4, stop: false };
    return { idx: 3, stop: false };
  }

  // Bond outcome per the STF tally hook: burned on no quorum or spam (yes < 10 % of yes+no).
  function bondState(p) {
    if (p.result === 0) return 'held';
    if (p.result === 3) return 'burned';
    if (p.result === 4) return 'returned';
    var yn = p.yes + p.no;
    return yn > 0 && 10 * p.yes < yn ? 'burned' : 'returned';
  }

  function model(s) {
    var m = { byId: {}, byKey: {}, pend: {}, props: [], members: [], part: {}, cats: { all: 0, open: 0, passed: 0, rejected: 0, executed: 0 } };
    (s.pending || []).forEach(function (x) { m.pend[x.proposal] = x; });
    (s.members || []).forEach(function (x) {
      var r = { id: x.id, nick: x.nick, nameKey: x.name_key, nameSince: x.name_since, registered: x.registered, edPk: x.ed_pk,
        seat: x.validator_seat, committee: x.committee_index, banned: x.banned, balance: x.balance,
        authored: [], passed: 0, ballots: [] };
      m.byId[x.id] = r;
      if (x.name_key) m.byKey[x.name_key] = r;
      m.members.push(r);
    });
    (s.proposals || []).forEach(function (p) {
      var pend = m.pend[p.id];
      var c = categoryOf(p, pend);
      var q = { p: p, pend: pend, cat: c, ph: phaseOf(p, pend, s.height, s.confirm_need || 0) };
      m.props.push(q);
      m.cats.all++; m.cats[c]++;
      var a = m.byId[p.author];
      if (a) { a.authored.push(q); if (p.result === 1) a.passed++; }
    });
    m.props.sort(function (a, b) { return b.p.start - a.p.start || (a.p.id < b.p.id ? -1 : 1); });
    m.byPid = {};
    m.props.forEach(function (q) { m.byPid[q.p.id] = q; });
    // Public participation: ballot keys in /status (proposal ‖ name_key). Never the ballot content.
    (s.ballots || []).forEach(function (b) {
      var who = m.byKey[b.name_key];
      if (who && who.ballots.indexOf(b.proposal) < 0) who.ballots.push(b.proposal);
    });
    m.openProps = m.props.filter(function (q) { return q.p.result === 0; });
    m.executed = m.props.filter(function (q) { return q.cat === 'executed'; });
    m.paid = m.executed.reduce(function (a, q) { return a + q.pend.amount; }, 0);
    m.named = m.members.filter(function (x) { return x.nick !== null; }).length;
    return m;
  }

  function nickOf(id) {
    var r = M && M.byId[id];
    return r && r.nick !== null ? r.nick : null;
  }

  function memberLink(id, opts) {
    opts = opts || {};
    var nick = nickOf(id);
    var a = link('#/member/' + id, 'link member-link', [
      opts.ident ? identicon(id) : null,
      nick !== null ? el('span', null, reveal(nick)) : el('span', 'mono', short(id, 8, 4))
    ]);
    if (opts.ident) a.classList.add('with-ident');
    keyed(a, 'm:' + id + (opts.k || ''));
    return a;
  }

  var CAT_LABEL = { open: 'Open', passed: 'Passed', rejected: 'Rejected', executed: 'Executed' };
  function statusChip(q) {
    var p = q.p;
    if (q.cat === 'open') return el('span', 'chip chip-open', q.ph.idx === 0 ? 'Proposed' : q.ph.idx === 1 ? 'Voting' : 'Tallying');
    if (q.cat === 'executed') return el('span', 'chip chip-solid', 'Executed');
    if (q.cat === 'passed') {
      var st = q.pend ? q.pend.status : 0;
      return el('span', 'chip', st === 3 ? 'Passed · not approved' : st === 1 ? 'Passed · approved' : 'Passed');
    }
    var lbl = p.result === 3 ? 'No quorum' : p.result === 4 ? 'Tally failed' : 'Rejected';
    return el('span', 'chip chip-muted', lbl);
  }

  function miniPhase(ph) {
    var w = el('span', 'mini-phase', null, { role: 'img', 'aria-label': 'Phase ' + (ph.idx + 1) + ' of 6: ' + PHASES[ph.idx] });
    for (var i = 0; i < 6; i++) w.appendChild(el('i', i < ph.idx ? 'on' : i === ph.idx ? 'cur' : ''));
    return w;
  }

  // ------------------------------------------------------------------ shared UI pieces

  function pageHead(title, sub, extra, crumbs) {
    var head = el('div', 'page-head', [
      el('div', null, [
        crumbs ? el('nav', 'crumbs', crumbs, { 'aria-label': 'Breadcrumb' }) : null,
        el('h1', 'page-title', title),
        sub ? el('div', 'page-sub', sub) : null
      ]),
      extra || null
    ]);
    return head;
  }

  function card(title, body, opts) {
    opts = opts || {};
    var c = el('section', 'card' + (opts.cls ? ' ' + opts.cls : ''));
    if (title) {
      var hid = 'h-' + Math.random().toString(36).slice(2, 8);
      c.setAttribute('aria-labelledby', hid);
      c.appendChild(el('div', 'card-head', [el('h2', 'card-title', title, { id: hid }), opts.aside ? el('div', 'card-aside', opts.aside) : null]));
    }
    if (body) c.appendChild(body);
    if (opts.foot) c.appendChild(el('div', 'card-foot', opts.foot));
    return c;
  }

  function empty(iconName, title, text) {
    return el('div', 'empty', [el('div', 'empty-icon', [icon(iconName)]), el('div', 'empty-title', title), text ? el('div', 'empty-text', text) : null]);
  }

  function kv(rows, cls) {
    var dl = el('dl', 'kv' + (cls ? ' ' + cls : ''));
    rows.forEach(function (r) {
      if (!r) return;
      dl.appendChild(el('dt', null, r[0]));
      dl.appendChild(el('dd', r[2] || null, r[1]));
    });
    return dl;
  }

  function table(cols, rows, opts) {
    opts = opts || {};
    var thead = el('thead', null, [el('tr', null, cols.map(function (c) {
      var th = el('th', c.cls || null, null, { scope: 'col' });
      if (c.sort) {
        var active = opts.sort && opts.sort.key === c.sort;
        if (active) th.setAttribute('aria-sort', opts.sort.dir > 0 ? 'ascending' : 'descending');
        var b = keyed(el('button', 'sort-btn', [c.label, el('span', 'sort-ind', active ? (opts.sort.dir > 0 ? '▲' : '▼') : '↕', { 'aria-hidden': 'true' })], { type: 'button' }), 'sort:' + c.sort);
        b.addEventListener('click', function () { opts.onSort(c.sort); });
        th.appendChild(b);
      } else {
        th.textContent = c.label;
      }
      return th;
    }))]);
    var tbody = el('tbody', null, rows);
    var t = el('table', null, [opts.caption ? el('caption', 'sr-only', opts.caption) : null, thead, tbody]);
    return el('div', 'table-wrap', [t]);
  }

  // Row that navigates on click (the first link inside stays the keyboard target).
  function rowLink(href, cells) {
    var tr = el('tr', 'row-link', cells);
    tr.addEventListener('click', function (ev) {
      if (ev.target.closest && ev.target.closest('a, button')) return;
      location.hash = href;
    });
    return tr;
  }

  function td(content, cls) { return el('td', cls || null, content); }

  function skeleton(lines) {
    var out = [];
    for (var i = 0; i < (lines || 4); i++) out.push(el('span', 'sk sk-line ' + ['sk-w90', 'sk-w70', 'sk-w50', 'sk-w30'][i % 4]));
    return el('div', 'card-body', out, { 'aria-hidden': 'true' });
  }

  function skeletonPage() {
    var k = el('div', 'kpis');
    for (var i = 0; i < 6; i++) k.appendChild(el('div', 'kpi', [el('span', 'sk sk-line sk-w50'), el('span', 'sk sk-big')]));
    return [
      el('div', 'page-head', [el('div', null, [el('span', 'sk sk-big sk-w30'), el('span', 'sk sk-line sk-w50')])]),
      k,
      el('div', 'grid grid-2', [card(' ', skeleton(6)), card(' ', skeleton(6))]),
      el('p', 'sr-only', 'Loading', { role: 'status' })
    ];
  }

  function note(iconName, content) { return el('div', 'note', [icon(iconName), el('div', null, content)]); }

  function verifyCmd() {
    var cmd = 'zbond-verify --node http://' + location.host + ' --html result.html';
    return el('div', 'cmd', [el('code', null, cmd), copyBtn(cmd, 'command', 'verify')]);
  }

  function fetchJSON(path) {
    return fetch(path, { method: 'GET', cache: 'no-store', credentials: 'omit', headers: { Accept: 'application/json' } })
      .then(function (r) {
        return r.json().then(function (j) {
          if (!r.ok) throw new Error(j && j.error ? j.error : 'HTTP ' + r.status);
          return j;
        });
      });
  }

  // ------------------------------------------------------------------ views

  function kpi(label, value, unit, sub, href) {
    var inner = [el('span', 'kpi-label', label), el('span', 'kpi-value', [value, unit ? el('span', 'kpi-unit', unit) : null]), el('span', 'kpi-sub', sub || ' ')];
    return href ? keyed(link(href, 'kpi', inner), 'kpi:' + label) : el('div', 'kpi', inner);
  }

  function proposalRowItem(q) {
    var p = q.p;
    return keyed(link('#/proposal/' + p.id, 'list-row', [
      el('div', 'list-main', [
        el('span', 'list-title', reveal(p.title) || '(untitled proposal)'),
        el('span', 'list-sub', [
          el('span', null, 'by ' + (nickOf(p.author) !== null ? reveal(nickOf(p.author)) : short(p.author, 8, 4))),
          el('span', 'sep-dot', '·'),
          el('span', 'mono', zec(p.amount)),
          el('span', 'sep-dot', '·'),
          el('span', null, plural(p.commits, 'ballot'))
        ])
      ]),
      el('div', 'list-end', [statusChip(q), miniPhase(q.ph)])
    ]), 'p:' + p.id);
  }

  function blocksTable(rows, compact) {
    var cols = [{ label: 'Height' }, { label: 'Block hash' }, { label: 'Msgs', cls: 'num' }];
    if (!compact) cols.push({ label: 'State root', cls: 'hide-sm' });
    cols.push({ label: 'Zcash tip', cls: 'num hide-xs' });
    return table(cols, rows.map(function (b) {
      var cells = [
        td(keyed(link('#/block/' + b.height, 'link mono', '#' + b.height), 'b:' + b.height)),
        td(hashCell(b.block_hash, 'block hash', { a: 10, b: compact ? 0 : 6, dim: true })),
        td(el('span', b.msgs ? 'mono' : 'mono dim', String(b.msgs)), 'num')
      ];
      if (!compact) cells.push(td(hashCell(b.state_root, 'state root', { a: 10, b: 6, dim: true }), 'hide-sm'));
      cells.push(td(el('span', 'mono muted', int(b.zc_tip)), 'num hide-xs'));
      return rowLink('#/block/' + b.height, cells);
    }), { caption: 'Blocks' });
  }

  function viewOverview() {
    var root = el('div');
    return {
      el: root,
      update: function (s, m) {
        var t = s.treasury || {};
        var kpis = el('div', 'kpis', [
          kpi('Height', int(s.height), null, 'hash ' + short(s.block_hash, 8, 0), '#/block/' + s.height),
          kpi('Zcash tip', int(s.zc_tip), null, 'mock chain at ' + int(s.mock_zc_tip)),
          kpi('Treasury', zec(t.balance, false), 'ZEC', plural(t.outputs || 0, 'output') + ' in view', '#/treasury'),
          kpi('Members', int(m.members.length), null, plural(m.named, 'nick') + ' registered', '#/members'),
          kpi('Open proposals', int(m.openProps.length), null, int(m.cats.all) + ' total', '#/proposals?f=open'),
          kpi('Payouts executed', int(m.executed.length), null, zec(m.paid) + ' paid', '#/treasury')
        ]);
        var active = m.props.filter(function (q) { return q.cat === 'open' || q.cat === 'passed'; });
        var list = active.length ? el('div', 'list', active.slice(0, 6).map(proposalRowItem))
          : m.props.length ? el('div', 'list', m.props.slice(0, 4).map(proposalRowItem))
          : empty('doc', 'No proposals yet', 'Anyone with a nick can propose a BudgetSpend. It appears here as soon as it is in a block.');
        var propCard = card(active.length ? 'Active proposals' : 'Recent proposals', list, {
          aside: [keyed(link('#/proposals', null, 'View all →'), 'all-props')]
        });
        var blocksCard = card('Latest blocks', (s.recent_blocks || []).length ? blocksTable((s.recent_blocks || []).slice(0, 8), true) : empty('cube', 'No blocks yet'), {
          aside: [keyed(link('#/blocks', null, 'View all →'), 'all-blocks')]
        });
        var anchors = s.anchors || [];
        var verify = card('Verify it yourself', el('div', 'card-body', [
          el('p', 'prose', ['Do not trust this page. ', el('strong', null, 'zbond-verify'), ' recomputes every result from genesis and the public block log, and checks treasury payouts against your own Zcash scan.']),
          el('div', 'section', [verifyCmd()]),
          el('ul', 'steps', [
            el('li', null, 'Certificates, hybrid Ed25519 + ML-DSA-87 signatures, state transition and roots'),
            el('li', null, 'Zcash header fields against the treasury scan; payouts against exec_ref'),
            el('li', null, anchors.length ? plural(anchors.length, 'Zcash anchor') + ', last at height ' + anchors[anchors.length - 1].height : 'Zcash anchors every 30 blocks')
          ])
        ]));
        var privacy = card('Privacy', el('div', 'card-body', [
          el('p', 'prose', [el('strong', null, 'Choices are never shown. '), 'Encrypted ballots are exponential ElGamal ciphertexts with 0-or-1 proofs; the tally committee decrypts only the homomorphic sum with DLEQ-proved shares.']),
          el('p', 'prose', 'That a nick cast a ballot is public on the chain until the tally; this explorer shows only that, never the choice.')
        ]));
        swap(root, [
          pageHead('Overview', [el('span', null, String(s.network)), el('span', 'sep-dot', '·'), hashCell(s.chain_id, 'chain ID', { a: 8, b: 4, dim: true }), el('span', 'sep-dot', '·'), el('span', 'muted', s.role)]),
          kpis,
          el('div', 'grid grid-2', [el('div', 'stack', [propCard, verify, privacy]), el('div', 'stack', [blocksCard])])
        ]);
      }
    };
  }

  function viewProposals(params) {
    var f = ['open', 'passed', 'rejected', 'executed'].indexOf(params.f) >= 0 ? params.f : 'all';
    var root = el('div');
    return {
      el: root,
      update: function (s, m) {
        var seg = el('nav', 'seg', ['all', 'open', 'passed', 'rejected', 'executed'].map(function (k) {
          var a = link('#/proposals' + (k === 'all' ? '' : '?f=' + k), null, [k === 'all' ? 'All' : CAT_LABEL[k], el('span', 'seg-n mono', String(m.cats[k]))]);
          if (k === f) a.setAttribute('aria-current', 'page');
          return keyed(a, 'seg:' + k);
        }), { 'aria-label': 'Filter proposals' });
        var list = m.props.filter(function (q) { return f === 'all' || q.cat === f; });
        var body = list.length ? table([
          { label: 'Proposal' }, { label: 'Author', cls: 'hide-sm' }, { label: 'Amount', cls: 'num' }, { label: 'Ballots', cls: 'num hide-xs' },
          { label: 'Phase', cls: 'hide-sm' }, { label: 'Status' }
        ], list.map(function (q) {
          var p = q.p;
          return rowLink('#/proposal/' + p.id, [
            td(el('div', null, [
              keyed(link('#/proposal/' + p.id, 'title-cell', reveal(p.title) || '(untitled proposal)'), 'p:' + p.id),
              el('span', 'mono dim', short(p.id, 10, 4))
            ])),
            td(memberLink(p.author, { ident: false }), 'hide-sm'),
            td(el('span', 'mono', zec(p.amount)), 'num'),
            td(el('span', 'mono', p.commits + ' / ' + p.eligible), 'num hide-xs'),
            td(miniPhase(q.ph), 'hide-sm'),
            td(statusChip(q))
          ]);
        }), { caption: 'Proposals' })
          : empty('doc', f === 'all' ? 'No proposals yet' : 'No ' + CAT_LABEL[f].toLowerCase() + ' proposals', f === 'all' ? 'Proposals appear here once they are included in a block.' : 'Try another filter.');
        swap(root, [
          pageHead('Proposals', 'BudgetSpend proposals: bond, vote, threshold tally, validator confirms, FROST treasury payout.'),
          el('div', 'toolbar', [seg]),
          card(null, body)
        ]);
      }
    };
  }

  function timeline(q, s) {
    var p = q.p;
    var at = ['@' + p.start, '@' + p.vote_start, '@' + p.end + '–' + p.reveal_end, p.result ? '@' + p.reveal_end : '', q.pend && q.pend.confirms.length ? q.pend.confirms.length + '/' + (s.confirm_need || 0) + ' seats' : '', q.pend && q.pend.status === 2 ? 'paid' : ''];
    var ol = el('ol', 'timeline', null, { 'aria-label': 'Phases' });
    PHASES.forEach(function (name, i) {
      var cls = i < q.ph.idx ? 'done' : i === q.ph.idx ? 'current' : q.ph.stop ? 'skipped' : 'todo';
      var li = el('li', 'tl-step ' + cls, [el('span', 'tl-dot', null, { 'aria-hidden': 'true' }), el('div', 'tl-name', name), el('div', 'tl-at mono', at[i] || ' ')]);
      if (i === q.ph.idx) li.setAttribute('aria-current', 'step');
      ol.appendChild(li);
    });
    return ol;
  }

  function tallyBody(q) {
    var p = q.p;
    var enc = p.method === 3;
    var body = el('div', 'card-body');
    if (p.result === 0) {
      body.appendChild(el('div', 'sealed', [
        el('div', 'sealed-icon', [icon('lock')]),
        el('div', null, [
          el('div', 'sealed-title', q.ph.idx === 0 ? 'Voting has not opened yet' : 'Sealed until the tally'),
          el('div', 'sealed-text', enc
            ? plural(p.commits, 'encrypted ballot') + ' counted. Only the homomorphic sum is decrypted by the committee' + (p.shares.length ? ' (' + plural(p.shares.length, 'share') + ' published).' : '.')
            : plural(p.commits, 'commitment') + ' counted. Choices stay hidden until the reveal phase.')
        ])
      ]));
    } else {
      var label = p.result === 1 ? 'Passed' : p.result === 2 ? 'Rejected' : p.result === 3 ? 'No quorum' : 'Tally failed';
      body.appendChild(el('div', 'verdict', [el('span', 'verdict-label', label), el('span', 'verdict-score mono', p.yes + ' yes · ' + p.no + ' no · ' + p.abstain + ' abstain')]));
      if (p.result === 1 || p.result === 2) {
        var total = Math.max(p.commits, 1);
        body.appendChild(el('div', 'bars', [['Yes', p.yes, ''], ['No', p.no, 'f-mid'], ['Abstain', p.abstain, 'f-low']].map(function (r) {
          var w = pct(r[1], total);
          return el('div', 'bar-row', [
            el('span', 'bar-label', r[0]),
            el('div', 'track', [el('div', 'fill w' + w + (r[2] ? ' ' + r[2] : ''))], { role: 'img', 'aria-label': r[0] + ': ' + r[1] + ' of ' + p.commits }),
            el('span', 'bar-num mono', r[1] + ' · ' + w + '%')
          ]);
        })));
      }
    }
    body.appendChild(el('div', 'quorum-line', [
      el('span', null, (enc ? 'Encrypted ballots ' : 'Commitments ') + p.commits + ' of ' + p.eligible + ' eligible'),
      el('span', null, 'Quorum ' + p.quorum + (p.commits >= p.quorum ? ' · met' : ' · not met'))
    ]));
    return body;
  }

  function payoutCard(q, s) {
    var pend = q.pend;
    var n = (s.validators || []).length;
    var need = s.confirm_need || 0;
    if (!pend) {
      var why = q.p.result === 0 ? 'A payout is created only if the proposal passes.' : q.p.result === 1 ? 'Waiting for the tally hook.' : 'No payout: the proposal did not pass.';
      return card('Treasury payout', el('div', 'card-body', [el('p', 'muted', why)]));
    }
    var chip = pend.status === 2 ? el('span', 'chip chip-solid', 'Executed')
      : pend.status === 3 ? el('span', 'chip chip-muted', 'Not approved')
      : pend.status === 1 ? el('span', 'chip', 'Approved · awaiting payout')
      : pend.confirms.length >= need ? el('span', 'chip chip-open', 'Confirmed · delay to @' + pend.not_before)
      : el('span', 'chip chip-open', 'Awaiting confirms');
    var seats = el('div', 'seats', (s.validators || []).map(function (v, i) {
      var on = pend.confirms.indexOf(i) >= 0;
      return el('span', 'seat' + (on ? ' on' : ''), 'Seat #' + i, { title: (on ? 'confirmed by ' : 'not confirmed by ') + v });
    }));
    var rows = [
      ['Status', chip],
      ['Amount', el('span', 'mono', zec(pend.amount))],
      ['Recipient', el('span', 'mono', reveal(pend.to))],
      ['Validator confirms', el('span', 'mono', pend.confirms.length + ' / ' + need)],
      ['Not before height', el('span', 'mono', '@' + pend.not_before)]
    ];
    if (pend.exec_ref) {
      rows.push(['Zcash txid', hashCell(pend.exec_ref.slice(0, 64), 'Zcash txid', { a: 10, b: 8 })]);
      rows.push(['Change output', el('span', 'mono', '#' + parseInt(pend.exec_ref.slice(66, 68) + pend.exec_ref.slice(64, 66), 16))]);
    }
    return card('Treasury payout', el('div', null, [
      el('div', 'card-body', [seats]),
      el('div', 'card-body flush', [kv(rows)])
    ]), { aside: 'FROST ' + need + '-of-' + n, foot: 'Validators confirm the decision on chain; the payout is signed by ' + need + ' of ' + n + ' treasury seats after each signer replays the chain itself.' });
  }

  function viewProposal(params) {
    var root = el('div');
    return {
      el: root,
      update: function (s, m) {
        var q = m.byPid[params.id];
        if (!q) {
          swap(root, [pageHead('Proposal not found', null, null, [link('#/proposals', null, 'Proposals')]), card(null, empty('search', 'No proposal with this ID', short(params.id, 16, 8)))]);
          return;
        }
        var p = q.p;
        var enc = p.method === 3;
        var request = card('Request', el('div', 'card-body', [
          el('div', 'request', [
            el('span', 'badge', 'BudgetSpend'),
            el('span', 'amount mono', zec(p.amount)),
            el('span', 'arrow', '→'),
            el('span', 'copyable', [el('span', 'mono', reveal(p.to)), copyBtn(p.to, 'recipient', 'to')])
          ]),
          p.body ? el('p', 'body-text section', reveal(p.body)) : null
        ]));
        var details = card('Details', el('div', 'card-body flush', [kv([
          ['Proposal ID', hashCell(p.id, 'proposal ID', { a: 8, b: 6 })],
          ['Author', memberLink(p.author, { ident: true })],
          ['Method', el('span', null, enc ? 'Encrypted ballots' : 'Commit-reveal')],
          ['Proposed at', keyed(link('#/block/' + p.start, 'link mono', '#' + p.start), 'b:' + p.start)],
          ['Eligibility snapshot', el('span', 'mono', '@' + p.snapshot)],
          ['Eligible nicks', el('span', 'mono', String(p.eligible))],
          ['Quorum', el('span', 'mono', String(p.quorum))],
          ['Ballots counted', el('span', 'mono', String(p.commits))],
          ['Voting window', el('span', 'mono', '[' + p.vote_start + ', ' + p.end + ')')],
          [enc ? 'Shares until' : 'Reveal until', el('span', 'mono', '@' + p.reveal_end)],
          ['Bond', el('span', 'mono', zec(p.bond) + ' · ' + bondState(p))],
          p.watch ? ['Watch', el('span', 'mono', reveal(p.watch))] : null
        ])]));
        swap(root, [
          pageHead(reveal(p.title) || '(untitled proposal)', [statusChip(q), el('span', 'sep-dot', '·'), el('span', null, 'by'), memberLink(p.author, { k: 'h' }), el('span', 'sep-dot', '·'), el('span', 'mono muted', short(p.id, 10, 4))], null,
            [keyed(link('#/proposals', null, 'Proposals'), 'crumb'), el('span', 'sep-dot', '/'), el('span', 'mono', short(p.id, 8, 0))]),
          el('div', 'grid grid-side', [
            el('div', 'stack', [
              request,
              card('Phase', el('div', 'card-body', [timeline(q, s)]), { aside: 'height ' + s.height }),
              card('Tally', tallyBody(q), { aside: enc ? 'threshold ElGamal' : 'commit-reveal' }),
              payoutCard(q, s)
            ]),
            el('div', 'stack', [
              details,
              note('lock', [el('strong', null, 'Ballot secrecy. '), 'Individual ballots and choices are never shown; only the tallied totals after the committee decrypts the sum.'])
            ])
          ])
        ]);
      }
    };
  }

  // ---- members

  function roleBadges(r) {
    var out = [];
    if (r.seat !== null && r.seat !== undefined) out.push(el('span', 'badge', 'Validator #' + r.seat));
    if (r.committee !== null && r.committee !== undefined) out.push(el('span', 'badge', 'Committee ' + r.committee));
    if (r.banned) out.push(el('span', 'badge badge-inv', 'Banned'));
    return out;
  }

  var memberSort = { key: 'registered', dir: 1 };
  var memberFilter = '';

  function matchMember(r, q) {
    if (!q) return true;
    q = q.toLowerCase();
    if (r.nick !== null && r.nick.toLowerCase().indexOf(q) === 0) return true;
    return /^[0-9a-f]+$/.test(q) && r.id.indexOf(q) === 0;
  }

  function viewMembers() {
    var root = el('div');
    var body = el('div');
    var input = el('input', 'field', null, { type: 'search', placeholder: 'Filter by nick or ID prefix', 'aria-label': 'Filter members by nick or ID prefix', autocomplete: 'off', spellcheck: 'false' });
    input.value = memberFilter;
    var count = el('span', 'muted');
    var last = null;
    function draw() {
      var s = last.s, m = last.m;
      var rows = m.members.filter(function (r) { return matchMember(r, memberFilter.trim()); });
      var key = memberSort.key, dir = memberSort.dir;
      var val = function (r) {
        if (key === 'nick') return r.nick === null ? '￿' + r.id : r.nick.toLowerCase();
        if (key === 'authored') return r.authored.length;
        if (key === 'ballots') return r.ballots.length;
        return r.registered === null ? Infinity : r.registered;
      };
      rows.sort(function (a, b) { var x = val(a), y = val(b); return (x < y ? -1 : x > y ? 1 : (a.id < b.id ? -1 : 1)) * dir; });
      count.textContent = rows.length === m.members.length ? plural(rows.length, 'member') : rows.length + ' of ' + m.members.length;
      var onSort = function (k) { memberSort = memberSort.key === k ? { key: k, dir: -memberSort.dir } : { key: k, dir: k === 'nick' || k === 'registered' ? 1 : -1 }; draw(); };
      var content = rows.length ? table([
        { label: 'Member', sort: 'nick' }, { label: 'ID', cls: 'hide-sm' }, { label: 'Registered', sort: 'registered', cls: 'num' },
        { label: 'Proposals', sort: 'authored', cls: 'num' }, { label: 'Open ballots', sort: 'ballots', cls: 'num hide-xs' }, { label: 'Role', cls: 'hide-sm' }
      ], rows.map(function (r) {
        return rowLink('#/member/' + r.id, [
          td(el('div', 'cell', [identicon(r.id), keyed(link('#/member/' + r.id, r.nick !== null ? 'link' : 'link mono', r.nick !== null ? reveal(r.nick) : short(r.id, 8, 4)), 'm:' + r.id)])),
          td(hashCell(r.id, 'member ID', { a: 10, b: 4, dim: true }), 'hide-sm'),
          td(el('span', 'mono', r.registered === null ? '—' : r.registered === 0 ? 'genesis' : '@' + r.registered), 'num'),
          td(el('span', 'mono', String(r.authored.length)), 'num'),
          td(el('span', 'mono', String(r.ballots.length)), 'num hide-xs'),
          td(el('div', 'cell', roleBadges(r).length ? roleBadges(r) : [el('span', 'dim', 'Member')]), 'hide-sm')
        ]);
      }), { sort: memberSort, onSort: onSort, caption: 'Members' })
        : empty('search', 'No members match', 'Search by nick prefix (case-insensitive) or a hex ID prefix.');
      swap(body, [
        card(null, content, { foot: [
          el('strong', null, 'Open ballots'), ' counts proposals not yet tallied on which the member’s nick has a ballot. Participation is public on the chain until the tally; ',
          el('strong', null, 'the choice is secret'), ' and is never shown. Ballots are deleted from the state at the tally.'
        ] })
      ]);
    }
    input.addEventListener('input', function () { memberFilter = input.value; if (last) draw(); });
    root.appendChild(pageHead('Members', 'Identities are hybrid Ed25519 + ML-DSA-87 keys. One nick = one vote.', el('div', null, [count])));
    root.appendChild(el('div', 'toolbar', [input]));
    root.appendChild(body);
    return { el: root, update: function (s, m) { last = { s: s, m: m }; draw(); } };
  }

  function fingerprint(hex) {
    var g = [];
    for (var i = 0; i < 32 && i < hex.length; i += 4) g.push(el('span', null, hex.slice(i, i + 4)));
    return el('span', 'fingerprint', g, { title: hex });
  }

  function bigStat(label, value, sub, ratio) {
    return el('div', 'big-stat', [
      el('div', 'kpi-label', label),
      el('div', 'kpi-value', value),
      sub ? el('div', 'kpi-sub', sub) : null,
      ratio !== undefined ? el('div', 'ratio', [el('div', 'fill w' + ratio)]) : null
    ]);
  }

  function viewMember(params) {
    var root = el('div');
    return {
      el: root,
      update: function (s, m) {
        var r = m.byId[params.id];
        if (!r) {
          swap(root, [pageHead('Member not found', null, null, [link('#/members', null, 'Members')]), card(null, empty('user', 'No identity with this ID', short(params.id, 16, 8)))]);
          return;
        }
        var name = r.nick !== null ? reveal(r.nick) : 'Unnamed identity';
        var authored = r.authored;
        var openN = m.openProps.length;
        var cast = r.ballots.filter(function (pid) { return m.byPid[pid] && m.byPid[pid].p.result === 0; }).length;
        var bonds = authored.reduce(function (a, q) { return a + q.p.bond; }, 0);
        var track = card('Public track record', el('div', 'big-stats', [
          bigStat('Proposals passed', authored.filter(function (q) { return q.p.result === 1; }).length + ' / ' + authored.length, authored.length ? pct(r.passed, authored.length) + '% of authored' : 'none authored', authored.length ? pct(r.passed, authored.length) : 0),
          bigStat('Participation', openN ? cast + ' / ' + openN : '—', openN ? pct(cast, openN) + '% of open proposals' : 'no open proposals', openN ? pct(cast, openN) : undefined),
          bigStat('Member since', r.registered === null ? '—' : r.registered === 0 ? 'Genesis' : 'Block ' + int(r.registered), r.nameSince !== null && r.nameSince !== undefined ? 'nick since block ' + int(r.nameSince) : 'no nick'),
          bigStat('Bonds posted', zec(bonds), plural(authored.length, 'proposal'))
        ]), { foot: [el('strong', null, 'Computed from the public log; anyone can recompute with zbond-verify. '), 'This is not a consensus REP score. Participation counts only proposals not yet tallied, because ballots leave the state at the tally.'] });
        var identity = card('Identity', el('div', 'card-body flush', [kv([
          ['Identity ID', hashCell(r.id, 'identity ID', { a: 10, b: 8 })],
          ['Ed25519 key', el('span', 'copyable', [fingerprint(r.edPk), copyBtn(r.edPk, 'Ed25519 public key', 'ed')])],
          ['ML-DSA-87 key', el('span', 'muted', '2,592 bytes, bound into the ID')],
          ['Nick', r.nick !== null ? el('span', null, '@' + reveal(r.nick)) : el('span', 'dim', 'none')],
          ['Name key', r.nameKey ? hashCell(r.nameKey, 'name key', { a: 8, b: 4, dim: true }) : el('span', 'dim', '—')],
          ['Registered', r.registered === null ? '—' : r.registered === 0 ? el('span', null, 'Genesis') : keyed(link('#/block/' + r.registered, 'link mono', '#' + r.registered), 'reg')],
          ['Nick since', r.nameSince !== null && r.nameSince !== undefined ? keyed(link('#/block/' + r.nameSince, 'link mono', '#' + r.nameSince), 'nick') : el('span', 'dim', '—')],
          ['Fee credit', el('span', 'mono', zec(r.balance))]
        ])]));
        var propsBody = authored.length ? table([{ label: 'Proposal' }, { label: 'Amount', cls: 'num' }, { label: 'Bond', cls: 'num hide-xs' }, { label: 'Outcome' }],
          authored.map(function (q) {
            return rowLink('#/proposal/' + q.p.id, [
              td(keyed(link('#/proposal/' + q.p.id, 'title-cell', reveal(q.p.title) || '(untitled proposal)'), 'p:' + q.p.id)),
              td(el('span', 'mono', zec(q.p.amount)), 'num'),
              td(el('span', 'mono muted', zec(q.p.bond, false) + ' · ' + bondState(q.p)), 'num hide-xs'),
              td(statusChip(q))
            ]);
          }), { caption: 'Proposals authored' })
          : empty('doc', 'No proposals authored');
        var partRows = m.openProps.map(function (q) {
          var yes = r.ballots.indexOf(q.p.id) >= 0;
          return el('li', 'list-row', [
            el('div', 'list-main', [keyed(link('#/proposal/' + q.p.id, 'list-title', reveal(q.p.title) || '(untitled proposal)'), 'pp:' + q.p.id), el('span', 'list-sub', 'until @' + q.p.reveal_end)]),
            el('span', yes ? 'chip' : 'chip chip-muted', yes ? 'Ballot cast' : 'No ballot')
          ]);
        });
        var part = card('Participation', partRows.length ? el('ul', 'list', partRows) : empty('lock', 'No open proposals', 'Participation is public only while a proposal is open.'), {
          foot: [el('strong', null, 'Participation is public; the choice is secret. '), 'Only whether this nick has a ballot on an open proposal is shown, as published in /status.']
        });
        swap(root, [
          el('nav', 'crumbs', [keyed(link('#/members', null, 'Members'), 'crumb'), el('span', 'sep-dot', '/'), el('span', null, name)], { 'aria-label': 'Breadcrumb' }),
          el('div', 'profile-head', [
            identicon(r.id, 'lg'),
            el('div', 'profile-meta', [
              el('h1', 'page-title', r.nick !== null ? '@' + name : name),
              el('div', 'page-sub', [hashCell(r.id, 'identity ID', { a: 12, b: 6, dim: true })].concat(roleBadges(r)))
            ])
          ]),
          el('div', 'grid grid-side', [
            el('div', 'stack', [track, card('Proposals authored', propsBody, { aside: plural(authored.length, 'proposal') }), part]),
            el('div', 'stack', [identity])
          ])
        ]);
      }
    };
  }

  // ---- treasury

  function viewTreasury() {
    var root = el('div');
    return {
      el: root,
      update: function (s, m) {
        var t = s.treasury || {};
        var inflows = t.inflows || [];
        var kpis = el('div', 'kpis k4', [
          kpi('Balance', zec(t.balance, false), 'ZEC', plural(t.outputs || 0, 'output') + ' in the treasury view'),
          kpi('Member credit', zec(t.liabilities, false), 'ZEC', 'liabilities to fee payers'),
          kpi('Reserved', zec(t.reserved, false), 'ZEC', 'approved, not yet paid'),
          kpi('Spent this quarter', zec(t.spent_q, false), 'ZEC', 'quarter ' + int(t.quarter))
        ]);
        var KIND = { 'proposal bond': 'Proposal bond', 'ballot fee': 'Ballot fee', 'payout change': 'Payout change', deposit: 'Deposit', unclaimed: 'Unclaimed' };
        var inBody = inflows.length ? table([
          { label: 'Block' }, { label: 'Kind' }, { label: 'Value', cls: 'num' }, { label: 'Zcash txid', cls: 'hide-sm' }, { label: 'Zcash height', cls: 'num hide-xs' }, { label: 'State', cls: 'hide-xs' }
        ], inflows.map(function (z, i) {
          return el('tr', null, [
            td(keyed(link('#/block/' + z.block, 'link mono', '#' + z.block), 'in:' + i)),
            td(z.change_of ? el('span', 'cell', [el('span', 'badge', KIND[z.kind] || z.kind), keyed(link('#/proposal/' + z.change_of, 'id-link mono', short(z.change_of, 6, 0)), 'inp:' + i)]) : el('span', 'badge', KIND[z.kind] || z.kind)),
            td(el('span', 'mono', zec(z.value)), 'num'),
            td(hashCell(z.txid, 'Zcash txid', { a: 10, b: 4, dim: true }), 'hide-sm'),
            td(el('span', 'mono muted', int(z.zc_height)), 'num hide-xs'),
            td(el('span', 'muted', z.spent ? 'spent' : z.used ? 'applied' : 'unspent'), 'hide-xs')
          ]);
        }), { caption: 'Treasury inflows' })
          : empty('vault', 'No inflows yet', 'Bonds, ballot fees and deposits appear once the treasury scan reports them in a block header.');
        var pend = (s.pending || []).slice().sort(function (a, b) { return b.not_before - a.not_before; });
        var outBody = pend.length ? table([
          { label: 'Proposal' }, { label: 'Amount', cls: 'num' }, { label: 'Recipient', cls: 'hide-sm' }, { label: 'Confirms', cls: 'num hide-xs' }, { label: 'Zcash txid' }, { label: 'Status' }
        ], pend.map(function (x) {
          var q = m.byPid[x.proposal];
          return rowLink('#/proposal/' + x.proposal, [
            td(keyed(link('#/proposal/' + x.proposal, 'title-cell', q ? reveal(q.p.title) || '(untitled)' : short(x.proposal)), 'po:' + x.proposal)),
            td(el('span', 'mono', zec(x.amount)), 'num'),
            td(el('span', 'mono muted', reveal(short(x.to, 18, 6))), 'hide-sm'),
            td(el('span', 'mono', x.confirms.length + ' / ' + (s.confirm_need || 0)), 'num hide-xs'),
            td(x.exec_ref ? hashCell(x.exec_ref.slice(0, 64), 'Zcash txid', { a: 8, b: 4 }) : el('span', 'dim', '—')),
            td(x.status === 2 ? el('span', 'chip chip-solid', 'Executed') : x.status === 3 ? el('span', 'chip chip-muted', 'Not approved') : x.status === 1 ? el('span', 'chip', 'Approved') : el('span', 'chip chip-open', 'Awaiting confirms'))
          ]);
        }), { caption: 'Payouts' })
          : empty('vault', 'No payouts yet', 'A payout is created when a BudgetSpend proposal passes.');
        swap(root, [
          pageHead('Treasury', 'Zcash treasury observed through its viewing key; spends need a FROST threshold of validator seats.'),
          kpis,
          card('Payouts', outBody, { aside: plural(pend.length, 'payout') }),
          card('Inflows', inBody, { aside: (t.inflow_count || 0) > inflows.length ? 'latest ' + inflows.length + ' of ' + t.inflow_count : plural(inflows.length, 'output') }),
          el('div', 'section', [note('info', [el('strong', null, 'How matching works. '), 'The node scans the treasury with its viewing key and reports outputs in block headers (zc_in). A fee or bond is matched when a message names the output and its memo hash equals FeePay(chain, author, type, context, nonce). Payout change is matched by its Change memo. zbond-verify repeats this against your own scan.'])])
        ]);
      }
    };
  }

  // ---- blocks

  function viewBlocks(params) {
    var root = el('div');
    var before = /^\d+$/.test(params.before || '') ? parseInt(params.before, 10) : null;
    var body = el('div', null, [card(null, skeleton(8))]);
    var lastTip = -1;
    var seq = 0;
    function load(tip) {
      var my = ++seq;
      var q = '/block-list?limit=' + PAGE + (before !== null ? '&before=' + before : '');
      fetchJSON(q).then(function (j) {
        if (my !== seq) return;
        var rows = j.blocks || [];
        var top = rows.length ? rows[0].height : 0;
        var bottom = rows.length ? rows[rows.length - 1].height : 0;
        var newer = before === null || top >= j.height ? null : '#/blocks' + (top + PAGE + 1 > j.height ? '' : '?before=' + (top + PAGE + 1));
        var older = bottom > 1 ? '#/blocks?before=' + bottom : null;
        var pager = el('div', 'pager', [
          el('span', null, rows.length ? 'Blocks ' + int(bottom) + '–' + int(top) + ' of ' + int(j.height) : 'No blocks'),
          el('div', 'pager-btns', [
            keyed(link(newer || '#/blocks', 'btn', [icon('left'), 'Newer'], { 'aria-disabled': newer ? null : 'true', tabindex: newer ? null : '-1' }), 'newer'),
            keyed(link(older || '#/blocks', 'btn', ['Older', icon('right')], { 'aria-disabled': older ? null : 'true', tabindex: older ? null : '-1' }), 'older')
          ])
        ]);
        swap(body, [card(null, el('div', null, [rows.length ? blocksTable(rows, false) : empty('cube', 'No blocks yet'), pager]))]);
      }, function (e) {
        if (my !== seq) return;
        swap(body, [card(null, empty('info', 'Could not load blocks', String(e.message || e)))]);
      });
      lastTip = tip;
    }
    root.appendChild(pageHead('Blocks', 'Certified devnet blocks. Each is signed by at least ⌈2n/3⌉ validators with hybrid Ed25519 + ML-DSA-87 signatures.'));
    root.appendChild(body);
    return {
      el: root,
      update: function (s) {
        // The first page follows the tip; older pages are immutable.
        if (lastTip < 0 || (before === null && s.height !== lastTip)) load(s.height);
      }
    };
  }

  function viewBlock(params) {
    var root = el('div');
    var h = /^\d+$/.test(params.h || '') ? parseInt(params.h, 10) : NaN;
    var loaded = false, loading = false, seenTip = -1;
    root.appendChild(el('div', null, [pageHead('Block #' + (isNaN(h) ? '?' : h)), card(null, skeleton(8))]));
    function render(b) {
      var prevH = b.height > 1 ? b.height - 1 : null;
      var nextH = b.height < b.tip ? b.height + 1 : null;
      var nav = el('div', 'pager-btns', [
        keyed(link(prevH ? '#/block/' + prevH : '#/blocks', 'btn', [icon('left'), 'Previous'], { 'aria-disabled': prevH ? null : 'true', tabindex: prevH ? null : '-1' }), 'prev'),
        keyed(link(nextH ? '#/block/' + nextH : '#/blocks', 'btn', ['Next', icon('right')], { 'aria-disabled': nextH ? null : 'true', tabindex: nextH ? null : '-1' }), 'next')
      ]);
      var kinds = {};
      (b.messages || []).forEach(function (x) { kinds[x.type_name] = (kinds[x.type_name] || 0) + 1; });
      var kindList = Object.keys(kinds).sort();
      var summary = card('Summary', el('div', 'card-body flush', [kv([
        ['Height', el('span', 'mono', int(b.height))],
        ['Block hash', hashCell(b.block_hash, 'block hash', { a: 12, b: 8 })],
        ['Parent', prevH ? hashCell(b.prev, 'parent hash', { a: 12, b: 8, href: '#/block/' + prevH }) : hashCell(b.prev, 'parent (chain ID)', { a: 12, b: 8 })],
        ['State root', hashCell(b.state_root, 'state root', { a: 12, b: 8 })],
        ['Messages root', hashCell(b.msgs_root, 'messages root', { a: 12, b: 8, dim: true })],
        ['Zcash tip', el('span', 'mono', int(b.zc_tip))],
        ['Zcash in / spent', el('span', 'mono', b.zc_in + ' / ' + b.zc_spent)],
        ['Certificate', el('span', 'cell', (b.cert_seats || []).map(function (x) { return el('span', 'badge', 'Seat #' + x); }))],
        ['Message types', kindList.length ? el('span', 'cell', kindList.map(function (k) { return el('span', 'badge', k + (kinds[k] > 1 ? ' ×' + kinds[k] : '')); })) : el('span', 'dim', 'none')]
      ])]));
      var msgs = b.messages || [];
      var anyWithheld = msgs.some(function (x) { return x.author_withheld; });
      var msgBody = msgs.length ? table([{ label: '#', cls: 'num' }, { label: 'Type' }, { label: 'Message ID', cls: 'hide-sm' }, { label: 'Author' }, { label: 'Proposal', cls: 'hide-xs' }, { label: 'Bytes', cls: 'num hide-sm' }],
        msgs.map(function (x) {
          return el('tr', null, [
            td(el('span', 'mono dim', String(x.index)), 'num'),
            td(el('span', 'cell', [el('span', null, x.type_name), x.type_hex ? el('span', 'mono dim', x.type_hex) : null])),
            td(x.msg_id ? hashCell(x.msg_id, 'message ID', { a: 8, b: 4, dim: true }) : el('span', 'dim', '—'), 'hide-sm'),
            td(x.author ? memberLink(x.author, { k: ':' + x.index }) : el('span', 'dim', x.author_withheld ? 'Not shown · ballot' : '—')),
            td(x.proposal ? keyed(link('#/proposal/' + x.proposal, 'id-link mono', short(x.proposal, 8, 0)), 'mp:' + x.index) : el('span', 'dim', '—'), 'hide-xs'),
            td(el('span', 'mono dim', int(x.bytes)), 'num hide-sm')
          ]);
        }), { caption: 'Messages' })
        : empty('cube', 'Empty block', 'No messages were included at this height.');
      swap(root, [
        pageHead('Block #' + int(b.height), [hashCell(b.block_hash, 'block hash', { a: 12, b: 6, dim: true })], nav,
          [keyed(link('#/blocks', null, 'Blocks'), 'crumb'), el('span', 'sep-dot', '/'), el('span', 'mono', '#' + b.height)]),
        el('div', 'grid grid-side', [
          el('div', 'stack', [card('Messages', msgBody, { aside: plural(msgs.length, 'message'), foot: anyWithheld ? 'Ballot messages are listed without their author here: participation is public on the chain only until the tally, and the choice is always secret.' : null })]),
          el('div', 'stack', [summary])
        ])
      ]);
    }
    function load() {
      if (loading || isNaN(h)) return;
      loading = true;
      fetchJSON('/block?h=' + h).then(function (b) { loaded = true; loading = false; render(b); }, function (e) {
        loading = false;
        swap(root, [pageHead('Block #' + h, null, null, [link('#/blocks', null, 'Blocks')]), card(null, empty('cube', 'Block not found', String(e.message || e)))]);
      });
    }
    if (isNaN(h)) swap(root, [pageHead('Block not found', null, null, [link('#/blocks', null, 'Blocks')]), card(null, empty('cube', 'Invalid block height'))]);
    return {
      el: root,
      update: function (s) {
        // Load once; reload while this block is at the tip (its "Next" link appears with the next
        // block) and while it does not exist yet.
        if (isNaN(h) || seenTip === s.height) return;
        seenTip = s.height;
        if (!loaded || h >= s.height - 1) load();
      }
    };
  }

  function viewDeals() {
    var root = el('div', null, [
      pageHead('Deals', 'Private deals and their messenger.'),
      card('Deals run on your device', el('div', 'card-body', [
        el('p', 'prose', ['The deal messenger runs locally in ', el('strong', null, 'zbondd'), ', the ZBOND daemon on your own machine. Deal keys and messages never leave the device, so this public explorer does not show deals and has nothing to show about them.']),
        el('p', 'prose', 'Open zbondd on your device to create, sign or follow a deal. This page only reads the public governance chain.')
      ]), { cls: 'narrow' })
    ]);
    return { el: root, update: function () {} };
  }

  function viewNotFound() {
    var root = el('div', null, [pageHead('Page not found'), card(null, empty('search', 'Nothing here', 'Use the navigation or search for a nick, ID, proposal or block.'))]);
    return { el: root, update: function () {} };
  }

  // ------------------------------------------------------------------ routing

  function parseRoute(hash) {
    var h = (hash === undefined ? location.hash : hash).replace(/^#/, '') || '/';
    var qi = h.indexOf('?');
    var path = qi >= 0 ? h.slice(0, qi) : h;
    var params = {};
    if (qi >= 0) h.slice(qi + 1).split('&').forEach(function (kvp) {
      var i = kvp.indexOf('=');
      if (i > 0) params[kvp.slice(0, i)] = decodeURIComponent(kvp.slice(i + 1));
    });
    var seg = path.split('/').filter(Boolean);
    var hex = function (x) { return /^[0-9a-f]{64}$/.test(x || '') ? x : null; };
    if (!seg.length) return { name: 'overview', nav: 'overview', params: params };
    if (seg[0] === 'proposals' && seg.length === 1) return { name: 'proposals', nav: 'proposals', params: params };
    if (seg[0] === 'proposal' && hex(seg[1])) return { name: 'proposal', nav: 'proposals', params: { id: seg[1] } };
    if (seg[0] === 'members' && seg.length === 1) return { name: 'members', nav: 'members', params: params };
    if (seg[0] === 'member' && hex(seg[1])) return { name: 'member', nav: 'members', params: { id: seg[1] } };
    if (seg[0] === 'treasury') return { name: 'treasury', nav: 'treasury', params: params };
    if (seg[0] === 'blocks' && seg.length === 1) return { name: 'blocks', nav: 'blocks', params: params };
    if (seg[0] === 'block' && /^\d+$/.test(seg[1] || '')) return { name: 'block', nav: 'blocks', params: { h: seg[1] } };
    if (seg[0] === 'deals') return { name: 'deals', nav: 'deals', params: params };
    return { name: 'notfound', nav: '', params: params };
  }

  var VIEWS = { overview: viewOverview, proposals: viewProposals, proposal: viewProposal, members: viewMembers, member: viewMember,
    treasury: viewTreasury, blocks: viewBlocks, block: viewBlock, deals: viewDeals, notfound: viewNotFound };
  var TITLES = { overview: 'Overview', proposals: 'Proposals', proposal: 'Proposal', members: 'Members', member: 'Member', treasury: 'Treasury', blocks: 'Blocks', block: 'Block', deals: 'Deals', notfound: 'Not found' };

  function mount(force) {
    var r = parseRoute();
    var key = location.hash;
    if (force !== true && key === routeKey && current) return;
    var sameView = current && routeKey && parseRoute(routeKey).name === r.name;
    routeKey = key;
    current = VIEWS[r.name](r.params);
    var navs = document.querySelectorAll('[data-nav]');
    for (var i = 0; i < navs.length; i++) {
      var on = navs[i].dataset.nav === r.nav;
      navs[i].classList.toggle('active', on);
      if (on) navs[i].setAttribute('aria-current', 'page'); else navs[i].removeAttribute('aria-current');
    }
    document.title = TITLES[r.name] + ' · ZBOND Explorer';
    var view = $('view');
    if (S || r.name === 'deals' || r.name === 'notfound') {
      view.replaceChildren(current.el);
      if (S) current.update(S, M);
    } else {
      view.replaceChildren.apply(view, skeletonPage());
    }
    if (!sameView) {
      window.scrollTo(0, 0);
      if (document.activeElement && document.activeElement !== $('q')) $('main').focus({ preventScroll: true });
    }
  }

  // ------------------------------------------------------------------ global search

  var sq = { items: [], active: -1, seq: 0, timer: null, remote: [], lastQ: '' };

  function searchItems(raw) {
    var q = raw.trim();
    var lq = q.toLowerCase();
    var groups = [];
    if (!q || !S || !M) return groups;
    var isHex = /^[0-9a-f]+$/.test(lq);
    var members = M.members.filter(function (r) {
      return (r.nick !== null && r.nick.toLowerCase().indexOf(lq.replace(/^@/, '')) === 0) || (isHex && lq.length >= 6 && r.id.indexOf(lq) === 0);
    }).slice(0, 6).map(function (r) {
      return { href: '#/member/' + r.id, glyph: identicon(r.id), title: r.nick !== null ? '@' + reveal(r.nick) : 'Unnamed identity', sub: short(r.id, 12, 6) + (r.registered ? ' · since @' + r.registered : ''), kind: 'Member' };
    });
    if (members.length) groups.push(['Members', members]);
    var props = M.props.filter(function (x) {
      return (isHex && lq.length >= 4 && x.p.id.indexOf(lq) === 0) || (lq.length >= 2 && typeof x.p.title === 'string' && x.p.title.toLowerCase().indexOf(lq) >= 0);
    }).slice(0, 6).map(function (x) {
      return { href: '#/proposal/' + x.p.id, glyph: el('span', 'r-glyph', [icon('doc')]), title: reveal(x.p.title) || '(untitled proposal)', sub: short(x.p.id, 10, 4) + ' · ' + zec(x.p.amount) + ' · ' + CAT_LABEL[x.cat], kind: 'Proposal' };
    });
    if (props.length) groups.push(['Proposals', props]);
    var blocks = [];
    var hm = lq.replace(/^#/, '');
    if (/^\d+$/.test(hm) && hm.length < 16) {
      var h = parseInt(hm, 10);
      if (h >= 1 && h <= S.height) blocks.push({ href: '#/block/' + h, glyph: el('span', 'r-glyph', '#'), title: 'Block #' + int(h), sub: h === S.height ? 'chain tip' : (S.height - h) + ' blocks below the tip', kind: 'Height' });
    }
    sq.remote.forEach(function (b) {
      if (b.prefix !== lq) return;
      b.hits.forEach(function (x) {
        if (blocks.some(function (y) { return y.href === '#/block/' + x.height; })) return;
        blocks.push({ href: '#/block/' + x.height, glyph: el('span', 'r-glyph', '#'), title: 'Block #' + int(x.height), sub: short(x.block_hash, 16, 6), kind: 'Hash' });
      });
    });
    if (blocks.length) groups.push(['Blocks', blocks]);
    return groups;
  }

  function renderSearch() {
    var input = $('q');
    var box = $('q-results');
    var q = input.value.trim();
    if (!q || document.activeElement !== input) { closeSearch(); return; }
    var groups = searchItems(q);
    sq.prevActive = sq.active;
    sq.items = [];
    var nodes = [];
    groups.forEach(function (g) {
      nodes.push(el('div', 'r-group', g[0], { role: 'presentation' }));
      g[1].forEach(function (it) {
        var idx = sq.items.length;
        var row = el('div', 'r-item', [it.glyph, el('div', 'r-main', [el('span', 'r-title', it.title), el('span', 'r-sub mono', it.sub)]), el('span', 'r-kind', it.kind)],
          { role: 'option', id: 'q-opt-' + idx, 'aria-selected': 'false' });
        row.addEventListener('mousedown', function (ev) { ev.preventDefault(); go(idx); });
        row.addEventListener('mousemove', function () { if (sq.active !== idx) setActive(idx); });
        sq.items.push({ href: it.href, node: row });
        nodes.push(row);
      });
    });
    if (!sq.items.length) {
      var pending = /^[0-9a-f]{6,64}$/.test(q.toLowerCase()) && !sq.remote.some(function (b) { return b.prefix === q.toLowerCase(); });
      nodes.push(el('div', 'r-empty', pending ? 'Searching block hashes…' : 'No matches for “' + reveal(q) + '”. Try a nick, a hex ID prefix (6+), a proposal ID, a block height or hash.'));
    }
    nodes.push(el('div', 'r-foot', [el('span', null, [el('kbd', 'key', '↑↓'), 'navigate']), el('span', null, [el('kbd', 'key', '↵'), 'open']), el('span', null, [el('kbd', 'key', 'esc'), 'close'])], { 'aria-hidden': 'true' }));
    box.replaceChildren.apply(box, nodes);
    box.hidden = false;
    input.setAttribute('aria-expanded', 'true');
    // Keep the highlighted row across live refreshes of the same query.
    var keep = q === sq.lastQ && sq.prevActive >= 0 ? Math.min(sq.prevActive, sq.items.length - 1) : 0;
    sq.lastQ = q;
    setActive(sq.items.length ? keep : -1);
  }

  function setActive(i) {
    sq.items.forEach(function (it, k) {
      it.node.classList.toggle('active', k === i);
      it.node.setAttribute('aria-selected', k === i ? 'true' : 'false');
    });
    sq.active = i;
    var input = $('q');
    if (i >= 0) { input.setAttribute('aria-activedescendant', 'q-opt-' + i); sq.items[i].node.scrollIntoView({ block: 'nearest' }); }
    else input.removeAttribute('aria-activedescendant');
  }

  function closeSearch() {
    var box = $('q-results');
    box.hidden = true;
    box.replaceChildren();
    sq.items = []; sq.active = -1; sq.lastQ = '';
    $('q').setAttribute('aria-expanded', 'false');
    $('q').removeAttribute('aria-activedescendant');
  }

  function go(i) {
    var it = sq.items[i];
    if (!it) return;
    var input = $('q');
    input.value = '';
    closeSearch();
    input.blur();
    location.hash = it.href;
  }

  function onSearchInput() {
    var q = $('q').value.trim().toLowerCase();
    renderSearch();
    clearTimeout(sq.timer);
    if (/^[0-9a-f]{6,64}$/.test(q) && !sq.remote.some(function (b) { return b.prefix === q; })) {
      var my = ++sq.seq;
      sq.timer = setTimeout(function () {
        fetchJSON('/find-block?prefix=' + q).then(function (j) {
          if (my !== sq.seq) return;
          sq.remote = [{ prefix: q, hits: j.blocks || [] }];
          renderSearch();
        }, function () {});
      }, 140);
    }
  }

  function initSearch() {
    var input = $('q');
    input.addEventListener('input', onSearchInput);
    input.addEventListener('focus', renderSearch);
    input.addEventListener('blur', function () { setTimeout(closeSearch, 0); });
    input.addEventListener('keydown', function (ev) {
      if (ev.key === 'ArrowDown' && sq.items.length) { ev.preventDefault(); setActive((sq.active + 1) % sq.items.length); }
      else if (ev.key === 'ArrowUp' && sq.items.length) { ev.preventDefault(); setActive((sq.active - 1 + sq.items.length) % sq.items.length); }
      else if (ev.key === 'Enter') { ev.preventDefault(); if (sq.items.length) go(sq.active >= 0 ? sq.active : 0); }
      else if (ev.key === 'Escape') { ev.preventDefault(); if (input.value) { input.value = ''; closeSearch(); } else input.blur(); }
    });
    document.addEventListener('keydown', function (ev) {
      if (ev.key !== '/' || ev.ctrlKey || ev.metaKey || ev.altKey) return;
      var t = ev.target;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)) return;
      ev.preventDefault();
      input.focus();
      input.select();
    });
  }

  // ------------------------------------------------------------------ polling

  function chrome(s, m) {
    $('s-network').textContent = s.network;
    var c = $('s-chain');
    c.textContent = short(s.chain_id, 6, 4);
    c.title = 'chain_id ' + s.chain_id;
    $('s-role').textContent = s.role;
    $('n-open').textContent = m.openProps.length ? String(m.openProps.length) : '';
    $('n-members').textContent = String(m.members.length);
    var pill = $('live');
    pill.classList.add('ok');
    pill.classList.remove('off');
    $('live-text').textContent = 'Live';
    $('live-height').textContent = '#' + int(s.height);
    pill.title = 'Connected · height ' + s.height + ' · updated ' + new Date().toLocaleTimeString('en-GB');
    if (lastHeight !== null && s.height !== lastHeight) {
      pill.classList.remove('beat');
      void pill.offsetWidth; // restart the CSS animation
      pill.classList.add('beat');
    }
    lastHeight = s.height;
  }

  function offline() {
    var pill = $('live');
    pill.classList.remove('ok');
    pill.classList.add('off');
    $('live-text').textContent = 'Offline';
    pill.title = 'The node does not answer; retrying';
  }

  function poll() {
    fetch('/status', { method: 'GET', cache: 'no-store', credentials: 'omit', headers: { Accept: 'application/json' } })
      .then(function (r) {
        if (!r.ok) throw new Error('HTTP ' + r.status);
        return r.text();
      })
      .then(function (text) {
        var first = S === null;
        if (text !== lastText) {
          lastText = text;
          S = JSON.parse(text);
          M = model(S);
          if (first) mount(true);
          else if (current) current.update(S, M);
          if (document.activeElement === $('q')) renderSearch();
        }
        chrome(S, M);
      })
      .catch(offline)
      .then(function () { setTimeout(poll, POLL_MS); });
  }

  document.addEventListener('DOMContentLoaded', function () {
    initSearch();
    window.addEventListener('hashchange', function () { mount(); });
    mount();
    poll();
  });
})();
