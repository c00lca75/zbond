/* ZBOND static prototype router. Classic script: works from file://, no build, no network.
   Routes:
     #/            landing (A1)
     #/create      create account (A2)
     #/recovery    recovery key, blocking step (A4)
     #/home        app: Home checklist / ready (A7)
     #/find        app: find people (B1/B2)
     #/deal        app: deal room, money in the safe (B5/B7/B8)
     #/wallet      app: wallet (C1)
     #/profile     app: profile, judge, network (C5)
     #/approval    approval sheet over the deal (B8)
*/
(function () {
  'use strict';

  var TITLES = {
    '/': 'Home',
    '/home': 'Home',
    '/find': 'Find people',
    '/deal': 'My deals',
    '/wallet': 'Wallet',
    '/profile': 'Profile'
  };

  var APP_VIEWS = { '/home': 'home', '/find': 'find', '/deal': 'deal', '/wallet': 'wallet', '/profile': 'profile' };

  var sections = document.querySelectorAll('[data-screen]');
  var publicTop = document.getElementById('public-top');
  var appTitle = document.getElementById('app-title');
  var main = document.getElementById('main');

  function route() {
    var raw = window.location.hash.replace(/^#/, '');
    if (!raw || raw === '/') return '/';
    if (raw.charAt(0) !== '/') return null;
    return raw;
  }

  function show(section) {
    for (var i = 0; i < sections.length; i += 1) {
      sections[i].hidden = sections[i] !== section;
    }
  }

  function render(focus) {
    var path = route();
    if (path === null) return;
    var isApp = !!APP_VIEWS[path];

    if (isApp) {
      show(document.querySelector('[data-screen="app"]'));
      publicTop.hidden = true;
      var view = APP_VIEWS[path];
      var views = document.querySelectorAll('[data-view]');
      for (var i = 0; i < views.length; i += 1) views[i].hidden = views[i].getAttribute('data-view') !== view;
      if (appTitle) appTitle.textContent = TITLES[path] || 'ZBOND';
      var navs = document.querySelectorAll('[data-nav]');
      for (var j = 0; j < navs.length; j += 1) {
        if (navs[j].getAttribute('data-nav') === view) navs[j].setAttribute('aria-current', 'page');
        else navs[j].removeAttribute('aria-current');
      }
      document.title = (TITLES[path] || 'ZBOND') + ' — zbond prototype';
    } else {
      publicTop.hidden = false;
      var screen = path === '/create' ? 'create' : path === '/recovery' ? 'recovery' : path === '/approval' ? 'approval' : 'landing';
      if (screen === 'approval') publicTop.hidden = true;   // the approval sheet covers the whole page
      show(document.querySelector('[data-screen="' + screen + '"]'));
      document.title = (screen === 'landing' ? 'zbond — private deals on Zcash' : screen[0].toUpperCase() + screen.slice(1) + ' — zbond prototype');
    }

    if (focus) {
      window.scrollTo(0, 0);
      var visible = document.querySelector('[data-screen]:not([hidden])');
      var heading = visible ? visible.querySelector('h1') : null;
      if (heading) heading.focus({ preventScroll: true });
      else if (main) main.focus({ preventScroll: true });
    }
  }

  // recovery key: continue only after the checkbox
  var saved = document.getElementById('saved');
  var savedGo = document.getElementById('saved-go');
  if (saved && savedGo) {
    var syncSaved = function () {
      savedGo.setAttribute('aria-disabled', saved.checked ? 'false' : 'true');
      savedGo.classList.toggle('btn-primary', saved.checked);
      savedGo.classList.toggle('btn', !saved.checked);
      savedGo.classList.add('btn');
      if (saved.checked) savedGo.classList.add('btn-primary');
    };
    saved.addEventListener('change', syncSaved);
    savedGo.addEventListener('click', function (e) {
      if (!saved.checked) { e.preventDefault(); saved.focus(); }
    });
    syncSaved();
  }

  // copy key: textContent only, no clipboard API needed for the prototype
  var copyKey = document.getElementById('copy-key');
  if (copyKey) {
    copyKey.addEventListener('click', function () {
      copyKey.textContent = 'Copied (prototype)';
      setTimeout(function () { copyKey.textContent = 'Copy key'; }, 2000);
    });
  }

  // create account: local checks only, then the recovery step
  var createForm = document.getElementById('create-form');
  if (createForm) {
    createForm.addEventListener('submit', function (e) {
      e.preventDefault();
      var pw = document.getElementById('pw');
      var pw2 = document.getElementById('pw2');
      if (!pw.value || pw.value.length < 10) { pw.focus(); pw.setCustomValidity('Use at least 10 characters.'); pw.reportValidity(); return; }
      if (pw.value !== pw2.value) { pw2.focus(); pw2.setCustomValidity('The two passwords are different.'); pw2.reportValidity(); return; }
      window.location.hash = '#/recovery';
    });
  }

  // find people: filter the sample rows; an empty result says so
  var findQ = document.getElementById('find-q');
  if (findQ) {
    findQ.addEventListener('input', function () {
      var q = findQ.value.trim().toLowerCase().replace(/^@/, '');
      var rows = document.querySelectorAll('[data-view="find"] .list-row');
      var shown = 0;
      for (var i = 0; i < rows.length; i += 1) {
        var hit = !q || rows[i].textContent.toLowerCase().indexOf(q) >= 0;
        rows[i].hidden = !hit;
        if (hit) shown += 1;
      }
      var note = document.getElementById('find-empty');
      if (note) note.hidden = shown > 0;
    });
  }

  // skip link: focus the visible heading, do not change the route
  var skip = document.querySelector('.skip');
  if (skip) {
    skip.addEventListener('click', function (e) {
      e.preventDefault();
      var visible = document.querySelector('[data-screen]:not([hidden])');
      var heading = visible ? visible.querySelector('h1') : null;
      if (heading) heading.focus();
    });
  }

  render(false);
  window.addEventListener('hashchange', function () { render(true); });
})();
