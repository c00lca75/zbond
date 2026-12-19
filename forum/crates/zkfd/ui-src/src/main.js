// Entry: mounts the precompiled app (runtime-only Vue; no template compiler, no string-to-code evaluation) and starts.
import { createApp } from 'vue';
import App from './App.vue';
import { start } from './store.js';
import './style.css';

createApp(App).mount('#root');
start();
