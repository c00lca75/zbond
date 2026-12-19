import { reactive } from 'vue';
/** Members table filter and sort, kept while navigating (as before). */
export const memberUi = reactive({ filter: '', sort: { key: 'registered', dir: 1 } });
