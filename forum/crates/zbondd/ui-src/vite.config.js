// Build of the zbondd UI (FE-1 §8c). Output: ../ui/{index.html,app.js,style.css} with stable names (embedded by
// include_bytes! and pinned in ui.lock). Strict CSP stays as is: script-src 'self', no unsafe-eval / unsafe-inline,
// require-trusted-types-for 'script'. Therefore:
//  - runtime-only Vue (templates precompiled by the SFC compiler; no template compiler, no new Function in the page);
//  - static hoisting OFF: the compiler never stringifies static subtrees, so the runtime never reaches
//    insertStaticContent (which assigns innerHTML and would be a Trusted Types violation);
//  - no Options API, no devtools hooks, no hydration-mismatch details.
//  - Vue's own pass-through Trusted Types policy ("vue": createHTML = identity) is removed at build time (exact match
//    on the pinned runtime-dom source), so any innerHTML assignment would be a Trusted Types violation (fail-closed)
//    instead of being silently allowed by a policy the page does not need.
// The guard plugin fails the build if a compiled component would still use a static vnode, v-html/innerHTML, inline
// styles, or if the template compiler is bundled.
import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
import { fileURLToPath } from 'node:url';

const here = (p) => fileURLToPath(new URL(p, import.meta.url));

// ZBOND_TARGET=web: the web version (D-88, docs/architecture/55-web-only-client.md). Same sources, two modules swapped
// (api.js → api-web.js: the daemon is zbondd in a SharedWorker; Onboarding.vue → OnboardingWeb.vue), a meta CSP (no HTTP
// headers on IPFS), output to forum/web/dist/. Everything else — every view, dialog and rule — is the same code.
const WEB = (process.env.ZBOND_TARGET || process.env.ZKF_TARGET) === 'web';
const WEB_SWAP = { 'src/api.js': 'src/api-web.js', 'src/views/Onboarding.vue': 'src/views/OnboardingWeb.vue' };
const WEB_CSP = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; worker-src 'self'; frame-src 'self'; " +
  "base-uri 'none'; form-action 'none'; require-trusted-types-for 'script'; trusted-types zbondd-worker";

function web_variant() {
  return {
    name: 'zbondd-web-variant',
    enforce: 'pre',
    async resolveId(source, importer, opts) {
      if (!WEB || !importer) return null;
      const r = await this.resolve(source, importer, { ...opts, skipSelf: true });
      if (!r) return null;
      for (const [from, to] of Object.entries(WEB_SWAP)) if (r.id === here(from)) return here(to);
      return null;
    },
    transformIndexHtml(html) {
      if (!WEB) return html;
      if (html.split('<meta charset="utf-8">').length !== 2) throw new Error('index.html: charset meta not found once');
      return html.replace('<meta charset="utf-8">', `<meta charset="utf-8">\n<meta http-equiv="Content-Security-Policy" content="${WEB_CSP}">\n<link rel="icon" type="image/png" href="icon-64.png">\n<link rel="apple-touch-icon" href="icon-192.png">`).replace('<title>ZBOND</title>', '<title>ZBOND</title>');
    },
  };
}

const TT_FROM = 'const tt = typeof window !== "undefined" && window.trustedTypes;';
const TT_TO = 'const tt = false; /* zbondd FE-1 §8c: no pass-through Trusted Types policy */';

function csp_guard() {
  const FORBIDDEN_IN_COMPILED = ['createStaticVNode', 'innerHTML', 'normalizeStyle', 'vShow'];
  return {
    name: 'zbondd-csp-guard',
    enforce: 'post',
    transform(code, id) {
      if (/\/node_modules\/@vue\/runtime-dom\/dist\/runtime-dom\.esm-bundler\.js$/.test(id)) {
        if (code.split(TT_FROM).length !== 2) this.error('runtime-dom: Trusted Types policy code not found exactly once — re-check after a Vue update');
        return { code: code.replace(TT_FROM, TT_TO), map: null };
      }
      if (/\/node_modules\/@vue\/compiler-/.test(id)) this.error('the Vue template compiler must not be bundled: ' + id);
      if (!/\.vue($|\?)/.test(id) || id.includes('node_modules')) return null;
      for (const f of FORBIDDEN_IN_COMPILED) {
        if (code.includes(f)) this.error(`${id}: compiled component contains \`${f}\` (static vnode / HTML sink / inline style)`);
      }
      return null;
    },
    generateBundle(_, bundle) {
      const names = Object.keys(bundle).sort().join(',');
      if (names !== 'app.js,index.html,style.css') this.error('unexpected build outputs: ' + names);
    },
  };
}

export default defineConfig({
  root: here('.'),
  base: WEB ? './' : '/',
  publicDir: false,
  plugins: [web_variant(), vue({ template: { compilerOptions: { hoistStatic: false, comments: false, whitespace: 'condense' } } }), csp_guard()],
  resolve: { alias: { vue: here('node_modules/vue/dist/vue.runtime.esm-bundler.js') } },
  define: {
    __VUE_OPTIONS_API__: 'false',
    __VUE_PROD_DEVTOOLS__: 'false',
    __VUE_PROD_HYDRATION_MISMATCH_DETAILS__: 'false',
  },
  build: {
    outDir: WEB ? here('../../../web/dist') : here('../ui'),
    emptyOutDir: false,
    assetsDir: '',
    target: 'es2022',
    minify: false,          // the shipped bundle stays readable for review; it is hashed in ui.lock
    cssMinify: false,
    sourcemap: false,
    cssCodeSplit: false,
    modulePreload: { polyfill: false },
    reportCompressedSize: false,
    rollupOptions: {
      output: {
        entryFileNames: 'app.js',
        chunkFileNames: 'app-[name].js',
        assetFileNames: 'style.css',
        codeSplitting: false,
      },
    },
  },
});
