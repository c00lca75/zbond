// ../../../../../zbond-full/forum/crates/zbondd/ui-src/node_modules/@vue/shared/dist/shared.esm-bundler.js
/**
* @vue/shared v3.5.47
* (c) 2018-present Yuxi (Evan) You and Vue contributors
* @license MIT
**/
// @__NO_SIDE_EFFECTS__
function makeMap(str) {
	const map = /* @__PURE__ */ Object.create(null);
	for (const key of str.split(",")) map[key] = 1;
	return (val) => val in map;
}
var EMPTY_OBJ = {};
var EMPTY_ARR = [];
var NOOP = () => {};
var NO = () => false;
var isOn = (key) => key.charCodeAt(0) === 111 && key.charCodeAt(1) === 110 && (key.charCodeAt(2) > 122 || key.charCodeAt(2) < 97);
var isModelListener = (key) => key.startsWith("onUpdate:");
var extend = Object.assign;
var remove = (arr, el) => {
	const i = arr.indexOf(el);
	if (i > -1) arr.splice(i, 1);
};
var hasOwnProperty$1 = Object.prototype.hasOwnProperty;
var hasOwn = (val, key) => hasOwnProperty$1.call(val, key);
var isArray = Array.isArray;
var isMap = (val) => toTypeString(val) === "[object Map]";
var isSet = (val) => toTypeString(val) === "[object Set]";
var isDate = (val) => toTypeString(val) === "[object Date]";
var isFunction = (val) => typeof val === "function";
var isString = (val) => typeof val === "string";
var isSymbol = (val) => typeof val === "symbol";
var isObject = (val) => val !== null && typeof val === "object";
var isPromise = (val) => {
	return (isObject(val) || isFunction(val)) && isFunction(val.then) && isFunction(val.catch);
};
var objectToString = Object.prototype.toString;
var toTypeString = (value) => objectToString.call(value);
var toRawType = (value) => {
	return toTypeString(value).slice(8, -1);
};
var isPlainObject = (val) => toTypeString(val) === "[object Object]";
var isIntegerKey = (key) => isString(key) && key !== "NaN" && key[0] !== "-" && "" + parseInt(key, 10) === key;
var isReservedProp = /* @__PURE__ */ makeMap(",key,ref,ref_for,ref_key,onVnodeBeforeMount,onVnodeMounted,onVnodeBeforeUpdate,onVnodeUpdated,onVnodeBeforeUnmount,onVnodeUnmounted");
var STRING_CACHE_MAX_SIZE = 1e4;
var cacheStringFunction = (fn) => {
	let cache = /* @__PURE__ */ Object.create(null);
	let size = 0;
	return ((str) => {
		const hit = cache[str];
		if (hit !== void 0) return hit;
		if (++size > STRING_CACHE_MAX_SIZE) {
			cache = /* @__PURE__ */ Object.create(null);
			size = 1;
		}
		return cache[str] = fn(str);
	});
};
var camelizeRE = /-\w/g;
var camelize = /* @__PURE__ */ cacheStringFunction((str) => {
	return str.replace(camelizeRE, (c) => c.slice(1).toUpperCase());
});
var hyphenateRE = /\B([A-Z])/g;
var hyphenate = /* @__PURE__ */ cacheStringFunction((str) => str.replace(hyphenateRE, "-$1").toLowerCase());
var capitalize = /* @__PURE__ */ cacheStringFunction((str) => {
	return str.charAt(0).toUpperCase() + str.slice(1);
});
var toHandlerKey = /* @__PURE__ */ cacheStringFunction((str) => {
	return str ? `on${capitalize(str)}` : ``;
});
var hasChanged = (value, oldValue) => !Object.is(value, oldValue);
var invokeArrayFns = (fns, ...arg) => {
	for (let i = 0; i < fns.length; i++) fns[i](...arg);
};
var def = (obj, key, value, writable = false) => {
	Object.defineProperty(obj, key, {
		configurable: true,
		enumerable: false,
		writable,
		value
	});
};
var looseToNumber = (val) => {
	const n = parseFloat(val);
	return isNaN(n) ? val : n;
};
var _globalThis;
var getGlobalThis = () => {
	return _globalThis || (_globalThis = typeof globalThis !== "undefined" ? globalThis : typeof self !== "undefined" ? self : typeof window !== "undefined" ? window : typeof global !== "undefined" ? global : {});
};
function normalizeStyle(value) {
	if (isArray(value)) {
		const res = {};
		for (let i = 0; i < value.length; i++) {
			const item = value[i];
			const normalized = isString(item) ? parseStringStyle(item) : normalizeStyle(item);
			if (normalized) for (const key in normalized) res[key] = normalized[key];
		}
		return res;
	} else if (isString(value) || isObject(value)) return value;
}
var listDelimiterRE = /;(?![^(]*\))/g;
var propertyDelimiterRE = /:([^]+)/;
var styleCommentRE = /"(?:[^"\\]|\\[^])*"|'(?:[^'\\]|\\[^])*'|\\[^]|\/\*[^]*?\*\//g;
function parseStringStyle(cssText) {
	const ret = {};
	cssText.replace(styleCommentRE, (match) => match.startsWith("/*") ? "" : match).split(listDelimiterRE).forEach((item) => {
		if (item) {
			const tmp = item.split(propertyDelimiterRE);
			tmp.length > 1 && (ret[tmp[0].trim()] = tmp[1].trim());
		}
	});
	return ret;
}
function normalizeClass(value) {
	let res = "";
	if (isString(value)) res = value;
	else if (isArray(value)) for (let i = 0; i < value.length; i++) {
		const normalized = normalizeClass(value[i]);
		if (normalized) res += normalized + " ";
	}
	else if (isObject(value)) {
		for (const name in value) if (value[name]) res += name + " ";
	}
	return res.trim();
}
var specialBooleanAttrs = `itemscope,allowfullscreen,disablepictureinpicture,disableremoteplayback,formnovalidate,ismap,nomodule,novalidate,playsinline,readonly`;
var isSpecialBooleanAttr = /* @__PURE__ */ makeMap(specialBooleanAttrs);
specialBooleanAttrs + "";
function includeBooleanAttr(value) {
	return !!value || value === "";
}
function looseCompareArrays(a, b, seen) {
	if (a.length !== b.length) return false;
	let equal = true;
	for (let i = 0; equal && i < a.length; i++) equal = looseEqual(a[i], b[i], seen);
	return equal;
}
function looseCompareCollections(a, b, seen) {
	if (a.size !== b.size) return false;
	const candidates = Array.from(b);
	const matched = new Uint8Array(candidates.length);
	for (const item of a) {
		let index = -1;
		for (let i = 0; i < candidates.length; i++) if (!matched[i] && looseEqual(item, candidates[i], seen)) {
			index = i;
			break;
		}
		if (index < 0) return false;
		matched[index] = 1;
	}
	return true;
}
function looseCompareObjects(a, b, seen) {
	let aValidType = isMap(a);
	let bValidType = isMap(b);
	if (aValidType || bValidType) return aValidType && bValidType ? looseCompareCollections(a, b, seen) : false;
	aValidType = isSet(a);
	bValidType = isSet(b);
	if (aValidType || bValidType) return aValidType && bValidType ? looseCompareCollections(a, b, seen) : false;
	if (Object.keys(a).length !== Object.keys(b).length) return false;
	for (const key in a) {
		const aHasKey = hasOwn(a, key);
		const bHasKey = hasOwn(b, key);
		if (aHasKey && !bHasKey || !aHasKey && bHasKey || !looseEqual(a[key], b[key], seen)) return false;
	}
	return toComparableString(a) === toComparableString(b);
}
function looseCompareNested(a, b, seen, compare) {
	if (!seen) seen = [/* @__PURE__ */ new Map(), /* @__PURE__ */ new Map()];
	const [seenA, seenB] = seen;
	if (seenA.has(a) || seenB.has(b)) return seenA.get(a) === b && seenB.get(b) === a;
	seenA.set(a, b);
	seenB.set(b, a);
	const equal = compare(a, b, seen);
	seenA.delete(a);
	seenB.delete(b);
	return equal;
}
function looseEqual(a, b, seen) {
	if (a === b) return true;
	let aValidType = isDate(a);
	let bValidType = isDate(b);
	if (aValidType || bValidType) return aValidType && bValidType ? a.getTime() === b.getTime() : false;
	aValidType = isSymbol(a);
	bValidType = isSymbol(b);
	if (aValidType || bValidType) return a === b;
	aValidType = isArray(a);
	bValidType = isArray(b);
	if (aValidType || bValidType) return aValidType && bValidType ? looseCompareNested(a, b, seen, looseCompareArrays) : false;
	aValidType = isObject(a);
	bValidType = isObject(b);
	if (aValidType || bValidType) {
		if (!aValidType || !bValidType) return false;
		return looseCompareNested(a, b, seen, looseCompareObjects);
	}
	return String(a) === String(b);
}
function toComparableString(value) {
	return Object.getPrototypeOf(value) === null && value[Symbol.toPrimitive] == null && typeof value.toString !== "function" && typeof value.valueOf !== "function" ? toTypeString(value) : String(value);
}
var isRef$1 = (val) => {
	return !!(val && val["__v_isRef"] === true);
};
var toDisplayString = (val) => {
	return isString(val) ? val : val == null ? "" : isArray(val) || isObject(val) && (val.toString === objectToString || !isFunction(val.toString)) ? isRef$1(val) ? toDisplayString(val.value) : JSON.stringify(val, replacer, 2) : String(val);
};
var replacer = (_key, val) => {
	if (isRef$1(val)) return replacer(_key, val.value);
	else if (isMap(val)) return { [`Map(${val.size})`]: [...val.entries()].reduce((entries, [key, val2], i) => {
		entries[stringifySymbol(key, i) + " =>"] = val2;
		return entries;
	}, {}) };
	else if (isSet(val)) return { [`Set(${val.size})`]: [...val.values()].map((v) => stringifySymbol(v)) };
	else if (isSymbol(val)) return stringifySymbol(val);
	else if (isObject(val) && !isArray(val) && !isPlainObject(val)) return String(val);
	return val;
};
var stringifySymbol = (v, i = "") => {
	var _a;
	return isSymbol(v) ? `Symbol(${(_a = v.description) != null ? _a : i})` : v;
};
// ../../../../../zbond-full/forum/crates/zbondd/ui-src/node_modules/@vue/reactivity/dist/reactivity.esm-bundler.js
/**
* @vue/reactivity v3.5.47
* (c) 2018-present Yuxi (Evan) You and Vue contributors
* @license MIT
**/
var activeEffectScope;
var EffectScope = class {
	constructor(detached = false) {
		this.detached = detached;
		/**
		* @internal
		*/
		this._active = true;
		/**
		* @internal track `on` calls, allow `on` call multiple times
		*/
		this._on = 0;
		/**
		* @internal
		*/
		this.effects = [];
		/**
		* @internal
		*/
		this.cleanups = [];
		this._isPaused = false;
		this._warnOnRun = true;
		this.__v_skip = true;
		if (!detached && activeEffectScope) {
			if (activeEffectScope.active) {
				this.parent = activeEffectScope;
				this.index = (activeEffectScope.scopes || (activeEffectScope.scopes = [])).push(this) - 1;
			} else {
				this._active = false;
				this._warnOnRun = false;
			}
		}
	}
	get active() {
		return this._active;
	}
	pause() {
		if (this._active) {
			this._isPaused = true;
			let i, l;
			if (this.scopes) {
				const scopes = this.scopes.slice();
				for (i = 0, l = scopes.length; i < l; i++) scopes[i].pause();
			}
			for (i = 0, l = this.effects.length; i < l; i++) this.effects[i].pause();
		}
	}
	/**
	* Resumes the effect scope, including all child scopes and effects.
	*/
	resume() {
		if (this._active) {
			if (this._isPaused) {
				this._isPaused = false;
				let i, l;
				if (this.scopes) {
					const scopes = this.scopes.slice();
					for (i = 0, l = scopes.length; i < l; i++) scopes[i].resume();
				}
				const effects = this.effects.slice();
				for (i = 0, l = effects.length; i < l; i++) effects[i].resume();
			}
		}
	}
	run(fn) {
		if (this._active) {
			const currentEffectScope = activeEffectScope;
			try {
				activeEffectScope = this;
				return fn();
			} finally {
				activeEffectScope = currentEffectScope;
			}
		}
	}
	/**
	* This should only be called on non-detached scopes
	* @internal
	*/
	on() {
		if (++this._on === 1) {
			this.prevScope = activeEffectScope;
			activeEffectScope = this;
		}
	}
	/**
	* This should only be called on non-detached scopes
	* @internal
	*/
	off() {
		if (this._on > 0 && --this._on === 0) {
			if (activeEffectScope === this) activeEffectScope = this.prevScope;
			else {
				let current = activeEffectScope;
				while (current) {
					if (current.prevScope === this) {
						current.prevScope = this.prevScope;
						break;
					}
					current = current.prevScope;
				}
			}
			this.prevScope = void 0;
		}
	}
	stop(fromParent) {
		if (this._active) {
			this._active = false;
			let i, l;
			for (i = 0, l = this.effects.length; i < l; i++) this.effects[i].stop();
			this.effects.length = 0;
			for (i = 0, l = this.cleanups.length; i < l; i++) this.cleanups[i]();
			this.cleanups.length = 0;
			if (this.scopes) {
				const scopes = this.scopes.slice();
				for (i = 0, l = scopes.length; i < l; i++) scopes[i].stop(true);
				this.scopes.length = 0;
			}
			if (!this.detached && this.parent && !fromParent) {
				const last = this.parent.scopes.pop();
				if (last && last !== this) {
					this.parent.scopes[this.index] = last;
					last.index = this.index;
				}
			}
			this.parent = void 0;
		}
	}
};
function getCurrentScope() {
	return activeEffectScope;
}
function onScopeDispose(fn, failSilently = false) {
	if (activeEffectScope) {
		if (activeEffectScope.active) activeEffectScope.cleanups.push(fn);
		else fn();
	}
}
var activeSub;
var pausedQueueEffects = /* @__PURE__ */ new WeakSet();
var ReactiveEffect = class {
	constructor(fn) {
		this.fn = fn;
		/**
		* @internal
		*/
		this.deps = void 0;
		/**
		* @internal
		*/
		this.depsTail = void 0;
		/**
		* @internal
		*/
		this.flags = 5;
		/**
		* @internal
		*/
		this.next = void 0;
		/**
		* @internal
		*/
		this.cleanup = void 0;
		this.scheduler = void 0;
		if (activeEffectScope) {
			if (activeEffectScope.active) activeEffectScope.effects.push(this);
			else this.flags &= -2;
		}
	}
	pause() {
		this.flags |= 64;
	}
	resume() {
		if (this.flags & 64) {
			this.flags &= -65;
			if (pausedQueueEffects.has(this)) {
				pausedQueueEffects.delete(this);
				this.trigger();
			}
		}
	}
	/**
	* @internal
	*/
	notify() {
		if (this.flags & 2 && !(this.flags & 32)) return;
		if (!(this.flags & 8)) batch(this);
	}
	run() {
		if (!(this.flags & 1)) return this.fn();
		this.flags |= 2;
		cleanupEffect(this);
		prepareDeps(this);
		const prevEffect = activeSub;
		const prevShouldTrack = shouldTrack;
		activeSub = this;
		shouldTrack = true;
		try {
			return this.fn();
		} finally {
			cleanupDeps(this);
			activeSub = prevEffect;
			shouldTrack = prevShouldTrack;
			this.flags &= -3;
		}
	}
	stop() {
		if (this.flags & 1) {
			for (let link = this.deps; link; link = link.nextDep) removeSub(link);
			this.deps = this.depsTail = void 0;
			cleanupEffect(this);
			this.onStop && this.onStop();
			this.flags &= -2;
		}
	}
	trigger() {
		if (this.flags & 64) pausedQueueEffects.add(this);
		else if (this.scheduler) this.scheduler();
		else this.runIfDirty();
	}
	/**
	* @internal
	*/
	runIfDirty() {
		if (isDirty(this)) this.run();
	}
	get dirty() {
		return isDirty(this);
	}
};
var batchDepth = 0;
var batchedSub;
var batchedComputed;
function batch(sub, isComputed = false) {
	sub.flags |= 8;
	if (isComputed) {
		sub.next = batchedComputed;
		batchedComputed = sub;
		return;
	}
	sub.next = batchedSub;
	batchedSub = sub;
}
function startBatch() {
	batchDepth++;
}
function endBatch() {
	if (--batchDepth > 0) return;
	if (batchedComputed) {
		let e = batchedComputed;
		batchedComputed = void 0;
		while (e) {
			const next = e.next;
			e.next = void 0;
			e.flags &= -9;
			e = next;
		}
	}
	let error;
	while (batchedSub) {
		let e = batchedSub;
		batchedSub = void 0;
		while (e) {
			const next = e.next;
			e.next = void 0;
			e.flags &= -9;
			if (e.flags & 1) try {
				e.trigger();
			} catch (err) {
				if (!error) error = err;
			}
			e = next;
		}
	}
	if (error) throw error;
}
function prepareDeps(sub) {
	for (let link = sub.deps; link; link = link.nextDep) {
		link.version = -1;
		link.prevActiveLink = link.dep.activeLink;
		link.dep.activeLink = link;
	}
}
function cleanupDeps(sub) {
	let head;
	let tail = sub.depsTail;
	let link = tail;
	while (link) {
		const prev = link.prevDep;
		if (link.version === -1) {
			if (link === tail) tail = prev;
			removeSub(link);
			removeDep(link);
		} else head = link;
		link.dep.activeLink = link.prevActiveLink;
		link.prevActiveLink = void 0;
		link = prev;
	}
	sub.deps = head;
	sub.depsTail = tail;
}
function isDirty(sub) {
	for (let link = sub.deps; link; link = link.nextDep) if (link.dep.version !== link.version || link.dep.computed && (refreshComputed(link.dep.computed) || link.dep.version !== link.version)) return true;
	if (sub._dirty) return true;
	return false;
}
function refreshComputed(computed) {
	if (computed.flags & 4 && !(computed.flags & 16)) return;
	computed.flags &= -17;
	if (computed.globalVersion === globalVersion) return;
	computed.globalVersion = globalVersion;
	if (!computed.isSSR && computed.flags & 128 && (!computed.deps && !computed._dirty || !isDirty(computed))) return;
	computed.flags |= 2;
	const dep = computed.dep;
	const prevSub = activeSub;
	const prevShouldTrack = shouldTrack;
	activeSub = computed;
	shouldTrack = true;
	try {
		prepareDeps(computed);
		const value = computed.fn(computed._value);
		if (dep.version === 0 || hasChanged(value, computed._value)) {
			computed.flags |= 128;
			computed._value = value;
			dep.version++;
		}
	} catch (err) {
		dep.version++;
		throw err;
	} finally {
		activeSub = prevSub;
		shouldTrack = prevShouldTrack;
		cleanupDeps(computed);
		computed.flags &= -3;
	}
}
function removeSub(link, soft = false) {
	const { dep, prevSub, nextSub } = link;
	if (prevSub) {
		prevSub.nextSub = nextSub;
		link.prevSub = void 0;
	}
	if (nextSub) {
		nextSub.prevSub = prevSub;
		link.nextSub = void 0;
	}
	if (dep.subs === link) {
		dep.subs = prevSub;
		if (!prevSub && dep.computed) {
			dep.computed.flags &= -5;
			for (let l = dep.computed.deps; l; l = l.nextDep) removeSub(l, true);
		}
	}
	if (!soft && !--dep.sc && dep.map) dep.map.delete(dep.key);
}
function removeDep(link) {
	const { prevDep, nextDep } = link;
	if (prevDep) {
		prevDep.nextDep = nextDep;
		link.prevDep = void 0;
	}
	if (nextDep) {
		nextDep.prevDep = prevDep;
		link.nextDep = void 0;
	}
}
var shouldTrack = true;
var trackStack = [];
function pauseTracking() {
	trackStack.push(shouldTrack);
	shouldTrack = false;
}
function resetTracking() {
	const last = trackStack.pop();
	shouldTrack = last === void 0 ? true : last;
}
function cleanupEffect(e) {
	const { cleanup } = e;
	e.cleanup = void 0;
	if (cleanup) {
		const prevSub = activeSub;
		activeSub = void 0;
		try {
			cleanup();
		} finally {
			activeSub = prevSub;
		}
	}
}
var globalVersion = 0;
var Link = class {
	constructor(sub, dep) {
		this.sub = sub;
		this.dep = dep;
		this.version = dep.version;
		this.nextDep = this.prevDep = this.nextSub = this.prevSub = this.prevActiveLink = void 0;
	}
};
var Dep = class {
	constructor(computed) {
		this.computed = computed;
		this.version = 0;
		/**
		* Link between this dep and the current active effect
		*/
		this.activeLink = void 0;
		/**
		* Doubly linked list representing the subscribing effects (tail)
		*/
		this.subs = void 0;
		/**
		* For object property deps cleanup
		*/
		this.map = void 0;
		this.key = void 0;
		/**
		* Subscriber counter
		*/
		this.sc = 0;
		/**
		* @internal
		*/
		this.__v_skip = true;
	}
	track(debugInfo) {
		if (!activeSub || !shouldTrack || activeSub === this.computed) return;
		let link = this.activeLink;
		if (link === void 0 || link.sub !== activeSub) {
			link = this.activeLink = new Link(activeSub, this);
			if (!activeSub.deps) activeSub.deps = activeSub.depsTail = link;
			else {
				link.prevDep = activeSub.depsTail;
				activeSub.depsTail.nextDep = link;
				activeSub.depsTail = link;
			}
			addSub(link);
		} else if (link.version === -1) {
			link.version = this.version;
			if (link.nextDep) {
				const next = link.nextDep;
				next.prevDep = link.prevDep;
				if (link.prevDep) link.prevDep.nextDep = next;
				link.prevDep = activeSub.depsTail;
				link.nextDep = void 0;
				activeSub.depsTail.nextDep = link;
				activeSub.depsTail = link;
				if (activeSub.deps === link) activeSub.deps = next;
			}
		}
		return link;
	}
	trigger(debugInfo) {
		this.version++;
		globalVersion++;
		this.notify(debugInfo);
	}
	notify(debugInfo) {
		startBatch();
		try {
			for (let link = this.subs; link; link = link.prevSub) if (link.sub.notify()) link.sub.dep.notify();
		} finally {
			endBatch();
		}
	}
};
function addSub(link) {
	link.dep.sc++;
	if (link.sub.flags & 4) {
		const computed = link.dep.computed;
		if (computed && !link.dep.subs) {
			computed.flags |= 20;
			for (let l = computed.deps; l; l = l.nextDep) addSub(l);
		}
		const currentTail = link.dep.subs;
		if (currentTail !== link) {
			link.prevSub = currentTail;
			if (currentTail) currentTail.nextSub = link;
		}
		link.dep.subs = link;
	}
}
var targetMap = /* @__PURE__ */ new WeakMap();
var ITERATE_KEY = /* @__PURE__ */ Symbol("");
var MAP_KEY_ITERATE_KEY = /* @__PURE__ */ Symbol("");
var ARRAY_ITERATE_KEY = /* @__PURE__ */ Symbol("");
function track(target, type, key) {
	if (shouldTrack && activeSub) {
		let depsMap = targetMap.get(target);
		if (!depsMap) targetMap.set(target, depsMap = /* @__PURE__ */ new Map());
		let dep = depsMap.get(key);
		if (!dep) {
			depsMap.set(key, dep = new Dep());
			dep.map = depsMap;
			dep.key = key;
		}
		dep.track();
	}
}
function trigger(target, type, key, newValue, oldValue, oldTarget) {
	const depsMap = targetMap.get(target);
	if (!depsMap) {
		globalVersion++;
		return;
	}
	const run = (dep) => {
		if (dep) dep.trigger();
	};
	startBatch();
	if (type === "clear") depsMap.forEach(run);
	else {
		const targetIsArray = isArray(target);
		const isArrayIndex = targetIsArray && isIntegerKey(key);
		if (targetIsArray && key === "length") {
			const newLength = Number(newValue);
			depsMap.forEach((dep, key2) => {
				if (key2 === "length" || key2 === ARRAY_ITERATE_KEY || !isSymbol(key2) && key2 >= newLength) run(dep);
			});
		} else {
			if (key !== void 0 || depsMap.has(void 0)) run(depsMap.get(key));
			if (isArrayIndex) run(depsMap.get(ARRAY_ITERATE_KEY));
			switch (type) {
				case "add":
					if (!targetIsArray) {
						run(depsMap.get(ITERATE_KEY));
						if (isMap(target)) run(depsMap.get(MAP_KEY_ITERATE_KEY));
					} else if (isArrayIndex) run(depsMap.get("length"));
					break;
				case "delete":
					if (!targetIsArray) {
						run(depsMap.get(ITERATE_KEY));
						if (isMap(target)) run(depsMap.get(MAP_KEY_ITERATE_KEY));
					}
					break;
				case "set": if (isMap(target)) run(depsMap.get(ITERATE_KEY));
			}
		}
	}
	endBatch();
}
function reactiveReadArray(array) {
	const raw = /* @__PURE__ */ toRaw(array);
	if (raw === array) return raw;
	track(raw, "iterate", ARRAY_ITERATE_KEY);
	if (/* @__PURE__ */ isShallow(array)) return raw;
	if (!/* @__PURE__ */ isReadonly(array)) return raw.map(toReactive);
	return /* @__PURE__ */ isReactive(array) ? raw.map((item) => toReadonly(toReactive(item))) : raw.map(toReadonly);
}
function shallowReadArray(arr) {
	track(arr = /* @__PURE__ */ toRaw(arr), "iterate", ARRAY_ITERATE_KEY);
	return arr;
}
var toReadonlyReactive = (item) => toReadonly(toReactive(item));
function getWrapper(target) {
	if (/* @__PURE__ */ isReadonly(target)) return /* @__PURE__ */ isReactive(target) ? toReadonlyReactive : toReadonly;
	return toReactive;
}
var arrayInstrumentations = {
	__proto__: null,
	[Symbol.iterator]() {
		return iterator(this, Symbol.iterator, getWrapper(this));
	},
	concat(...args) {
		return reactiveReadArray(this).concat(...args.map((x) => isArray(x) ? reactiveReadArray(x) : x));
	},
	entries() {
		const wrap = getWrapper(this);
		return iterator(this, "entries", (value) => {
			value[1] = wrap(value[1]);
			return value;
		});
	},
	every(fn, thisArg) {
		return apply(this, "every", fn, thisArg, void 0, arguments);
	},
	filter(fn, thisArg) {
		return apply(this, "filter", fn, thisArg, (v) => v.map(getWrapper(this)), arguments);
	},
	find(fn, thisArg) {
		return apply(this, "find", fn, thisArg, (item) => getWrapper(this)(item), arguments);
	},
	findIndex(fn, thisArg) {
		return apply(this, "findIndex", fn, thisArg, void 0, arguments);
	},
	findLast(fn, thisArg) {
		return apply(this, "findLast", fn, thisArg, (item) => getWrapper(this)(item), arguments);
	},
	findLastIndex(fn, thisArg) {
		return apply(this, "findLastIndex", fn, thisArg, void 0, arguments);
	},
	forEach(fn, thisArg) {
		return apply(this, "forEach", fn, thisArg, void 0, arguments);
	},
	includes(...args) {
		return searchProxy(this, "includes", args);
	},
	indexOf(...args) {
		return searchProxy(this, "indexOf", args);
	},
	join(separator) {
		return reactiveReadArray(this).join(separator);
	},
	lastIndexOf(...args) {
		return searchProxy(this, "lastIndexOf", args);
	},
	map(fn, thisArg) {
		return apply(this, "map", fn, thisArg, void 0, arguments);
	},
	pop() {
		return noTracking(this, "pop");
	},
	push(...args) {
		return noTracking(this, "push", args);
	},
	reduce(fn, ...args) {
		return reduce(this, "reduce", fn, args);
	},
	reduceRight(fn, ...args) {
		return reduce(this, "reduceRight", fn, args);
	},
	shift() {
		return noTracking(this, "shift");
	},
	some(fn, thisArg) {
		return apply(this, "some", fn, thisArg, void 0, arguments);
	},
	splice(...args) {
		return noTracking(this, "splice", args);
	},
	toReversed() {
		return reactiveReadArray(this).toReversed();
	},
	toSorted(comparer) {
		return reactiveReadArray(this).toSorted(comparer);
	},
	toSpliced(...args) {
		return reactiveReadArray(this).toSpliced(...args);
	},
	unshift(...args) {
		return noTracking(this, "unshift", args);
	},
	values() {
		return iterator(this, "values", getWrapper(this));
	}
};
function iterator(self, method, wrapValue) {
	const arr = shallowReadArray(self);
	const methodFn = arr[method];
	const iter = methodFn.call(arr);
	if (arr !== self && !/* @__PURE__ */ isShallow(self)) {
		if (iter[Symbol.toStringTag] === "Array Iterator") {
			const wrapped = Object.create(Object.getPrototypeOf(iter));
			wrapped.next = () => wrapResult(iter.next(), wrapValue);
			if (methodFn !== arrayProto[method]) Object.defineProperties(wrapped, {
				return: { get() {
					const fn = iter.return;
					return typeof fn === "function" ? fn.bind(iter) : fn;
				} },
				throw: { get() {
					const fn = iter.throw;
					return typeof fn === "function" ? fn.bind(iter) : fn;
				} }
			});
			return wrapped;
		}
		iter._next = iter.next;
		iter.next = () => wrapResult(iter._next(), wrapValue);
	}
	return iter;
}
function wrapResult(result, wrapValue) {
	if (!result.done) result.value = wrapValue(result.value);
	return result;
}
var arrayProto = Array.prototype;
function apply(self, method, fn, thisArg, wrappedRetFn, args) {
	const arr = shallowReadArray(self);
	const needsWrap = arr !== self && !/* @__PURE__ */ isShallow(self);
	const methodFn = arr[method];
	if (methodFn !== arrayProto[method]) {
		const result2 = methodFn.apply(self, args);
		return needsWrap ? toReactive(result2) : result2;
	}
	let wrappedFn = fn;
	if (arr !== self) {
		if (needsWrap) {
			const wrap = getWrapper(self);
			wrappedFn = function(item, index) {
				return fn.call(this, wrap(item), index, self);
			};
		} else if (fn.length > 2) wrappedFn = function(item, index) {
			return fn.call(this, item, index, self);
		};
	}
	const result = methodFn.call(arr, wrappedFn, thisArg);
	return needsWrap && wrappedRetFn ? wrappedRetFn(result) : result;
}
function reduce(self, method, fn, args) {
	const arr = shallowReadArray(self);
	const needsWrap = arr !== self && !/* @__PURE__ */ isShallow(self);
	let wrappedFn = fn;
	let wrapInitialAccumulator = false;
	if (arr !== self) {
		if (needsWrap) {
			const wrap = getWrapper(self);
			wrapInitialAccumulator = args.length === 0;
			wrappedFn = function(acc, item, index) {
				if (wrapInitialAccumulator) {
					wrapInitialAccumulator = false;
					acc = wrap(acc);
				}
				return fn.call(this, acc, wrap(item), index, self);
			};
		} else if (fn.length > 3) wrappedFn = function(acc, item, index) {
			return fn.call(this, acc, item, index, self);
		};
	}
	const result = arr[method](wrappedFn, ...args);
	return wrapInitialAccumulator ? getWrapper(self)(result) : result;
}
function searchProxy(self, method, args) {
	const arr = /* @__PURE__ */ toRaw(self);
	track(arr, "iterate", ARRAY_ITERATE_KEY);
	const res = arr[method](...args);
	if ((res === -1 || res === false) && /* @__PURE__ */ isProxy(args[0])) {
		args[0] = /* @__PURE__ */ toRaw(args[0]);
		return arr[method](...args);
	}
	return res;
}
function noTracking(self, method, args = []) {
	pauseTracking();
	startBatch();
	const res = (/* @__PURE__ */ toRaw(self))[method].apply(self, args);
	endBatch();
	resetTracking();
	return res;
}
var isNonTrackableKeys = /* @__PURE__ */ makeMap(`__proto__,__v_isRef,__isVue`);
var builtInSymbols = /* @__PURE__ */ new Set(/* @__PURE__ */ Object.getOwnPropertyNames(Symbol).filter((key) => key !== "arguments" && key !== "caller").map((key) => Symbol[key]).filter(isSymbol));
function hasOwnProperty(key) {
	if (!isSymbol(key)) key = String(key);
	const obj = /* @__PURE__ */ toRaw(this);
	track(obj, "has", key);
	return obj.hasOwnProperty(key);
}
var BaseReactiveHandler = class {
	constructor(_isReadonly = false, _isShallow = false) {
		this._isReadonly = _isReadonly;
		this._isShallow = _isShallow;
	}
	get(target, key, receiver) {
		if (key === "__v_skip") return target["__v_skip"];
		const isReadonly2 = this._isReadonly, isShallow2 = this._isShallow;
		if (key === "__v_isReactive") return !isReadonly2;
		else if (key === "__v_isReadonly") return isReadonly2;
		else if (key === "__v_isShallow") return isShallow2;
		else if (key === "__v_raw") {
			if (receiver === (isReadonly2 ? isShallow2 ? shallowReadonlyMap : readonlyMap : isShallow2 ? shallowReactiveMap : reactiveMap).get(target) || Object.getPrototypeOf(target) === Object.getPrototypeOf(receiver)) return target;
			return;
		}
		const targetIsArray = isArray(target);
		if (!isReadonly2) {
			let fn;
			if (targetIsArray && (fn = arrayInstrumentations[key])) return fn;
			if (key === "hasOwnProperty") return hasOwnProperty;
		}
		const res = Reflect.get(target, key, /* @__PURE__ */ isRef(target) ? target : receiver);
		if (isSymbol(key) ? builtInSymbols.has(key) : isNonTrackableKeys(key)) return res;
		if (!isReadonly2) track(target, "get", key);
		if (isShallow2) return res;
		if (/* @__PURE__ */ isRef(res)) {
			const value = targetIsArray && isIntegerKey(key) ? res : res.value;
			return isReadonly2 && isObject(value) ? /* @__PURE__ */ readonly(value) : value;
		}
		if (isObject(res)) return isReadonly2 ? /* @__PURE__ */ readonly(res) : /* @__PURE__ */ reactive(res);
		return res;
	}
};
var MutableReactiveHandler = class extends BaseReactiveHandler {
	constructor(isShallow2 = false) {
		super(false, isShallow2);
	}
	set(target, key, value, receiver) {
		let oldValue = target[key];
		const isArrayWithIntegerKey = isArray(target) && isIntegerKey(key);
		if (!this._isShallow) {
			const isOldValueReadonly = /* @__PURE__ */ isReadonly(oldValue);
			if (!/* @__PURE__ */ isShallow(value) && !/* @__PURE__ */ isReadonly(value)) {
				oldValue = /* @__PURE__ */ toRaw(oldValue);
				value = /* @__PURE__ */ toRaw(value);
			}
			if (!isArrayWithIntegerKey && /* @__PURE__ */ isRef(oldValue) && !/* @__PURE__ */ isRef(value)) {
				if (isOldValueReadonly) return true;
				else {
					oldValue.value = value;
					return true;
				}
			}
		}
		const hadKey = isArrayWithIntegerKey ? Number(key) < target.length : hasOwn(target, key);
		const result = Reflect.set(target, key, value, /* @__PURE__ */ isRef(target) ? target : receiver);
		if (target === /* @__PURE__ */ toRaw(receiver) && result) {
			if (!hadKey) trigger(target, "add", key, value);
			else if (hasChanged(value, oldValue)) trigger(target, "set", key, value, oldValue);
		}
		return result;
	}
	deleteProperty(target, key) {
		const hadKey = hasOwn(target, key);
		const oldValue = target[key];
		const result = Reflect.deleteProperty(target, key);
		if (result && hadKey) trigger(target, "delete", key, void 0, oldValue);
		return result;
	}
	has(target, key) {
		const result = Reflect.has(target, key);
		if (!isSymbol(key) || !builtInSymbols.has(key)) track(target, "has", key);
		return result;
	}
	ownKeys(target) {
		track(target, "iterate", isArray(target) ? "length" : ITERATE_KEY);
		return Reflect.ownKeys(target);
	}
};
var ReadonlyReactiveHandler = class extends BaseReactiveHandler {
	constructor(isShallow2 = false) {
		super(true, isShallow2);
	}
	set(target, key) {
		return true;
	}
	deleteProperty(target, key) {
		return true;
	}
};
var mutableHandlers = /* @__PURE__ */ new MutableReactiveHandler();
var readonlyHandlers = /* @__PURE__ */ new ReadonlyReactiveHandler();
var shallowReactiveHandlers = /* @__PURE__ */ new MutableReactiveHandler(true);
var toShallow = (value) => value;
var getProto = (v) => Reflect.getPrototypeOf(v);
function createIterableMethod(method, isReadonly2, isShallow2) {
	return function(...args) {
		const target = this["__v_raw"];
		const rawTarget = /* @__PURE__ */ toRaw(target);
		const targetIsMap = isMap(rawTarget);
		const isPair = method === "entries" || method === Symbol.iterator && targetIsMap;
		const isKeyOnly = method === "keys" && targetIsMap;
		const innerIterator = target[method](...args);
		const wrap = isShallow2 ? toShallow : isReadonly2 ? toReadonly : toReactive;
		!isReadonly2 && track(rawTarget, "iterate", isKeyOnly ? MAP_KEY_ITERATE_KEY : ITERATE_KEY);
		return extend(Object.create(innerIterator), { next() {
			const { value, done } = innerIterator.next();
			return done ? {
				value,
				done
			} : {
				value: isPair ? [wrap(value[0]), wrap(value[1])] : wrap(value),
				done
			};
		} });
	};
}
function createReadonlyMethod(type) {
	return function(...args) {
		return type === "delete" ? false : type === "clear" ? void 0 : this;
	};
}
function createInstrumentations(readonly, shallow) {
	const instrumentations = {
		get(key) {
			const target = this["__v_raw"];
			const rawTarget = /* @__PURE__ */ toRaw(target);
			const rawKey = /* @__PURE__ */ toRaw(key);
			if (!readonly) {
				if (hasChanged(key, rawKey)) track(rawTarget, "get", key);
				track(rawTarget, "get", rawKey);
			}
			const { has } = getProto(rawTarget);
			const wrap = shallow ? toShallow : readonly ? toReadonly : toReactive;
			if (has.call(rawTarget, key)) return wrap(target.get(key));
			else if (has.call(rawTarget, rawKey)) return wrap(target.get(rawKey));
			else if (target !== rawTarget) target.get(key);
		},
		get size() {
			const target = this["__v_raw"];
			!readonly && track(/* @__PURE__ */ toRaw(target), "iterate", ITERATE_KEY);
			return target.size;
		},
		has(key) {
			const target = this["__v_raw"];
			const rawTarget = /* @__PURE__ */ toRaw(target);
			const rawKey = /* @__PURE__ */ toRaw(key);
			if (!readonly) {
				if (hasChanged(key, rawKey)) track(rawTarget, "has", key);
				track(rawTarget, "has", rawKey);
			}
			return key === rawKey ? target.has(key) : target.has(key) || target.has(rawKey);
		},
		forEach(callback, thisArg) {
			const observed = this;
			const target = observed["__v_raw"];
			const rawTarget = /* @__PURE__ */ toRaw(target);
			const wrap = shallow ? toShallow : readonly ? toReadonly : toReactive;
			!readonly && track(rawTarget, "iterate", ITERATE_KEY);
			return target.forEach((value, key) => {
				return callback.call(thisArg, wrap(value), wrap(key), observed);
			});
		}
	};
	extend(instrumentations, readonly ? {
		add: createReadonlyMethod("add"),
		set: createReadonlyMethod("set"),
		delete: createReadonlyMethod("delete"),
		clear: createReadonlyMethod("clear")
	} : {
		add(value) {
			const target = /* @__PURE__ */ toRaw(this);
			const proto = getProto(target);
			const rawValue = /* @__PURE__ */ toRaw(value);
			const valueToAdd = !shallow && !/* @__PURE__ */ isShallow(value) && !/* @__PURE__ */ isReadonly(value) ? rawValue : value;
			if (!(proto.has.call(target, valueToAdd) || hasChanged(value, valueToAdd) && proto.has.call(target, value) || hasChanged(rawValue, valueToAdd) && proto.has.call(target, rawValue))) {
				target.add(valueToAdd);
				trigger(target, "add", valueToAdd, valueToAdd);
			}
			return this;
		},
		set(key, value) {
			if (!shallow && !/* @__PURE__ */ isShallow(value) && !/* @__PURE__ */ isReadonly(value)) value = /* @__PURE__ */ toRaw(value);
			const target = /* @__PURE__ */ toRaw(this);
			const { has, get } = getProto(target);
			let hadKey = has.call(target, key);
			if (!hadKey) {
				key = /* @__PURE__ */ toRaw(key);
				hadKey = has.call(target, key);
			}
			const oldValue = get.call(target, key);
			target.set(key, value);
			if (!hadKey) trigger(target, "add", key, value);
			else if (hasChanged(value, oldValue)) trigger(target, "set", key, value, oldValue);
			return this;
		},
		delete(key) {
			const target = /* @__PURE__ */ toRaw(this);
			const { has, get } = getProto(target);
			let hadKey = has.call(target, key);
			if (!hadKey) {
				key = /* @__PURE__ */ toRaw(key);
				hadKey = has.call(target, key);
			}
			const oldValue = get ? get.call(target, key) : void 0;
			const result = target.delete(key);
			if (hadKey) trigger(target, "delete", key, void 0, oldValue);
			return result;
		},
		clear() {
			const target = /* @__PURE__ */ toRaw(this);
			const hadItems = target.size !== 0;
			const oldTarget = void 0;
			const result = target.clear();
			if (hadItems) trigger(target, "clear", void 0, void 0, oldTarget);
			return result;
		}
	});
	[
		"keys",
		"values",
		"entries",
		Symbol.iterator
	].forEach((method) => {
		instrumentations[method] = createIterableMethod(method, readonly, shallow);
	});
	return instrumentations;
}
function createInstrumentationGetter(isReadonly2, shallow) {
	const instrumentations = createInstrumentations(isReadonly2, shallow);
	return (target, key, receiver) => {
		if (key === "__v_isReactive") return !isReadonly2;
		else if (key === "__v_isReadonly") return isReadonly2;
		else if (key === "__v_isShallow") return shallow;
		else if (key === "__v_raw") return target;
		return Reflect.get(hasOwn(instrumentations, key) && key in target ? instrumentations : target, key, receiver);
	};
}
var mutableCollectionHandlers = { get: /* @__PURE__ */ createInstrumentationGetter(false, false) };
var shallowCollectionHandlers = { get: /* @__PURE__ */ createInstrumentationGetter(false, true) };
var readonlyCollectionHandlers = { get: /* @__PURE__ */ createInstrumentationGetter(true, false) };
var reactiveMap = /* @__PURE__ */ new WeakMap();
var shallowReactiveMap = /* @__PURE__ */ new WeakMap();
var readonlyMap = /* @__PURE__ */ new WeakMap();
var shallowReadonlyMap = /* @__PURE__ */ new WeakMap();
function targetTypeMap(rawType) {
	switch (rawType) {
		case "Object":
		case "Array": return 1;
		case "Map":
		case "Set":
		case "WeakMap":
		case "WeakSet": return 2;
		default: return 0;
	}
}
// @__NO_SIDE_EFFECTS__
function reactive(target) {
	if (/* @__PURE__ */ isReadonly(target)) return target;
	return createReactiveObject(target, false, mutableHandlers, mutableCollectionHandlers, reactiveMap);
}
// @__NO_SIDE_EFFECTS__
function shallowReactive(target) {
	return createReactiveObject(target, false, shallowReactiveHandlers, shallowCollectionHandlers, shallowReactiveMap);
}
// @__NO_SIDE_EFFECTS__
function readonly(target) {
	return createReactiveObject(target, true, readonlyHandlers, readonlyCollectionHandlers, readonlyMap);
}
function createReactiveObject(target, isReadonly2, baseHandlers, collectionHandlers, proxyMap) {
	if (!isObject(target)) return target;
	if (target["__v_raw"] && !(isReadonly2 && target["__v_isReactive"])) return target;
	if (target["__v_skip"] || !Object.isExtensible(target)) return target;
	const existingProxy = proxyMap.get(target);
	if (existingProxy) return existingProxy;
	const targetType = targetTypeMap(toRawType(target));
	if (targetType === 0) return target;
	const proxy = new Proxy(target, targetType === 2 ? collectionHandlers : baseHandlers);
	proxyMap.set(target, proxy);
	return proxy;
}
// @__NO_SIDE_EFFECTS__
function isReactive(value) {
	if (/* @__PURE__ */ isReadonly(value)) return /* @__PURE__ */ isReactive(value["__v_raw"]);
	return !!(value && value["__v_isReactive"]);
}
// @__NO_SIDE_EFFECTS__
function isReadonly(value) {
	return !!(value && value["__v_isReadonly"]);
}
// @__NO_SIDE_EFFECTS__
function isShallow(value) {
	return !!(value && value["__v_isShallow"]);
}
// @__NO_SIDE_EFFECTS__
function isProxy(value) {
	return value ? !!value["__v_raw"] : false;
}
// @__NO_SIDE_EFFECTS__
function toRaw(observed) {
	const raw = observed && observed["__v_raw"];
	return raw ? /* @__PURE__ */ toRaw(raw) : observed;
}
function markRaw(value) {
	if (!hasOwn(value, "__v_skip") && Object.isExtensible(value)) def(value, "__v_skip", true);
	return value;
}
var toReactive = (value) => isObject(value) ? /* @__PURE__ */ reactive(value) : value;
var toReadonly = (value) => isObject(value) ? /* @__PURE__ */ readonly(value) : value;
// @__NO_SIDE_EFFECTS__
function isRef(r) {
	return r ? r["__v_isRef"] === true : false;
}
// @__NO_SIDE_EFFECTS__
function ref(value) {
	return createRef(value, false);
}
// @__NO_SIDE_EFFECTS__
function shallowRef(value) {
	return createRef(value, true);
}
function createRef(rawValue, shallow) {
	if (/* @__PURE__ */ isRef(rawValue)) return rawValue;
	return new RefImpl(rawValue, shallow);
}
var RefImpl = class {
	constructor(value, isShallow2) {
		this.dep = new Dep();
		this["__v_isRef"] = true;
		this["__v_isShallow"] = false;
		this._rawValue = isShallow2 ? value : /* @__PURE__ */ toRaw(value);
		this._value = isShallow2 ? value : toReactive(value);
		this["__v_isShallow"] = isShallow2;
	}
	get value() {
		this.dep.track();
		return this._value;
	}
	set value(newValue) {
		const oldValue = this._rawValue;
		const useDirectValue = this["__v_isShallow"] || /* @__PURE__ */ isShallow(newValue) || /* @__PURE__ */ isReadonly(newValue);
		newValue = useDirectValue ? newValue : /* @__PURE__ */ toRaw(newValue);
		if (hasChanged(newValue, oldValue)) {
			this._rawValue = newValue;
			this._value = useDirectValue ? newValue : toReactive(newValue);
			this.dep.trigger();
		}
	}
};
function unref(ref2) {
	return /* @__PURE__ */ isRef(ref2) ? ref2.value : ref2;
}
var shallowUnwrapHandlers = {
	get: (target, key, receiver) => key === "__v_raw" ? target : unref(Reflect.get(target, key, receiver)),
	set: (target, key, value, receiver) => {
		const oldValue = target[key];
		if (/* @__PURE__ */ isRef(oldValue) && !/* @__PURE__ */ isRef(value)) {
			oldValue.value = value;
			return true;
		} else return Reflect.set(target, key, value, receiver);
	}
};
function proxyRefs(objectWithRefs) {
	return /* @__PURE__ */ isReactive(objectWithRefs) ? objectWithRefs : new Proxy(objectWithRefs, shallowUnwrapHandlers);
}
var CustomRefImpl = class {
	constructor(factory) {
		this["__v_isRef"] = true;
		this._value = void 0;
		const dep = this.dep = new Dep();
		const { get, set } = factory(dep.track.bind(dep), dep.trigger.bind(dep));
		this._get = get;
		this._set = set;
	}
	get value() {
		return this._value = this._get();
	}
	set value(newVal) {
		this._set(newVal);
	}
};
function customRef(factory) {
	return new CustomRefImpl(factory);
}
var ComputedRefImpl = class {
	constructor(fn, setter, isSSR) {
		this.fn = fn;
		this.setter = setter;
		/**
		* @internal
		*/
		this._value = void 0;
		/**
		* @internal
		*/
		this.dep = new Dep(this);
		/**
		* @internal
		*/
		this.__v_isRef = true;
		/**
		* @internal
		*/
		this.deps = void 0;
		/**
		* @internal
		*/
		this.depsTail = void 0;
		/**
		* @internal
		*/
		this.flags = 16;
		/**
		* @internal
		*/
		this.globalVersion = globalVersion - 1;
		/**
		* @internal
		*/
		this.next = void 0;
		this.effect = this;
		this["__v_isReadonly"] = !setter;
		this.isSSR = isSSR;
	}
	/**
	* @internal
	*/
	notify() {
		this.flags |= 16;
		if (!(this.flags & 8) && activeSub !== this) {
			batch(this, true);
			return true;
		}
	}
	get value() {
		const link = this.dep.track();
		refreshComputed(this);
		if (link) link.version = this.dep.version;
		return this._value;
	}
	set value(newValue) {
		if (this.setter) this.setter(newValue);
	}
};
// @__NO_SIDE_EFFECTS__
function computed$1(getterOrOptions, debugOptions, isSSR = false) {
	let getter;
	let setter;
	if (isFunction(getterOrOptions)) getter = getterOrOptions;
	else {
		getter = getterOrOptions.get;
		setter = getterOrOptions.set;
	}
	return new ComputedRefImpl(getter, setter, isSSR);
}
var INITIAL_WATCHER_VALUE = {};
var cleanupMap = /* @__PURE__ */ new WeakMap();
var activeWatcher = void 0;
function onWatcherCleanup(cleanupFn, failSilently = false, owner = activeWatcher) {
	if (owner) {
		let cleanups = cleanupMap.get(owner);
		if (!cleanups) cleanupMap.set(owner, cleanups = []);
		cleanups.push(cleanupFn);
	}
}
function watch$1(source, cb, options = EMPTY_OBJ) {
	const { immediate, deep, once, scheduler, augmentJob, call, onStop } = options;
	const reactiveGetter = (source2) => {
		if (deep) return source2;
		if (/* @__PURE__ */ isShallow(source2) || deep === false || deep === 0) return traverse(source2, 1);
		return traverse(source2);
	};
	let effect;
	let getter;
	let cleanup;
	let boundCleanup;
	let forceTrigger = false;
	let isMultiSource = false;
	if (/* @__PURE__ */ isRef(source)) {
		getter = () => source.value;
		forceTrigger = /* @__PURE__ */ isShallow(source);
	} else if (/* @__PURE__ */ isReactive(source)) {
		getter = () => reactiveGetter(source);
		forceTrigger = true;
	} else if (isArray(source)) {
		isMultiSource = true;
		forceTrigger = source.some((s) => /* @__PURE__ */ isReactive(s) || /* @__PURE__ */ isShallow(s));
		getter = () => source.map((s) => {
			if (/* @__PURE__ */ isRef(s)) return s.value;
			else if (/* @__PURE__ */ isReactive(s)) return reactiveGetter(s);
			else if (isFunction(s)) return call ? call(s, 2) : s();
		});
	} else if (isFunction(source)) {
		if (cb) getter = call ? () => call(source, 2) : source;
		else getter = () => {
			if (cleanup) {
				pauseTracking();
				try {
					cleanup();
				} finally {
					resetTracking();
				}
			}
			const currentEffect = activeWatcher;
			activeWatcher = effect;
			try {
				return call ? call(source, 3, [boundCleanup]) : source(boundCleanup);
			} finally {
				activeWatcher = currentEffect;
			}
		};
	} else getter = NOOP;
	if (cb && deep) {
		const baseGetter = getter;
		const depth = deep === true ? 1e400 : deep;
		getter = () => traverse(baseGetter(), isMultiSource ? depth + 1 : depth);
	}
	const scope = getCurrentScope();
	const watchHandle = () => {
		effect.stop();
		if (scope && scope.active) remove(scope.effects, effect);
	};
	let onceCallbackInvoked = false;
	if (once && cb) {
		const _cb = cb;
		cb = (...args) => {
			onceCallbackInvoked = true;
			try {
				return _cb(...args);
			} finally {
				watchHandle();
			}
		};
	}
	let oldValue = isMultiSource ? new Array(source.length).fill(INITIAL_WATCHER_VALUE) : INITIAL_WATCHER_VALUE;
	const job = (immediateFirstRun) => {
		if (onceCallbackInvoked || !(effect.flags & 1) || !effect.dirty && !immediateFirstRun) return;
		if (cb) {
			const newValue = effect.run();
			if (immediateFirstRun || deep || forceTrigger || (isMultiSource ? newValue.some((v, i) => hasChanged(v, oldValue[i])) : hasChanged(newValue, oldValue))) {
				const currentWatcher = activeWatcher;
				pauseTracking();
				try {
					if (cleanup) cleanup();
					activeWatcher = effect;
					const args = [
						newValue,
						oldValue === INITIAL_WATCHER_VALUE ? void 0 : isMultiSource && oldValue[0] === INITIAL_WATCHER_VALUE ? [] : oldValue,
						boundCleanup
					];
					oldValue = newValue;
					call ? call(cb, 3, args) : cb(...args);
				} finally {
					activeWatcher = currentWatcher;
					resetTracking();
				}
			}
		} else effect.run();
	};
	if (augmentJob) augmentJob(job);
	effect = new ReactiveEffect(getter);
	effect.scheduler = scheduler ? () => scheduler(job, false) : job;
	boundCleanup = (fn) => onWatcherCleanup(fn, false, effect);
	cleanup = effect.onStop = () => {
		const cleanups = cleanupMap.get(effect);
		if (cleanups) {
			if (call) call(cleanups, 4);
			else for (const cleanup2 of cleanups) cleanup2();
			cleanupMap.delete(effect);
		}
	};
	if (onStop) effect.onStop = () => {
		cleanup();
		onStop();
	};
	if (cb) {
		if (immediate) job(true);
		else oldValue = effect.run();
	} else if (scheduler) scheduler(job.bind(null, true), true);
	else effect.run();
	watchHandle.pause = effect.pause.bind(effect);
	watchHandle.resume = effect.resume.bind(effect);
	watchHandle.stop = watchHandle;
	return watchHandle;
}
function traverse(value, depth = 1e400, seen) {
	if (depth <= 0 || !isObject(value) || value["__v_skip"]) return value;
	seen = seen || /* @__PURE__ */ new Map();
	if ((seen.get(value) || 0) >= depth) return value;
	seen.set(value, depth);
	depth--;
	if (/* @__PURE__ */ isRef(value)) traverse(value.value, depth, seen);
	else if (isArray(value)) {
		if (/* @__PURE__ */ isReactive(value) && !/* @__PURE__ */ isReadonly(value) && !/* @__PURE__ */ isShallow(value)) {
			const raw = /* @__PURE__ */ toRaw(value);
			track(raw, "iterate", ARRAY_ITERATE_KEY);
			for (let i = 0; i < raw.length; i++) {
				const item = raw[i];
				traverse(/* @__PURE__ */ isRef(item) ? item : toReactive(item), depth, seen);
			}
		} else for (let i = 0; i < value.length; i++) traverse(value[i], depth, seen);
	} else if (isSet(value) || isMap(value)) value.forEach((v) => {
		traverse(v, depth, seen);
	});
	else if (isPlainObject(value)) {
		for (const key in value) traverse(value[key], depth, seen);
		const raw = /* @__PURE__ */ toRaw(value);
		for (const key of Object.getOwnPropertySymbols(raw)) if (Object.prototype.propertyIsEnumerable.call(raw, key)) traverse(value[key], depth, seen);
	}
	return value;
}
// ../../../../../zbond-full/forum/crates/zbondd/ui-src/node_modules/@vue/runtime-core/dist/runtime-core.esm-bundler.js
/**
* @vue/runtime-core v3.5.47
* (c) 2018-present Yuxi (Evan) You and Vue contributors
* @license MIT
**/
function callWithErrorHandling(fn, instance, type, args) {
	try {
		return args ? fn(...args) : fn();
	} catch (err) {
		handleError(err, instance, type);
	}
}
function callWithAsyncErrorHandling(fn, instance, type, args) {
	if (isFunction(fn)) {
		const res = callWithErrorHandling(fn, instance, type, args);
		if (res && isPromise(res)) res.catch((err) => {
			handleError(err, instance, type, void 0, true);
		});
		return res;
	}
	if (isArray(fn)) {
		const values = [];
		for (let i = 0; i < fn.length; i++) values.push(callWithAsyncErrorHandling(fn[i], instance, type, args));
		return values;
	}
}
function handleError(err, instance, type, throwInDev = true, isAsyncError = false) {
	const contextVNode = instance ? instance.vnode : null;
	const { errorHandler, throwUnhandledErrorInProduction } = instance && instance.appContext.config || EMPTY_OBJ;
	if (instance) {
		let cur = instance.parent;
		const exposedInstance = instance.proxy;
		const errorInfo = `https://vuejs.org/error-reference/#runtime-${type}`;
		while (cur) {
			const errorCapturedHooks = cur.ec;
			if (errorCapturedHooks && !cur.isUnmounted && (!isAsyncError || cur.scope.active)) {
				for (let i = 0; i < errorCapturedHooks.length; i++) if (errorCapturedHooks[i](err, exposedInstance, errorInfo) === false) return;
			}
			cur = cur.parent;
		}
		if (errorHandler) {
			pauseTracking();
			callWithErrorHandling(errorHandler, null, 10, [
				err,
				exposedInstance,
				errorInfo
			]);
			resetTracking();
			return;
		}
	}
	logError(err, type, contextVNode, throwInDev, throwUnhandledErrorInProduction);
}
function logError(err, type, contextVNode, throwInDev = true, throwInProd = false) {
	if (throwInProd) throw err;
	else console.error(err);
}
var queue = [];
var flushIndex = -1;
var pendingPostFlushCbs = [];
var activePostFlushCbs = null;
var postFlushIndex = 0;
var resolvedPromise = /* @__PURE__ */ Promise.resolve();
var currentFlushPromise = null;
function nextTick(fn) {
	const p = currentFlushPromise || resolvedPromise;
	return fn ? p.then(this ? fn.bind(this) : fn) : p;
}
function findInsertionIndex(id) {
	let start = flushIndex + 1;
	let end = queue.length;
	while (start < end) {
		const middle = start + end >>> 1;
		const middleJob = queue[middle];
		const middleJobId = getId(middleJob);
		if (middleJobId < id || middleJobId === id && middleJob.flags & 2) start = middle + 1;
		else end = middle;
	}
	return start;
}
function queueJob(job) {
	if (!(job.flags & 1)) {
		const jobId = getId(job);
		const lastJob = queue[queue.length - 1];
		if (!lastJob || !(job.flags & 2) && jobId >= getId(lastJob)) queue.push(job);
		else queue.splice(findInsertionIndex(jobId), 0, job);
		job.flags |= 1;
		queueFlush();
	}
}
function queueFlush() {
	if (!currentFlushPromise) currentFlushPromise = resolvedPromise.then(flushJobs);
}
function queuePostFlushCb(cb) {
	if (!isArray(cb)) {
		if (activePostFlushCbs && cb.id === -1) activePostFlushCbs.splice(postFlushIndex + 1, 0, cb);
		else if (!(cb.flags & 1)) {
			pendingPostFlushCbs.push(cb);
			cb.flags |= 1;
		}
	} else for (let i = 0; i < cb.length; i++) pendingPostFlushCbs.push(cb[i]);
	queueFlush();
}
function flushPreFlushCbs(instance, minUid, seen, i = flushIndex + 1) {
	for (; i < queue.length; i++) {
		const cb = queue[i];
		if (cb && cb.flags & 2) {
			if (instance && cb.id !== instance.uid || minUid !== void 0 && !(cb.id >= minUid)) continue;
			queue.splice(i, 1);
			i = instance ? i - 1 : flushIndex;
			if (cb.flags & 4) cb.flags &= -2;
			cb();
			if (!(cb.flags & 4)) cb.flags &= -2;
		}
	}
}
function flushPostFlushCbs(seen, skip, minUid = 0) {
	if (pendingPostFlushCbs.length) {
		let cbs = pendingPostFlushCbs;
		let kept = 0;
		if (skip) {
			cbs = [];
			for (let i = 0; i < pendingPostFlushCbs.length; i++) {
				const cb = pendingPostFlushCbs[i];
				if (cb.i !== void 0 ? !cb.i || cb.i.uid < minUid : skip.has(cb)) pendingPostFlushCbs[kept++] = cb;
				else cbs.push(cb);
			}
		}
		const deduped = [...new Set(cbs)].sort((a, b) => getId(a) - getId(b));
		pendingPostFlushCbs.length = kept;
		if (activePostFlushCbs) {
			for (let i = 0; i < deduped.length; i++) activePostFlushCbs.push(deduped[i]);
			return;
		}
		activePostFlushCbs = deduped;
		for (postFlushIndex = 0; postFlushIndex < activePostFlushCbs.length; postFlushIndex++) {
			const cb = activePostFlushCbs[postFlushIndex];
			if (cb.flags & 4) cb.flags &= -2;
			if (!(cb.flags & 8)) cb();
			cb.flags &= -2;
		}
		activePostFlushCbs = null;
		postFlushIndex = 0;
	}
}
var isFlushing = false;
function flushOnAppMount(fn, minUid) {
	if (isFlushing) {
		fn();
		return;
	}
	const queued = minUid === void 0 ? void 0 : new Set(pendingPostFlushCbs);
	fn();
	isFlushing = true;
	try {
		flushPreFlushCbs(void 0, minUid);
		flushPostFlushCbs(void 0, queued, minUid);
	} finally {
		isFlushing = false;
	}
}
var getId = (job) => job.id == null ? job.flags & 2 ? -1 : 1e400 : job.id;
function flushJobs(seen) {
	try {
		for (flushIndex = 0; flushIndex < queue.length; flushIndex++) {
			const job = queue[flushIndex];
			if (job && !(job.flags & 8)) {
				if (job.flags & 4) job.flags &= -2;
				callWithErrorHandling(job, job.i, job.i ? 15 : 14);
				if (!(job.flags & 4)) job.flags &= -2;
			}
		}
	} finally {
		for (; flushIndex < queue.length; flushIndex++) {
			const job = queue[flushIndex];
			if (job) job.flags &= -2;
		}
		flushIndex = -1;
		queue.length = 0;
		flushPostFlushCbs(seen);
		currentFlushPromise = null;
		if (queue.length || pendingPostFlushCbs.length) flushJobs(seen);
	}
}
var currentRenderingInstance = null;
var currentScopeId = null;
function setCurrentRenderingInstance(instance) {
	const prev = currentRenderingInstance;
	currentRenderingInstance = instance;
	currentScopeId = instance && instance.type.__scopeId || null;
	return prev;
}
function withCtx(fn, ctx = currentRenderingInstance, isNonScopedSlot) {
	if (!ctx) return fn;
	if (fn._n) return fn;
	const renderFnWithContext = (...args) => {
		if (renderFnWithContext._d) setBlockTracking(-1);
		const prevInstance = setCurrentRenderingInstance(ctx);
		const prevStackSize = blockStack.length;
		let res;
		try {
			res = fn(...args);
		} finally {
			for (let i = blockStack.length; i > prevStackSize; i--) closeBlock();
			setCurrentRenderingInstance(prevInstance);
			if (renderFnWithContext._d) setBlockTracking(1);
		}
		return res;
	};
	renderFnWithContext._n = true;
	renderFnWithContext._c = true;
	renderFnWithContext._d = true;
	return renderFnWithContext;
}
function withDirectives(vnode, directives) {
	if (currentRenderingInstance === null) return vnode;
	const instance = getComponentPublicInstance(currentRenderingInstance);
	const bindings = vnode.dirs || (vnode.dirs = []);
	for (let i = 0; i < directives.length; i++) {
		let [dir, value, arg, modifiers = EMPTY_OBJ] = directives[i];
		if (dir) {
			if (isFunction(dir)) dir = {
				mounted: dir,
				updated: dir
			};
			if (dir.deep) traverse(value);
			bindings.push({
				dir,
				instance,
				value,
				oldValue: void 0,
				arg,
				modifiers
			});
		}
	}
	return vnode;
}
function invokeDirectiveHook(vnode, prevVNode, instance, name) {
	let hookVNode = vnode;
	if (name === "beforeMount") vnode._mount = vnode;
	else if (name === "beforeUpdate") {
		const mount = prevVNode && prevVNode._mount;
		if (mount) {
			mount._latest = vnode;
			vnode._mount = mount;
		}
	} else if (name === "mounted") {
		const latest = vnode._latest;
		vnode._mount = vnode._latest = void 0;
		if (latest) {
			hookVNode = latest;
			latest._mount = void 0;
		}
	}
	const bindings = hookVNode.dirs;
	const oldBindings = prevVNode && prevVNode.dirs;
	for (let i = 0; i < bindings.length; i++) {
		let binding = bindings[i];
		if (oldBindings) binding.oldValue = oldBindings[i].value;
		else if (name === "mounted" && binding.oldValue !== void 0) binding = extend({}, binding, { oldValue: void 0 });
		let hook = binding.dir[name];
		if (hook) {
			pauseTracking();
			callWithAsyncErrorHandling(hook, instance, 8, [
				vnode.el,
				binding,
				hookVNode,
				prevVNode
			]);
			resetTracking();
		}
	}
}
function inject(key, defaultValue, treatDefaultAsFactory = false) {
	const instance = getCurrentInstance();
	if (instance || currentApp) {
		let provides = currentApp ? currentApp._context.provides : instance ? instance.parent == null || instance.ce ? instance.vnode.appContext && instance.vnode.appContext.provides : instance.parent.provides : void 0;
		if (provides && key in provides) return provides[key];
		else if (arguments.length > 1) return treatDefaultAsFactory && isFunction(defaultValue) ? defaultValue.call(instance && instance.proxy) : defaultValue;
	}
}
var ssrContextKey = /* @__PURE__ */ Symbol.for("v-scx");
var useSSRContext = () => {
	{
		const ctx = inject(ssrContextKey);
		if (!ctx) {}
		return ctx;
	}
};
function watchSyncEffect(effect, options) {
	return doWatch(effect, null, { flush: "sync" });
}
function watch(source, cb, options) {
	return doWatch(source, cb, options);
}
function doWatch(source, cb, options = EMPTY_OBJ) {
	const { immediate, deep, flush, once } = options;
	const baseWatchOptions = extend({}, options);
	const runsImmediately = cb && immediate || !cb && flush !== "post";
	let ssrCleanup;
	if (isInSSRComponentSetup) {
		if (flush === "sync") {
			const ctx = useSSRContext();
			ssrCleanup = ctx.__watcherHandles || (ctx.__watcherHandles = []);
		} else if (!runsImmediately) {
			const watchStopHandle = () => {};
			watchStopHandle.stop = NOOP;
			watchStopHandle.resume = NOOP;
			watchStopHandle.pause = NOOP;
			return watchStopHandle;
		}
	}
	let instance = currentInstance;
	let watcherJob;
	if (instance && getCurrentScope() !== instance.scope) {
		if (instance.scope.active) {
			const ownerScope = instance.scope.run(() => new EffectScope());
			ownerScope.run(() => onScopeDispose(() => Promise.resolve().then(() => {
				instance = null;
				if (watcherJob) watcherJob.i = null;
			})));
			baseWatchOptions.onStop = () => ownerScope.stop();
		} else instance = null;
	}
	baseWatchOptions.call = (fn, type, args) => callWithAsyncErrorHandling(fn, instance, type, args);
	let isPre = false;
	if (flush === "post") baseWatchOptions.scheduler = (job) => {
		job.i = instance;
		queuePostRenderEffect(job, instance && instance.suspense);
	};
	else if (flush !== "sync") {
		isPre = true;
		baseWatchOptions.scheduler = (job, isFirstRun) => {
			if (isFirstRun) job();
			else queueJob(job);
		};
	}
	baseWatchOptions.augmentJob = (job) => {
		watcherJob = job;
		if (cb) job.flags |= 4;
		if (isPre) {
			job.flags |= 2;
			if (instance) {
				job.id = instance.uid;
				job.i = instance;
			}
		}
	};
	const watchHandle = watch$1(source, cb, baseWatchOptions);
	if (isInSSRComponentSetup) {
		if (ssrCleanup) ssrCleanup.push(watchHandle);
		else if (runsImmediately) watchHandle();
	}
	return watchHandle;
}
var pendingMounts = /* @__PURE__ */ new WeakMap();
var TeleportEndKey = /* @__PURE__ */ Symbol("_vte");
var isTeleport = (type) => type.__isTeleport;
var isTeleportDisabled = (props) => props && (props.disabled || props.disabled === "");
var isTeleportDeferred = (props) => props && (props.defer || props.defer === "");
var isTargetSVG = (target) => typeof SVGElement !== "undefined" && target instanceof SVGElement;
var isTargetMathML = (target) => typeof MathMLElement === "function" && target instanceof MathMLElement;
var resolveTarget = (props, select) => {
	const targetSelector = props && props.to;
	if (isString(targetSelector)) {
		if (!select) return null;
		else return select(targetSelector);
	} else return targetSelector;
};
var TeleportImpl = {
	name: "Teleport",
	__isTeleport: true,
	process(n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized, internals) {
		const { mc: mountChildren, pc: patchChildren, pbc: patchBlockChildren, o: { insert, querySelector, createText, createComment, parentNode } } = internals;
		const disabled = isTeleportDisabled(n2.props);
		let { dynamicChildren } = n2;
		const mount = (vnode, container2, anchor2) => {
			if (vnode.shapeFlag & 16) mountChildren(vnode.children, container2, anchor2, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
		};
		const mountToTarget = (vnode = n2) => {
			const disabled2 = isTeleportDisabled(vnode.props);
			const target = vnode.target = resolveTarget(vnode.props, querySelector);
			const targetAnchor = prepareAnchor(target, vnode, createText, insert);
			if (target) {
				if (namespace !== "svg" && isTargetSVG(target)) namespace = "svg";
				else if (namespace !== "mathml" && isTargetMathML(target)) namespace = "mathml";
				if (parentComponent && parentComponent.isCE) (parentComponent.ce._teleportTargets || (parentComponent.ce._teleportTargets = /* @__PURE__ */ new Set())).add(target);
				if (!disabled2) {
					mount(vnode, target, targetAnchor);
					updateCssVars(vnode, false);
				}
			}
		};
		const queuePendingMount = (vnode) => {
			const mountJob = () => {
				if (pendingMounts.get(vnode) !== mountJob) return;
				pendingMounts.delete(vnode);
				if (isTeleportDisabled(vnode.props)) {
					const mountContainer = parentNode(vnode.el) || container;
					mount(vnode, mountContainer, vnode.anchor);
					updateCssVars(vnode, true);
				}
				mountToTarget(vnode);
			};
			pendingMounts.set(vnode, mountJob);
			queuePostRenderEffect(mountJob, parentSuspense);
		};
		if (n1 == null) {
			const placeholder = n2.el = createText("");
			const mainAnchor = n2.anchor = createText("");
			insert(placeholder, container, anchor);
			insert(mainAnchor, container, anchor);
			if (isTeleportDeferred(n2.props) || parentSuspense && parentSuspense.pendingBranch) {
				queuePendingMount(n2);
				return;
			}
			if (disabled) {
				mount(n2, container, mainAnchor);
				updateCssVars(n2, true);
			}
			mountToTarget();
		} else {
			n2.el = n1.el;
			const mainAnchor = n2.anchor = n1.anchor;
			const pendingMount = pendingMounts.get(n1);
			if (pendingMount) {
				pendingMount.flags |= 8;
				pendingMounts.delete(n1);
				queuePendingMount(n2);
				return;
			}
			n2.targetStart = n1.targetStart;
			const target = n2.target = n1.target;
			const targetAnchor = n2.targetAnchor = n1.targetAnchor;
			const wasDisabled = isTeleportDisabled(n1.props);
			const currentContainer = wasDisabled ? container : target;
			const currentAnchor = wasDisabled ? mainAnchor : targetAnchor;
			if (namespace === "svg" || isTargetSVG(target)) namespace = "svg";
			else if (namespace === "mathml" || isTargetMathML(target)) namespace = "mathml";
			if (dynamicChildren) {
				patchBlockChildren(n1.dynamicChildren, dynamicChildren, currentContainer, parentComponent, parentSuspense, namespace, slotScopeIds);
				traverseStaticChildren(n1, n2, true);
			} else if (!optimized) patchChildren(n1, n2, currentContainer, currentAnchor, parentComponent, parentSuspense, namespace, slotScopeIds, false);
			if (disabled) {
				if (!wasDisabled) moveTeleport(n2, container, mainAnchor, internals, 1);
				else if (n2.props && n1.props && n2.props.to !== n1.props.to) n2.props.to = n1.props.to;
			} else if ((n2.props && n2.props.to) !== (n1.props && n1.props.to)) {
				const nextTarget = resolveTarget(n2.props, querySelector);
				if (nextTarget) {
					n2.target = nextTarget;
					moveTeleport(n2, nextTarget, null, internals, 0);
				}
			} else if (wasDisabled) moveTeleport(n2, target, targetAnchor, internals, 1);
			updateCssVars(n2, disabled);
		}
	},
	remove(vnode, parentComponent, parentSuspense, { um: unmount, o: { remove: hostRemove } }, doRemove) {
		const { shapeFlag, children, anchor, targetStart, targetAnchor, target, props } = vnode;
		const disabled = isTeleportDisabled(props);
		const shouldRemove = doRemove || !disabled;
		const pendingMount = pendingMounts.get(vnode);
		if (pendingMount) {
			pendingMount.flags |= 8;
			pendingMounts.delete(vnode);
		}
		if (target) {
			hostRemove(targetStart);
			hostRemove(targetAnchor);
		}
		doRemove && hostRemove(anchor);
		if (!pendingMount && (disabled || target) && shapeFlag & 16) for (let i = 0; i < children.length; i++) {
			const child = children[i];
			unmount(child, parentComponent, parentSuspense, shouldRemove, !!child.dynamicChildren);
		}
	},
	move: moveTeleport,
	hydrate: hydrateTeleport
};
function moveTeleport(vnode, container, parentAnchor, { o: { insert }, m: move }, moveType = 2) {
	if (moveType === 0) {
		if (vnode.targetStart) insert(vnode.targetStart, container, parentAnchor);
		insert(vnode.targetAnchor, container, parentAnchor);
		parentAnchor = vnode.targetAnchor;
	}
	const { el, anchor, shapeFlag, children, props } = vnode;
	const isReorder = moveType === 2;
	if (isReorder) insert(el, container, parentAnchor);
	if (!pendingMounts.has(vnode) && (!isReorder || isTeleportDisabled(props))) {
		if (shapeFlag & 16) for (let i = 0; i < children.length; i++) move(children[i], container, parentAnchor, 2);
	}
	if (isReorder) insert(anchor, container, parentAnchor);
}
function hydrateTeleport(node, vnode, parentComponent, parentSuspense, slotScopeIds, optimized, { o: { nextSibling, parentNode, querySelector, insert, createText } }, hydrateChildren) {
	function hydrateAnchor(target2, targetNode) {
		let targetAnchor = targetNode;
		while (targetAnchor) {
			if (targetAnchor && targetAnchor.nodeType === 8) {
				if (targetAnchor.data === "teleport start anchor") vnode.targetStart = targetAnchor;
				else if (targetAnchor.data === "teleport anchor") {
					vnode.targetAnchor = targetAnchor;
					target2._lpa = vnode.targetAnchor && nextSibling(vnode.targetAnchor);
					break;
				}
			}
			targetAnchor = nextSibling(targetAnchor);
		}
	}
	function hydrateDisabledTeleport(node2, vnode2) {
		vnode2.anchor = hydrateChildren(nextSibling(node2), vnode2, parentNode(node2), parentComponent, parentSuspense, slotScopeIds, optimized);
	}
	const target = vnode.target = resolveTarget(vnode.props, querySelector);
	const disabled = isTeleportDisabled(vnode.props);
	if (target) {
		const targetNode = target._lpa || target.firstChild;
		if (vnode.shapeFlag & 16) {
			if (disabled) {
				hydrateAnchor(target, targetNode);
				hydrateDisabledTeleport(node, vnode);
				if (!vnode.targetAnchor) prepareAnchor(target, vnode, createText, insert, parentNode(node) === target ? node : null);
			} else {
				vnode.anchor = nextSibling(node);
				hydrateAnchor(target, targetNode);
				const hasSSRAnchor = !!vnode.targetAnchor;
				if (!hasSSRAnchor) prepareAnchor(target, vnode, createText, insert);
				hydrateChildren(hasSSRAnchor ? targetNode && nextSibling(targetNode) : null, vnode, target, parentComponent, parentSuspense, slotScopeIds, optimized, vnode.targetAnchor);
			}
		}
		updateCssVars(vnode, disabled);
	} else if (disabled) {
		if (vnode.shapeFlag & 16) {
			hydrateDisabledTeleport(node, vnode);
			vnode.targetStart = node;
			vnode.targetAnchor = nextSibling(node);
		}
	}
	return vnode.anchor && nextSibling(vnode.anchor);
}
var Teleport = TeleportImpl;
function updateCssVars(vnode, isDisabled) {
	const ctx = vnode.ctx;
	if (ctx && ctx.ut) {
		if (isDisabled) ctx.ut(vnode.el, vnode.anchor);
		else ctx.ut(vnode.targetStart, vnode.targetAnchor);
	}
}
function prepareAnchor(target, vnode, createText, insert, anchor = null) {
	const targetStart = vnode.targetStart = createText("");
	const targetAnchor = vnode.targetAnchor = createText("");
	targetStart[TeleportEndKey] = targetAnchor;
	if (target) {
		insert(targetStart, target, anchor);
		insert(targetAnchor, target, anchor);
	}
	return targetAnchor;
}
var leaveCbKey = /* @__PURE__ */ Symbol("_leaveCb");
function findNonCommentChild(children) {
	let child = children[0];
	if (children.length > 1) {
		for (const c of children) if (c.type !== Comment) {
			child = c;
			break;
		}
	}
	return child;
}
function getInnerChild$1(vnode) {
	if (!isKeepAlive(vnode)) {
		if (isTeleport(vnode.type) && vnode.children) return findNonCommentChild(vnode.children);
		return vnode;
	}
	if (vnode.component) return vnode.component.subTree;
	const { shapeFlag, children } = vnode;
	if (children) {
		if (shapeFlag & 16) return children[0];
		if (shapeFlag & 32 && isFunction(children.default)) return children.default();
	}
}
function setTransitionHooks(vnode, hooks) {
	if (vnode.shapeFlag & 6 && vnode.component) {
		vnode.transition = hooks;
		const subTree = vnode.component.subTree;
		setTransitionHooks(isTeleport(subTree.type) ? getInnerChild$1(subTree) || subTree : subTree, hooks);
	} else if (vnode.shapeFlag & 128) {
		const suspense = vnode.suspense;
		if (suspense) {
			const branch = suspense.isHydrating ? suspense.pendingBranch : suspense.activeBranch;
			if (branch) setTransitionHooks(branch, hooks.clone(branch));
		} else {
			vnode.ssContent.transition = hooks.clone(vnode.ssContent);
			vnode.ssFallback.transition = hooks.clone(vnode.ssFallback);
		}
	} else {
		vnode.transition = hooks;
		if (vnode.type === Fragment && isArray(vnode.children)) {
			const child = filterSingleRoot(vnode.children, false);
			if (child) setTransitionHooks(child, hooks);
		}
	}
}
function getTransitionRoot(vnode) {
	if (vnode.component) return getTransitionRoot(vnode.component.subTree);
	if (vnode.type === Fragment) {
		const child = isArray(vnode.children) && filterSingleRoot(vnode.children, false);
		return child ? getTransitionRoot(child) : void 0;
	}
	if (vnode.type !== Comment) return vnode;
}
function markAsyncBoundary(instance) {
	instance.ids = [
		instance.ids[0] + instance.ids[2]++ + "-",
		0,
		0
	];
}
function isTemplateRefKey(refs, key) {
	let desc;
	return !!((desc = Object.getOwnPropertyDescriptor(refs, key)) && !desc.configurable);
}
var pendingSetRefMap = /* @__PURE__ */ new WeakMap();
function setRef(rawRef, oldRawRef, parentSuspense, vnode, isUnmount = false) {
	if (isArray(rawRef)) {
		rawRef.forEach((r, i) => setRef(r, oldRawRef && (isArray(oldRawRef) ? oldRawRef[i] : oldRawRef), parentSuspense, vnode, isUnmount));
		return;
	}
	if (isAsyncWrapper(vnode) && !isUnmount) {
		if (vnode.shapeFlag & 512 && vnode.type.__asyncResolved && vnode.component.subTree.component) setRef(rawRef, oldRawRef, parentSuspense, vnode.component.subTree);
		return;
	}
	const refValue = vnode.shapeFlag & 4 ? getComponentPublicInstance(vnode.component) : vnode.el;
	const value = isUnmount ? null : refValue;
	const { i: owner, r: ref } = rawRef;
	const oldRef = oldRawRef && oldRawRef.r;
	const refs = owner.refs === EMPTY_OBJ ? owner.refs = {} : owner.refs;
	const setupState = owner.setupState;
	const rawSetupState = /* @__PURE__ */ toRaw(setupState);
	const canSetSetupRef = setupState === EMPTY_OBJ ? NO : (key) => {
		if (isTemplateRefKey(refs, key)) return false;
		return hasOwn(rawSetupState, key);
	};
	const canSetRef = (ref2, key) => {
		if (key && isTemplateRefKey(refs, key)) return false;
		return true;
	};
	if (oldRef != null && oldRef !== ref) {
		invalidatePendingSetRef(oldRawRef);
		if (isString(oldRef)) {
			refs[oldRef] = null;
			if (canSetSetupRef(oldRef)) setupState[oldRef] = null;
		} else if (/* @__PURE__ */ isRef(oldRef)) {
			const oldRawRefAtom = oldRawRef;
			if (canSetRef(oldRef, oldRawRefAtom.k)) oldRef.value = null;
			if (oldRawRefAtom.k) refs[oldRawRefAtom.k] = null;
		}
	}
	if (isFunction(ref)) callWithErrorHandling(ref, owner, 12, [value, refs]);
	else {
		const _isString = isString(ref);
		const _isRef = /* @__PURE__ */ isRef(ref);
		if (_isString || _isRef) {
			const doSet = () => {
				if (rawRef.f) {
					const existing = _isString ? canSetSetupRef(ref) ? setupState[ref] : refs[ref] : canSetRef(ref) || !rawRef.k ? ref.value : refs[rawRef.k];
					if (isUnmount) isArray(existing) && remove(existing, refValue);
					else if (!isArray(existing)) {
						if (_isString) {
							refs[ref] = [refValue];
							if (canSetSetupRef(ref)) setupState[ref] = refs[ref];
						} else {
							const newVal = [refValue];
							if (canSetRef(ref, rawRef.k)) ref.value = newVal;
							if (rawRef.k) refs[rawRef.k] = newVal;
						}
					} else if (!existing.includes(refValue)) existing.push(refValue);
				} else if (_isString) {
					refs[ref] = value;
					if (canSetSetupRef(ref)) setupState[ref] = value;
				} else if (_isRef) {
					if (canSetRef(ref, rawRef.k)) ref.value = value;
					if (rawRef.k) refs[rawRef.k] = value;
				}
			};
			if (value) {
				const job = () => {
					doSet();
					pendingSetRefMap.delete(rawRef);
				};
				job.id = -1;
				pendingSetRefMap.set(rawRef, job);
				queuePostRenderEffect(job, parentSuspense);
			} else {
				invalidatePendingSetRef(rawRef);
				doSet();
			}
		}
	}
}
function invalidatePendingSetRef(rawRef) {
	const pendingSetRef = pendingSetRefMap.get(rawRef);
	if (pendingSetRef) {
		pendingSetRef.flags |= 8;
		pendingSetRefMap.delete(rawRef);
	}
}
getGlobalThis().requestIdleCallback;
getGlobalThis().cancelIdleCallback;
var isAsyncWrapper = (i) => !!i.type.__asyncLoader;
var isKeepAlive = (vnode) => vnode.type.__isKeepAlive;
function injectHook(type, hook, target = currentInstance, prepend = false) {
	if (target) {
		const hooks = target[type] || (target[type] = []);
		const wrappedHook = hook.__weh || (hook.__weh = (...args) => {
			pauseTracking();
			const reset = setCurrentInstance(target);
			const res = callWithAsyncErrorHandling(hook, target, type, args);
			reset();
			resetTracking();
			return res;
		});
		if (prepend) hooks.unshift(wrappedHook);
		else hooks.push(wrappedHook);
		return wrappedHook;
	}
}
var createHook = (lifecycle) => (hook, target = currentInstance) => {
	if (!isInSSRComponentSetup || lifecycle === "sp") injectHook(lifecycle, (...args) => hook(...args), target);
};
var onMounted = createHook("m");
var onBeforeUnmount = createHook("bum");
var onUnmounted = createHook("um");
var COMPONENTS = "components";
function resolveComponent(name, maybeSelfReference) {
	return resolveAsset(COMPONENTS, name, true, maybeSelfReference) || name;
}
var NULL_DYNAMIC_COMPONENT = /* @__PURE__ */ Symbol.for("v-ndc");
function resolveDynamicComponent(component) {
	if (isString(component)) return resolveAsset(COMPONENTS, component, false) || component;
	else return component || NULL_DYNAMIC_COMPONENT;
}
function resolveAsset(type, name, warnMissing = true, maybeSelfReference = false) {
	const instance = currentRenderingInstance || currentInstance;
	if (instance) {
		const Component = instance.type;
		if (type === COMPONENTS) {
			const selfName = getComponentName(Component, false);
			if (selfName && (selfName === name || selfName === camelize(name) || selfName === capitalize(camelize(name)))) return Component;
		}
		const res = resolve(instance[type] || Component[type], name) || resolve(instance.appContext[type], name);
		if (!res && maybeSelfReference) return Component;
		return res;
	}
}
function resolve(registry, name) {
	return registry && (registry[name] || registry[camelize(name)] || registry[capitalize(camelize(name))]);
}
function renderList(source, renderItem, cache, index) {
	let ret;
	const cached = cache && cache[index];
	const sourceIsArray = isArray(source);
	if (sourceIsArray || isString(source)) {
		const sourceIsReactiveArray = sourceIsArray && /* @__PURE__ */ isReactive(source);
		let needsWrap = false;
		let isReadonlySource = false;
		if (sourceIsReactiveArray) {
			needsWrap = !/* @__PURE__ */ isShallow(source);
			isReadonlySource = /* @__PURE__ */ isReadonly(source);
			source = shallowReadArray(source);
		}
		ret = new Array(source.length);
		for (let i = 0, l = source.length; i < l; i++) ret[i] = renderItem(needsWrap ? isReadonlySource ? toReadonly(toReactive(source[i])) : toReactive(source[i]) : source[i], i, void 0, cached && cached[i]);
	} else if (typeof source === "number") {
		if (!Number.isInteger(source) || source < 0) ret = [];
		else {
			ret = new Array(source);
			for (let i = 0; i < source; i++) ret[i] = renderItem(i + 1, i, void 0, cached && cached[i]);
		}
	} else if (isObject(source)) {
		if (source[Symbol.iterator]) ret = Array.from(source, (item, i) => renderItem(item, i, void 0, cached && cached[i]));
		else {
			const keys = Object.keys(source);
			ret = new Array(keys.length);
			for (let i = 0, l = keys.length; i < l; i++) {
				const key = keys[i];
				ret[i] = renderItem(source[key], key, i, cached && cached[i]);
			}
		}
	} else ret = [];
	if (cache) cache[index] = ret;
	return ret;
}
function renderSlot(slots, name, props, fallback, noSlotted, branchKey) {
	if (props == null) props = {};
	if (currentRenderingInstance.ce || currentRenderingInstance.parent && isAsyncWrapper(currentRenderingInstance.parent) && currentRenderingInstance.parent.ce) {
		const slotProps = branchKey != null && props.key == null ? extend({}, props, { key: branchKey }) : props;
		const hasProps = Object.keys(slotProps).length > 0;
		if (name !== "default") slotProps.name = name;
		return openBlock(), createBlock(Fragment, null, [createVNode("slot", slotProps, fallback && fallback())], hasProps ? -2 : 64);
	}
	let slot = slots[name];
	if (slot && slot._c) slot._d = false;
	const prevStackSize = blockStack.length;
	openBlock();
	let rendered;
	try {
		const validSlotContent = slot && ensureValidVNode(slot(props));
		const slotKey = props.key || branchKey || validSlotContent && validSlotContent.key;
		rendered = createBlock(Fragment, { key: (slotKey && !isSymbol(slotKey) ? slotKey : `_${name}`) + (!validSlotContent && fallback ? "_fb" : "") }, validSlotContent || (fallback ? fallback() : []), validSlotContent && slots._ === 1 ? 64 : -2);
	} catch (err) {
		for (let i = blockStack.length; i > prevStackSize; i--) closeBlock();
		throw err;
	} finally {
		if (slot && slot._c) slot._d = true;
	}
	if (!noSlotted && rendered.scopeId) rendered.slotScopeIds = [rendered.scopeId + "-s"];
	return rendered;
}
function ensureValidVNode(vnodes) {
	return vnodes.some((child) => {
		if (!isVNode(child)) return true;
		if (child.type === Comment) return false;
		if (child.type === Fragment && !ensureValidVNode(child.children)) return false;
		return true;
	}) ? vnodes : null;
}
var getPublicInstance = (i) => {
	if (!i) return null;
	if (isStatefulComponent(i)) return getComponentPublicInstance(i);
	return getPublicInstance(i.parent);
};
var publicPropertiesMap = /* @__PURE__ */ extend(/* @__PURE__ */ Object.create(null), {
	$: (i) => i,
	$el: (i) => i.vnode.el,
	$data: (i) => i.data,
	$props: (i) => i.props,
	$attrs: (i) => i.attrs,
	$slots: (i) => i.slots,
	$refs: (i) => i.refs,
	$parent: (i) => getPublicInstance(i.parent),
	$root: (i) => getPublicInstance(i.root),
	$host: (i) => i.ce,
	$emit: (i) => i.emit,
	$options: (i) => i.type,
	$forceUpdate: (i) => i.f || (i.f = () => {
		queueJob(i.update);
	}),
	$nextTick: (i) => i.n || (i.n = nextTick.bind(i.proxy)),
	$watch: (i) => NOOP
});
var hasSetupBinding = (state, key) => state !== EMPTY_OBJ && !state.__isScriptSetup && hasOwn(state, key);
var PublicInstanceProxyHandlers = {
	get({ _: instance }, key) {
		if (key === "__v_skip") return true;
		const { ctx, setupState, data, props, accessCache, type, appContext } = instance;
		if (key[0] !== "$") {
			const n = accessCache[key];
			if (n !== void 0) switch (n) {
				case 1: return setupState[key];
				case 2: return data[key];
				case 4: return ctx[key];
				case 3: return props[key];
			}
			else if (hasSetupBinding(setupState, key)) {
				accessCache[key] = 1;
				return setupState[key];
			} else if (hasOwn(props, key)) {
				accessCache[key] = 3;
				return props[key];
			} else if (ctx !== EMPTY_OBJ && hasOwn(ctx, key)) {
				accessCache[key] = 4;
				return ctx[key];
			} else accessCache[key] = 0;
		}
		const publicGetter = publicPropertiesMap[key];
		let cssModule, globalProperties;
		if (publicGetter) {
			if (key === "$attrs") track(instance.attrs, "get", "");
			return publicGetter(instance);
		} else if ((cssModule = type.__cssModules) && (cssModule = cssModule[key])) return cssModule;
		else if (ctx !== EMPTY_OBJ && hasOwn(ctx, key)) {
			accessCache[key] = 4;
			return ctx[key];
		} else if (globalProperties = appContext.config.globalProperties, hasOwn(globalProperties, key)) return globalProperties[key];
	},
	set({ _: instance }, key, value) {
		const { data, setupState, ctx } = instance;
		if (hasSetupBinding(setupState, key)) {
			setupState[key] = value;
			return true;
		} else if (hasOwn(instance.props, key)) return false;
		if (key[0] === "$" && key.slice(1) in instance) return false;
		else ctx[key] = value;
		return true;
	},
	has({ _: { data, setupState, accessCache, ctx, appContext, props, type } }, key) {
		let cssModules;
		return !!(accessCache[key] || hasSetupBinding(setupState, key) || hasOwn(props, key) || hasOwn(ctx, key) || hasOwn(publicPropertiesMap, key) || hasOwn(appContext.config.globalProperties, key) || (cssModules = type.__cssModules) && cssModules[key]);
	},
	defineProperty(target, key, descriptor) {
		if (descriptor.get != null) target._.accessCache[key] = 0;
		else if (hasOwn(descriptor, "value")) this.set(target, key, descriptor.value, null);
		return Reflect.defineProperty(target, key, descriptor);
	}
};
function normalizePropsOrEmits(props) {
	return isArray(props) ? props.reduce((normalized, p) => (normalized[p] = null, normalized), {}) : props;
}
function mergeModels(a, b) {
	if (!a || !b) return a || b;
	if (isArray(a) && isArray(b)) return a.concat(b);
	return extend({}, normalizePropsOrEmits(a), normalizePropsOrEmits(b));
}
function createAppContext() {
	return {
		app: null,
		config: {
			isNativeTag: NO,
			performance: false,
			globalProperties: {},
			optionMergeStrategies: {},
			errorHandler: void 0,
			warnHandler: void 0,
			compilerOptions: {}
		},
		mixins: [],
		components: {},
		directives: {},
		provides: /* @__PURE__ */ Object.create(null),
		optionsCache: /* @__PURE__ */ new WeakMap(),
		propsCache: /* @__PURE__ */ new WeakMap(),
		emitsCache: /* @__PURE__ */ new WeakMap()
	};
}
var uid$1 = 0;
function createAppAPI(render, hydrate) {
	return function createApp(rootComponent, rootProps = null) {
		if (!isFunction(rootComponent)) rootComponent = extend({}, rootComponent);
		if (rootProps != null && !isObject(rootProps)) rootProps = null;
		const context = createAppContext();
		const installedPlugins = /* @__PURE__ */ new WeakSet();
		const pluginCleanupFns = [];
		let isMounted = false;
		const app = context.app = {
			_uid: uid$1++,
			_component: rootComponent,
			_props: rootProps,
			_container: null,
			_context: context,
			_instance: null,
			version,
			get config() {
				return context.config;
			},
			set config(v) {},
			use(plugin, ...options) {
				if (installedPlugins.has(plugin)) {} else if (plugin && isFunction(plugin.install)) {
					installedPlugins.add(plugin);
					plugin.install(app, ...options);
				} else if (isFunction(plugin)) {
					installedPlugins.add(plugin);
					plugin(app, ...options);
				}
				return app;
			},
			mixin(mixin) {
				return app;
			},
			component(name, component) {
				if (!component) return context.components[name];
				context.components[name] = component;
				return app;
			},
			directive(name, directive) {
				if (!directive) return context.directives[name];
				context.directives[name] = directive;
				return app;
			},
			mount(rootContainer, isHydrate, namespace) {
				if (!isMounted) {
					const vnode = app._ceVNode || createVNode(rootComponent, rootProps);
					vnode.appContext = context;
					if (namespace === true) namespace = "svg";
					else if (namespace === false) namespace = void 0;
					if (isHydrate && hydrate) hydrate(vnode, rootContainer);
					else render(vnode, rootContainer, namespace);
					isMounted = true;
					app._container = rootContainer;
					rootContainer.__vue_app__ = app;
					return getComponentPublicInstance(vnode.component);
				}
			},
			onUnmount(cleanupFn) {
				pluginCleanupFns.push(cleanupFn);
			},
			unmount() {
				if (isMounted) {
					callWithAsyncErrorHandling(pluginCleanupFns, app._instance, 16);
					render(null, app._container);
					delete app._container.__vue_app__;
				}
			},
			provide(key, value) {
				context.provides[key] = value;
				return app;
			},
			runWithContext(fn) {
				const lastApp = currentApp;
				currentApp = app;
				try {
					return fn();
				} finally {
					currentApp = lastApp;
				}
			}
		};
		return app;
	};
}
var currentApp = null;
function useModel(props, name, options = EMPTY_OBJ) {
	const i = getCurrentInstance();
	const camelizedName = camelize(name);
	const hyphenatedName = hyphenate(name);
	const modifiers = getModelModifiers(props, camelizedName);
	const res = customRef((track, trigger) => {
		let localValue;
		let prevSetValue = EMPTY_OBJ;
		let prevEmittedValue;
		watchSyncEffect(() => {
			const propValue = props[camelizedName];
			if (hasChanged(localValue, propValue)) {
				localValue = propValue;
				trigger();
			}
		});
		return {
			get() {
				track();
				return options.get ? options.get(localValue) : localValue;
			},
			set(value) {
				const emittedValue = options.set ? options.set(value) : value;
				if (!hasChanged(emittedValue, localValue) && !(prevSetValue !== EMPTY_OBJ && hasChanged(value, prevSetValue))) return;
				const rawProps = i.vnode.props;
				const hasVModel = !!(rawProps && (name in rawProps || camelizedName in rawProps || hyphenatedName in rawProps) && (`onUpdate:${name}` in rawProps || `onUpdate:${camelizedName}` in rawProps || `onUpdate:${hyphenatedName}` in rawProps));
				if (!hasVModel) {
					localValue = value;
					trigger();
				}
				i.emit(`update:${name}`, emittedValue);
				if (hasChanged(value, prevSetValue) && (hasChanged(value, emittedValue) && !hasChanged(emittedValue, prevEmittedValue) || hasVModel && prevSetValue !== EMPTY_OBJ && !hasChanged(emittedValue, localValue))) trigger();
				prevSetValue = value;
				prevEmittedValue = emittedValue;
			}
		};
	});
	res[Symbol.iterator] = () => {
		let i2 = 0;
		return { next() {
			if (i2 < 2) return {
				value: i2++ ? modifiers || EMPTY_OBJ : res,
				done: false
			};
			else return { done: true };
		} };
	};
	return res;
}
var getModelModifiers = (props, modelName) => {
	return modelName === "modelValue" || modelName === "model-value" ? props.modelModifiers : props[`${modelName}Modifiers`] || props[`${camelize(modelName)}Modifiers`] || props[`${hyphenate(modelName)}Modifiers`];
};
function emit(instance, event, ...rawArgs) {
	if (instance.isUnmounted) return;
	const props = instance.vnode.props || EMPTY_OBJ;
	let args = rawArgs;
	const isModelListener = event.startsWith("update:");
	const modifiers = isModelListener && getModelModifiers(props, event.slice(7));
	if (modifiers) {
		if (modifiers.trim) args = rawArgs.map((a) => isString(a) ? a.trim() : a);
		if (modifiers.number) args = args.map(looseToNumber);
	}
	let handlerName;
	let handler = props[handlerName = toHandlerKey(event)] || props[handlerName = toHandlerKey(camelize(event))];
	if (!handler && isModelListener) handler = props[handlerName = toHandlerKey(hyphenate(event))];
	if (handler) callWithAsyncErrorHandling(handler, instance, 6, args);
	const onceHandler = props[handlerName + `Once`];
	if (onceHandler) {
		if (!instance.emitted) instance.emitted = {};
		else if (instance.emitted[handlerName]) return;
		instance.emitted[handlerName] = true;
		callWithAsyncErrorHandling(onceHandler, instance, 6, args);
	}
}
function normalizeEmitsOptions(comp, appContext, asMixin = false) {
	const cache = appContext.emitsCache;
	const cached = cache.get(comp);
	if (cached !== void 0) return cached;
	const raw = comp.emits;
	let normalized = {};
	if (!raw && true) {
		if (isObject(comp)) cache.set(comp, null);
		return null;
	}
	if (isArray(raw)) raw.forEach((key) => normalized[key] = null);
	else extend(normalized, raw);
	if (isObject(comp)) cache.set(comp, normalized);
	return normalized;
}
function isEmitListener(options, key) {
	if (!options || !isOn(key)) return false;
	key = key.slice(2);
	key = key === "Once" ? key : key.replace(/Once$/, "");
	return hasOwn(options, key[0].toLowerCase() + key.slice(1)) || hasOwn(options, hyphenate(key)) || hasOwn(options, key);
}
function renderComponentRoot(instance) {
	const { type: Component, vnode, proxy, withProxy, propsOptions: [propsOptions], slots, attrs, emit, render, renderCache, props, data, setupState, ctx, inheritAttrs } = instance;
	const prev = setCurrentRenderingInstance(instance);
	let result;
	let fallthroughAttrs;
	try {
		if (vnode.shapeFlag & 4) {
			const proxyToUse = withProxy || proxy;
			const thisProxy = proxyToUse;
			result = normalizeVNode(render.call(thisProxy, proxyToUse, renderCache, props, setupState, data, ctx));
			fallthroughAttrs = attrs;
		} else {
			const render2 = Component;
			result = normalizeVNode(render2.length > 1 ? render2(props, {
				attrs,
				slots,
				emit
			}) : render2(props, null));
			fallthroughAttrs = Component.props ? attrs : getFunctionalFallthrough(attrs);
		}
	} catch (err) {
		blockStack.length = 0;
		handleError(err, instance, 1);
		result = createVNode(Comment);
	}
	let root = result;
	if (fallthroughAttrs && inheritAttrs !== false) {
		const keys = Object.keys(fallthroughAttrs);
		const { shapeFlag } = root;
		if (keys.length) {
			if (shapeFlag & 7) {
				if (propsOptions && keys.some(isModelListener)) fallthroughAttrs = filterModelListeners(fallthroughAttrs, propsOptions);
				root = cloneVNode(root, fallthroughAttrs, false, true);
			}
		}
	}
	if (vnode.dirs) {
		root = cloneVNode(root, null, false, true);
		root.dirs = root.dirs ? root.dirs.concat(vnode.dirs) : vnode.dirs;
	}
	if (vnode.transition) setTransitionHooks(isTeleport(root.type) ? getInnerChild$1(root) || root : root, vnode.transition);
	result = root;
	setCurrentRenderingInstance(prev);
	return result;
}
function filterSingleRoot(children, recurse = true) {
	let singleRoot;
	for (let i = 0; i < children.length; i++) {
		const child = children[i];
		if (isVNode(child)) {
			if (child.type !== Comment || child.children === "v-if") {
				if (singleRoot) return;
				else singleRoot = child;
			}
		} else return;
	}
	return singleRoot;
}
var getFunctionalFallthrough = (attrs) => {
	let res;
	for (const key in attrs) if (key === "class" || key === "style" || isOn(key)) (res || (res = {}))[key] = attrs[key];
	return res;
};
var filterModelListeners = (attrs, props) => {
	const res = {};
	for (const key in attrs) if (!isModelListener(key) || !(key.slice(9) in props)) res[key] = attrs[key];
	return res;
};
function shouldUpdateComponent(prevVNode, nextVNode, optimized) {
	const { props: prevProps, children: prevChildren, component } = prevVNode;
	const { props: nextProps, children: nextChildren, patchFlag } = nextVNode;
	const emits = component.emitsOptions;
	if (nextVNode.dirs || nextVNode.transition) return true;
	if (optimized && patchFlag >= 0) {
		if (patchFlag & 1024) return true;
		if (patchFlag & 16) {
			if (!prevProps) return !!nextProps;
			return hasPropsChanged(prevProps, nextProps, emits);
		} else if (patchFlag & 8) {
			const dynamicProps = nextVNode.dynamicProps;
			for (let i = 0; i < dynamicProps.length; i++) {
				const key = dynamicProps[i];
				if (hasPropValueChanged(nextProps, prevProps, key) && !isEmitListener(emits, key)) return true;
			}
		}
	} else {
		if (prevChildren || nextChildren) {
			if (!nextChildren || !nextChildren.$stable) return true;
		}
		if (prevProps === nextProps) return false;
		if (!prevProps) return !!nextProps;
		if (!nextProps) return true;
		return hasPropsChanged(prevProps, nextProps, emits);
	}
	return false;
}
function hasPropsChanged(prevProps, nextProps, emitsOptions) {
	const nextKeys = Object.keys(nextProps);
	if (nextKeys.length !== Object.keys(prevProps).length) return true;
	for (let i = 0; i < nextKeys.length; i++) {
		const key = nextKeys[i];
		if (!hasOwn(prevProps, key) || hasPropValueChanged(nextProps, prevProps, key) && !isEmitListener(emitsOptions, key)) return true;
	}
	return false;
}
function hasPropValueChanged(nextProps, prevProps, key) {
	const nextProp = nextProps[key];
	const prevProp = prevProps[key];
	if (key === "style" && isObject(nextProp) && isObject(prevProp)) return !looseEqual(nextProp, prevProp);
	return nextProp !== prevProp;
}
function updateHOCHostEl({ vnode, parent, suspense }, el) {
	while (parent) {
		const root = parent.subTree;
		if (root.suspense && root.suspense.activeBranch === vnode) {
			root.suspense.vnode.el = root.el = el;
			vnode = root;
		}
		if (root === vnode) {
			(vnode = parent.vnode).el = el;
			parent = parent.parent;
		} else break;
	}
	if (suspense && suspense.activeBranch === vnode) suspense.vnode.el = el;
}
var internalObjectProto = {};
var createInternalObject = () => Object.create(internalObjectProto);
var isInternalObject = (obj) => Object.getPrototypeOf(obj) === internalObjectProto;
function initProps(instance, rawProps, isStateful, isSSR = false) {
	const props = {};
	const attrs = createInternalObject();
	instance.propsDefaults = /* @__PURE__ */ Object.create(null);
	setFullProps(instance, rawProps, props, attrs);
	for (const key in instance.propsOptions[0]) if (!(key in props)) props[key] = void 0;
	if (isStateful) instance.props = isSSR ? props : /* @__PURE__ */ shallowReactive(props);
	else if (!instance.type.props) instance.props = attrs;
	else instance.props = props;
	instance.attrs = attrs;
}
function updateProps(instance, rawProps, rawPrevProps, optimized) {
	const { props, attrs, vnode: { patchFlag } } = instance;
	const rawCurrentProps = /* @__PURE__ */ toRaw(props);
	const [options] = instance.propsOptions;
	let hasAttrsChanged = false;
	if ((optimized || patchFlag > 0) && !(patchFlag & 16)) {
		if (patchFlag & 8) {
			const propsToUpdate = instance.vnode.dynamicProps;
			for (let i = 0; i < propsToUpdate.length; i++) {
				let key = propsToUpdate[i];
				if (isEmitListener(instance.emitsOptions, key)) continue;
				const value = rawProps[key];
				if (options) {
					if (hasOwn(attrs, key)) {
						if (value !== attrs[key]) {
							attrs[key] = value;
							hasAttrsChanged = true;
						}
					} else {
						const camelizedKey = camelize(key);
						props[camelizedKey] = resolvePropValue(options, rawCurrentProps, camelizedKey, value, instance, false);
					}
				} else if (value !== attrs[key]) {
					attrs[key] = value;
					hasAttrsChanged = true;
				}
			}
		}
	} else {
		if (setFullProps(instance, rawProps, props, attrs)) hasAttrsChanged = true;
		let kebabKey;
		for (const key in rawCurrentProps) if (!rawProps || !hasOwn(rawProps, key) && ((kebabKey = hyphenate(key)) === key || !hasOwn(rawProps, kebabKey))) {
			if (options) {
				if (rawPrevProps && (rawPrevProps[key] !== void 0 || rawPrevProps[kebabKey] !== void 0)) props[key] = resolvePropValue(options, rawCurrentProps, key, void 0, instance, true);
			} else delete props[key];
		}
		if (attrs !== rawCurrentProps) {
			for (const key in attrs) if (!rawProps || !hasOwn(rawProps, key) && true) {
				delete attrs[key];
				hasAttrsChanged = true;
			}
		}
	}
	if (hasAttrsChanged) trigger(instance.attrs, "set", "");
}
function setFullProps(instance, rawProps, props, attrs) {
	const [options, needCastKeys] = instance.propsOptions;
	let hasAttrsChanged = false;
	let rawCastValues;
	if (rawProps) for (let key in rawProps) {
		if (isReservedProp(key)) continue;
		const value = rawProps[key];
		let camelKey;
		if (options && hasOwn(options, camelKey = camelize(key))) {
			if (!needCastKeys || !needCastKeys.includes(camelKey)) props[camelKey] = value;
			else (rawCastValues || (rawCastValues = {}))[camelKey] = value;
		} else if (!isEmitListener(instance.emitsOptions, key)) {
			if (!(key in attrs) || value !== attrs[key]) {
				attrs[key] = value;
				hasAttrsChanged = true;
			}
		}
	}
	if (needCastKeys) {
		const rawCurrentProps = /* @__PURE__ */ toRaw(props);
		const castValues = rawCastValues || EMPTY_OBJ;
		for (let i = 0; i < needCastKeys.length; i++) {
			const key = needCastKeys[i];
			props[key] = resolvePropValue(options, rawCurrentProps, key, castValues[key], instance, !hasOwn(castValues, key));
		}
	}
	return hasAttrsChanged;
}
function resolvePropValue(options, props, key, value, instance, isAbsent) {
	const opt = options[key];
	if (opt != null) {
		const hasDefault = hasOwn(opt, "default");
		if (hasDefault && value === void 0) {
			const defaultValue = opt.default;
			if (opt.type !== Function && !opt.skipFactory && isFunction(defaultValue)) {
				const { propsDefaults } = instance;
				if (key in propsDefaults) value = propsDefaults[key];
				else {
					const reset = setCurrentInstance(instance);
					value = propsDefaults[key] = defaultValue.call(null, props);
					reset();
				}
			} else value = defaultValue;
			if (instance.ce) instance.ce._setProp(key, value);
		}
		if (opt[0]) {
			if (isAbsent && !hasDefault) value = false;
			else if (opt[1] && (value === "" || value === hyphenate(key))) value = true;
		}
	}
	return value;
}
function normalizePropsOptions(comp, appContext, asMixin = false) {
	const cache = appContext.propsCache;
	const cached = cache.get(comp);
	if (cached) return cached;
	const raw = comp.props;
	const normalized = {};
	const needCastKeys = [];
	if (!raw && true) {
		if (isObject(comp)) cache.set(comp, EMPTY_ARR);
		return EMPTY_ARR;
	}
	if (isArray(raw)) for (let i = 0; i < raw.length; i++) {
		const normalizedKey = camelize(raw[i]);
		if (validatePropName(normalizedKey)) normalized[normalizedKey] = EMPTY_OBJ;
	}
	else if (raw) for (const key in raw) {
		const normalizedKey = camelize(key);
		if (validatePropName(normalizedKey)) {
			const opt = raw[key];
			const prop = normalized[normalizedKey] = isArray(opt) || isFunction(opt) ? { type: opt } : extend({}, opt);
			const propType = prop.type;
			let shouldCast = false;
			let shouldCastTrue = true;
			if (isArray(propType)) for (let index = 0; index < propType.length; ++index) {
				const type = propType[index];
				const typeName = isFunction(type) && type.name;
				if (typeName === "Boolean") {
					shouldCast = true;
					break;
				} else if (typeName === "String") shouldCastTrue = false;
			}
			else shouldCast = isFunction(propType) && propType.name === "Boolean";
			prop[0] = shouldCast;
			prop[1] = shouldCastTrue;
			if (shouldCast || hasOwn(prop, "default")) needCastKeys.push(normalizedKey);
		}
	}
	const res = [normalized, needCastKeys];
	if (isObject(comp)) cache.set(comp, res);
	return res;
}
function validatePropName(key) {
	if (key[0] !== "$" && !isReservedProp(key)) return true;
	return false;
}
var isInternalKey = (key) => key === "_" || key === "_ctx" || key === "$stable";
var normalizeSlotValue = (value) => isArray(value) ? value.map(normalizeVNode) : [normalizeVNode(value)];
var normalizeSlot = (key, rawSlot, ctx) => {
	if (rawSlot._n) return rawSlot;
	const normalized = withCtx((...args) => {
		return normalizeSlotValue(rawSlot(...args));
	}, ctx);
	normalized._c = false;
	return normalized;
};
var normalizeObjectSlots = (rawSlots, slots, instance) => {
	const ctx = rawSlots._ctx;
	for (const key in rawSlots) {
		if (isInternalKey(key)) continue;
		const value = rawSlots[key];
		if (isFunction(value)) slots[key] = normalizeSlot(key, value, ctx);
		else if (value != null) {
			const normalized = normalizeSlotValue(value);
			slots[key] = () => normalized;
		}
	}
};
var normalizeVNodeSlots = (instance, children) => {
	const normalized = normalizeSlotValue(children);
	instance.slots.default = () => normalized;
};
var assignSlots = (slots, children, optimized) => {
	for (const key in children) if (optimized || !isInternalKey(key)) slots[key] = children[key];
};
var initSlots = (instance, children, optimized) => {
	const slots = instance.slots = createInternalObject();
	if (instance.vnode.shapeFlag & 32) {
		const type = children._;
		if (type) {
			assignSlots(slots, children, optimized);
			if (optimized) def(slots, "_", type, true);
		} else normalizeObjectSlots(children, slots);
	} else if (children) normalizeVNodeSlots(instance, children);
};
var updateSlots = (instance, children, optimized) => {
	const { vnode, slots } = instance;
	let needDeletionCheck = true;
	let deletionComparisonTarget = EMPTY_OBJ;
	if (vnode.shapeFlag & 32) {
		const type = children._;
		if (type) {
			if (optimized && type === 1) needDeletionCheck = false;
			else assignSlots(slots, children, optimized);
		} else {
			needDeletionCheck = !children.$stable;
			normalizeObjectSlots(children, slots);
		}
		deletionComparisonTarget = children;
	} else if (children) {
		normalizeVNodeSlots(instance, children);
		deletionComparisonTarget = { default: 1 };
	}
	if (needDeletionCheck) {
		for (const key in slots) if (!isInternalKey(key) && deletionComparisonTarget[key] == null) delete slots[key];
	}
};
var queuePostRenderEffect = queueEffectWithSuspense;
function createRenderer(options) {
	return baseCreateRenderer(options);
}
function baseCreateRenderer(options, createHydrationFns) {
	const target = getGlobalThis();
	target.__VUE__ = true;
	const { insert: hostInsert, remove: hostRemove, patchProp: hostPatchProp, createElement: hostCreateElement, createText: hostCreateText, createComment: hostCreateComment, setText: hostSetText, setElementText: hostSetElementText, parentNode: hostParentNode, nextSibling: hostNextSibling, setScopeId: hostSetScopeId = NOOP, insertStaticContent: hostInsertStaticContent } = options;
	const patch = (n1, n2, container, anchor = null, parentComponent = null, parentSuspense = null, namespace = void 0, slotScopeIds = null, optimized = !!n2.dynamicChildren) => {
		if (n1 === n2) return;
		if (n1 && !isSameVNodeType(n1, n2)) {
			anchor = getNextHostNode(n1);
			unmount(n1, parentComponent, parentSuspense, true);
			n1 = null;
		}
		if (n2.patchFlag === -2) {
			optimized = false;
			n2.dynamicChildren = null;
		}
		if (n2.dynamicChildren && n1 && n1.dynamicChildren && n1.dynamicChildren.hasOnce) {
			if (n2.dynamicChildren === EMPTY_ARR) n2.dynamicChildren = [];
			n2.dynamicChildren.hasOnce = true;
		}
		const { type, ref, shapeFlag } = n2;
		switch (type) {
			case Text:
				processText(n1, n2, container, anchor);
				break;
			case Comment:
				processCommentNode(n1, n2, container, anchor);
				break;
			case Static:
				if (n1 == null) mountStaticNode(n2, container, anchor, namespace);
				break;
			case Fragment:
				processFragment(n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
				break;
			default: if (shapeFlag & 1) processElement(n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
			else if (shapeFlag & 6) processComponent(n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
			else if (shapeFlag & 64) type.process(n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized, internals);
			else if (shapeFlag & 128) type.process(n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized, internals);
		}
		if (ref != null && parentComponent) setRef(ref, n1 && n1.ref, parentSuspense, n2 || n1, !n2);
		else if (ref == null && n1 && n1.ref != null) setRef(n1.ref, null, parentSuspense, n1, true);
	};
	const processText = (n1, n2, container, anchor) => {
		if (n1 == null) hostInsert(n2.el = hostCreateText(n2.children), container, anchor);
		else {
			const el = n2.el = n1.el;
			if (n2.children !== n1.children) hostSetText(el, n2.children);
		}
	};
	const processCommentNode = (n1, n2, container, anchor) => {
		if (n1 == null) hostInsert(n2.el = hostCreateComment(n2.children || ""), container, anchor);
		else n2.el = n1.el;
	};
	const mountStaticNode = (n2, container, anchor, namespace) => {
		[n2.el, n2.anchor] = hostInsertStaticContent(n2.children, container, anchor, namespace, n2.el, n2.anchor);
	};
	const moveStaticNode = ({ el, anchor }, container, nextSibling) => {
		let next;
		while (el && el !== anchor) {
			next = hostNextSibling(el);
			hostInsert(el, container, nextSibling);
			el = next;
		}
		hostInsert(anchor, container, nextSibling);
	};
	const removeStaticNode = ({ el, anchor }) => {
		let next;
		while (el && el !== anchor) {
			next = hostNextSibling(el);
			hostRemove(el);
			el = next;
		}
		hostRemove(anchor);
	};
	const processElement = (n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized) => {
		if (n2.type === "svg") namespace = "svg";
		else if (n2.type === "math") namespace = "mathml";
		if (n1 == null) mountElement(n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
		else {
			const customElement = n1.el && n1.el._isVueCE ? n1.el : null;
			try {
				if (customElement) customElement._beginPatch();
				patchElement(n1, n2, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
			} finally {
				if (customElement) customElement._endPatch();
			}
		}
	};
	const mountElement = (vnode, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized) => {
		let el;
		let vnodeHook;
		const { props, shapeFlag, transition, dirs } = vnode;
		el = vnode.el = hostCreateElement(vnode.type, namespace, props && props.is, props);
		if (shapeFlag & 8) hostSetElementText(el, vnode.children);
		else if (shapeFlag & 16) mountChildren(vnode.children, el, null, parentComponent, parentSuspense, resolveChildrenNamespace(vnode, namespace), slotScopeIds, optimized);
		if (dirs) invokeDirectiveHook(vnode, null, parentComponent, "created");
		setScopeId(el, vnode, vnode.scopeId, slotScopeIds, parentComponent);
		if (props) {
			for (const key in props) if (key !== "value" && !isReservedProp(key)) hostPatchProp(el, key, null, props[key], namespace, parentComponent);
			if ("value" in props) hostPatchProp(el, "value", null, props.value, namespace);
			if (vnodeHook = props.onVnodeBeforeMount) invokeVNodeHook(vnodeHook, parentComponent, vnode);
		}
		if (dirs) invokeDirectiveHook(vnode, null, parentComponent, "beforeMount");
		const needCallTransitionHooks = needTransition(parentSuspense, transition);
		if (needCallTransitionHooks) transition.beforeEnter(el);
		else if (transition && !transition.persisted) el[deferredEnterKey] = true;
		hostInsert(el, container, anchor);
		if ((vnodeHook = props && props.onVnodeMounted) || needCallTransitionHooks || dirs) queuePostRenderEffect(() => {
			try {
				vnodeHook && invokeVNodeHook(vnodeHook, parentComponent, vnode);
				needCallTransitionHooks && transition.enter(el);
				dirs && invokeDirectiveHook(vnode, null, parentComponent, "mounted");
			} finally {}
		}, parentSuspense);
	};
	const setScopeId = (el, vnode, scopeId, slotScopeIds, parentComponent) => {
		if (scopeId) hostSetScopeId(el, scopeId);
		if (slotScopeIds) for (let i = 0; i < slotScopeIds.length; i++) hostSetScopeId(el, slotScopeIds[i]);
		if (parentComponent) {
			let subTree = parentComponent.subTree;
			if (vnode === subTree || isSuspense(subTree.type) && (subTree.ssContent === vnode || subTree.ssFallback === vnode)) {
				const parentVNode = parentComponent.vnode;
				setScopeId(el, parentVNode, parentVNode.scopeId, parentVNode.slotScopeIds, parentComponent.parent);
			}
		}
	};
	const mountChildren = (children, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized, start = 0) => {
		for (let i = start; i < children.length; i++) {
			const child = children[i] = optimized ? cloneIfMounted(children[i]) : normalizeVNode(children[i]);
			patch(null, child, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
		}
	};
	const patchElement = (n1, n2, parentComponent, parentSuspense, namespace, slotScopeIds, optimized) => {
		const el = n2.el = n1.el;
		let { patchFlag, dynamicChildren, dirs } = n2;
		patchFlag |= n1.patchFlag & 16;
		const oldProps = n1.props || EMPTY_OBJ;
		const newProps = n2.props || EMPTY_OBJ;
		let vnodeHook;
		parentComponent && toggleRecurse(parentComponent, false);
		if (vnodeHook = newProps.onVnodeBeforeUpdate) invokeVNodeHook(vnodeHook, parentComponent, n2, n1);
		if (dirs) invokeDirectiveHook(n2, n1, parentComponent, "beforeUpdate");
		parentComponent && toggleRecurse(parentComponent, true);
		if (dynamicChildren && (!n1.dynamicChildren || n1.dynamicChildren.length !== dynamicChildren.length)) {
			patchFlag = 0;
			optimized = false;
			dynamicChildren = null;
		}
		if (oldProps.innerHTML && newProps.innerHTML == null || oldProps.textContent && newProps.textContent == null) hostSetElementText(el, "");
		if (dynamicChildren) patchBlockChildren(n1.dynamicChildren, dynamicChildren, el, parentComponent, parentSuspense, resolveChildrenNamespace(n2, namespace), slotScopeIds);
		else if (!optimized) patchChildren(n1, n2, el, null, parentComponent, parentSuspense, resolveChildrenNamespace(n2, namespace), slotScopeIds, false);
		if (patchFlag > 0) {
			if (patchFlag & 16) patchProps(el, oldProps, newProps, parentComponent, namespace);
			else {
				if (patchFlag & 2) {
					if (oldProps.class !== newProps.class) hostPatchProp(el, "class", null, newProps.class, namespace);
				}
				if (patchFlag & 4) hostPatchProp(el, "style", oldProps.style, newProps.style, namespace);
				if (patchFlag & 8) {
					const propsToUpdate = n2.dynamicProps;
					for (let i = 0; i < propsToUpdate.length; i++) {
						const key = propsToUpdate[i];
						const prev = oldProps[key];
						const next = newProps[key];
						if (next !== prev || key === "value") hostPatchProp(el, key, prev, next, namespace, parentComponent);
					}
				}
			}
			if (patchFlag & 1) {
				if (n1.children !== n2.children) hostSetElementText(el, n2.children);
			}
		} else if (!optimized && dynamicChildren == null) patchProps(el, oldProps, newProps, parentComponent, namespace);
		if ((vnodeHook = newProps.onVnodeUpdated) || dirs) queuePostRenderEffect(() => {
			vnodeHook && invokeVNodeHook(vnodeHook, parentComponent, n2, n1);
			dirs && invokeDirectiveHook(n2, n1, parentComponent, "updated");
		}, parentSuspense);
	};
	const patchBlockChildren = (oldChildren, newChildren, fallbackContainer, parentComponent, parentSuspense, namespace, slotScopeIds) => {
		for (let i = 0; i < newChildren.length; i++) {
			const oldVNode = oldChildren[i];
			const newVNode = newChildren[i];
			const oldEl = oldVNode.el || resolveAsyncComponentPlaceholder(oldVNode);
			const container = oldEl && (oldVNode.type === Fragment || !isSameVNodeType(oldVNode, newVNode) || oldVNode.shapeFlag & 198) ? hostParentNode(oldEl) : fallbackContainer;
			patch(oldVNode, newVNode, container, null, parentComponent, parentSuspense, namespace, slotScopeIds, true);
		}
	};
	const patchProps = (el, oldProps, newProps, parentComponent, namespace) => {
		if (oldProps !== newProps) {
			if (oldProps !== EMPTY_OBJ) {
				for (const key in oldProps) if (!isReservedProp(key) && !(key in newProps)) hostPatchProp(el, key, oldProps[key], null, namespace, parentComponent);
			}
			for (const key in newProps) {
				if (isReservedProp(key)) continue;
				const next = newProps[key];
				const prev = oldProps[key];
				if (next !== prev && key !== "value") hostPatchProp(el, key, prev, next, namespace, parentComponent);
			}
			if ("value" in newProps) hostPatchProp(el, "value", oldProps.value, newProps.value, namespace);
		}
	};
	const processFragment = (n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized) => {
		const fragmentStartAnchor = n2.el = n1 ? n1.el : hostCreateText("");
		const fragmentEndAnchor = n2.anchor = n1 ? n1.anchor : hostCreateText("");
		let { patchFlag, dynamicChildren, slotScopeIds: fragmentSlotScopeIds } = n2;
		if (fragmentSlotScopeIds) slotScopeIds = slotScopeIds ? slotScopeIds.concat(fragmentSlotScopeIds) : fragmentSlotScopeIds;
		if (n1 == null) {
			hostInsert(fragmentStartAnchor, container, anchor);
			hostInsert(fragmentEndAnchor, container, anchor);
			mountChildren(n2.children || [], container, fragmentEndAnchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
		} else if (patchFlag > 0 && patchFlag & 64 && dynamicChildren && n1.dynamicChildren && n1.dynamicChildren.length === dynamicChildren.length) {
			patchBlockChildren(n1.dynamicChildren, dynamicChildren, container, parentComponent, parentSuspense, namespace, slotScopeIds);
			if (n2.key != null || parentComponent && n2 === parentComponent.subTree) traverseStaticChildren(n1, n2, true);
		} else patchChildren(n1, n2, container, fragmentEndAnchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
	};
	const processComponent = (n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized) => {
		n2.slotScopeIds = slotScopeIds;
		if (n1 == null) {
			if (n2.shapeFlag & 512) parentComponent.ctx.activate(n2, container, anchor, namespace, optimized);
			else mountComponent(n2, container, anchor, parentComponent, parentSuspense, namespace, optimized);
		} else updateComponent(n1, n2, optimized);
	};
	const mountComponent = (initialVNode, container, anchor, parentComponent, parentSuspense, namespace, optimized) => {
		const instance = initialVNode.component = createComponentInstance(initialVNode, parentComponent, parentSuspense);
		if (isKeepAlive(initialVNode)) instance.ctx.renderer = internals;
		setupComponent(instance, false, optimized);
		if (instance.asyncDep) {
			parentSuspense && parentSuspense.registerDep(instance, setupRenderEffect, optimized, namespace);
			if (!initialVNode.el) {
				const placeholder = instance.subTree = createVNode(Comment);
				processCommentNode(null, placeholder, container, anchor);
				initialVNode.placeholder = placeholder.el;
			}
		} else setupRenderEffect(instance, initialVNode, container, anchor, parentSuspense, namespace, optimized);
	};
	const updateComponent = (n1, n2, optimized) => {
		const instance = n2.component = n1.component;
		if (shouldUpdateComponent(n1, n2, optimized)) {
			if (instance.asyncDep && !instance.asyncResolved) {
				n2.el = n1.el;
				n2.placeholder = n1.placeholder;
				updateComponentPreRender(instance, n2, optimized);
				return;
			} else {
				instance.next = n2;
				instance.update();
			}
		} else {
			n2.el = n1.el;
			n2.placeholder = n1.placeholder;
			instance.vnode = n2;
		}
	};
	const setupRenderEffect = (instance, initialVNode, container, anchor, parentSuspense, namespace, optimized) => {
		const componentUpdateFn = () => {
			if (!instance.isMounted) {
				let vnodeHook;
				const { el, props } = initialVNode;
				const { bm, m, parent, root, type } = instance;
				const isAsyncWrapperVNode = isAsyncWrapper(initialVNode);
				toggleRecurse(instance, false);
				if (bm) invokeArrayFns(bm);
				if (!isAsyncWrapperVNode && (vnodeHook = props && props.onVnodeBeforeMount)) invokeVNodeHook(vnodeHook, parent, initialVNode);
				toggleRecurse(instance, true);
				if (el && hydrateNode) {
					const hydrateSubTree = () => {
						instance.subTree = renderComponentRoot(instance);
						hydrateNode(el, instance.subTree, instance, parentSuspense, null);
					};
					if (isAsyncWrapperVNode && type.__asyncHydrate) type.__asyncHydrate(el, instance, hydrateSubTree);
					else hydrateSubTree();
				} else {
					if (root.ce && root.ce._hasShadowRoot()) root.ce._injectChildStyle(type, instance.parent ? instance.parent.type : void 0);
					const subTree = instance.subTree = renderComponentRoot(instance);
					patch(null, subTree, container, anchor, instance, parentSuspense, namespace);
					initialVNode.el = subTree.el;
				}
				if (m) queuePostRenderEffect(m, parentSuspense);
				if (!isAsyncWrapperVNode && (vnodeHook = props && props.onVnodeMounted)) {
					const scopedInitialVNode = initialVNode;
					queuePostRenderEffect(() => invokeVNodeHook(vnodeHook, parent, scopedInitialVNode), parentSuspense);
				}
				if (initialVNode.shapeFlag & 256 || parent && isAsyncWrapper(parent.vnode) && parent.vnode.shapeFlag & 256) instance.a && queuePostRenderEffect(instance.a, parentSuspense);
				instance.isMounted = true;
				initialVNode = container = anchor = null;
			} else {
				let { next, bu, u, parent, vnode } = instance;
				{
					const unresolvedAsyncRoot = locateUnresolvedAsyncRoot(instance);
					if (unresolvedAsyncRoot) {
						if (next) {
							next.el = vnode.el;
							updateComponentPreRender(instance, next, optimized);
						}
						unresolvedAsyncRoot.asyncDep.then(() => {
							const retry = () => {
								if (instance.job.flags & 8) return;
								if (parentSuspense && parentSuspense.pendingBranch) queuePostRenderEffect(retry, parentSuspense);
								else update();
							};
							retry.flags = 48;
							queuePostRenderEffect(retry, parentSuspense);
						});
						return;
					}
				}
				let originNext = next;
				let vnodeHook;
				toggleRecurse(instance, false);
				if (next) {
					next.el = vnode.el;
					updateComponentPreRender(instance, next, optimized);
				} else next = vnode;
				if (bu) invokeArrayFns(bu);
				if (vnodeHook = next.props && next.props.onVnodeBeforeUpdate) invokeVNodeHook(vnodeHook, parent, next, vnode);
				toggleRecurse(instance, true);
				const nextTree = renderComponentRoot(instance);
				const prevTree = instance.subTree;
				instance.subTree = nextTree;
				patch(prevTree, nextTree, hostParentNode(prevTree.el || resolveAsyncComponentPlaceholder(prevTree)), getNextHostNode(prevTree), instance, parentSuspense, namespace);
				next.el = nextTree.el;
				if (originNext === null) updateHOCHostEl(instance, nextTree.el);
				if (u) queuePostRenderEffect(u, parentSuspense);
				if (vnodeHook = next.props && next.props.onVnodeUpdated) queuePostRenderEffect(() => invokeVNodeHook(vnodeHook, parent, next, vnode), parentSuspense);
			}
		};
		instance.scope.on();
		const effect = instance.effect = new ReactiveEffect(componentUpdateFn);
		instance.scope.off();
		const update = instance.update = effect.run.bind(effect);
		const job = instance.job = effect.runIfDirty.bind(effect);
		job.i = instance;
		job.id = instance.uid;
		effect.scheduler = () => queueJob(job);
		toggleRecurse(instance, true);
		update();
	};
	const updateComponentPreRender = (instance, nextVNode, optimized) => {
		nextVNode.component = instance;
		const prevProps = instance.vnode.props;
		instance.vnode = nextVNode;
		instance.next = null;
		updateProps(instance, nextVNode.props, prevProps, optimized);
		updateSlots(instance, nextVNode.children, optimized);
		pauseTracking();
		flushPreFlushCbs(instance);
		resetTracking();
	};
	const patchChildren = (n1, n2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized = false) => {
		const c1 = n1 && n1.children;
		const prevShapeFlag = n1 ? n1.shapeFlag : 0;
		const c2 = n2.children;
		const { patchFlag, shapeFlag } = n2;
		if (patchFlag > 0) {
			if (patchFlag & 128) {
				patchKeyedChildren(c1, c2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
				return;
			} else if (patchFlag & 256) {
				patchUnkeyedChildren(c1, c2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
				return;
			}
		}
		if (shapeFlag & 8) {
			if (prevShapeFlag & 16) unmountChildren(c1, parentComponent, parentSuspense);
			if (c2 !== c1) hostSetElementText(container, c2);
		} else if (prevShapeFlag & 16) {
			if (shapeFlag & 16) patchKeyedChildren(c1, c2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
			else unmountChildren(c1, parentComponent, parentSuspense, true);
		} else {
			if (prevShapeFlag & 8) hostSetElementText(container, "");
			if (shapeFlag & 16) mountChildren(c2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
		}
	};
	const patchUnkeyedChildren = (c1, c2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized) => {
		c1 = c1 || EMPTY_ARR;
		c2 = c2 || EMPTY_ARR;
		const oldLength = c1.length;
		const newLength = c2.length;
		const commonLength = Math.min(oldLength, newLength);
		let i = 0;
		for (; i < commonLength; i++) {
			const nextChild = c2[i] = optimized ? cloneIfMounted(c2[i]) : normalizeVNode(c2[i]);
			patch(c1[i], nextChild, container, null, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
		}
		if (oldLength > newLength) unmountChildren(c1, parentComponent, parentSuspense, true, false, commonLength);
		else mountChildren(c2, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized, commonLength);
	};
	const patchKeyedChildren = (c1, c2, container, parentAnchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized) => {
		let i = 0;
		const l2 = c2.length;
		let e1 = c1.length - 1;
		let e2 = l2 - 1;
		while (i <= e1 && i <= e2) {
			const n1 = c1[i];
			const n2 = c2[i] = optimized ? cloneIfMounted(c2[i]) : normalizeVNode(c2[i]);
			if (isSameVNodeType(n1, n2)) patch(n1, n2, container, null, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
			else break;
			i++;
		}
		while (i <= e1 && i <= e2) {
			const n1 = c1[e1];
			const n2 = c2[e2] = optimized ? cloneIfMounted(c2[e2]) : normalizeVNode(c2[e2]);
			if (isSameVNodeType(n1, n2)) patch(n1, n2, container, null, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
			else break;
			e1--;
			e2--;
		}
		if (i > e1) {
			if (i <= e2) {
				const nextPos = e2 + 1;
				const anchor = nextPos < l2 ? c2[nextPos].el : parentAnchor;
				while (i <= e2) {
					patch(null, c2[i] = optimized ? cloneIfMounted(c2[i]) : normalizeVNode(c2[i]), container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
					i++;
				}
			}
		} else if (i > e2) while (i <= e1) {
			unmount(c1[i], parentComponent, parentSuspense, true);
			i++;
		}
		else {
			const s1 = i;
			const s2 = i;
			const keyToNewIndexMap = /* @__PURE__ */ new Map();
			for (i = s2; i <= e2; i++) {
				const nextChild = c2[i] = optimized ? cloneIfMounted(c2[i]) : normalizeVNode(c2[i]);
				if (nextChild.key != null) keyToNewIndexMap.set(nextChild.key, i);
			}
			let j;
			let patched = 0;
			const toBePatched = e2 - s2 + 1;
			let moved = false;
			let maxNewIndexSoFar = 0;
			const newIndexToOldIndexMap = new Array(toBePatched);
			for (i = 0; i < toBePatched; i++) newIndexToOldIndexMap[i] = 0;
			for (i = s1; i <= e1; i++) {
				const prevChild = c1[i];
				if (patched >= toBePatched) {
					unmount(prevChild, parentComponent, parentSuspense, true);
					continue;
				}
				let newIndex;
				if (prevChild.key != null) newIndex = keyToNewIndexMap.get(prevChild.key);
				else for (j = s2; j <= e2; j++) if (newIndexToOldIndexMap[j - s2] === 0 && isSameVNodeType(prevChild, c2[j])) {
					newIndex = j;
					break;
				}
				if (newIndex === void 0) unmount(prevChild, parentComponent, parentSuspense, true);
				else {
					newIndexToOldIndexMap[newIndex - s2] = i + 1;
					if (newIndex >= maxNewIndexSoFar) maxNewIndexSoFar = newIndex;
					else moved = true;
					patch(prevChild, c2[newIndex], container, null, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
					patched++;
				}
			}
			const increasingNewIndexSequence = moved ? getSequence(newIndexToOldIndexMap) : EMPTY_ARR;
			j = increasingNewIndexSequence.length - 1;
			for (i = toBePatched - 1; i >= 0; i--) {
				const nextIndex = s2 + i;
				const nextChild = c2[nextIndex];
				const anchorVNode = c2[nextIndex + 1];
				const anchor = nextIndex + 1 < l2 ? anchorVNode.el || resolveAsyncComponentPlaceholder(anchorVNode) : parentAnchor;
				if (newIndexToOldIndexMap[i] === 0) patch(null, nextChild, container, anchor, parentComponent, parentSuspense, namespace, slotScopeIds, optimized);
				else if (moved) {
					if (j < 0 || i !== increasingNewIndexSequence[j]) move(nextChild, container, anchor, 2);
					else j--;
				}
			}
		}
	};
	const move = (vnode, container, anchor, moveType, parentSuspense = null) => {
		const { el, type, transition, children, shapeFlag } = vnode;
		if (shapeFlag & 6) {
			move(vnode.component.subTree, container, anchor, moveType);
			return;
		}
		if (shapeFlag & 128) {
			vnode.suspense.move(container, anchor, moveType);
			return;
		}
		if (shapeFlag & 64) {
			type.move(vnode, container, anchor, internals);
			return;
		}
		if (type === Fragment) {
			hostInsert(el, container, anchor);
			for (let i = 0; i < children.length; i++) move(children[i], container, anchor, moveType);
			hostInsert(vnode.anchor, container, anchor);
			return;
		}
		if (type === Static) {
			moveStaticNode(vnode, container, anchor);
			return;
		}
		if (moveType !== 2 && shapeFlag & 1 && transition) {
			if (moveType === 0) {
				if (transition.persisted && !el[leaveCbKey]) hostInsert(el, container, anchor);
				else {
					transition.beforeEnter(el);
					hostInsert(el, container, anchor);
					queuePostRenderEffect(() => transition.enter(el), parentSuspense);
				}
			} else {
				const { leave, delayLeave, afterLeave } = transition;
				const remove2 = () => {
					if (vnode.ctx.isUnmounted) hostRemove(el);
					else hostInsert(el, container, anchor);
				};
				const performLeave = () => {
					const wasLeaving = el._isLeaving || !!el[leaveCbKey];
					if (el._isLeaving) el[leaveCbKey](true);
					if (transition.persisted && !wasLeaving) remove2();
					else leave(el, () => {
						remove2();
						afterLeave && afterLeave();
					});
				};
				if (delayLeave) delayLeave(el, remove2, performLeave);
				else performLeave();
			}
		} else hostInsert(el, container, anchor);
	};
	const unmount = (vnode, parentComponent, parentSuspense, doRemove = false, optimized = false) => {
		const { type, props, ref, children, dynamicChildren, shapeFlag, patchFlag, dirs, cacheIndex, memo } = vnode;
		if (patchFlag === -2 || dynamicChildren && dynamicChildren.hasOnce) optimized = false;
		if (ref != null) {
			pauseTracking();
			setRef(ref, null, parentSuspense, vnode, true);
			resetTracking();
		}
		if (cacheIndex != null && (!vnode.ctx || vnode.ctx === parentComponent)) parentComponent.renderCache[cacheIndex] = void 0;
		if (shapeFlag & 256 && parentComponent.ctx.deactivate(vnode)) return;
		const shouldInvokeDirs = shapeFlag & 1 && dirs;
		const shouldInvokeVnodeHook = !isAsyncWrapper(vnode);
		let vnodeHook;
		if (shouldInvokeVnodeHook && (vnodeHook = props && props.onVnodeBeforeUnmount)) invokeVNodeHook(vnodeHook, parentComponent, vnode);
		if (shapeFlag & 6) unmountComponent(vnode.component, parentSuspense, doRemove);
		else {
			if (shapeFlag & 128) {
				vnode.suspense.unmount(parentSuspense, doRemove);
				return;
			}
			if (shouldInvokeDirs) invokeDirectiveHook(vnode, null, parentComponent, "beforeUnmount");
			if (shapeFlag & 64) vnode.type.remove(vnode, parentComponent, parentSuspense, internals, doRemove);
			else if (dynamicChildren && !dynamicChildren.hasOnce && (type !== Fragment || patchFlag > 0 && patchFlag & 64)) unmountChildren(dynamicChildren, parentComponent, parentSuspense, false, true);
			else if (type === Fragment && patchFlag & 384 || !optimized && shapeFlag & 16) unmountChildren(children, parentComponent, parentSuspense);
			if (doRemove) remove(vnode);
		}
		const shouldInvalidateMemo = memo != null && cacheIndex == null;
		if (shouldInvokeVnodeHook && (vnodeHook = props && props.onVnodeUnmounted) || shouldInvokeDirs || shouldInvalidateMemo) queuePostRenderEffect(() => {
			vnodeHook && invokeVNodeHook(vnodeHook, parentComponent, vnode);
			shouldInvokeDirs && invokeDirectiveHook(vnode, null, parentComponent, "unmounted");
			if (shouldInvalidateMemo) vnode.el = null;
		}, parentSuspense);
	};
	const remove = (vnode) => {
		const { type, el, anchor, transition } = vnode;
		const isFragment = type === Fragment;
		if (isFragment && !transition) {
			removeFragment(el, anchor);
			return;
		}
		if (type === Static) {
			removeStaticNode(vnode);
			if (transition && !transition.persisted && transition.afterLeave) transition.afterLeave();
			return;
		}
		const leavingNode = isFragment ? getTransitionRoot(vnode) : vnode;
		const performRemove = () => {
			if (isFragment) {
				if (hostParentNode(el)) removeFragment(el, anchor);
			} else hostRemove(el);
			if (transition && !transition.persisted && transition.afterLeave) transition.afterLeave();
		};
		if (leavingNode && leavingNode.shapeFlag & 1 && transition && !transition.persisted) {
			const { leave, delayLeave } = transition;
			const leavingEl = leavingNode.el;
			const performLeave = () => leave(leavingEl, performRemove);
			if (delayLeave) delayLeave(leavingEl, performRemove, performLeave);
			else performLeave();
		} else performRemove();
	};
	const removeFragment = (cur, end) => {
		let next;
		while (cur !== end) {
			next = hostNextSibling(cur);
			hostRemove(cur);
			cur = next;
		}
		hostRemove(end);
	};
	const unmountComponent = (instance, parentSuspense, doRemove) => {
		const { bum, scope, job, subTree, um, m, a } = instance;
		invalidateMount(m);
		invalidateMount(a);
		if (bum) invokeArrayFns(bum);
		scope.stop();
		if (job) {
			job.flags |= 8;
			unmount(subTree, instance, parentSuspense, doRemove);
		} else if (subTree) {
			subTree.transition = instance.vnode.transition;
			unmount(subTree, instance, parentSuspense, doRemove);
		}
		if (um) queuePostRenderEffect(um, parentSuspense);
		const markUnmounted = () => {
			instance.isUnmounted = true;
		};
		markUnmounted.flags = 16;
		queuePostRenderEffect(markUnmounted, parentSuspense);
	};
	const unmountChildren = (children, parentComponent, parentSuspense, doRemove = false, optimized = false, start = 0) => {
		for (let i = start; i < children.length; i++) unmount(children[i], parentComponent, parentSuspense, doRemove, optimized);
	};
	const getNextHostNode = (vnode) => {
		if (vnode.shapeFlag & 6) return getNextHostNode(vnode.component.subTree);
		if (vnode.shapeFlag & 128) return vnode.suspense.next();
		const el = hostNextSibling(vnode.anchor || vnode.el);
		const teleportEnd = el && el[TeleportEndKey];
		return teleportEnd ? hostNextSibling(teleportEnd) : el;
	};
	const render = (vnode, container, namespace) => {
		flushOnAppMount(() => {
			if (vnode == null) {
				if (container._vnode) unmount(container._vnode, null, null, true);
			} else patch(container._vnode || null, vnode, container, null, null, null, namespace);
			container._vnode = vnode;
		}, vnode && container._vnode ? void 0 : vnode && vnode.component ? vnode.component.uid : getNextUid());
	};
	const internals = {
		p: patch,
		um: unmount,
		m: move,
		r: remove,
		mt: mountComponent,
		mc: mountChildren,
		pc: patchChildren,
		pbc: patchBlockChildren,
		n: getNextHostNode,
		o: options
	};
	let hydrate;
	let hydrateNode;
	if (createHydrationFns) [hydrate, hydrateNode] = createHydrationFns(internals);
	return {
		render,
		hydrate,
		createApp: createAppAPI(render, hydrate)
	};
}
function resolveChildrenNamespace({ type, props }, currentNamespace) {
	return currentNamespace === "svg" && type === "foreignObject" || currentNamespace === "mathml" && type === "annotation-xml" && props && props.encoding && props.encoding.includes("html") ? void 0 : currentNamespace;
}
function toggleRecurse({ effect, job }, allowed) {
	if (allowed) {
		effect.flags |= 32;
		job.flags |= 4;
	} else {
		effect.flags &= -33;
		job.flags &= -5;
	}
}
function needTransition(parentSuspense, transition) {
	return (!parentSuspense || parentSuspense && !parentSuspense.pendingBranch) && transition && !transition.persisted;
}
function traverseStaticChildren(n1, n2, shallow = false) {
	const ch1 = n1.children;
	const ch2 = n2.children;
	if (isArray(ch1) && isArray(ch2)) for (let i = 0; i < ch1.length; i++) {
		const c1 = ch1[i];
		let c2 = ch2[i];
		if (c2.shapeFlag & 1 && !c2.dynamicChildren) {
			if (c2.patchFlag <= 0 || c2.patchFlag === 32) {
				c2 = ch2[i] = cloneIfMounted(ch2[i]);
				c2.el = c1.el;
			}
			if (!shallow && c2.patchFlag !== -2) traverseStaticChildren(c1, c2);
		}
		if (c2.type === Text) {
			if (c2.patchFlag === -1) c2 = ch2[i] = cloneIfMounted(c2);
			c2.el = c1.el;
		}
		if (c2.type === Comment && !c2.el) c2.el = c1.el;
	}
}
function getSequence(arr) {
	const p = arr.slice();
	const result = [0];
	let i, j, u, v, c;
	const len = arr.length;
	for (i = 0; i < len; i++) {
		const arrI = arr[i];
		if (arrI !== 0) {
			j = result[result.length - 1];
			if (arr[j] < arrI) {
				p[i] = j;
				result.push(i);
				continue;
			}
			u = 0;
			v = result.length - 1;
			while (u < v) {
				c = u + v >> 1;
				if (arr[result[c]] < arrI) u = c + 1;
				else v = c;
			}
			if (arrI < arr[result[u]]) {
				if (u > 0) p[i] = result[u - 1];
				result[u] = i;
			}
		}
	}
	u = result.length;
	v = result[u - 1];
	while (u-- > 0) {
		result[u] = v;
		v = p[v];
	}
	return result;
}
function locateUnresolvedAsyncRoot(instance) {
	const subComponent = instance.subTree.component;
	if (subComponent) {
		if (subComponent.asyncDep && !subComponent.asyncResolved) return subComponent;
		else return locateUnresolvedAsyncRoot(subComponent);
	}
}
function invalidateMount(hooks) {
	if (hooks) for (let i = 0; i < hooks.length; i++) hooks[i].flags |= 8;
}
function resolveAsyncComponentPlaceholder(anchorVnode) {
	if (anchorVnode.placeholder) return anchorVnode.placeholder;
	const instance = anchorVnode.component;
	if (instance) return resolveAsyncComponentPlaceholder(instance.subTree);
	const suspense = anchorVnode.suspense;
	if (suspense && suspense.activeBranch) return resolveAsyncComponentPlaceholder(suspense.activeBranch);
	return null;
}
var isSuspense = (type) => type.__isSuspense;
var deferredEnterKey = /* @__PURE__ */ Symbol("_deferredEnter");
function queueEffectWithSuspense(fn, suspense) {
	if (suspense && suspense.pendingBranch) {
		if (isArray(fn)) suspense.effects.push(...fn);
		else suspense.effects.push(fn);
	} else queuePostFlushCb(fn);
}
var Fragment = /* @__PURE__ */ Symbol.for("v-fgt");
var Text = /* @__PURE__ */ Symbol.for("v-txt");
var Comment = /* @__PURE__ */ Symbol.for("v-cmt");
var Static = /* @__PURE__ */ Symbol.for("v-stc");
var blockStack = [];
var currentBlock = null;
function openBlock(disableTracking = false) {
	blockStack.push(currentBlock = disableTracking ? null : []);
}
function closeBlock() {
	blockStack.pop();
	currentBlock = blockStack[blockStack.length - 1] || null;
}
var isBlockTreeEnabled = 1;
function setBlockTracking(value, inVOnce = false) {
	isBlockTreeEnabled += value;
	if (value < 0 && currentBlock && inVOnce) currentBlock.hasOnce = true;
}
function setupBlock(vnode) {
	vnode.dynamicChildren = isBlockTreeEnabled > 0 ? currentBlock || EMPTY_ARR : null;
	closeBlock();
	if (isBlockTreeEnabled > 0 && currentBlock) currentBlock.push(vnode);
	return vnode;
}
function createElementBlock(type, props, children, patchFlag, dynamicProps, shapeFlag) {
	return setupBlock(createBaseVNode(type, props, children, patchFlag, dynamicProps, shapeFlag, true));
}
function createBlock(type, props, children, patchFlag, dynamicProps) {
	return setupBlock(createVNode(type, props, children, patchFlag, dynamicProps, true));
}
function isVNode(value) {
	return value ? value.__v_isVNode === true : false;
}
function isSameVNodeType(n1, n2) {
	return n1.type === n2.type && n1.key === n2.key;
}
var normalizeKey = ({ key }) => key != null ? key : null;
var normalizeRef = ({ ref, ref_key, ref_for }) => {
	if (typeof ref === "number") ref = "" + ref;
	return ref != null ? isString(ref) || /* @__PURE__ */ isRef(ref) || isFunction(ref) ? {
		i: currentRenderingInstance,
		r: ref,
		k: ref_key,
		f: !!ref_for
	} : ref : null;
};
function createBaseVNode(type, props = null, children = null, patchFlag = 0, dynamicProps = null, shapeFlag = type === Fragment ? 0 : 1, isBlockNode = false, needFullChildrenNormalization = false) {
	const vnode = {
		__v_isVNode: true,
		__v_skip: true,
		type,
		props,
		key: props && normalizeKey(props),
		ref: props && normalizeRef(props),
		scopeId: currentScopeId,
		slotScopeIds: null,
		children,
		component: null,
		suspense: null,
		ssContent: null,
		ssFallback: null,
		dirs: null,
		transition: null,
		el: null,
		anchor: null,
		target: null,
		targetStart: null,
		targetAnchor: null,
		staticCount: 0,
		shapeFlag,
		patchFlag,
		dynamicProps,
		dynamicChildren: null,
		appContext: null,
		ctx: currentRenderingInstance
	};
	if (needFullChildrenNormalization) {
		normalizeChildren(vnode, children);
		if (shapeFlag & 128) type.normalize(vnode);
	} else if (children) vnode.shapeFlag |= isString(children) ? 8 : 16;
	if (isBlockTreeEnabled > 0 && !isBlockNode && currentBlock && (vnode.patchFlag > 0 || shapeFlag & 6) && vnode.patchFlag !== 32) currentBlock.push(vnode);
	return vnode;
}
var createVNode = _createVNode;
function _createVNode(type, props = null, children = null, patchFlag = 0, dynamicProps = null, isBlockNode = false) {
	if (!type || type === NULL_DYNAMIC_COMPONENT) type = Comment;
	if (isVNode(type)) {
		const cloned = cloneVNode(type, props, true);
		if (children) normalizeChildren(cloned, children);
		if (isBlockTreeEnabled > 0 && !isBlockNode && currentBlock) {
			if (cloned.shapeFlag & 6) currentBlock[currentBlock.indexOf(type)] = cloned;
			else currentBlock.push(cloned);
		}
		cloned.patchFlag = -2;
		return cloned;
	}
	if (isClassComponent(type)) type = type.__vccOpts;
	if (props) {
		props = guardReactiveProps(props);
		let { class: klass, style } = props;
		if (klass && !isString(klass)) props.class = normalizeClass(klass);
		if (isObject(style)) {
			if (/* @__PURE__ */ isProxy(style) && !isArray(style)) style = extend({}, style);
			props.style = normalizeStyle(style);
		}
	}
	const shapeFlag = isString(type) ? 1 : isSuspense(type) ? 128 : isTeleport(type) ? 64 : isObject(type) ? 4 : isFunction(type) ? 2 : 0;
	return createBaseVNode(type, props, children, patchFlag, dynamicProps, shapeFlag, isBlockNode, true);
}
function guardReactiveProps(props) {
	if (!props) return null;
	if (/* @__PURE__ */ isProxy(props)) return extend({}, props);
	return isInternalObject(props) ? extend({}, props[rawAttrsKey] || props) : props;
}
function cloneVNode(vnode, extraProps, mergeRef = false, cloneTransition = false) {
	const { props, ref, patchFlag, children, transition } = vnode;
	const mergedProps = extraProps ? mergeProps(props || {}, extraProps) : props;
	const cloned = {
		__v_isVNode: true,
		__v_skip: true,
		type: vnode.type,
		props: mergedProps,
		key: mergedProps && normalizeKey(mergedProps),
		ref: extraProps && extraProps.ref ? mergeRef && ref ? isArray(ref) ? ref.concat(normalizeRef(extraProps)) : [ref, normalizeRef(extraProps)] : normalizeRef(extraProps) : ref,
		scopeId: vnode.scopeId,
		slotScopeIds: vnode.slotScopeIds,
		children,
		target: vnode.target,
		targetStart: vnode.targetStart,
		targetAnchor: vnode.targetAnchor,
		staticCount: vnode.staticCount,
		shapeFlag: vnode.shapeFlag,
		patchFlag: extraProps && vnode.type !== Fragment ? patchFlag === -1 ? 16 : patchFlag | 16 : patchFlag,
		dynamicProps: vnode.dynamicProps,
		dynamicChildren: vnode.dynamicChildren,
		appContext: vnode.appContext,
		dirs: vnode.dirs,
		transition,
		component: vnode.component,
		suspense: vnode.suspense,
		ssContent: vnode.ssContent && cloneVNode(vnode.ssContent),
		ssFallback: vnode.ssFallback && cloneVNode(vnode.ssFallback),
		placeholder: vnode.placeholder,
		el: vnode.el,
		anchor: vnode.anchor,
		ctx: vnode.ctx,
		ce: vnode.ce,
		cacheIndex: vnode.cacheIndex
	};
	if (transition && cloneTransition) setTransitionHooks(cloned, transition.clone(cloned));
	return cloned;
}
function createTextVNode(text = " ", flag = 0) {
	return createVNode(Text, null, text, flag);
}
function createCommentVNode(text = "", asBlock = false) {
	return asBlock ? (openBlock(), createBlock(Comment, null, text)) : createVNode(Comment, null, text);
}
function normalizeVNode(child) {
	if (child == null || typeof child === "boolean") return createVNode(Comment);
	else if (isArray(child)) return createVNode(Fragment, null, child.slice());
	else if (isVNode(child)) return cloneIfMounted(child);
	else return createVNode(Text, null, String(child));
}
function cloneIfMounted(child) {
	return child.el === null && child.patchFlag !== -1 || child.memo ? child : cloneVNode(child);
}
function normalizeChildren(vnode, children) {
	let type = 0;
	const { shapeFlag } = vnode;
	if (children == null) children = null;
	else if (isArray(children)) type = 16;
	else if (typeof children === "object") {
		if (shapeFlag & 65) {
			const slot = children.default;
			if (slot) {
				slot._c && (slot._d = false);
				normalizeChildren(vnode, slot());
				slot._c && (slot._d = true);
			}
			return;
		} else {
			type = 32;
			const slotFlag = children._;
			if (!slotFlag && !isInternalObject(children)) children._ctx = currentRenderingInstance;
			else if (slotFlag === 3 && currentRenderingInstance) {
				if (currentRenderingInstance.slots._ === 1) children._ = 1;
				else {
					children._ = 2;
					vnode.patchFlag |= 1024;
				}
			}
		}
	} else if (isFunction(children)) {
		if (shapeFlag & 65) {
			normalizeChildren(vnode, { default: children });
			return;
		}
		children = {
			default: children,
			_ctx: currentRenderingInstance
		};
		type = 32;
	} else {
		children = String(children);
		if (shapeFlag & 64) {
			type = 16;
			children = [createTextVNode(children)];
		} else type = 8;
	}
	vnode.children = children;
	vnode.shapeFlag |= type;
}
function mergeProps(...args) {
	const ret = {};
	for (let i = 0; i < args.length; i++) {
		const toMerge = args[i];
		for (const key in toMerge) if (key === "class") {
			if (ret.class !== toMerge.class) ret.class = normalizeClass([ret.class, toMerge.class]);
		} else if (key === "style") ret.style = normalizeStyle([ret.style, toMerge.style]);
		else if (isOn(key)) {
			const existing = ret[key];
			const incoming = toMerge[key];
			if (incoming && existing !== incoming && !(isArray(existing) && existing.includes(incoming))) ret[key] = existing ? [].concat(existing, incoming) : incoming;
			else if (incoming == null && existing == null && !isModelListener(key)) ret[key] = incoming;
		} else if (key !== "") ret[key] = toMerge[key];
	}
	return ret;
}
function invokeVNodeHook(hook, instance, vnode, prevVNode = null) {
	callWithAsyncErrorHandling(hook, instance, 7, [vnode, prevVNode]);
}
var emptyAppContext = /* @__PURE__ */ createAppContext();
var uid = 0;
function getNextUid() {
	return uid;
}
function createComponentInstance(vnode, parent, suspense) {
	const type = vnode.type;
	const appContext = (parent ? parent.appContext : vnode.appContext) || emptyAppContext;
	const instance = {
		uid: uid++,
		vnode,
		type,
		parent,
		appContext,
		root: null,
		next: null,
		subTree: null,
		effect: null,
		update: null,
		job: null,
		scope: new EffectScope(true),
		render: null,
		proxy: null,
		exposed: null,
		exposeProxy: null,
		withProxy: null,
		provides: parent ? parent.provides : Object.create(appContext.provides),
		ids: parent ? parent.ids : [
			"",
			0,
			0
		],
		accessCache: null,
		renderCache: [],
		components: null,
		directives: null,
		propsOptions: normalizePropsOptions(type, appContext),
		emitsOptions: normalizeEmitsOptions(type, appContext),
		emit: null,
		emitted: null,
		propsDefaults: EMPTY_OBJ,
		inheritAttrs: type.inheritAttrs,
		ctx: EMPTY_OBJ,
		data: EMPTY_OBJ,
		props: EMPTY_OBJ,
		attrs: EMPTY_OBJ,
		slots: EMPTY_OBJ,
		refs: EMPTY_OBJ,
		setupState: EMPTY_OBJ,
		setupContext: null,
		suspense,
		suspenseId: suspense ? suspense.pendingId : 0,
		asyncDep: null,
		asyncResolved: false,
		isMounted: false,
		isUnmounted: false,
		isDeactivated: false,
		bc: null,
		c: null,
		bm: null,
		m: null,
		bu: null,
		u: null,
		um: null,
		bum: null,
		da: null,
		a: null,
		rtg: null,
		rtc: null,
		ec: null,
		sp: null
	};
	instance.ctx = { _: instance };
	instance.root = parent ? parent.root : instance;
	instance.emit = emit.bind(null, instance);
	if (vnode.ce) vnode.ce(instance);
	return instance;
}
var currentInstance = null;
var getCurrentInstance = () => currentInstance || currentRenderingInstance;
var internalSetCurrentInstance;
var setInSSRSetupState;
{
	const g = getGlobalThis();
	const registerGlobalSetter = (key, setter) => {
		let setters;
		if (!(setters = g[key])) setters = g[key] = [];
		setters.push(setter);
		return (v) => {
			if (setters.length > 1) setters.forEach((set) => set(v));
			else setters[0](v);
		};
	};
	internalSetCurrentInstance = registerGlobalSetter(`__VUE_INSTANCE_SETTERS__`, (v) => currentInstance = v);
	setInSSRSetupState = registerGlobalSetter(`__VUE_SSR_SETTERS__`, (v) => isInSSRComponentSetup = v);
}
var setCurrentInstance = (instance) => {
	const prev = currentInstance;
	internalSetCurrentInstance(instance);
	instance.scope.on();
	return () => {
		instance.scope.off();
		internalSetCurrentInstance(prev);
	};
};
var unsetCurrentInstance = () => {
	currentInstance && currentInstance.scope.off();
	internalSetCurrentInstance(null);
};
function isStatefulComponent(instance) {
	return instance.vnode.shapeFlag & 4;
}
var isInSSRComponentSetup = false;
function setupComponent(instance, isSSR = false, optimized = false) {
	isSSR && setInSSRSetupState(isSSR);
	const { props, children } = instance.vnode;
	const isStateful = isStatefulComponent(instance);
	initProps(instance, props, isStateful, isSSR);
	initSlots(instance, children, optimized || isSSR);
	const setupResult = isStateful ? setupStatefulComponent(instance, isSSR) : void 0;
	isSSR && setInSSRSetupState(false);
	return setupResult;
}
function setupStatefulComponent(instance, isSSR) {
	const Component = instance.type;
	instance.accessCache = /* @__PURE__ */ Object.create(null);
	instance.proxy = new Proxy(instance.ctx, PublicInstanceProxyHandlers);
	const { setup } = Component;
	if (setup) {
		pauseTracking();
		const setupContext = instance.setupContext = setup.length > 1 ? createSetupContext(instance) : null;
		const reset = setCurrentInstance(instance);
		const setupResult = callWithErrorHandling(setup, instance, 0, [instance.props, setupContext]);
		const isAsyncSetup = isPromise(setupResult);
		resetTracking();
		reset();
		if ((isAsyncSetup || instance.sp) && !isAsyncWrapper(instance)) markAsyncBoundary(instance);
		if (isAsyncSetup) {
			setupResult.then(unsetCurrentInstance, unsetCurrentInstance);
			if (isSSR) return setupResult.then((resolvedResult) => {
				setInSSRSetupState(true);
				try {
					handleSetupResult(instance, resolvedResult, isSSR);
				} finally {
					setInSSRSetupState(false);
				}
			}).catch((e) => {
				handleError(e, instance, 0, void 0, true);
				instance.ssrRender = (_, push) => push("<!---->");
			});
			else instance.asyncDep = setupResult;
		} else handleSetupResult(instance, setupResult, isSSR);
	} else finishComponentSetup(instance, isSSR);
}
function handleSetupResult(instance, setupResult, isSSR) {
	if (isFunction(setupResult)) {
		if (instance.type.__ssrInlineRender) instance.ssrRender = setupResult;
		else instance.render = setupResult;
	} else if (isObject(setupResult)) instance.setupState = proxyRefs(setupResult);
	finishComponentSetup(instance, isSSR);
}
function finishComponentSetup(instance, isSSR, skipOptions) {
	const Component = instance.type;
	if (!instance.render) instance.render = Component.render || NOOP;
}
var rawAttrsKey = /* @__PURE__ */ Symbol();
var attrsProxyHandlers = { get(target, key) {
	track(target, "get", "");
	return key === rawAttrsKey ? target : target[key];
} };
function createSetupContext(instance) {
	const expose = (exposed) => {
		instance.exposed = exposed || {};
	};
	return {
		attrs: new Proxy(instance.attrs, attrsProxyHandlers),
		slots: instance.slots,
		emit: instance.emit,
		expose
	};
}
function getComponentPublicInstance(instance) {
	if (instance.exposed) return instance.exposeProxy || (instance.exposeProxy = new Proxy(proxyRefs(markRaw(instance.exposed)), {
		get(target, key) {
			if (key in target) return target[key];
			else if (key in publicPropertiesMap) return publicPropertiesMap[key](instance);
		},
		has(target, key) {
			return key in target || key in publicPropertiesMap;
		}
	}));
	else return instance.proxy;
}
function getComponentName(Component, includeInferred = true) {
	return isFunction(Component) ? Component.displayName || Component.name : Component.name || includeInferred && Component.__name;
}
function isClassComponent(value) {
	return isFunction(value) && "__vccOpts" in value;
}
var computed = (getterOrOptions, debugOptions) => {
	return /* @__PURE__ */ computed$1(getterOrOptions, debugOptions, isInSSRComponentSetup);
};
var version = "3.5.47";
// ../../../../../zbond-full/forum/crates/zbondd/ui-src/node_modules/@vue/runtime-dom/dist/runtime-dom.esm-bundler.js
/**
* @vue/runtime-dom v3.5.47
* (c) 2018-present Yuxi (Evan) You and Vue contributors
* @license MIT
**/
var unsafeToTrustedHTML = (0, (val) => val);
var svgNS = "http://www.w3.org/2000/svg";
var mathmlNS = "http://www.w3.org/1998/Math/MathML";
var doc = typeof document !== "undefined" ? document : null;
var templateContainer = doc && /* @__PURE__ */ doc.createElement("template");
var nodeOps = {
	insert: (child, parent, anchor) => {
		parent.insertBefore(child, anchor || null);
	},
	remove: (child) => {
		const parent = child.parentNode;
		if (parent) parent.removeChild(child);
	},
	createElement: (tag, namespace, is, props) => {
		const el = namespace === "svg" ? doc.createElementNS(svgNS, tag) : namespace === "mathml" ? doc.createElementNS(mathmlNS, tag) : is ? doc.createElement(tag, { is }) : doc.createElement(tag);
		if (tag === "select" && props && props.multiple != null) el.setAttribute("multiple", props.multiple);
		return el;
	},
	createText: (text) => doc.createTextNode(text),
	createComment: (text) => doc.createComment(text),
	setText: (node, text) => {
		node.nodeValue = text;
	},
	setElementText: (el, text) => {
		el.textContent = text;
	},
	parentNode: (node) => node.parentNode,
	nextSibling: (node) => node.nextSibling,
	querySelector: (selector) => doc.querySelector(selector),
	setScopeId(el, id) {
		el.setAttribute(id, "");
	},
	insertStaticContent(content, parent, anchor, namespace, start, end) {
		const before = anchor ? anchor.previousSibling : parent.lastChild;
		if (start && (start === end || start.nextSibling)) while (true) {
			parent.insertBefore(start.cloneNode(true), anchor);
			if (start === end || !(start = start.nextSibling)) break;
		}
		else {
			templateContainer.innerHTML = unsafeToTrustedHTML(namespace === "svg" ? `<svg>${content}</svg>` : namespace === "mathml" ? `<math>${content}</math>` : content);
			const template = templateContainer.content;
			if (namespace === "svg" || namespace === "mathml") {
				const wrapper = template.firstChild;
				while (wrapper.firstChild) template.appendChild(wrapper.firstChild);
				template.removeChild(wrapper);
			}
			parent.insertBefore(template, anchor);
		}
		return [before ? before.nextSibling : parent.firstChild, anchor ? anchor.previousSibling : parent.lastChild];
	}
};
var vtcKey = /* @__PURE__ */ Symbol("_vtc");
function patchClass(el, value, isSVG) {
	const transitionClasses = el[vtcKey];
	if (transitionClasses) value = (value ? [value, ...transitionClasses] : [...transitionClasses]).join(" ");
	if (value == null) el.removeAttribute("class");
	else if (isSVG) el.setAttribute("class", value);
	else el.className = value;
}
var vShowOriginalDisplay = /* @__PURE__ */ Symbol("_vod");
var vShowHidden = /* @__PURE__ */ Symbol("_vsh");
var CSS_VAR_TEXT = /* @__PURE__ */ Symbol("");
var displayRE = /(?:^|;)\s*display\s*:/;
function patchStyle(el, prev, next) {
	const style = el.style;
	const isCssString = isString(next);
	let hasControlledDisplay = false;
	if (next && !isCssString) {
		if (prev) {
			if (!isString(prev)) {
				for (const key in prev) if (next[key] == null) setStyle(style, key, "");
			} else for (const prevStyle of prev.split(";")) {
				const key = prevStyle.slice(0, prevStyle.indexOf(":")).trim();
				if (next[key] == null) setStyle(style, key, "");
			}
		}
		for (const key in next) {
			if (key === "display") hasControlledDisplay = true;
			const value = next[key];
			if (value != null) {
				if (!shouldPreserveTextareaResizeStyle(el, key, !isString(prev) && prev ? prev[key] : void 0, value)) setStyle(style, key, value);
			} else setStyle(style, key, "");
		}
	} else if (isCssString) {
		if (prev !== next) {
			const cssVarText = style[CSS_VAR_TEXT];
			if (cssVarText) next += ";" + cssVarText;
			style.cssText = next;
			hasControlledDisplay = displayRE.test(next);
		}
	} else if (prev) el.removeAttribute("style");
	if (vShowOriginalDisplay in el) {
		if (!isCssString || prev !== next) el[vShowOriginalDisplay] = hasControlledDisplay ? style.display : "";
		if (el[vShowHidden]) style.display = "none";
	}
}
var importantRE = /\s*!important$/;
function setStyle(style, name, val) {
	if (isArray(val)) val.forEach((v) => setStyle(style, name, v));
	else {
		if (val == null) val = "";
		if (name.startsWith("--")) {
			if (importantRE.test(val)) style.setProperty(name, val.replace(importantRE, ""), "important");
			else style.setProperty(name, val);
		} else {
			const prefixed = autoPrefix(style, name);
			if (importantRE.test(val)) style.setProperty(hyphenate(prefixed), val.replace(importantRE, ""), "important");
			else style[prefixed] = val;
		}
	}
}
var prefixes = [
	"Webkit",
	"Moz",
	"ms"
];
var prefixCache = {};
function autoPrefix(style, rawName) {
	const cached = prefixCache[rawName];
	if (cached) return cached;
	let name = camelize(rawName);
	if (name !== "filter" && name in style) return prefixCache[rawName] = name;
	name = capitalize(name);
	for (let i = 0; i < prefixes.length; i++) {
		const prefixed = prefixes[i] + name;
		if (prefixed in style) return prefixCache[rawName] = prefixed;
	}
	return rawName;
}
function shouldPreserveTextareaResizeStyle(el, key, prev, next) {
	return el.tagName === "TEXTAREA" && (key === "width" || key === "height") && isString(next) && prev === next;
}
var xlinkNS = "http://www.w3.org/1999/xlink";
function patchAttr(el, key, value, isSVG, instance, isBoolean = isSpecialBooleanAttr(key)) {
	if (isSVG && key.startsWith("xlink:")) {
		if (value == null) el.removeAttributeNS(xlinkNS, key.slice(6, key.length));
		else el.setAttributeNS(xlinkNS, key, value);
	} else if (value == null || isBoolean && !includeBooleanAttr(value)) el.removeAttribute(key);
	else el.setAttribute(key, isBoolean ? "" : isSymbol(value) ? String(value) : value);
}
function patchDOMProp(el, key, value, parentComponent, attrName) {
	if (key === "innerHTML" || key === "textContent") {
		if (value != null) el[key] = key === "innerHTML" ? unsafeToTrustedHTML(value) : value;
		return;
	}
	const tag = el.tagName;
	if (key === "value" && tag !== "PROGRESS" && !tag.includes("-")) {
		const oldValue = tag === "OPTION" ? el.getAttribute("value") || "" : el.value;
		const newValue = value == null ? el.type === "checkbox" ? "on" : "" : String(value);
		if (oldValue !== newValue || !("_value" in el)) el.value = newValue;
		if (value == null) el.removeAttribute(key);
		el._value = value;
		return;
	}
	let needRemove = false;
	if (value === "" || value == null) {
		const type = typeof el[key];
		if (type === "boolean") value = includeBooleanAttr(value);
		else if (value == null && type === "string") {
			value = "";
			needRemove = true;
		} else if (type === "number") {
			value = 0;
			needRemove = true;
		}
	}
	try {
		el[key] = value;
	} catch (e) {}
	needRemove && el.removeAttribute(attrName || key);
}
function addEventListener(el, event, handler, options) {
	el.addEventListener(event, handler, options);
}
function removeEventListener(el, event, handler, options) {
	el.removeEventListener(event, handler, options);
}
var veiKey = /* @__PURE__ */ Symbol("_vei");
function patchEvent(el, rawName, prevValue, nextValue, instance = null) {
	const invokers = el[veiKey] || (el[veiKey] = {});
	const existingInvoker = invokers[rawName];
	if (nextValue && existingInvoker) existingInvoker.value = nextValue;
	else {
		const [name, options] = parseName(rawName);
		if (nextValue) addEventListener(el, name, invokers[rawName] = createInvoker(nextValue, instance), options);
		else if (existingInvoker) {
			removeEventListener(el, name, existingInvoker, options);
			invokers[rawName] = void 0;
		}
	}
}
var optionsModifierRE = /(Once|Passive|Capture)$/;
var optionsModifierEventRE = /^on:?(?:Once|Passive|Capture)$/;
function parseName(name) {
	let options;
	let m;
	while ((m = name.match(optionsModifierRE)) && !optionsModifierEventRE.test(name)) {
		if (!options) options = {};
		name = name.slice(0, name.length - m[1].length);
		options[m[1].toLowerCase()] = true;
	}
	return [name[2] === ":" ? name.slice(3) : hyphenate(name.slice(2)), options];
}
var cachedNow = 0;
var p = /* @__PURE__ */ Promise.resolve();
var getNow = () => cachedNow || (p.then(() => cachedNow = 0), cachedNow = Date.now());
function createInvoker(initialValue, instance) {
	const invoker = (e) => {
		if (!e._vts) e._vts = Date.now();
		else if (e._vts <= invoker.attached) return;
		const value = invoker.value;
		if (isArray(value)) {
			const originalStop = e.stopImmediatePropagation;
			e.stopImmediatePropagation = () => {
				originalStop.call(e);
				e._stopped = true;
			};
			const handlers = value.slice();
			const args = [e];
			for (let i = 0; i < handlers.length; i++) {
				if (e._stopped) break;
				const handler = handlers[i];
				if (handler) callWithAsyncErrorHandling(handler, instance, 5, args);
			}
		} else callWithAsyncErrorHandling(value, instance, 5, [e]);
	};
	invoker.value = initialValue;
	invoker.attached = getNow();
	return invoker;
}
var isNativeOn = (key) => key.charCodeAt(0) === 111 && key.charCodeAt(1) === 110 && key.charCodeAt(2) > 96 && key.charCodeAt(2) < 123;
var patchProp = (el, key, prevValue, nextValue, namespace, parentComponent) => {
	const isSVG = namespace === "svg";
	if (key === "class") patchClass(el, nextValue, isSVG);
	else if (key === "style") patchStyle(el, prevValue, nextValue);
	else if (isOn(key)) {
		if (!isModelListener(key)) patchEvent(el, key, prevValue, nextValue, parentComponent);
	} else if (key[0] === "." ? (key = key.slice(1), true) : key[0] === "^" ? (key = key.slice(1), false) : shouldSetAsProp(el, key, nextValue, isSVG)) {
		patchDOMProp(el, key, nextValue);
		if (!el.tagName.includes("-") && (key === "value" || key === "checked" || key === "selected")) patchAttr(el, key, nextValue, isSVG, parentComponent, key !== "value");
	} else if (el._isVueCE && (shouldSetAsPropForVueCE(el, key) || el._def.__asyncLoader && (/[A-Z]/.test(key) || !isString(nextValue)))) patchDOMProp(el, camelize(key), nextValue, parentComponent, key);
	else {
		if (key === "true-value") el._trueValue = nextValue;
		else if (key === "false-value") el._falseValue = nextValue;
		patchAttr(el, key, nextValue, isSVG);
	}
};
function shouldSetAsProp(el, key, value, isSVG) {
	if (isSVG) {
		if (key === "innerHTML" || key === "textContent") return true;
		if (key in el && isNativeOn(key) && isFunction(value)) return true;
		return false;
	}
	if (key === "spellcheck" || key === "draggable" || key === "translate" || key === "autocorrect") return false;
	if (key === "sandbox" && el.tagName === "IFRAME") return false;
	if (key === "form") return false;
	if (key === "list" && el.tagName === "INPUT") return false;
	if (key === "type" && el.tagName === "TEXTAREA") return false;
	if (key === "width" || key === "height") {
		const tag = el.tagName;
		if (tag === "IMG" || tag === "VIDEO" || tag === "CANVAS" || tag === "SOURCE") return false;
	}
	if (isNativeOn(key) && isString(value)) return false;
	return key in el;
}
function shouldSetAsPropForVueCE(el, key) {
	const props = el._def.props;
	if (!props) return false;
	const camelKey = camelize(key);
	return Array.isArray(props) ? props.some((prop) => camelize(prop) === camelKey) : Object.keys(props).some((prop) => camelize(prop) === camelKey);
}
var getModelAssigner = (vnode) => {
	const fn = vnode.props["onUpdate:modelValue"] || false;
	return isArray(fn) ? (value) => invokeArrayFns(fn, value) : fn;
};
function onCompositionStart(e) {
	e.target.composing = true;
}
function onCompositionEnd(e) {
	const target = e.target;
	if (target.composing) {
		target.composing = false;
		target.dispatchEvent(new Event("input"));
	}
}
var assignKey = /* @__PURE__ */ Symbol("_assign");
var initialValueKey = /* @__PURE__ */ Symbol("_initialValue");
function castValue(value, trim, number) {
	if (trim) value = value.trim();
	if (number) value = looseToNumber(value);
	return value;
}
var vModelText = {
	created(el, { modifiers: { lazy, trim, number } }, vnode) {
		if (el.parentNode) {
			if (el.type === "text") el[initialValueKey] = el.defaultValue.replace(/[\r\n]/g, "");
			else if (el.type === "textarea") el[initialValueKey] = el.defaultValue.replace(/\r\n?/g, "\n");
		}
		el[assignKey] = getModelAssigner(vnode);
		const castToNumber = number || vnode.props && vnode.props.type === "number";
		addEventListener(el, lazy ? "change" : "input", (e) => {
			if (e.target.composing) return;
			el[assignKey](castValue(el.value, trim, castToNumber));
		});
		if (trim || castToNumber) addEventListener(el, "change", () => {
			el.value = castValue(el.value, trim, castToNumber);
		});
		if (!lazy) {
			addEventListener(el, "compositionstart", onCompositionStart);
			addEventListener(el, "compositionend", onCompositionEnd);
			addEventListener(el, "change", onCompositionEnd);
		}
	},
	mounted(el, { value, modifiers: { trim, number } }) {
		const newValue = value == null ? "" : value;
		const initialValue = el[initialValueKey];
		delete el[initialValueKey];
		if (initialValue !== void 0 && (el.type === "text" || el.type === "textarea") && el.value !== initialValue) el[assignKey](castValue(el.value, trim, number));
		else el.value = newValue;
	},
	beforeUpdate(el, { value, oldValue, modifiers: { lazy, trim, number } }, vnode) {
		el[assignKey] = getModelAssigner(vnode);
		if (el.composing) return;
		const elValue = (number || el.type === "number") && !/^0\d/.test(el.value) ? looseToNumber(el.value) : el.value;
		const newValue = value == null ? "" : value;
		if (elValue === newValue) return;
		const rootNode = el.getRootNode();
		if ((rootNode instanceof Document || rootNode instanceof ShadowRoot) && rootNode.activeElement === el && el.type !== "range") {
			if (lazy && value === oldValue) return;
			if (trim && el.value.trim() === newValue) return;
		}
		el.value = newValue;
	}
};
var vModelRadio = {
	created(el, { value }, vnode) {
		el.checked = looseEqual(value, vnode.props.value);
		el[assignKey] = getModelAssigner(vnode);
		addEventListener(el, "change", () => {
			el[assignKey](getValue(el));
		});
	},
	beforeUpdate(el, { value, oldValue }, vnode) {
		el[assignKey] = getModelAssigner(vnode);
		if (value !== oldValue) el.checked = looseEqual(value, vnode.props.value);
	}
};
function getValue(el) {
	return "_value" in el ? el._value : el.value;
}
var systemModifiers = [
	"ctrl",
	"shift",
	"alt",
	"meta"
];
var modifierGuards = {
	stop: (e) => e.stopPropagation(),
	prevent: (e) => e.preventDefault(),
	self: (e) => e.target !== e.currentTarget,
	ctrl: (e) => !e.ctrlKey,
	shift: (e) => !e.shiftKey,
	alt: (e) => !e.altKey,
	meta: (e) => !e.metaKey,
	left: (e) => "button" in e && e.button !== 0,
	middle: (e) => "button" in e && e.button !== 1,
	right: (e) => "button" in e && e.button !== 2,
	exact: (e, modifiers) => systemModifiers.some((m) => e[`${m}Key`] && !modifiers.includes(m))
};
var withModifiers = (fn, modifiers) => {
	if (!fn) return fn;
	const cache = fn._withMods || (fn._withMods = {});
	const cacheKey = modifiers.join(".");
	return cache[cacheKey] || (cache[cacheKey] = ((event, ...args) => {
		for (let i = 0; i < modifiers.length; i++) {
			const guard = modifierGuards[modifiers[i]];
			if (guard && guard(event, modifiers)) return;
		}
		return fn(event, ...args);
	}));
};
var keyNames = {
	esc: "escape",
	space: " ",
	up: "arrow-up",
	left: "arrow-left",
	right: "arrow-right",
	down: "arrow-down",
	delete: "backspace"
};
var withKeys = (fn, modifiers) => {
	const cache = fn._withKeys || (fn._withKeys = {});
	const cacheKey = modifiers.join(".");
	const cached = cache[cacheKey];
	if (cached) return cached;
	const hasButtonModifier = modifiers.some((m) => m === "left" || m === "right");
	return cache[cacheKey] = ((event) => {
		if (!("key" in event)) {
			if (hasButtonModifier) return fn(event);
			return;
		}
		const eventKey = hyphenate(event.key);
		if (modifiers.some((k) => k === eventKey || keyNames[k] === eventKey)) return fn(event);
	});
};
var rendererOptions = /* @__PURE__ */ extend({ patchProp }, nodeOps);
var renderer;
function ensureRenderer() {
	return renderer || (renderer = createRenderer(rendererOptions));
}
var createApp = ((...args) => {
	const app = ensureRenderer().createApp(...args);
	const { mount } = app;
	app.mount = (containerOrSelector) => {
		const container = normalizeContainer(containerOrSelector);
		if (!container) return;
		const component = app._component;
		if (!isFunction(component) && !component.render && !component.template) component.template = container.innerHTML;
		if (container.nodeType === 1) container.textContent = "";
		const proxy = mount(container, false, resolveRootNamespace(container));
		if (container instanceof Element) {
			container.removeAttribute("v-cloak");
			container.setAttribute("data-v-app", "");
		}
		return proxy;
	};
	return app;
});
function resolveRootNamespace(container) {
	if (container instanceof SVGElement) return "svg";
	if (typeof MathMLElement === "function" && container instanceof MathMLElement) return "mathml";
}
function normalizeContainer(container) {
	if (isString(container)) return document.querySelector(container);
	return container;
}
// src/api.js
var token = null;
var onRevoked = () => {};
var onReach = () => {};
function paired() {
	return token !== null;
}
/** Called with a message when ZBOND answers 401 (restarted, or a newer pairing revoked this tab). */
function setHooks(h) {
	onRevoked = h.revoked;
	onReach = h.reach;
}
function timeoutError(ms) {
	const s = ms >= 6e4 ? Math.round(ms / 6e4) + " minutes" : Math.round(ms / 1e3) + " seconds";
	return /* @__PURE__ */ new Error("No answer from ZBOND after " + s + ". Try again.");
}
async function api(method, path, body, opts) {
	const ms = opts && opts.timeout || 45e3;
	const ctl = typeof AbortController === "function" ? new AbortController() : null;
	const timer = setTimeout(() => {
		if (ctl) ctl.abort();
	}, ms);
	const opt = {
		method,
		headers: {},
		cache: "no-store",
		credentials: "omit",
		redirect: "error"
	};
	if (ctl) opt.signal = ctl.signal;
	if (token) opt.headers["Authorization"] = "Bearer " + token;
	if (body !== void 0) {
		opt.headers["Content-Type"] = "application/json";
		opt.body = JSON.stringify(body);
	}
	try {
		let r;
		try {
			r = await fetch(path, opt);
		} catch (e) {
			if (ctl && ctl.signal.aborted) throw timeoutError(ms);
			onReach(false);
			throw new Error("ZBOND is not reachable");
		}
		onReach(true);
		let j;
		try {
			j = await r.json();
		} catch (e) {
			if (ctl && ctl.signal.aborted) throw timeoutError(ms);
			j = { error: "bad response" };
		}
		if (r.status === 401 && path !== "/api/pair") {
			token = null;
			onRevoked("This tab is no longer paired (ZBOND restarted, or a newer pairing revoked it). Type pair in the ZBOND window for a new link.");
		}
		if (!r.ok) throw new Error(j.error || "HTTP " + r.status);
		return j;
	} finally {
		clearTimeout(timer);
	}
}
/** Reads the one-time code from #pair=…, erases it from the address bar and history at once (FE-1 §3 p. 2), pairs.
*  Returns null on success or when there was no code, else an error message. */
async function pair() {
	const m = /^#pair=([0-9a-f]{32})$/.exec(location.hash);
	if (!m) return null;
	history.replaceState(null, "", location.pathname);
	try {
		token = (await api("POST", "/api/pair", { code: m[1] })).token;
		return null;
	} catch (e) {
		return "Pairing failed: " + e.message + ". Type pair in the ZBOND window for a fresh link.";
	}
}
/** Native: ZBOND's page shows notifications itself (`new Notification`). */
async function notifier() {
	return null;
}
function openTrusted() {}
function trustedPort() {
	return null;
}
function openNetSwitch() {}
/** Where approvals happen (web only: a separate secure window, or a panel inside the app page). */
function approveMode() {
	return "native";
}
/** The faucet is a feature of a web gateway; the native ZBOND has none. */
/** Hide-your-IP card: the desktop app hides it with --tor / --proxy (`/api/info` says whether it does). */
async function privacyInfo() {
	try {
		return { proxied: !!(await api("GET", "/api/info")).proxied };
	} catch (_) {
		return { proxied: false };
	}
}
async function faucetInfo() {
	try {
		const j = await api("GET", "/api/faucet");
		return typeof j.zat === "number" ? j.zat : null;
	} catch (_) {
		return null;
	}
}
async function faucet(ua) {
	return api("POST", "/api/faucet", { ua });
}
// src/notify.js
var reg = null;
var enabled = typeof Notification === "function" && Notification.permission === "granted";
function notifySupported() {
	return typeof Notification === "function";
}
function notifyOn() {
	return notifySupported() && enabled && Notification.permission === "granted";
}
/** Turn on (asks the browser for permission: call it from a tap) or off. Returns the state. */
async function setNotify(on) {
	if (!on) {
		enabled = false;
		return false;
	}
	if (!notifySupported()) return false;
	if ((Notification.permission === "granted" ? "granted" : await Notification.requestPermission()) !== "granted") {
		enabled = false;
		return false;
	}
	enabled = true;
	reg = reg || await notifier();
	return true;
}
/** Show one notification. `tag` groups them: a new one of the same deal replaces the old one. */
async function notify(title, body, tag, hash) {
	if (!notifyOn()) return;
	const o = {
		body,
		tag,
		renotify: true,
		icon: "./icon-192.png",
		badge: "./icon-64.png",
		data: { hash: hash || "" }
	};
	try {
		reg = reg || await notifier();
		if (reg) {
			await reg.showNotification(title, o);
			return;
		}
		const n = new Notification(title, o);
		n.onclick = () => {
			window.focus();
			if (hash) location.hash = hash;
			n.close();
		};
	} catch (e) {}
}
// src/util.js
var HEX64 = /^[0-9a-f]{64}$/;
/** The node base URL for `zbond-verify --node`: one scheme, no trailing slash. ZBOND sends a complete URL;
*  an older engine prefixed a web node URL that already had a scheme, so a repeated scheme is collapsed to the
*  last one. The UI never builds an origin of its own. */
function nodeBase(addr) {
	let a = String(addr || "").trim();
	let m;
	while (m = /^https?:\/\/(https?:\/\/.+)$/i.exec(a)) a = m[1];
	return a.replace(/\/+$/, "");
}
function short(h) {
	return h ? h.slice(0, 8) + "…" + h.slice(-4) : "";
}
/** Network-style shortening: first `a` and last `b` characters. */
function shortN(hex, a, b) {
	if (typeof hex !== "string") return "—";
	a = a || 8;
	b = b === void 0 ? 6 : b;
	return hex.length <= a + b + 1 ? hex : hex.slice(0, a) + "…" + (b ? hex.slice(-b) : "");
}
function initials(t) {
	const w = (t || "").replace(/⟦U\+[0-9A-F]+⟧/g, "").replace(/[^\p{L}\p{N}\s_]/gu, " ").trim().split(/[\s_]+/).filter(Boolean);
	return (w.length >= 2 ? w[0][0] + w[1][0] : (w[0] || "#").slice(0, 2)).toUpperCase();
}
function personName(nick, id) {
	return nick ? "@" + nick : short(id);
}
function fmtTime(t) {
	return (/* @__PURE__ */ new Date(t * 1e3)).toLocaleTimeString([], {
		hour: "numeric",
		minute: "2-digit"
	});
}
function fmtDate(t) {
	return (/* @__PURE__ */ new Date(t * 1e3)).toLocaleDateString([], {
		year: "numeric",
		month: "short",
		day: "numeric",
		timeZone: "UTC"
	});
}
function fmtWhen(t) {
	const d = /* @__PURE__ */ new Date(t * 1e3);
	if (d.toDateString() === (/* @__PURE__ */ new Date()).toDateString()) return fmtTime(t);
	return d.toLocaleDateString([], {
		month: "short",
		day: "numeric"
	});
}
function fmtDay(t) {
	const d = /* @__PURE__ */ new Date(t * 1e3);
	const now = /* @__PURE__ */ new Date();
	const y = new Date(now);
	y.setDate(now.getDate() - 1);
	if (d.toDateString() === now.toDateString()) return "Today";
	if (d.toDateString() === y.toDateString()) return "Yesterday";
	return d.toLocaleDateString([], {
		weekday: "long",
		month: "long",
		day: "numeric"
	});
}
/** Splits ZBOND's safe rendering into text and ⟦U+XXXX⟧ chip segments (odd indexes are chips). */
function chipSegments(text) {
	return String(text).split(/(⟦U\+[0-9A-F]{4,6}⟧)/).map((p, i) => ({
		chip: i % 2 === 1,
		text: p
	})).filter((x) => x.text);
}
var HIDDEN = /[­؜​-‏‪-‮⁠-⁤⁦-⁩﻿]/g;
function reveal(v) {
	if (typeof v !== "string") return v;
	return v.replace(HIDDEN, (c) => "⟦U+" + c.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0") + "⟧");
}
var ZAT = 1e8;
function zec(zat, unit) {
	if (typeof zat !== "number") return "—";
	const whole = Math.floor(zat / ZAT);
	let frac = String(zat % ZAT);
	while (frac.length < 8) frac = "0" + frac;
	frac = frac.replace(/0+$/, "");
	if (frac.length < 2) frac = (frac + "00").slice(0, 2);
	return whole.toLocaleString("en-US") + "." + frac + (unit === false ? "" : " ZEC");
}
function int(n) {
	return typeof n === "number" ? n.toLocaleString("en-US") : "—";
}
function plural(n, one, many) {
	return n + " " + (n === 1 ? one : many || one + "s");
}
function pct(a, b) {
	return b > 0 ? Math.round(a / b * 100) : 0;
}
var ESC_LABELS = {
	EscrowInvite: "set up the safe",
	EscrowJoin: "joined the safe",
	FundingNotice: "paid into the safe",
	OutcomeRequest: "asked for the payout",
	ReleaseConfirm: "payout sent",
	Dispute: "opened a dispute",
	Ruling: "arbiter’s ruling"
};
function escLabel(m) {
	const k = (/^\[escrow: (\w+)\]$/.exec(m && m.safe_text || "") || [])[1];
	if (!k) return "⚠ invalid escrow message";
	return ESC_LABELS[k] || null;
}
/** An escrow outcome (`release`, `refund`, `compensate:D` in zat) in plain words. */
function outcomeText(o) {
	if (o === "release") return "pay the seller";
	if (o === "refund") return "refund the buyer";
	const d = /^compensate:(\d+)$/.exec(o || "");
	if (d) return "refund the buyer + " + zec(Number(d[1])) + " from the collateral";
	return o || "—";
}
/** Past tense of {@link outcomeText}, for a closed escrow. */
function outcomeDone(o) {
	if (o === "release") return "paid to the seller";
	if (o === "refund") return "refunded to the buyer";
	const d = /^compensate:(\d+)$/.exec(o || "");
	if (d) return "buyer refunded + " + zec(Number(d[1])) + " compensation";
	return o || "—";
}
/** My role in a chat: an arbiter's link chat says "arbiter", not the link session's technical side. */
function roleOf(d) {
	return d && d.link && d.link.arbiter ? "arbiter" : d ? d.role : "";
}
/** Who the other side is, for chat lines: the buyer / seller in an arbiter's case chat, else "Counterparty". */
function peerLabel(d) {
	const x = d && d.link && d.link.arbiter ? d.link.side : "";
	return x ? x[0].toUpperCase() + x.slice(1) : "They";
}
/** An arbiter's case title in plain words: a case drawn by lot (sealed seat) carries no item title, only its words. */
function linkTitle(t) {
	const m = /^sealed case (.+)$/.exec(t);
	return m ? "Dispute to decide · " + m[1].split(" ")[0] : t.replace(/^Arbiter: /, "");
}
/** A chat's title: an arbiter's case chat names the deal and the side. */
function chatTitle(d) {
	if (d && d.link && d.link.arbiter) return "With the " + d.link.side + " · " + linkTitle(d.link.title || "Deal");
	return d && d.title || (d && (d.peer_nick || d.peer) ? "Deal with " + personName(d.peer_nick, d.peer) : "New deal");
}
/** The list title: an arbiter's two chats of one case share it (and its avatar), so they read as one case. */
function caseTitle(d) {
	if (d && d.link && d.link.arbiter) return linkTitle(d.link.title || "Case");
	return chatTitle(d);
}
/** Service chats between a party and the arbiter: hidden from the parties' deal list (the escrow card covers them). */
function hiddenLink(d) {
	return !!(d && (d.link && !d.link.arbiter || !d.link && d.title === "escrow link: sealed case"));
}
/** One short status line for a deal, in plain words; `attn` = it is my move. */
function dealStatus(d) {
	if (d.link) return {
		text: d.link.arbiter ? "You’re the arbiter" : "",
		attn: false
	};
	if (d.escrow_done) return {
		text: "Done · " + outcomeDone(d.escrow_done),
		attn: false
	};
	if (d.dispute) return {
		text: "Dispute",
		attn: true
	};
	const t = d.terms || {};
	if (t.conflict) return {
		text: "Price unclear — open",
		attn: true
	};
	if (t.current && !t.me_accepted) return {
		text: "Check the price and accept",
		attn: true
	};
	if (t.current && !t.both) return {
		text: "Waiting for the other side",
		attn: false
	};
	if (t.both) return {
		text: d.role === "buyer" ? "Next: pay into the safe" : "In progress",
		attn: d.role === "buyer"
	};
	if (!d.session) return {
		text: d.role === "buyer" ? "Connecting…" : "Waiting for the buyer",
		attn: false
	};
	return {
		text: d.role === "buyer" ? "Propose a price" : "Waiting for the price",
		attn: d.role === "buyer"
	};
}
/** The first line of a ZBOND confirmation (`/api/pending` `what`) in plain words. Same table as the secure window. */
var ACTIONS = [
	[/^START A DEAL/, "Start a deal"],
	[/^ACCEPT A DEAL INVITATION/, "Open a private chat"],
	[/^ACCEPT DEAL TERMS/, "Accept the price"],
	[/^PROPOSE DEAL TERMS/, "Propose a price"],
	[/^PUBLISH DIRECTORY PROFILE/, "Save your name"],
	[/^CREATE ZCASH MEMBER WALLET/, "Create your wallet"],
	[/^CREATE DEAL ESCROW/, "Set up the safe and pay"],
	[/^JOIN DEAL ESCROW/, "Join the safe for this deal"],
	[/^APPROVE ESCROW SETUP/, "Confirm the safe"],
	[/^DEPOSIT YOUR SELLER COLLATERAL/, "Put down your guarantee"],
	[/^DEPOSIT INTO THE ESCROW/, "Pay into the safe"],
	[/^CO-SIGN ESCROW (REFUND|COMPENSATE)/, "Get your money back"],
	[/^CO-SIGN ESCROW/, "Receive the money"],
	[/^ARBITER RULING.*assigned arbiter/, "Your decision as the drawn arbiter"],
	[/^ARBITER RULING/, "Your decision in the dispute"],
	[/^BUYER: I CONFIRM RECEIPT/, "Pay the seller"],
	[/^SELLER: I AGREE TO REFUND/, "Refund the buyer"],
	[/^ACT AS ARBITER/, "Be the arbiter for a deal"],
	[/^OPEN PQ SESSION/, "Open a private chat"],
	[/^ADD DEAL/, "Add a deal"],
	[/TRANSCRIPT ANCHOR/, "Seal the chat as proof"],
	[/^PRESENT VERIFIABLE/, "Show your deal history"],
	[/^SHOW OUR CHAT TO THE ARBITER/, "Show your chat to the arbiter"],
	[/^SEAL THE ARBITER'S KEY PIECE/, "Seal the arbiter seat"],
	[/^OPEN A DISPUTE/, "Open a dispute"],
	[/^SEND YOUR SIDE OF THE DISPUTE/, "Send your side"]
];
function plainAction(what) {
	for (const [re, t] of ACTIONS) if (re.test(what || "")) return t;
	return what || "";
}
/** A short id for a long hex string (a deal or transaction id). */
var shortHex = (t) => String(t).replace(/\b([0-9a-f]{8})[0-9a-f]{56}\b/g, "$1…");
var DETAILS = [
	[/^deal [0-9a-f]+ started: chat opened, terms sent \((.+)\)$/, (m) => "Deal started: the chat is open and your terms are sent (terms words: " + m[1] + ")."],
	[/^deal added$/, () => "Deal added."],
	[/^invitation accepted$/, () => "Invitation accepted: the chat is open."],
	[/^session opened/, () => "Secure chat opened."],
	[/^anchor proposed$/, () => "Seal sent. It counts once the other person co-signs it."],
	[/^disclosed (\d+)\+(\d+) messages/, (m) => "Your chat (" + (Number(m[1]) + Number(m[2])) + " records: messages, terms and deal steps) is now visible to the arbiter."],
	[/^terms proposed and accepted by me: (.+)$/, (m) => "Terms sent; you accepted them (" + m[1] + ")."],
	[/^terms accepted: (.+)$/, (m) => "Terms accepted (" + m[1] + ")."],
	[/^profile @(\S+) published/, (m) => "Profile @" + m[1] + " published."],
	[/^deal history presented \((\d+) anchors\)$/, (m) => "Deal history shown (" + m[1] + " sealed " + (m[1] === "1" ? "deal" : "deals") + ")."],
	[/^wallet created: (\S+)/, (m) => "Wallet created: " + m[1].slice(0, 16) + "…"],
	[/^escrow invite created \((.+)\); link chat/, (m) => "Safe created (" + m[1] + "). The arbiter got a chat with you."],
	[/^arbiter case added/, () => "You are the arbiter for this deal."],
	[/^joined escrow (.+) as the (\w+)$/, (m) => "Joined the safe (" + m[1] + ") as the " + m[2] + "."],
	[/^seal (\S+) approved/, () => "Your seal is sent to the forum chain. The validators check it next."],
	[/^dispute approved/, () => "Your dispute is sent to the forum chain. An arbiter is drawn by lot next."],
	[/^setup (.+) approved$/, (m) => "Safe approved (" + m[1] + ")."],
	[/^(deposit|collateral) broadcast: (\S+)/, (m) => (m[1] === "deposit" ? "Money sent to the safe" : "Collateral sent to the safe") + " (transaction " + m[2].slice(0, 8) + "…)."],
	[/^(\S+) requested, FROST round 1 sent to the (\w+)$/, (m) => "Asked to " + outcomeText(m[1]) + ". Waiting for the " + m[2] + "’s app to add the second signature."],
	[/^co-signed (\S+): shares sent to the (\w+)$/, (m) => "You co-signed: " + outcomeText(m[1]) + ". The money is on its way."]
];
/** The result line of an approved request, in plain words (the engine's own text stays in the tooltip). */
function plainDetail(detail, what) {
	const d = String(detail || "");
	if (/TRANSCRIPT ANCHOR/.test(what || "") && d.startsWith("{")) return "Chat sealed by both of you.";
	for (const [re, f] of DETAILS) {
		const m = re.exec(d);
		if (m) return f(m);
	}
	return shortHex(d);
}
/** A safe whose arbiter seat is sealed to the forum validators (А-60.1): no arbiter is named; one is drawn by lot
*  after a dispute. True for the escrow status (`sealed`, or an invite naming nobody) or, before any safe exists,
*  for a ZBOND that runs with a forum node (`/api/info` `node`). */
function isSealed(x, info) {
	if (x && x.sealed) return true;
	if (x && x.invite && typeof x.invite.arbiter === "string" && /^0+$/.test(x.invite.arbiter)) return true;
	if (info && info.sealed_ok === false) return false;
	return !!(!(x && x.invite) && info && info.node);
}
/** The sealed seat's progress, as a list of plain lines ({ id, text, state: done | now | todo }), from the escrow
*  status (`forum{…}` is ZBOND's own replay of the forum chain). `arbName`: the drawn arbiter's name, if known. */
function sealSteps(x, arbName) {
	const f = x && x.sealed && x.forum;
	if (!f || f.error || f.validators == null) return [];
	const st = (done, now) => done ? "done" : now ? "now" : "todo";
	const other = x.seat === 1 ? "seller" : "buyer";
	const checks = Math.min(f.acks || 0, f.validators);
	const disputed = f.dispute_open || f.my_dispute_approved || f.arbiter;
	const out = [];
	if (x.seat === 3) {
		out.push({
			id: "drawn",
			text: "You were drawn by lot as the arbiter",
			state: "done"
		});
		const n = Math.min(f.releases || 0, f.releases_needed);
		out.push({
			id: "key",
			text: f.seat3_share ? "You have the arbiter’s key: you can decide" : "Getting the arbiter’s key from the validators: " + n + " of " + f.releases_needed,
			state: st(f.seat3_share, true)
		});
		return out;
	}
	const sealedLine = {
		id: "sealed",
		text: "Arbiter’s key locked with the validators (" + checks + " of " + f.validators + " checked it)",
		state: "done"
	};
	if (!disputed && f.deposit_allowed && x.funded) return [sealedLine];
	if (!disputed) {
		const mine = f.my_seal_on_chain ? "Your half of the arbiter’s key is locked with the validators" : !f.seal_approved ? "Your half of the arbiter’s key: not locked yet" : f.peer_seal_on_chain ? "Your half of the arbiter’s key: on its way to the validators" : "Your half of the arbiter’s key: approved, goes to the validators with the " + other + "’s";
		out.push({
			id: "my-seal",
			text: mine,
			state: st(f.my_seal_on_chain, f.seal_approved)
		});
		out.push({
			id: "peer-seal",
			text: f.peer_seal_on_chain ? "The " + other + "’s half is locked with the validators" : "The " + other + "’s half: waiting",
			state: st(f.peer_seal_on_chain, false)
		});
		out.push({
			id: "checks",
			text: "Validator checks: " + checks + " of " + f.validators,
			state: st(f.deposit_allowed, f.my_seal_on_chain && f.peer_seal_on_chain)
		});
		out.push({
			id: "unlock",
			text: f.deposit_allowed ? "Adding money is unlocked" : "Adding money unlocks after " + f.acks_needed + " checks",
			state: st(f.deposit_allowed, false)
		});
		return out;
	}
	out.push(sealedLine);
	out.push({
		id: "dispute",
		text: f.dispute_open ? "Dispute recorded on the forum chain" : "Dispute: on its way to the forum chain",
		state: st(f.dispute_open, true)
	});
	if (!f.arbiter) out.push({
		id: "draw",
		text: "Drawing an arbiter" + (f.beacon_z ? " (waits for Zcash block " + f.beacon_z + ")" : ""),
		state: st(false, f.dispute_open)
	});
	if (f.arbiter) {
		out.push({
			id: "arbiter",
			text: "Arbiter drawn by lot: " + (arbName ? arbName + " · " : "") + short(f.arbiter),
			state: "done"
		});
		const n = Math.min(f.releases || 0, f.releases_needed);
		out.push({
			id: "key",
			text: n >= f.releases_needed ? "The arbiter has the sealed key: it can decide" : "The arbiter is unlocking its key: " + n + " of " + f.releases_needed + " validator pieces (nothing for you to do)",
			state: st(n >= f.releases_needed, true)
		});
	}
	return out;
}
/** One plain sentence: what this person should do now (or what they are waiting for). `info`: `/api/info` (only
*  used before a safe exists, to tell whether it will have a sealed arbiter seat). */
function escNext(x, sent, agreedPrice, writingDispute, info) {
	if (!x) return "";
	const c = x && x.can || {};
	const seller = x.seat === 2, arb = x.seat === 3;
	const sealed = isSealed(x, info);
	const f = x.sealed && x.forum || null;
	const coll = x.setup && x.setup.collateral_zat ? x.setup.collateral : null;
	if (x.phase === "FAILED") return "This safe cannot be used: see the problem below. Do not pay into it.";
	const fin = x.result && x.result.outcome;
	if (fin && ![
		"RELEASED",
		"REFUNDED",
		"COMPENSATED"
	].includes(x.phase)) return x.result.chain && x.result.chain.mined === false ? "The payout was sent; waiting for the network to confirm it (a few minutes)." : "Done: " + outcomeDone(fin) + ".";
	if (x.phase === "RELEASED") return x.seat === 2 ? "Done: the money came to you." : "Done: the money went to the seller.";
	if (x.phase === "REFUNDED") return x.seat === 1 ? "Done: your money came back to you." : "Done: the money went back to the buyer.";
	if (x.phase === "COMPENSATED") return "Done: the buyer got the payment back plus compensation; the rest of the collateral went to the seller.";
	if (c.wallet) return "Setting up your wallet on this device…";
	if (c.create) return sealed ? "Set up the safe. No arbiter is chosen now: one is drawn by lot only if there is a dispute." : "Choose an arbiter you both trust, then set up the safe.";
	if (x.phase === "NONE" && agreedPrice && x.seat === 2) return "You agreed on the price. Nothing to do now: the buyer sets up the safe next, and you will see a Join button here.";
	if (x.phase === "NONE") return x.seat === 1 ? "First you both agree on the price. Then you set up the safe here." : "First agree on the price. Then the buyer sets up the safe and you join it.";
	if (c.join && arb) return "Join the safe. Money can leave it only when 2 of the 3 of you agree. Check the amount and that you are named as the arbiter.";
	if (c.join && sealed) {
		const amt = x.setup && x.setup.amount;
		return "The buyer set up a safe" + (amt ? " for " + amt + " ZEC" : "") + (x.invite && x.invite.collateral_zat ? " and asks you for a guarantee" : "") + ". No arbiter is chosen: if one of you opens a dispute, the forum network draws one by lot. Join the safe.";
	}
	if (c.join) {
		const amt = x.setup && x.setup.amount, nick = x.invite && x.invite.arbiter_nick;
		return "The buyer set up a safe" + (amt ? " for " + amt + " ZEC" : "") + (nick ? " with @" + nick + " as the arbiter" : "") + (x.invite && x.invite.collateral_zat ? ", and asks you for a guarantee" : "") + ". The arbiter steps in only if you two disagree. Don’t know them? Ask in the chat first. Then join the safe.";
	}
	if (x.phase === "SETUP" && sealed) return "Building the safe together with the " + (seller ? "buyer" : "seller") + ". This takes a moment.";
	if (x.phase === "SETUP" && x.dkg && !x.dkg.joined.includes("arbiter") && !arb) return "We asked " + (x.invite && x.invite.arbiter_nick ? "@" + x.invite.arbiter_nick : "the arbiter") + " to be the arbiter; this can take a while. Nothing can be paid into the safe before they accept. If they don’t answer, you can start again with someone else.";
	if (x.phase === "SETUP") return "Building the safe together with the other two. This takes a moment.";
	if (f && f.error && !arb) return "Can’t read the forum chain right now. Do not pay into this safe until it shows the validator checks.";
	if (f && !arb && !f.deposit_allowed && !x.funded && !(x.disputes && x.disputes.length)) {
		if (c.seal) return "Seal the arbiter seat: the arbiter’s key piece is locked away with the forum validators. Nobody can use it unless there is a dispute.";
		if (!f.my_seal_on_chain) return f.peer_seal_on_chain ? "Your seal is on its way to the forum chain. This takes a moment." : "Your seal is approved. It goes on the forum chain once the " + (seller ? "buyer" : "seller") + " seals too.";
		if (!f.peer_seal_on_chain) return "Waiting for the " + (seller ? "buyer" : "seller") + " to seal the arbiter seat.";
		return "The forum validators are checking the seals: " + Math.min(f.acks || 0, f.validators) + " of " + f.validators + ". " + (seller ? "The buyer can pay" : "Adding money unlocks") + " after " + f.acks_needed + " checks.";
	}
	if (c.deposit_collateral) return "Deposit your collateral of " + coll + " ZEC. The buyer pays after it is in.";
	if (c.wait_collateral) return "Waiting for the seller to deposit the collateral. Then you can pay.";
	if (c.deposit) return "Pay " + x.setup.amount + " ZEC into the safe. Nobody can take it out alone.";
	if (x.phase === "FUNDING") {
		if (x.seat === 1 && x.paid_tx) return "Your payment was sent (txid " + String(x.paid_tx).slice(0, 12) + "…). It shows in the safe once the Zcash network confirms it, usually a few minutes.";
		if (x.seat === 1 && x.prepay && x.prepay_err) return "Your payment of " + x.prepay + " ZEC could not go out: " + x.prepay_err + ". Nothing is in the safe yet.";
		if (x.seat === 1 && x.prepay) return "You approved paying " + x.prepay + " ZEC: it goes out by itself as soon as the safe is ready. Keep this page open until then. Nothing is in the safe yet.";
		return x.seat === 1 ? "Nothing is in the safe yet: 0 ZEC. Pay into it to go on." : "Waiting for the buyer to pay. Nothing is in the safe yet: 0 ZEC.";
	}
	if (c.cosign && x.request.from === "arbiter" && (x.seat === 1 && x.request.outcome === "refund" || x.seat === 2 && x.request.outcome === "release")) return "The arbiter decided for you. Your app is checking the payout and signing it; the money comes to you in a few minutes.";
	if (c.cosign && x.seat === 2 && x.request.from === "buyer" && x.request.outcome === "release") return "The buyer confirmed they got the item. Your app is checking the payout and signing it; the money comes to you in a few minutes.";
	if (c.cosign && x.seat === 1 && x.request.from === "seller" && x.request.outcome === "refund") return "The seller agreed to give your money back. Your app is checking it and signing; the money comes back in a few minutes.";
	if (c.cosign) return "The " + x.request.from + " asks you to sign: " + outcomeText(x.request.outcome) + ". Review it and co-sign.";
	if (x.request && x.request.mine && ![
		"RELEASED",
		"REFUNDED",
		"COMPENSATED"
	].includes(x.phase)) return (arb ? "Your decision is sent: " : "Sent: ") + outcomeText(x.request.outcome) + ". The " + x.request.to + "’s app checks it and adds the second signature by itself; then the money moves.";
	if (x.phase === "SIGNING") return "The payout is being sent" + (x.request && x.request.outcome ? ": " + outcomeText(x.request.outcome) + "." : ".");
	if (writingDispute && x.seat !== 3) return "Write what went wrong in the Safe payment card and press “Send dispute”. The money stays in the safe until the arbiter decides.";
	if (f && !arb && !f.arbiter && (f.dispute_open || f.my_dispute_approved)) {
		const mineD = x.disputes && x.disputes.some((d) => d.by === (seller ? "seller" : "buyer"));
		if (!f.dispute_open) return "Your dispute is on its way to the forum chain. Then an arbiter is drawn by lot.";
		return (f.dispute_by === (seller ? "seller" : "buyer") ? "You opened a dispute: it is recorded on the forum chain. " : "The " + f.dispute_by + " opened a dispute. ") + "An arbiter is being drawn by lot" + (f.beacon_z ? " (this waits for Zcash block " + f.beacon_z + ")" : "") + ". The money stays in the safe. " + (mineD ? "Nothing to do until then." : "Write your side below meanwhile.");
	}
	if (c.disclose && !x.shared) return (f && f.arbiter ? "The forum network drew an arbiter by lot. " : "") + "A dispute is open: the money stays in the safe until the arbiter decides. Show your chat to the arbiter" + (x.disputes && x.disputes.some((d) => d.by === (seller ? "seller" : "buyer")) ? "." : ", and write your side in the Safe payment card.");
	const mine = x.disputes && x.disputes.some((d) => d.by === (seller ? "seller" : "buyer"));
	const openedByMe = x.disputes && x.disputes.length && x.disputes[0].by === (seller ? "seller" : "buyer");
	if (!arb && x.ruling && ![
		"RELEASED",
		"REFUNDED",
		"COMPENSATED"
	].includes(x.phase)) return x.seat === 1 && x.ruling === "refund" || x.seat === 2 && x.ruling === "release" ? "The arbiter decided for you. Your app is checking the payout and signing it; the money comes to you in a few minutes." : "The arbiter decided: " + outcomeText(x.ruling) + ". The money moves when the " + (seller ? "buyer" : "seller") + "’s app adds its signature.";
	if (!arb && x.disputes && x.disputes.length) return mine ? (openedByMe ? "You opened a dispute." : "You answered the dispute.") + " The arbiter reads both sides and decides who gets the money. Nothing to do until then." : "The " + (seller ? "buyer" : "seller") + " opened a dispute. Add your side below; the arbiter reads both and decides.";
	if (arb && f && !f.seat3_share && !c.rule) return "You were drawn by lot as the arbiter of this deal. Your app is collecting the sealed key from the forum validators (" + Math.min(f.releases || 0, f.releases_needed) + " of " + f.releases_needed + "). Meanwhile read both sides below.";
	if (arb) return c.rule ? "A dispute is open. Read both sides and their chat in the Safe payment card. The buttons to pick who gets the money are at the bottom." : "You’re all set. If the buyer or the seller opens a dispute, it shows up here. Nothing to do until then.";
	if (seller) return sent ? "You told the buyer the item is on its way. When they confirm they got it, the money comes to you." : "The money is in the safe. Send the item now. When the buyer confirms they got it, the money comes to you.";
	if (sent) return "The seller says the item is on its way. When you get it, press “I got it — pay the seller”. Something wrong? Open a dispute.";
	return "Your money is in the safe. Now the seller sends the item. When you get it, press “I got it — pay the seller”. Something wrong? Open a dispute.";
}
/** Arbiter suggestions: names from your own deal list (never looked up or sent), without this deal's other side and you. */
function knownNicks(deals, cur, mine) {
	const out = [];
	const clash = new Set((deals || []).filter((d) => d.peer_nick && (d.dispute || d.escrow_done && d.escrow_done !== "release")).map((d) => d.peer_nick));
	for (const d of deals || []) {
		const n = d.peer_nick;
		if (!n || n === mine || clash.has(n) || cur && (d.deal === cur.deal || n === cur.peer_nick) || out.includes(n)) continue;
		out.push(n);
	}
	return out.slice(0, 6);
}
var USD_RE = /^(\d{1,9})(?:\.(\d{1,2}))?$/;
var RATE_RE = /^(\d{1,7})(?:\.(\d{1,6}))?$/;
function micro(m, digits) {
	return BigInt(m[1]) * 1000000n + BigInt((m[2] || "").padEnd(digits, "0").slice(0, digits).padEnd(6, "0"));
}
function zecForUsd(usdTxt, rateTxt) {
	const u = USD_RE.exec(String(usdTxt).trim());
	const r = RATE_RE.exec(String(rateTxt).trim());
	if (!u || !r) return null;
	const usd = micro(u, 2);
	const rate = micro(r, 6);
	if (usd === 0n || rate === 0n) return null;
	const zat = (usd * 100000000n + rate / 2n) / rate;
	if (zat === 0n || zat > 2100000000000000n) return null;
	const whole = zat / 100000000n;
	const frac = (zat % 100000000n).toString().padStart(8, "0").replace(/0+$/, "");
	return whole.toString() + (frac ? "." + frac : "");
}
function usdForZec(zecTxt, rateTxt) {
	const z = /^(\d{1,8})(?:\.(\d{1,8}))?$/.exec(String(zecTxt).trim());
	const r = RATE_RE.exec(String(rateTxt).trim());
	if (!z || !r) return null;
	const cents = ((BigInt(z[1]) * 100000000n + BigInt((z[2] || "").padEnd(8, "0"))) * micro(r, 6) / 10000n + 50000000n) / 100000000n;
	return (cents / 100n).toString() + "." + (cents % 100n).toString().padStart(2, "0");
}
function parseRate(j) {
	const v = j && j.usd;
	if (typeof v !== "number" || !Number.isFinite(v) || v < .01 || v > 9999999) return null;
	return String(Math.round(v * 1e6) / 1e6);
}
// src/store.js
var st = /* @__PURE__ */ reactive({
	paired: false,
	sent: {},
	withheld: [],
	repin: null,
	pairError: null,
	info: null,
	route: {
		name: "home",
		params: {},
		key: "/home"
	},
	cases: [],
	invites: [],
	deals: [],
	dealsLoaded: false,
	dealsError: null,
	current: null,
	dstate: null,
	msgs: null,
	detailsTab: false,
	viewChat: false,
	pendings: [],
	pendingLoaded: false,
	pendingError: null,
	prof: null,
	profError: null,
	search: {
		q: null,
		input: "",
		data: null,
		loading: false,
		seq: 0
	},
	offline: false,
	seen: {},
	previews: {},
	dismissed: {},
	toast: {
		id: null,
		until: 0
	},
	buyFrom: null,
	now: Date.now(),
	notice: null,
	dialog: {
		deal: null,
		terms: null,
		present: null,
		arbitrate: null
	},
	esc: null,
	wallet: null,
	walletError: null,
	syncing: false,
	syncSec: 0,
	syncStarted: 0,
	syncDone: false,
	syncError: null,
	syncRetryAt: 0
});
var NET_VIEWS = [
	"overview",
	"proposals",
	"proposal",
	"members",
	"member",
	"treasury",
	"arbiters",
	"blocks",
	"block"
];
var NET_NAV = {
	proposal: "proposals",
	member: "members",
	block: "blocks"
};
var MY_VIEWS = [
	"home",
	"deals",
	"search",
	"profile",
	"confirms"
];
/** #/home, #/deals, #/deals/<deal> (opens that chat), #/search?q=, #/profile, #/confirms; network: #/overview, #/proposals?f=, #/proposal/<id>, #/members,
*  #/member/<id>, #/treasury, #/arbiters?setup=<hash>, #/blocks?before=N, #/block/<h>. Anything else → #/home. */
function parseRoute(hash) {
	const h = hash.replace(/^#/, "") || "/home";
	const qi = h.indexOf("?");
	const path = qi >= 0 ? h.slice(0, qi) : h;
	const params = {};
	if (qi >= 0) for (const kv of h.slice(qi + 1).split("&")) {
		const i = kv.indexOf("=");
		if (i > 0) try {
			params[kv.slice(0, i)] = decodeURIComponent(kv.slice(i + 1));
		} catch (e) {}
	}
	const seg = path.split("/").filter(Boolean);
	const hex = (x) => /^[0-9a-f]{64}$/.test(x || "");
	const name = seg[0] || "home";
	if (MY_VIEWS.includes(name) && seg.length === 1) return {
		name,
		params,
		key: h
	};
	if (name === "deals" && hex(seg[1])) return {
		name,
		params: { deal: seg[1] },
		key: h
	};
	if ([
		"overview",
		"proposals",
		"members",
		"treasury",
		"arbiters",
		"blocks"
	].includes(name) && seg.length === 1) return {
		name,
		params,
		key: h
	};
	if (name === "proposal" && hex(seg[1])) return {
		name,
		params: { id: seg[1] },
		key: h
	};
	if (name === "member" && hex(seg[1])) return {
		name,
		params: { id: seg[1] },
		key: h
	};
	if (name === "block" && /^\d{1,15}$/.test(seg[1] || "")) return {
		name,
		params: { h: seg[1] },
		key: h
	};
	return {
		name: "home",
		params: {},
		key: "/home"
	};
}
var view = computed(() => NET_VIEWS.includes(st.route.name) ? "net" : st.route.name);
var navView = computed(() => NET_NAV[st.route.name] || st.route.name);
function go(v) {
	const h = "#/" + v;
	if (location.hash === h) onRoute();
	else location.hash = h;
}
function onRoute() {
	if (!st.paired) return;
	const r = parseRoute(location.hash);
	const prev = view.value;
	st.route = r;
	const v = view.value;
	if (v !== "net") document.title = "ZBOND";
	if (v === "search") {
		if (typeof r.params.q === "string" && r.params.q !== st.search.input) {
			st.search.input = r.params.q;
			runSearch(r.params.q);
		} else if (prev !== "search" && st.search.q === null) runSearch(st.search.input);
	}
	if (v === "profile") loadProfile().catch(() => {});
	if (v === "deals" && r.params.deal && st.current !== r.params.deal) select(r.params.deal);
}
var noticeTimer = null;
var noticeSeq = 0;
function notice(msg, bad, ms) {
	st.notice = {
		msg,
		bad: !!bad,
		seq: ++noticeSeq
	};
	clearTimeout(noticeTimer);
	noticeTimer = setTimeout(() => {
		st.notice = null;
	}, ms || (bad ? 6e3 : 3200));
}
async function copy(text, what) {
	try {
		await navigator.clipboard.writeText(text);
		notice(what + " copied");
	} catch (e) {
		notice("Copy failed: " + text, true);
	}
}
function dealTotal(d) {
	return (d.n0 || 0) + (d.n1 || 0);
}
/** Messages from the other side that the chat shows (not the safe's hidden key/signing plumbing). */
function lastShown(list) {
	for (let i = list.length - 1; i >= 0; i--) {
		const m = list[i];
		if (m.kind !== 6 || escLabel(m)) {
			if (escLabel(m) === "opened a dispute" && list.slice(0, i).some((x) => escLabel(x) === "opened a dispute")) return {
				...m,
				answered: true
			};
			return m;
		}
	}
	return null;
}
function shownIn(list) {
	return list.filter((m) => !m.mine && (m.kind !== 6 || escLabel(m))).length;
}
/** Unread messages of a deal: what the other side wrote since I last looked at the chat. */
function unreadOf(d) {
	const p = st.previews[d.deal];
	if (d.deal === st.current || !p || p.shown == null) return 0;
	return Math.max(0, p.shown - (st.seen[d.deal] ?? p.shown));
}
var curDeal = computed(() => st.deals.find((x) => x.deal === st.current) || null);
/** The seller pressed “I've sent the item” in the open deal's chat (a plain chat message, from either view). */
/** The dispute form is open in the safe panel: the chat banner then hides "pay the seller" so a wrong click can't pay. */
var disputing = /* @__PURE__ */ ref(false);
var itemSent = computed(() => !!(st.msgs && st.msgs.list.some((m) => ![
	1,
	4,
	5,
	6
].includes(m.kind) && /^I’ve sent the item/.test(m.safe_text || ""))));
var waitingCount = computed(() => st.pendings.filter((x) => x.state === "waiting").length);
var unreadCount = computed(() => {
	let n = 0;
	for (const d of st.deals) if (!hiddenLink(d)) n += unreadOf(d);
	return n;
});
function select(deal) {
	if (st.current !== deal) {
		st.dstate = null;
		st.detailsTab = false;
		st.msgs = null;
		st.esc = null;
	}
	st.current = deal;
	st.viewChat = true;
	msgsDirty = true;
	refresh();
}
var previewsLoaded = false;
/** The open chat must be read on the next tick whatever its count says (the person opened it, or acted in it). */
var msgsDirty = true;
async function loadPreviews() {
	const firstLoad = !previewsLoaded;
	for (const d of st.deals) {
		if (d.deal === st.current) continue;
		const total = dealTotal(d);
		const p = st.previews[d.deal];
		if (d.session && (!p || p.total !== total)) try {
			const msgs = await api("GET", "/api/messages?deal=" + encodeURIComponent(d.deal));
			const shown = shownIn(msgs);
			if (!(d.deal in st.seen)) st.seen[d.deal] = firstLoad ? shown : 0;
			st.previews[d.deal] = {
				total,
				shown,
				last: lastShown(msgs)
			};
		} catch (e) {}
	}
	previewsLoaded = true;
}
/** Reads the open chat. The message count (from the deal list, on this device) says whether anything can be new:
*  a tick with the same count does not ask for the whole list again (А-113). `force` after the person opened the
*  chat or did something in it, where a count can lag behind what the chat should show. */
/** After the person sent a message: show it now, without waiting for the next tick's sync. */
function showSent() {
	return loadMessages(true).catch(() => {});
}
async function loadMessages(force) {
	const d = curDeal.value;
	if (!d || !d.session) return;
	const total = dealTotal(d);
	const p = st.previews[d.deal];
	if (!force && st.msgs && st.msgs.deal === d.deal && p && p.total === total) return;
	const list = await api("GET", "/api/messages?deal=" + encodeURIComponent(d.deal));
	if (d.deal !== st.current) return;
	const shown = shownIn(list);
	st.seen[d.deal] = shown;
	st.previews[d.deal] = {
		total,
		shown,
		last: lastShown(list)
	};
	if (!st.msgs || st.msgs.deal !== d.deal || JSON.stringify(st.msgs.list) !== JSON.stringify(list)) st.msgs = {
		deal: d.deal,
		list
	};
}
/** Asks ZBOND for a privileged action; it only becomes real after `y <id>` in the ZBOND window. */
var DONE_NOW = {
	"/api/accept": "Price accepted",
	"/api/invitation/accept": "Chat opened"
};
var PREPARING = "Preparing… you will be asked to approve in a moment";
var inflight$1 = /* @__PURE__ */ new Set();
async function request(path, body) {
	const key = path + " " + JSON.stringify(body || {});
	if (inflight$1.has(key)) return null;
	inflight$1.add(key);
	try {
		return await requestOnce(path, body);
	} finally {
		inflight$1.delete(key);
	}
}
async function requestOnce(path, body) {
	const slow = setTimeout(() => notice(PREPARING, false, 6e4), 1500);
	try {
		const r = await api("POST", path, body);
		clearTimeout(slow);
		if (st.notice && st.notice.msg === PREPARING) st.notice = null;
		if (r && r.pending == null) {
			notice(DONE_NOW[path] || "Done");
			msgsDirty = true;
			refresh();
			return r;
		}
		if (r.again) notice("Already waiting for your approval in the secure window");
		st.sent[sentKey(path, body)] = {
			id: r.pending,
			done: 0
		};
		announced(r.pending);
		await loadPending();
		return r;
	} catch (e) {
		clearTimeout(slow);
		notice(e.message, true);
		return null;
	}
}
/** A new pending id: show its toast even if an older one was dismissed. */
function announced(id) {
	delete st.dismissed[id];
	st.toast = {
		id,
		until: 0
	};
}
var SENT_KEEP_MS = 18e4;
function sentKey(path, body) {
	return path + "|" + (body && (body.deal || body.target) || "");
}
/** An approved (or still waiting) request for `path` of this deal or target. */
function sent(path, deal) {
	return !!st.sent[path + "|" + (deal || "")];
}
/** Escrow actions whose button an approved request hides (path → the `can` flags it answers). */
var ESC_HIDE = {
	join: ["join"],
	"confirm-setup": ["confirm_setup"],
	seal: ["seal"],
	deposit: ["deposit", "deposit_collateral"],
	cosign: ["cosign"],
	outcome: [
		"release",
		"rule",
		"agree_refund"
	],
	disclose: ["disclose"],
	dispute: ["dispute"]
};
/** The escrow's `can` flags without the actions already approved and on their way to the chain. */
function maskCan(c, deal) {
	const m = { ...c || {} };
	for (const [p, keys] of Object.entries(ESC_HIDE)) if (sent("/api/escrow/" + p, deal)) for (const k of keys) m[k] = false;
	return m;
}
/** An approved request of this deal waits for the chain. */
function sentDone(deal) {
	return Object.entries(st.sent).some(([k, v]) => v.done && k.endsWith("|" + deal));
}
function syncSent() {
	const now = Date.now();
	for (const [k, v] of Object.entries(st.sent)) {
		const p = (st.pendings || []).find((x) => x.id === v.id);
		if (!p || p.state === "declined" || p.state === "failed" || p.state === "expired") delete st.sent[k];
		else if (p.state === "done" && !v.done) v.done = now;
		else if (v.done && now - v.done > SENT_KEEP_MS) delete st.sent[k];
	}
}
/** The shown state of a deal changed: approved actions of it are reflected now. */
function clearSent(deal) {
	for (const [k, v] of Object.entries(st.sent)) if (v.done && k.endsWith("|" + deal)) delete st.sent[k];
}
async function loadPending() {
	const before = st.pendings.filter((x) => x.state === "done").length;
	try {
		st.pendings = await api("GET", "/api/pending");
		st.pendingError = null;
		st.pendingLoaded = true;
	} catch (e) {
		if (!st.pendingLoaded) st.pendingError = e.message;
	}
	syncSent();
	if (st.pendings.filter((x) => x.state === "done").length !== before) {
		profDirty = true;
		again = true;
	}
}
async function loadProfile() {
	try {
		st.prof = await api("GET", "/api/profile");
		st.profError = null;
	} catch (e) {
		if (!st.prof) st.profError = e.message;
	}
}
/** The Zcash member wallet; a failed read keeps `walletError` so Home can explain it and offer Retry. */
async function loadWallet() {
	try {
		st.wallet = await api("GET", "/api/wallet");
		st.walletError = null;
	} catch (e) {
		if (!st.wallet) st.walletError = e.message;
	}
}
/** Reads the deal list (kept on this device): its error is shown instead of a skeleton only before the first read. */
async function loadDeals() {
	try {
		const deals = await api("GET", "/api/deals");
		if (JSON.stringify(deals) !== JSON.stringify(st.deals)) st.deals = deals;
		st.dealsLoaded = true;
		st.dealsError = null;
	} catch (e) {
		if (!st.dealsLoaded) st.dealsError = e.message;
	}
}
/** "Start deal" with someone from Search or the directory: the simple path on Home (one approval adds the deal, opens
*  the chat and sends the price, so the seller gets the request at once). Without a peer: the advanced dialog, which
*  only adds the deal here and sends nothing yet. */
function openDealDialog(peer) {
	if (peer && peer.id) {
		st.buyFrom = {
			seller: peer.nick || peer.id,
			n: Date.now()
		};
		go("home");
		return;
	}
	st.dialog.deal = {
		peer: peer || null,
		n: Date.now()
	};
}
function openTermsDialog(prefill) {
	st.dialog.terms = {
		prefill: prefill || null,
		n: Date.now()
	};
}
function openPresentDialog() {
	st.dialog.present = { n: Date.now() };
}
function openArbitrateDialog() {
	st.dialog.arbitrate = { n: Date.now() };
}
/** Escrow is in this build and ZBOND was started with a lightwalletd. */
var escrowOn = computed(() => !!(st.info && st.info.escrow && st.info.escrow.available));
/** The deal whose escrow the selected chat shows: the deal itself, or the main deal of an escrow link chat. */
var escDeal = computed(() => {
	const d = curDeal.value;
	if (!d) return null;
	return d.link && d.link.main ? d.link.main : d.deal;
});
async function loadEscrow() {
	if (!escrowOn.value) {
		st.esc = null;
		st.wallet = null;
		return;
	}
	await loadWallet();
	const deal = escDeal.value;
	if (!deal) {
		st.esc = null;
		return;
	}
	let e;
	try {
		e = await api("GET", "/api/escrow?deal=" + encodeURIComponent(deal));
	} catch (err) {
		e = {
			deal,
			error: err.message
		};
	}
	if (escDeal.value !== deal) return;
	const sig = (x) => JSON.stringify(x && [
		x.can,
		x.phase,
		x.shared,
		x.request,
		x.disputes,
		x.ruling,
		x.result,
		x.forum && x.forum.appeal && [
			x.forum.appeal.can_appeal,
			x.forum.appeal.appeal,
			x.forum.appeal.cover
		]
	]);
	if (st.esc && st.esc.deal === deal && sig(e) !== sig(st.esc)) clearSent(deal);
	if (JSON.stringify(e) !== JSON.stringify(st.esc)) st.esc = e;
}
/** Opening a dispute only sends a chat message (no money moves): no window approval. With a sealed arbiter seat
*  (А-60.3) it is also posted on the forum chain, signed by my ID: then ZBOND answers `{pending}` and the secure window
*  asks first. Returns 'sent', 'pending' or false. */
async function openDispute(deal, reason) {
	try {
		const r = await api("POST", "/api/escrow/dispute", {
			deal,
			reason
		});
		if (r && r.pending != null) {
			st.sent["/api/escrow/dispute|" + deal] = {
				id: r.pending,
				done: 0
			};
			announced(r.pending);
			await loadPending();
			return "pending";
		}
		notice("Sent to the other side and the arbiter.");
		refresh();
		return "sent";
	} catch (e) {
		notice(e.message, true);
		return false;
	}
}
async function runSearch(q) {
	const s = st.search;
	const seq = ++s.seq;
	s.q = q;
	s.loading = true;
	try {
		const r = await api("GET", "/api/search?q=" + encodeURIComponent(q));
		if (seq !== s.seq) return;
		s.data = r;
	} catch (e) {
		if (seq === s.seq) s.data = { error: e.message };
	} finally {
		if (seq === s.seq) s.loading = false;
	}
}
var EVENTS = {
	session_opened: ["Private chat opened", false],
	anchor_accepted: ["Chat sealed by both of you", false],
	anchor_cosigned: ["You co-signed the chat seal", false],
	anchor_proposed: ["The other person asks you to co-sign the chat seal", false],
	rejected: ["Rejected an invalid message", true],
	dropped: ["Dropped a message", true],
	anchor_rejected: ["Rejected a chat seal", true],
	handshake_rejected: ["Rejected a handshake", true]
};
var busy = false;
var profDirty = false;
var again = false;
var tick = 0;
/** The first `/api/sync` after sign-in can take minutes and blocks the engine's single thread, so it gets a longer
*  budget than ordinary calls and a visible state: elapsed seconds while it runs, an error with Retry if it fails. */
var SYNC_TIMEOUT = 3e5;
var syncTimer = null;
function syncBegin() {
	st.syncing = true;
	st.syncStarted = Date.now();
	st.syncSec = 0;
	clearInterval(syncTimer);
	syncTimer = setInterval(() => {
		if (st.syncing) st.syncSec = Math.round((Date.now() - st.syncStarted) / 1e3);
	}, 1e3);
}
function syncEnd(err) {
	st.syncing = false;
	clearInterval(syncTimer);
	syncTimer = null;
	if (err) {
		st.syncError = err;
		st.syncRetryAt = Date.now() + 6e4;
	} else {
		st.syncDone = true;
		st.syncError = null;
		st.syncRetryAt = 0;
	}
}
/** The person pressed Retry: clear the error and start a fresh refresh now. */
function retrySync() {
	st.syncError = null;
	st.syncRetryAt = 0;
	st.syncSec = 0;
	refresh();
}
async function refresh() {
	if (!paired()) return;
	if (busy) {
		again = true;
		return;
	}
	if (st.syncError && Date.now() < st.syncRetryAt) return;
	busy = true;
	try {
		if (!st.dealsLoaded) await loadDeals();
		if (!st.prof) await loadProfile();
		if (!st.wallet && escrowOn.value) await loadWallet();
		syncBegin();
		let s;
		try {
			s = await api("POST", "/api/sync", {}, { timeout: SYNC_TIMEOUT });
			syncEnd(null);
		} catch (e) {
			syncEnd(e.message);
			throw e;
		}
		for (const e of s.events || []) {
			const ev = EVENTS[e.type];
			const d = e.deal && (st.deals || []).find((x) => x.deal === e.deal);
			const inDeal = d && d.title ? " · " + d.title : "";
			if (ev) notice(ev[0] + (e.code ? " (" + e.code + ")" : "") + (e.k && !/^anchor_/.test(e.type) ? " #" + e.k : "") + inDeal, ev[1]);
			if (e.type === "message" && e.kind === 1 && e.deal !== st.current) notice("New message about the price" + (inDeal || " in a deal"));
			if (e.type === "message" && e.kind !== 4 && (document.hidden || e.deal !== st.current)) notify("New message from " + (d ? personName(d.peer_nick, d.peer) : "someone"), d && d.title ? "In the deal “" + d.title + "”. Open ZBOND to read it." : "Open ZBOND to read it.", "msg-" + e.deal, "#/deals");
			if (e.type === "message" && e.kind === 5) notice("A counterparty presented their deal history");
			if (e.type === "censorship_proven") notice("Your proof went through: " + e.what + " is in the forum chain now, and validator #" + e.seat + " has " + e.faults + " proven censorship fault" + (e.faults === 1 ? "" : "s") + " on record.", false, 15e3);
			if (e.type === "censored") notice("The forum chain is holding back " + e.what + ": validator #" + e.seat + " took it at block " + e.taken_at + ", still not in a block at " + e.now + ". Proof kept.", true, 15e3);
			if (e.type === "escrow_broadcast") notice("Sent to the Zcash network. It shows on chain within a few minutes.");
		}
		await loadDeals();
		if (st.current && !curDeal.value) st.current = null;
		if (!st.current && st.deals.length && !matchMedia("(max-width: 860px)").matches) st.current = st.deals[0].deal;
		const force = msgsDirty;
		msgsDirty = false;
		await loadMessages(force);
		const before = unreadCount.value;
		await loadPreviews();
		if (unreadCount.value > before) notice("New message" + (unreadCount.value > 1 ? "s" : "") + ": " + unreadCount.value + " unread in My deals", false, 6e3);
		const slow = tick % 4 === 0;
		if (!st.prof || profDirty || slow || view.value === "profile") {
			profDirty = false;
			await loadProfile();
		}
		tick++;
		const d = curDeal.value;
		if (d) {
			const sd = await api("GET", "/api/state?deal=" + encodeURIComponent(d.deal));
			if (sd.deal === st.current && JSON.stringify(sd) !== JSON.stringify(st.dstate)) st.dstate = sd;
		}
		await loadEscrow();
		try {
			const iv = await api("GET", "/api/invitations");
			if (JSON.stringify(iv) !== JSON.stringify(st.invites)) {
				for (const x of iv || []) if (!knownInvites.has(x.deal)) {
					notice(personName(x.nick, x.buyer) + " sent you a private request: open Home to see it", false, 9e3);
					notify(personName(x.nick, x.buyer) + " sent you a private request", "Open ZBOND to see it.", "inv-" + x.deal, "#/home");
				}
				st.invites = iv;
			}
			for (const x of iv || []) knownInvites.add(x.deal);
		} catch (e) {}
		try {
			const cs = (await api("GET", "/api/escrow/cases") || {}).cases || [];
			if (JSON.stringify(cs) !== JSON.stringify(st.cases)) st.cases = cs;
		} catch (e) {}
		if (slow) {
			try {
				const p = await api("GET", "/api/forum/pin");
				st.repin = p && p.differs ? p : null;
			} catch (e) {}
			try {
				const w = (await api("GET", "/api/chain/withheld") || {}).withheld || [];
				if (JSON.stringify(w) !== JSON.stringify(st.withheld)) st.withheld = w;
			} catch (e) {}
		}
		const n = unreadCount.value + (st.invites || []).length;
		if (typeof document !== "undefined") document.title = (n ? "(" + n + ") " : "") + baseTitle;
		await loadPending();
	} catch (e) {
		if (paired() && !st.offline) notice(e.message, true);
	} finally {
		busy = false;
		if (again) {
			again = false;
			refresh();
		}
	}
}
var knownInvites = /* @__PURE__ */ new Set();
var baseTitle = typeof document !== "undefined" ? document.title.replace(/^\(\d+\) /, "") : "";
async function loadInfo() {
	st.info = await api("GET", "/api/info");
}
async function start() {
	setHooks({
		revoked: (msg) => {
			st.paired = false;
			st.pairError = msg;
		},
		reach: (ok) => {
			st.offline = !ok;
		}
	});
	window.addEventListener("hashchange", onRoute);
	const err = await pair();
	if (err) st.pairError = err;
	st.paired = paired();
	if (!st.paired) return;
	onRoute();
	try {
		await loadInfo();
	} catch (e) {
		notice(e.message, true);
	}
	await refresh();
	setInterval(refresh, 2500);
	setInterval(() => {
		if (st.toast.until) st.now = Date.now();
	}, 1e3);
}
// src/net/model.js
var PHASES = [
	"Proposed",
	"Voting",
	"Tally",
	"Decided",
	"Confirmed",
	"Executed"
];
var CAT_LABEL = {
	open: "Open",
	passed: "Passed",
	rejected: "Rejected",
	executed: "Executed"
};
function categoryOf(p, pend) {
	if (p.result === 0) return "open";
	if (p.result === 1) return pend && pend.status === 2 ? "executed" : "passed";
	return "rejected";
}
function phaseOf(p, pend, h, need) {
	if (p.result === 0) {
		if (h + 1 < p.vote_start) return {
			idx: 0,
			stop: false
		};
		if (h + 1 < p.end) return {
			idx: 1,
			stop: false
		};
		return {
			idx: 2,
			stop: false
		};
	}
	if (p.result !== 1) return {
		idx: 3,
		stop: true
	};
	if (!pend) return {
		idx: 3,
		stop: false
	};
	if (pend.status === 2) return {
		idx: 5,
		stop: false
	};
	if (pend.status === 3) return {
		idx: 3,
		stop: true
	};
	if (pend.status === 1 || pend.confirms.length >= need) return {
		idx: 4,
		stop: false
	};
	return {
		idx: 3,
		stop: false
	};
}
/** Bond outcome per the STF tally hook: burned on no quorum or spam (yes < 10 % of yes+no). */
function bondState(p) {
	if (p.result === 0) return "held";
	if (p.result === 3) return "burned";
	if (p.result === 4) return "returned";
	const yn = p.yes + p.no;
	return yn > 0 && 10 * p.yes < yn ? "burned" : "returned";
}
function model(s) {
	const m = {
		byId: {},
		byKey: {},
		pend: {},
		props: [],
		members: [],
		people: [],
		nodes: [],
		cats: {
			all: 0,
			open: 0,
			passed: 0,
			rejected: 0,
			executed: 0
		}
	};
	(s.pending || []).forEach((x) => {
		m.pend[x.proposal] = x;
	});
	(s.members || []).forEach((x) => {
		const r = {
			id: x.id,
			nick: x.nick,
			nameKey: x.name_key,
			nameSince: x.name_since,
			registered: x.registered,
			edPk: x.ed_pk,
			seat: x.validator_seat,
			committee: x.committee_index,
			banned: x.banned,
			balance: x.balance,
			authored: [],
			passed: 0,
			ballots: []
		};
		m.byId[x.id] = r;
		if (x.name_key) m.byKey[x.name_key] = r;
		m.members.push(r);
		(r.seat === null || r.seat === void 0 ? m.people : m.nodes).push(r);
	});
	(s.proposals || []).forEach((p) => {
		const pend = m.pend[p.id];
		const c = categoryOf(p, pend);
		const q = {
			p,
			pend,
			cat: c,
			ph: phaseOf(p, pend, s.height, s.confirm_need || 0)
		};
		m.props.push(q);
		m.cats.all++;
		m.cats[c]++;
		const a = m.byId[p.author];
		if (a) {
			a.authored.push(q);
			if (p.result === 1) a.passed++;
		}
	});
	m.props.sort((a, b) => b.p.start - a.p.start || (a.p.id < b.p.id ? -1 : 1));
	m.byPid = {};
	m.props.forEach((q) => {
		m.byPid[q.p.id] = q;
	});
	(s.ballots || []).forEach((b) => {
		const who = m.byKey[b.name_key];
		if (who && who.ballots.indexOf(b.proposal) < 0) who.ballots.push(b.proposal);
	});
	m.openProps = m.props.filter((q) => q.p.result === 0);
	m.executed = m.props.filter((q) => q.cat === "executed");
	m.paid = m.executed.reduce((a, q) => a + q.pend.amount, 0);
	m.named = m.members.filter((x) => x.nick !== null).length;
	return m;
}
function statusChip(q) {
	const p = q.p;
	if (q.cat === "open") return ["chip chip-open", q.ph.idx === 0 ? "Proposed" : q.ph.idx === 1 ? "Voting" : "Tallying"];
	if (q.cat === "executed") return ["chip chip-solid", "Executed"];
	if (q.cat === "passed") {
		const st = q.pend ? q.pend.status : 0;
		return ["chip", st === 3 ? "Passed · not approved" : st === 1 ? "Passed · approved" : "Passed"];
	}
	return ["chip chip-muted", p.result === 3 ? "No quorum" : p.result === 4 ? "Tally failed" : "Rejected"];
}
function payoutChip(x) {
	return x.status === 2 ? ["chip chip-solid", "Executed"] : x.status === 3 ? ["chip chip-muted", "Not approved"] : x.status === 1 ? ["chip", "Approved"] : ["chip chip-open", "Awaiting confirms"];
}
// src/net/store.js
var POLL_MS = 2e3;
var S = /* @__PURE__ */ shallowRef(null);
var M = /* @__PURE__ */ shallowRef(null);
var net = /* @__PURE__ */ reactive({
	err: null,
	active: false,
	beat: 0,
	updated: ""
});
var lastText = "";
var lastHeight = null;
var inflight = false;
var statusAt = 0;
var nodeAddr = computed(() => st.info && st.info.node || null);
var nodeUrl = computed(() => nodeBase(st.info && st.info.node_url) || null);
function fetchJSON(path) {
	const qi = path.indexOf("?");
	const p = qi >= 0 ? path.slice(0, qi) : path;
	return api("GET", "/api/chain?path=" + encodeURIComponent(p) + (qi >= 0 ? "&" + path.slice(qi + 1) : ""));
}
function pollNow() {
	if (inflight || !nodeUrl.value || !paired()) return Promise.resolve();
	inflight = true;
	return api("GET", "/api/chain?path=%2Fstatus").then((j) => {
		statusAt = Date.now();
		const text = JSON.stringify(j);
		const wasErr = net.err;
		net.err = null;
		if (text !== lastText || wasErr) {
			lastText = text;
			S.value = j;
			M.value = model(j);
		}
		if (lastHeight !== null && j.height !== lastHeight) net.beat++;
		lastHeight = j.height;
		net.updated = (/* @__PURE__ */ new Date()).toLocaleTimeString("en-GB");
	}, (e) => {
		net.err = String(e.message || e);
	}).then(() => {
		inflight = false;
	});
}
setInterval(() => {
	if (net.active) pollNow();
}, POLL_MS);
function setActive(on) {
	net.active = on;
	if (on) pollNow();
}
function nickOf(id) {
	const r = M.value && M.value.byId[id];
	return r && r.nick !== null ? r.nick : null;
}
var sq = /* @__PURE__ */ reactive({
	remote: [],
	seq: 0
});
var sqTimer = null;
/** Network result groups for `raw`. Items: { href, glyph: {kind, …}, title, sub, kind }. Pure: reads the current
*  status and the block-hash lookups (lookupBlocks), both reactive. */
function searchGroups(raw) {
	if (!nodeUrl.value) return [];
	const q = raw.trim();
	const lq = q.toLowerCase();
	const groups = [];
	const s = S.value, m = M.value;
	if (!q || !s || !m) return groups;
	const isHex = /^[0-9a-f]+$/.test(lq);
	const members = m.members.filter((r) => r.nick !== null && r.nick.toLowerCase().indexOf(lq.replace(/^@/, "")) === 0 || isHex && lq.length >= 6 && r.id.indexOf(lq) === 0).slice(0, 6).map((r) => ({
		href: "#/member/" + r.id,
		glyph: {
			kind: "ident",
			id: r.id
		},
		title: r.nick !== null ? "@" + reveal(r.nick) : "Unnamed identity",
		sub: shortN(r.id, 12, 6) + (r.registered ? " · since @" + r.registered : ""),
		kind: "Governance ID"
	}));
	if (members.length) groups.push(["Network · Members", members]);
	const props = m.props.filter((x) => isHex && lq.length >= 4 && x.p.id.indexOf(lq) === 0 || lq.length >= 2 && typeof x.p.title === "string" && x.p.title.toLowerCase().indexOf(lq) >= 0).slice(0, 6).map((x) => ({
		href: "#/proposal/" + x.p.id,
		glyph: {
			kind: "icon",
			name: "doc"
		},
		title: reveal(x.p.title) || "(untitled proposal)",
		sub: shortN(x.p.id, 10, 4) + " · " + zec(x.p.amount) + " · " + CAT_LABEL[x.cat],
		kind: "Proposal"
	}));
	if (props.length) groups.push(["Network · Proposals", props]);
	const blocks = [];
	const hm = lq.replace(/^#/, "");
	if (/^\d+$/.test(hm) && hm.length < 16) {
		const h = parseInt(hm, 10);
		if (h >= 1 && h <= s.height) blocks.push({
			href: "#/block/" + h,
			glyph: {
				kind: "text",
				text: "#"
			},
			title: "Block #" + int(h),
			sub: h === s.height ? "chain tip" : s.height - h + " blocks below the tip",
			kind: "Height"
		});
	}
	sq.remote.forEach((b) => {
		if (b.prefix !== lq) return;
		b.hits.forEach((x) => {
			if (blocks.some((y) => y.href === "#/block/" + x.height)) return;
			blocks.push({
				href: "#/block/" + x.height,
				glyph: {
					kind: "text",
					text: "#"
				},
				title: "Block #" + int(x.height),
				sub: shortN(x.block_hash, 16, 6),
				kind: "Hash"
			});
		});
	});
	if (blocks.length) groups.push(["Network · Blocks", blocks]);
	return groups;
}
/** Refreshes /status for the search when it is missing or older than 10 s. */
function refreshIfStale() {
	if (nodeUrl.value && (!S.value || Date.now() - statusAt > 1e4)) pollNow();
}
/** Starts a debounced block-hash prefix lookup for `raw` (called on input, not from render). */
function lookupBlocks(raw) {
	if (!nodeUrl.value) return;
	const lq = raw.trim().toLowerCase();
	clearTimeout(sqTimer);
	if (/^[0-9a-f]{6,64}$/.test(lq) && !sq.remote.some((b) => b.prefix === lq)) {
		const my = ++sq.seq;
		sqTimer = setTimeout(() => {
			fetchJSON("/find-block?prefix=" + lq).then((j) => {
				if (my !== sq.seq) return;
				sq.remote = [{
					prefix: lq,
					hits: j.blocks || []
				}];
			}, () => {});
		}, 140);
	}
}
// src/components/Icon.vue
var _sfc_main$68 = {
	__name: "Icon",
	props: {
		name: {
			type: String,
			required: true
		},
		cls: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("svg", {
				class: normalizeClass(__props.cls ? "ico " + __props.cls : "ico"),
				"aria-hidden": "true"
			}, [createBaseVNode("use", { href: "#i-" + __props.name }, null, 8, ["href"])], 2);
		};
	}
};
// src/components/Avatar.vue
var _sfc_main$67 = {
	__name: "Avatar",
	props: {
		text: {
			type: String,
			default: ""
		},
		cls: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("span", { class: normalizeClass(__props.cls ? "avatar " + __props.cls : "avatar") }, toDisplayString(unref(initials)(__props.text)), 3);
		};
	}
};
// src/components/Rail.vue
var LOGO = "logo-mark.png";
var _sfc_main$66 = {
	__name: "Rail",
	setup(__props) {
		const openN = computed(() => S.value && !net.err && M.value.openProps.length ? String(M.value.openProps.length) : "");
		const membersN = computed(() => S.value && !net.err ? String(M.value.people.length) : "");
		const nick = computed(() => st.prof && st.prof.profile ? st.prof.profile.nick : null);
		const nodeTitle = computed(() => nodeAddr.value ? "Network pages read node " + nodeAddr.value + " through ZBOND (read-only). The node is not trusted: verify with zbond-verify." : "Started without --node: Network pages are empty.");
		const more = computed(() => ![
			"home",
			"deals",
			"confirms",
			"profile"
		].includes(navView.value));
		const cur = (v) => navView.value === v ? "page" : void 0;
		const sheet = /* @__PURE__ */ ref(false);
		const MORE = [
			[
				"search",
				"search",
				"Find people"
			],
			[
				"overview",
				"grid",
				"Network"
			],
			[
				"proposals",
				"doc",
				"Proposals"
			],
			[
				"members",
				"users",
				"Members"
			],
			[
				"treasury",
				"bank",
				"Treasury"
			],
			[
				"arbiters",
				"scale",
				"Arbiters"
			],
			[
				"blocks",
				"cube",
				"Blocks"
			]
		];
		function pick(v) {
			sheet.value = false;
			go(v);
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("nav", {
				class: "rail",
				"aria-label": "Main"
			}, [
				createBaseVNode("div", { class: "brand" }, [createBaseVNode("span", { class: "brand-mark logo" }, [createBaseVNode("img", {
					src: LOGO,
					alt: "",
					width: "30",
					height: "30"
				})]), createBaseVNode("span", { class: "brand-text" }, [createBaseVNode("span", { class: "brand-name" }, "ZBOND"), createBaseVNode("span", { class: "brand-sub" }, "Safe private deals")])]),
				createBaseVNode("ul", {
					class: "nav",
					role: "list"
				}, [
					createBaseVNode("li", null, [createBaseVNode("button", {
						type: "button",
						class: "nav-item",
						"data-view": "home",
						"aria-current": cur("home"),
						title: "Home",
						"aria-label": "Home",
						onClick: _cache[0] || (_cache[0] = ($event) => unref(go)("home"))
					}, [createVNode(_sfc_main$68, { name: "handshake" }), createBaseVNode("span", { class: "nav-label" }, "Home")], 8, ["aria-current"])]),
					createBaseVNode("li", null, [createBaseVNode("button", {
						type: "button",
						class: "nav-item",
						"data-view": "deals",
						"aria-current": cur("deals"),
						title: "My deals",
						"aria-label": "My deals",
						onClick: _cache[1] || (_cache[1] = ($event) => unref(go)("deals"))
					}, [
						createVNode(_sfc_main$68, { name: "chat" }),
						createBaseVNode("span", { class: "nav-label" }, [createBaseVNode("span", { class: "nl-long" }, "My deals"), createBaseVNode("span", { class: "nl-short" }, "Deals")]),
						createBaseVNode("span", {
							id: "nav-deals-count",
							class: "nav-count",
							hidden: !unref(unreadCount)
						}, toDisplayString(unref(unreadCount)), 9, ["hidden"])
					], 8, ["aria-current"])]),
					createBaseVNode("li", null, [createBaseVNode("button", {
						type: "button",
						class: "nav-item",
						"data-view": "confirms",
						"aria-current": cur("confirms"),
						title: "Approvals",
						"aria-label": "Approvals",
						onClick: _cache[2] || (_cache[2] = ($event) => unref(go)("confirms"))
					}, [
						createVNode(_sfc_main$68, { name: "inbox" }),
						createBaseVNode("span", { class: "nav-label" }, [createBaseVNode("span", { class: "nl-long" }, "Approvals"), createBaseVNode("span", { class: "nl-short" }, "Approvals")]),
						createBaseVNode("span", {
							id: "nav-confirm-count",
							class: "nav-count",
							hidden: !unref(waitingCount)
						}, toDisplayString(unref(waitingCount)), 9, ["hidden"])
					], 8, ["aria-current"])]),
					createBaseVNode("li", null, [createBaseVNode("button", {
						type: "button",
						class: "nav-item",
						"data-view": "profile",
						"aria-current": cur("profile"),
						title: "My profile",
						"aria-label": "My profile",
						onClick: _cache[3] || (_cache[3] = ($event) => unref(go)("profile"))
					}, [createVNode(_sfc_main$68, { name: "user" }), createBaseVNode("span", { class: "nav-label" }, [createBaseVNode("span", { class: "nl-long" }, "My profile"), createBaseVNode("span", { class: "nl-short" }, "Profile")])], 8, ["aria-current"])]),
					createBaseVNode("li", { class: "nav-more-tab" }, [createBaseVNode("button", {
						type: "button",
						class: "nav-item",
						"aria-current": more.value ? "page" : void 0,
						"aria-expanded": sheet.value,
						title: "More",
						"aria-label": "More",
						onClick: _cache[4] || (_cache[4] = ($event) => sheet.value = !sheet.value)
					}, [createVNode(_sfc_main$68, { name: "grid" }), createBaseVNode("span", { class: "nav-label" }, "More")], 8, ["aria-current", "aria-expanded"])]),
					createBaseVNode("li", { class: "nav-more" }, [createBaseVNode("details", { open: more.value }, [createBaseVNode("summary", {
						class: "nav-group",
						title: "More",
						"aria-label": "More"
					}, "More"), createBaseVNode("ul", {
						class: "nav",
						role: "list"
					}, [
						createBaseVNode("li", null, [createBaseVNode("button", {
							type: "button",
							class: "nav-item",
							"data-view": "search",
							"aria-current": cur("search"),
							title: "Find people",
							"aria-label": "Find people",
							onClick: _cache[5] || (_cache[5] = ($event) => unref(go)("search"))
						}, [createVNode(_sfc_main$68, { name: "search" }), createBaseVNode("span", { class: "nav-label" }, "Find people")], 8, ["aria-current"])]),
						createBaseVNode("li", null, [createBaseVNode("button", {
							type: "button",
							class: "nav-item",
							"data-view": "overview",
							"aria-current": cur("overview"),
							title: "Network",
							"aria-label": "Network",
							onClick: _cache[6] || (_cache[6] = ($event) => unref(go)("overview"))
						}, [createVNode(_sfc_main$68, { name: "grid" }), createBaseVNode("span", { class: "nav-label" }, "Network")], 8, ["aria-current"])]),
						createBaseVNode("li", { class: "nav-sub" }, [createBaseVNode("button", {
							type: "button",
							class: "nav-item",
							"data-view": "proposals",
							"aria-current": cur("proposals"),
							title: "Proposals",
							"aria-label": "Proposals",
							onClick: _cache[7] || (_cache[7] = ($event) => unref(go)("proposals"))
						}, [
							createVNode(_sfc_main$68, { name: "doc" }),
							createBaseVNode("span", { class: "nav-label" }, "Proposals"),
							createBaseVNode("span", {
								id: "n-open",
								class: "nav-count quiet"
							}, toDisplayString(openN.value), 1)
						], 8, ["aria-current"])]),
						createBaseVNode("li", { class: "nav-sub" }, [createBaseVNode("button", {
							type: "button",
							class: "nav-item",
							"data-view": "members",
							"aria-current": cur("members"),
							title: "Members",
							"aria-label": "Members",
							onClick: _cache[8] || (_cache[8] = ($event) => unref(go)("members"))
						}, [
							createVNode(_sfc_main$68, { name: "users" }),
							createBaseVNode("span", { class: "nav-label" }, "Members"),
							createBaseVNode("span", {
								id: "n-members",
								class: "nav-count quiet"
							}, toDisplayString(membersN.value), 1)
						], 8, ["aria-current"])]),
						createBaseVNode("li", { class: "nav-sub" }, [createBaseVNode("button", {
							type: "button",
							class: "nav-item",
							"data-view": "treasury",
							"aria-current": cur("treasury"),
							title: "Treasury",
							"aria-label": "Treasury",
							onClick: _cache[9] || (_cache[9] = ($event) => unref(go)("treasury"))
						}, [createVNode(_sfc_main$68, { name: "bank" }), createBaseVNode("span", { class: "nav-label" }, "Treasury")], 8, ["aria-current"])]),
						createBaseVNode("li", { class: "nav-sub" }, [createBaseVNode("button", {
							type: "button",
							class: "nav-item",
							"data-view": "arbiters",
							"aria-current": cur("arbiters"),
							title: "Arbiters",
							"aria-label": "Arbiters",
							onClick: _cache[10] || (_cache[10] = ($event) => unref(go)("arbiters"))
						}, [createVNode(_sfc_main$68, { name: "scale" }), createBaseVNode("span", { class: "nav-label" }, "Arbiters")], 8, ["aria-current"])]),
						createBaseVNode("li", { class: "nav-sub" }, [createBaseVNode("button", {
							type: "button",
							class: "nav-item",
							"data-view": "blocks",
							"aria-current": cur("blocks"),
							title: "Blocks",
							"aria-label": "Blocks",
							onClick: _cache[11] || (_cache[11] = ($event) => unref(go)("blocks"))
						}, [createVNode(_sfc_main$68, { name: "cube" }), createBaseVNode("span", { class: "nav-label" }, "Blocks")], 8, ["aria-current"])])
					])], 8, ["open"])])
				]),
				(openBlock(), createBlock(Teleport, { to: "body" }, [sheet.value ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "more-sheet",
					onClick: _cache[12] || (_cache[12] = withModifiers(($event) => sheet.value = false, ["self"]))
				}, [createBaseVNode("div", {
					class: "more-card",
					role: "menu",
					"aria-label": "More"
				}, [createBaseVNode("div", {
					class: "more-grab",
					"aria-hidden": "true"
				}), (openBlock(), createElementBlock(Fragment, null, renderList(MORE, (m) => {
					return createBaseVNode("button", {
						key: m[0],
						type: "button",
						class: "more-item",
						role: "menuitem",
						"aria-current": cur(m[0]),
						onClick: ($event) => pick(m[0])
					}, [createVNode(_sfc_main$68, { name: m[1] }, null, 8, ["name"]), createBaseVNode("span", null, toDisplayString(m[2]), 1)], 8, ["aria-current", "onClick"]);
				}), 64))])])) : createCommentVNode("", true)])),
				createBaseVNode("div", { class: "rail-foot" }, [createBaseVNode("details", { class: "sec-more" }, [createBaseVNode("summary", {
					class: "sec-sum",
					title: "Private: keys stay on this device",
					"aria-label": "Private: keys stay on this device"
				}, [createVNode(_sfc_main$68, { name: "lock" }), createBaseVNode("span", null, "Keys stay on this device")]), createBaseVNode("div", {
					class: "sec-card",
					"aria-label": "Security status"
				}, [
					createBaseVNode("div", {
						id: "pair-state",
						class: normalizeClass({
							"sec-row": true,
							on: unref(st).paired
						})
					}, [createBaseVNode("span", {
						class: "dot",
						"aria-hidden": "true"
					}), createBaseVNode("span", { id: "pair-label" }, toDisplayString(unref(st).paired ? "Paired with ZBOND" : "Not paired"), 1)], 2),
					createBaseVNode("div", {
						id: "node-row",
						class: "sec-row",
						title: unref(st).info ? nodeTitle.value : ""
					}, [createVNode(_sfc_main$68, { name: "cube" }), createBaseVNode("span", { id: "node-label" }, toDisplayString(unref(st).info && unref(st).info.node ? "Node " + unref(st).info.node + " · unverified" : "No node"), 1)], 8, ["title"]),
					createBaseVNode("div", {
						class: "sec-row",
						title: "Private keys are held by the ZBOND process only. This page has no keys and does no cryptography."
					}, [createVNode(_sfc_main$68, { name: "key" }), createBaseVNode("span", null, "Keys stay in ZBOND")]),
					createBaseVNode("div", {
						class: "sec-row",
						title: "Sessions: ML-KEM-1024 + X25519. Signatures: Ed25519 + ML-DSA-87."
					}, [createVNode(_sfc_main$68, { name: "atom" }), createBaseVNode("span", null, "Post-quantum encryption")]),
					unref(st).paired && unref(st).info && unref(st).info.release_kind !== "web" ? (openBlock(), createElementBlock("div", {
						key: 0,
						id: "release-row",
						class: "sec-row mono",
						title: "UI release (BLAKE3 of ui.lock, verified by ZBOND at start): " + unref(st).info.release
					}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, [
						createTextVNode("UI "),
						createBaseVNode("span", { id: "release-short" }, toDisplayString(unref(st).info.release.slice(0, 8)), 1),
						createTextVNode(" verified")
					])], 8, ["title"])) : unref(st).paired && unref(st).info ? (openBlock(), createElementBlock("div", {
						key: 1,
						id: "release-row",
						class: "sec-row mono",
						title: "Web build " + unref(st).info.release + " (hash of release.json). A web page cannot check its own code: compare this hash with the one published for the release, or run forum/web/verify-release.sh against this site."
					}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, [
						createTextVNode("Web "),
						createBaseVNode("span", { id: "release-short" }, toDisplayString(unref(st).info.release.slice(0, 8)), 1),
						createTextVNode(" · compare")
					])], 8, ["title"])) : createCommentVNode("", true)
				])]), unref(st).paired && unref(st).info ? (openBlock(), createElementBlock("button", {
					key: 0,
					id: "copy-id",
					type: "button",
					class: "me-chip",
					title: "My ID (click to copy): " + unref(st).info.id,
					onClick: _cache[13] || (_cache[13] = ($event) => unref(copy)(unref(st).info.id, "My ID"))
				}, [
					createVNode(_sfc_main$67, {
						text: nick.value || unref(st).info.id,
						cls: "av-sm",
						"aria-hidden": "true"
					}, null, 8, ["text"]),
					createBaseVNode("span", { class: "me-text" }, [createBaseVNode("span", {
						id: "me-name",
						class: "me-name"
					}, toDisplayString(nick.value ? "@" + nick.value : "No name yet"), 1), createBaseVNode("span", {
						id: "me-short",
						class: "me-id mono"
					}, toDisplayString(unref(short)(unref(st).info.id)), 1)]),
					createVNode(_sfc_main$68, { name: "copy" })
				], 8, ["title"])) : createCommentVNode("", true)])
			]);
		};
	}
};
// src/components/Identicon.vue
var _sfc_main$65 = {
	__name: "Identicon",
	props: {
		id: {
			type: String,
			default: ""
		},
		size: {
			type: String,
			default: "sm"
		}
	},
	setup(__props) {
		const p = __props;
		const rects = computed(() => {
			const out = [];
			const h = typeof p.id === "string" ? p.id : "";
			for (let y = 0; y < 5; y++) for (let x = 0; x < 3; x++) {
				if (parseInt(h.charAt(y * 3 + x) || "0", 16) % 2 === 0) continue;
				out.push([x + 1, y + 1]);
				if (4 - x !== x) out.push([4 - x + 1, y + 1]);
			}
			return out;
		});
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("svg", {
				viewBox: "0 0 7 7",
				"aria-hidden": "true",
				class: normalizeClass("ident " + (__props.size === "lg" ? "ident-lg" : "ident-sm")),
				"shape-rendering": "crispEdges"
			}, [(openBlock(true), createElementBlock(Fragment, null, renderList(rects.value, (r, i) => {
				return openBlock(), createElementBlock("rect", {
					key: i,
					x: String(r[0]),
					y: String(r[1]),
					width: "1",
					height: "1"
				}, null, 8, ["x", "y"]);
			}), 128))], 2);
		};
	}
};
// src/net/NetIcon.vue
var _sfc_main$64 = {
	__name: "NetIcon",
	props: { name: {
		type: String,
		required: true
	} },
	setup(__props) {
		const ICONS = {
			copy: "M9 9h10v11H9zM5 15V4h10",
			check: "M5 12.5 10 17l9-10",
			lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
			info: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 7.5v.5",
			doc: "M6 3h9l4 4v14H6zM14 3v5h5M9 12h7M9 16h7",
			user: "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4.5 20.5c.8-4 3.7-6.5 7.5-6.5s6.7 2.5 7.5 6.5",
			cube: "m12 3 8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9",
			vault: "M3 9.5 12 4l9 5.5M5 10v8M9.5 10v8M14.5 10v8M19 10v8M3 20.5h18",
			chat: "M4 5h16v11H9l-5 4zM8 9h8M8 12h5",
			search: "M10.5 18a7.5 7.5 0 1 1 0-15 7.5 7.5 0 0 1 0 15zM16 16l5 5",
			shield: "M12 3 5 6v5c0 4.5 3 8.3 7 10 4-1.7 7-5.5 7-10V6z",
			left: "M15 5l-7 7 7 7",
			right: "M9 5l7 7-7 7"
		};
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("svg", {
				viewBox: "0 0 24 24",
				"aria-hidden": "true",
				focusable: "false",
				class: "ico"
			}, [createBaseVNode("path", { d: ICONS[__props.name] || ICONS.info }, null, 8, ["d"])]);
		};
	}
};
// src/components/SearchBox.vue
var _sfc_main$63 = {
	__name: "SearchBox",
	setup(__props) {
		const q = /* @__PURE__ */ ref("");
		const focused = /* @__PURE__ */ ref(false);
		const active = /* @__PURE__ */ ref(-1);
		const input = /* @__PURE__ */ ref(null);
		const box = /* @__PURE__ */ ref(null);
		const gs = /* @__PURE__ */ reactive({
			dir: null,
			dirQ: null,
			dirBusy: false,
			seq: 0
		});
		let timer = null;
		let lastQ = "";
		const groups = computed(() => {
			const raw = q.value.trim();
			const lq = raw.toLowerCase().replace(/^@/, "");
			const out = [...searchGroups(raw)];
			if (gs.dir && gs.dirQ === lq && !gs.dir.error) {
				const items = gs.dir.results.slice(0, 6).map((x) => ({
					run: () => {
						location.hash = "#/search?q=" + encodeURIComponent(x.nick);
					},
					glyph: {
						kind: "avatar",
						text: x.nick
					},
					title: "@" + x.nick + (x.conflict.length ? " · nick conflict" : ""),
					sub: "chat key " + short(x.id) + " · " + x.fp,
					kind: x.me ? "You" : "Chat key"
				}));
				if (items.length) out.push(["Deal directory · chat keys, verified by ZBOND", items]);
			}
			const isHex = /^[0-9a-f]{6,64}$/.test(lq);
			const mine = st.deals.filter((d) => lq && ((d.title || "").toLowerCase().includes(lq) || d.peer_nick && d.peer_nick.startsWith(lq) || isHex && (d.deal.startsWith(lq) || d.peer.startsWith(lq)))).slice(0, 5).map((d) => ({
				run: () => {
					go("deals");
					select(d.deal);
				},
				glyph: {
					kind: "avatar",
					text: d.title
				},
				title: d.title || "New deal",
				sub: personName(d.peer_nick, d.peer) + " · you are the " + d.role,
				kind: "Chat"
			}));
			if (mine.length) out.push(["My deals", mine]);
			return out;
		});
		const flat = computed(() => groups.value.flatMap((g) => g[1]));
		const rows = computed(() => {
			const out = [];
			let idx = 0;
			for (const [label, items] of groups.value) {
				out.push({ group: label });
				for (const it of items) out.push({
					it,
					idx: idx++
				});
			}
			return out;
		});
		const open = computed(() => focused.value && !!q.value.trim());
		const emptyText = computed(() => {
			const raw = q.value.trim();
			const lq = raw.toLowerCase().replace(/^@/, "");
			if (gs.dir && gs.dirQ === lq && gs.dir.error) return "Search failed: " + gs.dir.error;
			return gs.dirBusy || gs.dirQ !== lq ? "Searching…" : "No matches for “" + raw + "”. Try a nick, a hex ID prefix (6+), a proposal, a block height or hash.";
		});
		function keepActive() {
			const raw = q.value.trim();
			const n = flat.value.length;
			active.value = n ? raw === lastQ && active.value >= 0 ? Math.min(active.value, n - 1) : 0 : -1;
			lastQ = raw;
		}
		function setActive(i) {
			active.value = i;
			nextTick(() => {
				const n = box.value && box.value.querySelector("#gq-opt-" + i);
				if (n) n.scrollIntoView({ block: "nearest" });
			});
		}
		function onInput() {
			keepActive();
			refreshIfStale();
			lookupBlocks(q.value);
			clearTimeout(timer);
			const lq = q.value.trim().toLowerCase().replace(/^@/, "");
			if (!lq || lq === gs.dirQ && !(gs.dir && gs.dir.error)) return;
			const my = ++gs.seq;
			gs.dirBusy = true;
			timer = setTimeout(async () => {
				try {
					const r = await api("GET", "/api/search?q=" + encodeURIComponent(lq));
					if (my !== gs.seq) return;
					gs.dir = r;
					gs.dirQ = lq;
				} catch (e) {
					if (my !== gs.seq) return;
					gs.dir = {
						error: e.message,
						results: []
					};
					gs.dirQ = lq;
				}
				gs.dirBusy = false;
			}, 180);
		}
		function close() {
			active.value = -1;
			lastQ = "";
		}
		function pick(i) {
			const x = flat.value[i];
			if (!x) return;
			q.value = "";
			close();
			input.value.blur();
			if (x.href) location.hash = x.href;
			else x.run();
		}
		function onKey(ev) {
			const n = flat.value.length;
			if (ev.key === "ArrowDown" && n) {
				ev.preventDefault();
				setActive((active.value + 1) % n);
			} else if (ev.key === "ArrowUp" && n) {
				ev.preventDefault();
				setActive((active.value - 1 + n) % n);
			} else if (ev.key === "Enter") {
				ev.preventDefault();
				if (n) pick(active.value >= 0 ? active.value : 0);
			} else if (ev.key === "Escape") {
				ev.preventDefault();
				if (q.value) {
					q.value = "";
					close();
				} else input.value.blur();
			}
		}
		function onFocus() {
			focused.value = true;
			refreshIfStale();
			keepActive();
		}
		function onBlur() {
			setTimeout(() => {
				focused.value = false;
				close();
			}, 0);
		}
		const activeIdx = computed(() => active.value >= flat.value.length ? flat.value.length ? 0 : -1 : active.value);
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", {
				id: "gsearch",
				class: "gsearch"
			}, [
				createVNode(_sfc_main$68, { name: "search" }),
				withDirectives(createBaseVNode("input", {
					id: "gq",
					ref_key: "input",
					ref: input,
					"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => q.value = $event),
					type: "search",
					autocomplete: "off",
					spellcheck: "false",
					maxlength: "64",
					enterkeyhint: "search",
					placeholder: "Search people or deals",
					role: "combobox",
					"aria-expanded": open.value ? "true" : "false",
					"aria-controls": "gq-results",
					"aria-autocomplete": "list",
					"aria-activedescendant": open.value && activeIdx.value >= 0 ? "gq-opt-" + activeIdx.value : void 0,
					"aria-label": "Search the network (members, proposals, blocks), the deal directory and my deals",
					onInput,
					onFocus,
					onBlur,
					onKeydown: onKey
				}, null, 40, ["aria-expanded", "aria-activedescendant"]), [[vModelText, q.value]]),
				createBaseVNode("kbd", {
					class: "kbd",
					"aria-hidden": "true"
				}, "/"),
				createBaseVNode("div", {
					id: "gq-results",
					ref_key: "box",
					ref: box,
					class: "results",
					role: "listbox",
					"aria-label": "Search results",
					hidden: !open.value
				}, [open.value ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [
					(openBlock(true), createElementBlock(Fragment, null, renderList(rows.value, (r, k) => {
						return openBlock(), createElementBlock(Fragment, { key: k }, [r.group ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "r-group"
						}, toDisplayString(r.group), 1)) : (openBlock(), createElementBlock("div", {
							key: 1,
							id: "gq-opt-" + r.idx,
							class: normalizeClass({
								"r-item": true,
								active: r.idx === activeIdx.value
							}),
							role: "option",
							"aria-selected": r.idx === activeIdx.value ? "true" : "false",
							onMousedown: withModifiers(($event) => pick(r.idx), ["prevent"]),
							onMousemove: ($event) => activeIdx.value !== r.idx && setActive(r.idx)
						}, [
							r.it.glyph.kind === "ident" ? (openBlock(), createBlock(_sfc_main$65, {
								key: 0,
								id: r.it.glyph.id
							}, null, 8, ["id"])) : r.it.glyph.kind === "icon" ? (openBlock(), createElementBlock("span", {
								key: 1,
								class: "r-glyph"
							}, [createVNode(_sfc_main$64, { name: r.it.glyph.name }, null, 8, ["name"])])) : r.it.glyph.kind === "text" ? (openBlock(), createElementBlock("span", {
								key: 2,
								class: "r-glyph"
							}, toDisplayString(r.it.glyph.text), 1)) : (openBlock(), createBlock(_sfc_main$67, {
								key: 3,
								text: r.it.glyph.text,
								cls: "av-sm"
							}, null, 8, ["text"])),
							createBaseVNode("div", { class: "r-main" }, [createBaseVNode("span", { class: "r-title" }, toDisplayString(r.it.title), 1), createBaseVNode("span", { class: "r-sub mono" }, toDisplayString(r.it.sub), 1)]),
							createBaseVNode("span", { class: "r-kind" }, toDisplayString(r.it.kind), 1)
						], 42, [
							"id",
							"aria-selected",
							"onMousedown",
							"onMousemove"
						]))], 64);
					}), 128)),
					!flat.value.length ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "r-empty"
					}, toDisplayString(emptyText.value), 1)) : createCommentVNode("", true),
					createBaseVNode("div", {
						class: "r-foot",
						"aria-hidden": "true"
					}, [
						createBaseVNode("span", null, [createBaseVNode("kbd", { class: "key" }, "↑↓"), createTextVNode("navigate")]),
						createBaseVNode("span", null, [createBaseVNode("kbd", { class: "key" }, "↵"), createTextVNode("open")]),
						createBaseVNode("span", null, [createBaseVNode("kbd", { class: "key" }, "esc"), createTextVNode("close")])
					])
				], 64)) : createCommentVNode("", true)], 8, ["hidden"])
			]);
		};
	}
};
// src/components/TopBar.vue
var _sfc_main$62 = {
	__name: "TopBar",
	setup(__props) {
		let timer = null;
		onMounted(() => {
			refreshIfStale();
			timer = setInterval(refreshIfStale, 1e4);
		});
		onUnmounted(() => clearInterval(timer));
		const escNet = computed(() => st.info && st.info.escrow && st.info.escrow.network || "");
		const showNet = computed(() => [
			"main",
			"test",
			"regtest"
		].includes(escNet.value));
		const mainnet = computed(() => escNet.value === "main");
		const netLabel = computed(() => mainnet.value ? "Mainnet · real ZEC" : escNet.value === "regtest" ? "Regtest" : "Testnet");
		const netShort = computed(() => mainnet.value ? "Mainnet" : escNet.value === "regtest" ? "Regtest" : "Testnet");
		const ok = computed(() => !!(nodeAddr.value && S.value && !net.err));
		const text = computed(() => !nodeAddr.value ? "No node" : ok.value ? "Online" : net.err ? "Node offline" : "Connecting");
		const title = computed(() => {
			const node = nodeAddr.value;
			if (!node) return "ZBOND was started without --node";
			if (!ok.value) return net.err ? "Node " + node + ": " + net.err : "Node " + node;
			return "Node " + node + ": data unverified · height " + S.value.height + " · updated " + net.updated;
		});
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("header", { class: "topbar" }, [
				createVNode(_sfc_main$63),
				showNet.value ? (openBlock(), createElementBlock("div", {
					key: 0,
					id: "net-chip",
					class: normalizeClass(["net-chip", mainnet.value ? "main" : "test"]),
					title: mainnet.value ? "Zcash mainnet: real ZEC" : "Zcash testnet: coins are free and worth nothing"
				}, [createBaseVNode("span", { class: "nc-long" }, toDisplayString(netLabel.value), 1), createBaseVNode("span", { class: "nc-short" }, toDisplayString(netShort.value), 1)], 10, ["title"])) : createCommentVNode("", true),
				unref(nodeAddr) ? (openBlock(), createElementBlock("div", {
					key: 1,
					id: "live",
					class: normalizeClass({
						"status-pill": true,
						ok: ok.value,
						off: !ok.value,
						beat: ok.value && unref(net).beat > 0
					}),
					"aria-live": "polite",
					"aria-label": "Node status: " + text.value,
					title: title.value
				}, [(openBlock(), createElementBlock("span", {
					key: unref(net).beat,
					class: "live-dot",
					"aria-hidden": "true"
				})), createBaseVNode("span", {
					id: "live-text",
					class: "live-text"
				}, toDisplayString(text.value), 1)], 10, ["aria-label", "title"])) : createCommentVNode("", true)
			]);
		};
	}
};
// src/components/Btn.vue
var _sfc_main$61 = {
	__name: "Btn",
	props: {
		cls: {
			type: String,
			default: "btn"
		},
		label: {
			type: String,
			default: ""
		},
		icon: {
			type: String,
			default: ""
		},
		title: {
			type: String,
			default: void 0
		},
		disabled: Boolean
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("button", {
				type: "button",
				class: normalizeClass(__props.cls),
				title: __props.title,
				"aria-label": __props.label || void 0,
				disabled: __props.disabled
			}, [__props.icon ? (openBlock(), createBlock(_sfc_main$68, {
				key: 0,
				name: __props.icon
			}, null, 8, ["name"])) : createCommentVNode("", true), __props.label ? (openBlock(), createElementBlock("span", {
				key: 1,
				class: "btn-label"
			}, toDisplayString(__props.label), 1)) : createCommentVNode("", true)], 10, [
				"title",
				"aria-label",
				"disabled"
			]);
		};
	}
};
// src/views/Onboarding.vue
var _sfc_main$60 = {
	__name: "Onboarding",
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("main", {
				id: "unpaired",
				class: "onboard"
			}, [createBaseVNode("div", { class: "onboard-card" }, [
				createBaseVNode("div", {
					class: "onboard-glyph",
					"aria-hidden": "true"
				}, [createVNode(_sfc_main$68, { name: "lock" })]),
				createBaseVNode("h1", null, "Pair this tab with ZBOND"),
				createBaseVNode("p", { class: "lead" }, [
					createTextVNode("This page is only a window. Your keys, sessions and transcripts stay inside the local "),
					createBaseVNode("strong", null, "ZBOND"),
					createTextVNode(" daemon, and every sensitive action is approved there, not here.")
				]),
				createBaseVNode("ol", { class: "steps" }, [
					createBaseVNode("li", null, [createBaseVNode("span", { class: "step-ico" }, [createVNode(_sfc_main$68, { name: "terminal" })]), createBaseVNode("div", null, [
						createBaseVNode("h2", null, "Start ZBOND"),
						createBaseVNode("p", null, [
							createTextVNode("It listens on "),
							createBaseVNode("code", null, "127.0.0.1"),
							createTextVNode(" only and verifies this UI against "),
							createBaseVNode("code", null, "ui.lock"),
							createTextVNode(".")
						]),
						createBaseVNode("pre", { class: "cmd" }, "zbondd --home ~/.zbond --relay ~/.zbond-relay --port 8787 \\\n     --node http://127.0.0.1:7650"),
						createBaseVNode("p", null, [
							createTextVNode("The optional "),
							createBaseVNode("code", null, "--node"),
							createTextVNode(" shows the network read-only, through ZBOND.")
						])
					])]),
					createBaseVNode("li", null, [createBaseVNode("span", { class: "step-ico" }, [createVNode(_sfc_main$68, { name: "link" })]), createBaseVNode("div", null, [
						createBaseVNode("h2", null, "Open the pairing link"),
						createBaseVNode("p", null, "Use the one-time link printed in the ZBOND window. The code is erased from the address bar at once, and the session token lives only in this tab's memory."),
						createBaseVNode("pre", { class: "cmd" }, "http://127.0.0.1:8787/#pair=…")
					])]),
					createBaseVNode("li", null, [createBaseVNode("span", { class: "step-ico" }, [createVNode(_sfc_main$68, { name: "shield" })]), createBaseVNode("div", null, [createBaseVNode("h2", null, "Approve in the ZBOND window"), createBaseVNode("p", null, [
						createTextVNode("Deals, terms, sessions, anchors, profile, reputation and disclosure wait for "),
						createBaseVNode("code", null, "y <id>"),
						createTextVNode(" in ZBOND.")
					])])])
				]),
				createBaseVNode("p", { class: "hint" }, [
					createTextVNode("Reloaded the page? Type "),
					createBaseVNode("code", null, "pair"),
					createTextVNode(" in the ZBOND window for a fresh link.")
				]),
				createBaseVNode("p", {
					id: "pair-error",
					class: "alert",
					role: "alert",
					hidden: !unref(st).pairError
				}, [unref(st).pairError ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(unref(st).pairError), 1)], 64)) : createCommentVNode("", true)], 8, ["hidden"])
			])]);
		};
	}
};
// src/net/PageHead.vue
var _sfc_main$59 = {
	__name: "PageHead",
	props: {
		title: {
			type: String,
			required: true
		},
		sub: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", { class: "page-head" }, [createBaseVNode("div", null, [
				_ctx.$slots.crumbs ? (openBlock(), createElementBlock("nav", {
					key: 0,
					class: "crumbs",
					"aria-label": "Breadcrumb"
				}, [renderSlot(_ctx.$slots, "crumbs")])) : createCommentVNode("", true),
				createBaseVNode("h1", { class: "page-title" }, toDisplayString(__props.title), 1),
				__props.sub || _ctx.$slots.sub ? (openBlock(), createElementBlock("div", {
					key: 1,
					class: "page-sub"
				}, [renderSlot(_ctx.$slots, "sub", {}, () => [createTextVNode(toDisplayString(__props.sub), 1)])])) : createCommentVNode("", true)
			]), renderSlot(_ctx.$slots, "extra")]);
		};
	}
};
// src/net/NetCard.vue
var _sfc_main$58 = {
	__name: "NetCard",
	props: {
		title: {
			type: String,
			default: ""
		},
		cls: {
			type: String,
			default: ""
		},
		aside: {
			type: String,
			default: ""
		},
		foot: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		let seq = 0;
		const hid = "h-" + (++seq).toString(36);
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				class: normalizeClass(__props.cls ? "card " + __props.cls : "card"),
				"aria-labelledby": __props.title ? hid : void 0
			}, [
				__props.title ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "card-head"
				}, [createBaseVNode("h2", {
					id: hid,
					class: "card-title"
				}, toDisplayString(__props.title), 1), __props.aside || _ctx.$slots.aside ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "card-aside"
				}, [renderSlot(_ctx.$slots, "aside", {}, () => [createTextVNode(toDisplayString(__props.aside), 1)])])) : createCommentVNode("", true)])) : createCommentVNode("", true),
				renderSlot(_ctx.$slots, "default"),
				__props.foot || _ctx.$slots.foot ? (openBlock(), createElementBlock("div", {
					key: 1,
					class: "card-foot"
				}, [renderSlot(_ctx.$slots, "foot", {}, () => [createTextVNode(toDisplayString(__props.foot), 1)])])) : createCommentVNode("", true)
			], 10, ["aria-labelledby"]);
		};
	}
};
// src/net/Empty.vue
var _sfc_main$57 = {
	__name: "Empty",
	props: {
		icon: {
			type: String,
			required: true
		},
		title: {
			type: String,
			required: true
		},
		text: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", { class: "empty" }, [
				createBaseVNode("div", { class: "empty-icon" }, [createVNode(_sfc_main$64, { name: __props.icon }, null, 8, ["name"])]),
				createBaseVNode("div", { class: "empty-title" }, toDisplayString(__props.title), 1),
				__props.text ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "empty-text"
				}, toDisplayString(__props.text), 1)) : createCommentVNode("", true)
			]);
		};
	}
};
// src/net/Skeleton.vue
var _sfc_main$56 = {
	__name: "Skeleton",
	props: { lines: {
		type: Number,
		default: 4
	} },
	setup(__props) {
		const W = [
			"sk-w90",
			"sk-w70",
			"sk-w50",
			"sk-w30"
		];
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", {
				class: "card-body",
				"aria-hidden": "true"
			}, [(openBlock(true), createElementBlock(Fragment, null, renderList(__props.lines, (i) => {
				return openBlock(), createElementBlock("span", {
					key: i,
					class: normalizeClass("sk sk-line " + W[(i - 1) % 4])
				}, null, 2);
			}), 128))]);
		};
	}
};
// src/net/Kpi.vue
var _sfc_main$55 = {
	__name: "Kpi",
	props: {
		label: {
			type: String,
			required: true
		},
		value: {
			type: String,
			required: true
		},
		unit: {
			type: String,
			default: ""
		},
		sub: {
			type: String,
			default: ""
		},
		href: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createBlock(resolveDynamicComponent(__props.href ? "a" : "div"), {
				class: "kpi",
				href: __props.href || void 0
			}, {
				default: withCtx(() => [
					createBaseVNode("span", { class: "kpi-label" }, toDisplayString(__props.label), 1),
					createBaseVNode("span", { class: "kpi-value" }, [createTextVNode(toDisplayString(__props.value), 1), __props.unit ? (openBlock(), createElementBlock("span", {
						key: 0,
						class: "kpi-unit"
					}, toDisplayString(__props.unit), 1)) : createCommentVNode("", true)]),
					createBaseVNode("span", { class: "kpi-sub" }, toDisplayString(__props.sub || "\xA0"), 1)
				]),
				_: 1
			}, 8, ["href"]);
		};
	}
};
// src/net/CopyBtn.vue
var _sfc_main$54 = {
	__name: "CopyBtn",
	props: {
		value: {
			type: String,
			required: true
		},
		label: {
			type: String,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const done = /* @__PURE__ */ ref(false);
		function onClick() {
			if (!navigator.clipboard || !navigator.clipboard.writeText) {
				notice("Clipboard is not available here");
				return;
			}
			navigator.clipboard.writeText(String(p.value)).then(() => {
				done.value = true;
				notice("Copied " + p.label);
				setTimeout(() => {
					done.value = false;
				}, 1200);
			}, () => notice("Copy failed"));
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("button", {
				type: "button",
				class: normalizeClass({
					copy: true,
					done: done.value
				}),
				"aria-label": "Copy " + __props.label,
				title: "Copy " + __props.label,
				onClick: withModifiers(onClick, ["prevent", "stop"])
			}, [createVNode(_sfc_main$64, { name: done.value ? "check" : "copy" }, null, 8, ["name"])], 10, ["aria-label", "title"]);
		};
	}
};
// src/net/HashCell.vue
var _sfc_main$53 = {
	__name: "HashCell",
	props: {
		hex: {
			type: String,
			default: null
		},
		label: {
			type: String,
			required: true
		},
		a: {
			type: Number,
			default: 8
		},
		b: {
			type: Number,
			default: 6
		},
		href: {
			type: String,
			default: ""
		},
		dim: Boolean
	},
	setup(__props) {
		const p = __props;
		const text = computed(() => shortN(p.hex, p.a, p.b));
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("span", { class: "copyable" }, [__props.href ? (openBlock(), createElementBlock("a", {
				key: 0,
				class: "mono id-link",
				href: __props.href,
				title: __props.hex
			}, toDisplayString(text.value), 9, ["href", "title"])) : (openBlock(), createElementBlock("span", {
				key: 1,
				class: normalizeClass(__props.dim ? "mono muted" : "mono"),
				title: __props.hex
			}, toDisplayString(text.value), 11, ["title"])), typeof __props.hex === "string" ? (openBlock(), createBlock(_sfc_main$54, {
				key: 2,
				value: __props.hex,
				label: __props.label
			}, null, 8, ["value", "label"])) : createCommentVNode("", true)]);
		};
	}
};
// src/net/Chip.vue
var _sfc_main$52 = {
	__name: "Chip",
	props: { c: {
		type: Array,
		required: true
	} },
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("span", { class: normalizeClass(__props.c[0]) }, toDisplayString(__props.c[1]), 3);
		};
	}
};
// src/net/MiniPhase.vue
var _sfc_main$51 = {
	__name: "MiniPhase",
	props: { ph: {
		type: Object,
		required: true
	} },
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("span", {
				class: "mini-phase",
				role: "img",
				"aria-label": "Phase " + (__props.ph.idx + 1) + " of 6: " + unref(PHASES)[__props.ph.idx]
			}, [(openBlock(), createElementBlock(Fragment, null, renderList(6, (i) => {
				return createBaseVNode("i", {
					key: i,
					class: normalizeClass(i - 1 < __props.ph.idx ? "on" : i - 1 === __props.ph.idx ? "cur" : void 0)
				}, null, 2);
			}), 64))], 8, ["aria-label"]);
		};
	}
};
// src/net/ProposalRow.vue
var _sfc_main$50 = {
	__name: "ProposalRow",
	props: { q: {
		type: Object,
		required: true
	} },
	setup(__props) {
		const p = __props;
		const author = computed(() => nickOf(p.q.p.author) !== null ? reveal(nickOf(p.q.p.author)) : shortN(p.q.p.author, 8, 4));
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("a", {
				href: "#/proposal/" + __props.q.p.id,
				class: "list-row"
			}, [createBaseVNode("div", { class: "list-main" }, [createBaseVNode("span", { class: "list-title" }, toDisplayString(unref(reveal)(__props.q.p.title) || "(untitled proposal)"), 1), createBaseVNode("span", { class: "list-sub" }, [
				createBaseVNode("span", null, "by " + toDisplayString(author.value), 1),
				createBaseVNode("span", { class: "sep-dot" }, "·"),
				createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(__props.q.p.amount)), 1),
				createBaseVNode("span", { class: "sep-dot" }, "·"),
				createBaseVNode("span", null, toDisplayString(unref(plural)(__props.q.p.commits, "ballot")), 1)
			])]), createBaseVNode("div", { class: "list-end" }, [createVNode(_sfc_main$52, { c: unref(statusChip)(__props.q) }, null, 8, ["c"]), createVNode(_sfc_main$51, { ph: __props.q.ph }, null, 8, ["ph"])])], 8, ["href"]);
		};
	}
};
// src/net/rows.js
/** Row that navigates on click (links and buttons inside keep their own action). `href` is always a #/… route. */
function rowGo(ev, href) {
	if (ev.target.closest && ev.target.closest("a, button")) return;
	location.hash = href;
}
// src/net/NetTable.vue
var _sfc_main$49 = {
	__name: "NetTable",
	props: {
		cols: {
			type: Array,
			required: true
		},
		caption: {
			type: String,
			default: ""
		},
		sort: {
			type: Object,
			default: null
		}
	},
	emits: ["sort"],
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", { class: "table-wrap" }, [createBaseVNode("table", null, [
				__props.caption ? (openBlock(), createElementBlock("caption", {
					key: 0,
					class: "sr-only"
				}, toDisplayString(__props.caption), 1)) : createCommentVNode("", true),
				createBaseVNode("thead", null, [createBaseVNode("tr", null, [(openBlock(true), createElementBlock(Fragment, null, renderList(__props.cols, (c) => {
					return openBlock(), createElementBlock("th", {
						key: c.label,
						class: normalizeClass(c.cls || void 0),
						scope: "col",
						"aria-sort": c.sort && __props.sort && __props.sort.key === c.sort ? __props.sort.dir > 0 ? "ascending" : "descending" : void 0
					}, [c.sort ? (openBlock(), createElementBlock("button", {
						key: 0,
						type: "button",
						class: "sort-btn",
						onClick: ($event) => _ctx.$emit("sort", c.sort)
					}, [createTextVNode(toDisplayString(c.label), 1), createBaseVNode("span", {
						class: "sort-ind",
						"aria-hidden": "true"
					}, toDisplayString(__props.sort && __props.sort.key === c.sort ? __props.sort.dir > 0 ? "▲" : "▼" : "↕"), 1)], 8, ["onClick"])) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [createTextVNode(toDisplayString(c.label), 1)], 64))], 10, ["aria-sort"]);
				}), 128))])]),
				createBaseVNode("tbody", null, [renderSlot(_ctx.$slots, "default")])
			])]);
		};
	}
};
// src/net/BlocksTable.vue
var _sfc_main$48 = {
	__name: "BlocksTable",
	props: {
		rows: {
			type: Array,
			required: true
		},
		compact: Boolean
	},
	setup(__props) {
		const p = __props;
		const cols = computed(() => {
			const c = [
				{ label: "Height" },
				{ label: "Block hash" },
				{
					label: "Msgs",
					cls: "num"
				}
			];
			if (!p.compact) c.push({
				label: "State root",
				cls: "hide-sm"
			});
			c.push({
				label: "Zcash tip",
				cls: "num hide-xs"
			});
			return c;
		});
		return (_ctx, _cache) => {
			return openBlock(), createBlock(_sfc_main$49, {
				cols: cols.value,
				caption: "Blocks"
			}, {
				default: withCtx(() => [(openBlock(true), createElementBlock(Fragment, null, renderList(__props.rows, (b) => {
					return openBlock(), createElementBlock("tr", {
						key: b.height,
						class: "row-link",
						onClick: ($event) => unref(rowGo)($event, "#/block/" + b.height)
					}, [
						createBaseVNode("td", null, [createBaseVNode("a", {
							href: "#/block/" + b.height,
							class: "link mono"
						}, "#" + toDisplayString(b.height), 9, ["href"])]),
						createBaseVNode("td", null, [createVNode(_sfc_main$53, {
							hex: b.block_hash,
							label: "block hash",
							a: 10,
							b: __props.compact ? 0 : 6,
							dim: ""
						}, null, 8, ["hex", "b"])]),
						createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: normalizeClass(b.msgs ? "mono" : "mono dim") }, toDisplayString(b.msgs), 3)]),
						!__props.compact ? (openBlock(), createElementBlock("td", {
							key: 0,
							class: "hide-sm"
						}, [createVNode(_sfc_main$53, {
							hex: b.state_root,
							label: "state root",
							a: 10,
							b: 6,
							dim: ""
						}, null, 8, ["hex"])])) : createCommentVNode("", true),
						createBaseVNode("td", { class: "num hide-xs" }, [createBaseVNode("span", { class: "mono muted" }, toDisplayString(unref(int)(b.zc_tip)), 1)])
					], 8, ["onClick"]);
				}), 128))]),
				_: 1
			}, 8, ["cols"]);
		};
	}
};
// src/net/VerifyCmd.vue
var _sfc_main$47 = {
	__name: "VerifyCmd",
	setup(__props) {
		const cmd = computed(() => "zbond-verify --node " + (nodeUrl.value || "<node URL>") + " --html result.html");
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", { class: "cmd" }, [createBaseVNode("code", null, toDisplayString(cmd.value), 1), createVNode(_sfc_main$54, {
				value: cmd.value,
				label: "command"
			}, null, 8, ["value"])]);
		};
	}
};
// src/net/Overview.vue
var _sfc_main$46 = {
	__name: "Overview",
	props: {
		s: {
			type: Object,
			required: true
		},
		m: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const t = computed(() => p.s.treasury || {});
		const active = computed(() => p.m.props.filter((q) => q.cat === "open" || q.cat === "passed"));
		const list = computed(() => active.value.length ? active.value.slice(0, 6) : p.m.props.slice(0, 4));
		const blocks = computed(() => (p.s.recent_blocks || []).slice(0, 8));
		const anchors = computed(() => p.s.anchors || []);
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", null, [
				createVNode(_sfc_main$59, { title: "Overview" }, {
					sub: withCtx(() => [
						createBaseVNode("span", null, toDisplayString(String(__props.s.network)), 1),
						createBaseVNode("span", { class: "sep-dot" }, "·"),
						createVNode(_sfc_main$53, {
							hex: __props.s.chain_id,
							label: "chain ID",
							a: 8,
							b: 4,
							dim: ""
						}, null, 8, ["hex"]),
						createBaseVNode("span", { class: "sep-dot" }, "·"),
						createBaseVNode("span", { class: "muted" }, toDisplayString(__props.s.role), 1)
					]),
					_: 1
				}),
				createBaseVNode("div", { class: "kpis" }, [
					createVNode(_sfc_main$55, {
						label: "Height",
						value: unref(int)(__props.s.height),
						sub: "hash " + unref(shortN)(__props.s.block_hash, 8, 0),
						href: "#/block/" + __props.s.height
					}, null, 8, [
						"value",
						"sub",
						"href"
					]),
					createVNode(_sfc_main$55, {
						label: "Zcash tip",
						value: unref(int)(__props.s.zc_tip),
						sub: "test chain at " + unref(int)(__props.s.mock_zc_tip)
					}, null, 8, ["value", "sub"]),
					createVNode(_sfc_main$55, {
						label: "Treasury",
						value: unref(zec)(t.value.balance, false),
						unit: "ZEC",
						sub: unref(plural)(t.value.outputs || 0, "output") + " in view",
						href: "#/treasury"
					}, null, 8, ["value", "sub"]),
					createVNode(_sfc_main$55, {
						label: "Members",
						value: unref(int)(__props.m.people.length),
						sub: unref(plural)(__props.m.named, "nick") + " registered",
						href: "#/members"
					}, null, 8, ["value", "sub"]),
					createVNode(_sfc_main$55, {
						label: "Open proposals",
						value: unref(int)(__props.m.openProps.length),
						sub: unref(int)(__props.m.cats.all) + " total",
						href: "#/proposals?f=open"
					}, null, 8, ["value", "sub"]),
					createVNode(_sfc_main$55, {
						label: "Payouts executed",
						value: unref(int)(__props.m.executed.length),
						sub: unref(zec)(__props.m.paid) + " paid",
						href: "#/treasury"
					}, null, 8, ["value", "sub"])
				]),
				createBaseVNode("div", { class: "grid grid-2" }, [createBaseVNode("div", { class: "stack" }, [
					createVNode(_sfc_main$58, { title: active.value.length ? "Active proposals" : "Recent proposals" }, {
						aside: withCtx(() => [createBaseVNode("a", { href: "#/proposals" }, "View all →")]),
						default: withCtx(() => [list.value.length ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "list"
						}, [(openBlock(true), createElementBlock(Fragment, null, renderList(list.value, (q) => {
							return openBlock(), createBlock(_sfc_main$50, {
								key: q.p.id,
								q
							}, null, 8, ["q"]);
						}), 128))])) : (openBlock(), createBlock(_sfc_main$57, {
							key: 1,
							icon: "doc",
							title: "No proposals yet",
							text: "Anyone with a nick can propose spending from the treasury. It appears here as soon as it is in a block."
						}))]),
						_: 1
					}, 8, ["title"]),
					createVNode(_sfc_main$58, { title: "Verify it yourself" }, {
						default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [
							createBaseVNode("p", { class: "prose" }, [
								createTextVNode("Do not trust this page. "),
								createBaseVNode("strong", null, "zbond-verify"),
								createTextVNode(" recomputes every result from genesis and the public block log, and checks treasury payouts against your own Zcash scan.")
							]),
							createBaseVNode("div", { class: "section" }, [createVNode(_sfc_main$47)]),
							createBaseVNode("ul", { class: "steps" }, [
								createBaseVNode("li", null, "Certificates, hybrid Ed25519 + ML-DSA-87 signatures, state transition and roots"),
								createBaseVNode("li", null, "Zcash header fields against the treasury scan; payouts against exec_ref"),
								createBaseVNode("li", null, toDisplayString(anchors.value.length ? unref(plural)(anchors.value.length, "Zcash anchor") + ", last at height " + anchors.value[anchors.value.length - 1].height : "Zcash anchors every 30 blocks"), 1)
							])
						])]),
						_: 1
					}),
					createVNode(_sfc_main$58, { title: "Privacy" }, {
						default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "prose" }, [createBaseVNode("strong", null, "Choices are never shown. "), createTextVNode("Ballots are encrypted so that only the final tally can be read; nobody can open a single ballot.")]), createBaseVNode("p", { class: "prose" }, "That a nick cast a ballot is public on the chain until the tally; this explorer shows only that, never the choice.")])]),
						_: 1
					})
				]), createBaseVNode("div", { class: "stack" }, [createVNode(_sfc_main$58, { title: "Latest blocks" }, {
					aside: withCtx(() => [createBaseVNode("a", { href: "#/blocks" }, "View all →")]),
					default: withCtx(() => [blocks.value.length ? (openBlock(), createBlock(_sfc_main$48, {
						key: 0,
						rows: blocks.value,
						compact: ""
					}, null, 8, ["rows"])) : (openBlock(), createBlock(_sfc_main$57, {
						key: 1,
						icon: "cube",
						title: "No blocks yet"
					}))]),
					_: 1
				})])])
			]);
		};
	}
};
// src/net/MemberLink.vue
var _sfc_main$45 = {
	__name: "MemberLink",
	props: {
		id: {
			type: String,
			required: true
		},
		ident: Boolean
	},
	setup(__props) {
		const p = __props;
		const nick = computed(() => nickOf(p.id));
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("a", {
				href: "#/member/" + __props.id,
				class: normalizeClass(__props.ident ? "link member-link with-ident" : "link member-link")
			}, [__props.ident ? (openBlock(), createBlock(_sfc_main$65, {
				key: 0,
				id: __props.id
			}, null, 8, ["id"])) : createCommentVNode("", true), nick.value !== null ? (openBlock(), createElementBlock("span", { key: 1 }, toDisplayString(unref(reveal)(nick.value)), 1)) : (openBlock(), createElementBlock("span", {
				key: 2,
				class: "mono"
			}, toDisplayString(unref(shortN)(__props.id, 8, 4)), 1))], 10, ["href"]);
		};
	}
};
// src/net/Proposals.vue
var _sfc_main$44 = {
	__name: "Proposals",
	props: {
		s: {
			type: Object,
			required: true
		},
		m: {
			type: Object,
			required: true
		},
		params: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const f = computed(() => [
			"open",
			"passed",
			"rejected",
			"executed"
		].indexOf(p.params.f) >= 0 ? p.params.f : "all");
		const list = computed(() => p.m.props.filter((q) => f.value === "all" || q.cat === f.value));
		const cols = [
			{ label: "Proposal" },
			{
				label: "Author",
				cls: "hide-sm"
			},
			{
				label: "Amount",
				cls: "num"
			},
			{
				label: "Ballots",
				cls: "num hide-xs"
			},
			{
				label: "Phase",
				cls: "hide-sm"
			},
			{ label: "Status" }
		];
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", null, [
				createVNode(_sfc_main$59, {
					title: "Proposals",
					sub: "Treasury spending proposals: a bond, a vote, a validator check, then a payout."
				}),
				createBaseVNode("div", { class: "toolbar" }, [createBaseVNode("nav", {
					class: "seg",
					"aria-label": "Filter proposals"
				}, [(openBlock(), createElementBlock(Fragment, null, renderList([
					"all",
					"open",
					"passed",
					"rejected",
					"executed"
				], (k) => {
					return createBaseVNode("a", {
						key: k,
						href: "#/proposals" + (k === "all" ? "" : "?f=" + k),
						"aria-current": k === f.value ? "page" : void 0
					}, [createTextVNode(toDisplayString(k === "all" ? "All" : unref(CAT_LABEL)[k]), 1), createBaseVNode("span", { class: "seg-n mono" }, toDisplayString(String(__props.m.cats[k])), 1)], 8, ["href", "aria-current"]);
				}), 64))])]),
				createVNode(_sfc_main$58, null, {
					default: withCtx(() => [list.value.length ? (openBlock(), createBlock(_sfc_main$49, {
						key: 0,
						cols,
						caption: "Proposals"
					}, {
						default: withCtx(() => [(openBlock(true), createElementBlock(Fragment, null, renderList(list.value, (q) => {
							return openBlock(), createElementBlock("tr", {
								key: q.p.id,
								class: "row-link",
								onClick: ($event) => unref(rowGo)($event, "#/proposal/" + q.p.id)
							}, [
								createBaseVNode("td", null, [createBaseVNode("div", null, [createBaseVNode("a", {
									href: "#/proposal/" + q.p.id,
									class: "title-cell"
								}, toDisplayString(unref(reveal)(q.p.title) || "(untitled proposal)"), 9, ["href"]), createBaseVNode("span", { class: "mono dim" }, toDisplayString(unref(shortN)(q.p.id, 10, 4)), 1)])]),
								createBaseVNode("td", { class: "hide-sm" }, [createVNode(_sfc_main$45, { id: q.p.author }, null, 8, ["id"])]),
								createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(q.p.amount)), 1)]),
								createBaseVNode("td", { class: "num hide-xs" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(q.p.commits) + " / " + toDisplayString(q.p.eligible), 1)]),
								createBaseVNode("td", { class: "hide-sm" }, [createVNode(_sfc_main$51, { ph: q.ph }, null, 8, ["ph"])]),
								createBaseVNode("td", null, [createVNode(_sfc_main$52, { c: unref(statusChip)(q) }, null, 8, ["c"])])
							], 8, ["onClick"]);
						}), 128))]),
						_: 1
					})) : (openBlock(), createBlock(_sfc_main$57, {
						key: 1,
						icon: "doc",
						title: f.value === "all" ? "No proposals yet" : "No " + unref(CAT_LABEL)[f.value].toLowerCase() + " proposals",
						text: f.value === "all" ? "Proposals appear here once they are included in a block." : "Try another filter."
					}, null, 8, ["title", "text"]))]),
					_: 1
				})
			]);
		};
	}
};
// src/net/Note.vue
var _sfc_main$43 = {
	__name: "Note",
	props: { icon: {
		type: String,
		required: true
	} },
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", { class: "note" }, [createVNode(_sfc_main$64, { name: __props.icon }, null, 8, ["name"]), createBaseVNode("div", null, [renderSlot(_ctx.$slots, "default")])]);
		};
	}
};
// src/net/Proposal.vue
var _sfc_main$42 = {
	__name: "Proposal",
	props: {
		s: {
			type: Object,
			required: true
		},
		m: {
			type: Object,
			required: true
		},
		params: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const pr = __props;
		const q = computed(() => pr.m.byPid[pr.params.id] || null);
		const p = computed(() => q.value.p);
		const enc = computed(() => p.value.method === 3);
		const steps = computed(() => {
			const x = q.value, s = pr.s, pp = x.p;
			const at = [
				"@" + pp.start,
				"@" + pp.vote_start,
				"@" + pp.end + "–" + pp.reveal_end,
				pp.result ? "@" + pp.reveal_end : "",
				x.pend && x.pend.confirms.length ? x.pend.confirms.length + "/" + (s.confirm_need || 0) + " seats" : "",
				x.pend && x.pend.status === 2 ? "paid" : ""
			];
			return PHASES.map((name, i) => ({
				name,
				at: at[i] || "\xA0",
				cls: i < x.ph.idx ? "done" : i === x.ph.idx ? "current" : x.ph.stop ? "skipped" : "todo",
				cur: i === x.ph.idx
			}));
		});
		const verdict = computed(() => {
			const r = p.value.result;
			return r === 1 ? "Passed" : r === 2 ? "Rejected" : r === 3 ? "No quorum" : "Tally failed";
		});
		const bars = computed(() => {
			const pp = p.value;
			const total = Math.max(pp.commits, 1);
			return [
				[
					"Yes",
					pp.yes,
					""
				],
				[
					"No",
					pp.no,
					"f-mid"
				],
				[
					"Abstain",
					pp.abstain,
					"f-low"
				]
			].map((r) => ({
				label: r[0],
				n: r[1],
				w: pct(r[1], total),
				cls: r[2]
			}));
		});
		const sealedText = computed(() => {
			const pp = p.value;
			return enc.value ? plural(pp.commits, "encrypted ballot") + " counted. Only the homomorphic sum is decrypted by the committee" + (pp.shares.length ? " (" + plural(pp.shares.length, "share") + " published)." : ".") : plural(pp.commits, "commitment") + " counted. Choices stay hidden until the reveal phase.";
		});
		const pend = computed(() => q.value.pend);
		const need = computed(() => pr.s.confirm_need || 0);
		const nSeats = computed(() => (pr.s.validators || []).length);
		const noPayout = computed(() => p.value.result === 0 ? "A payout is created only if the proposal passes." : p.value.result === 1 ? "Waiting for the tally hook." : "No payout: the proposal did not pass.");
		const payChip = computed(() => {
			const x = pend.value;
			return x.status === 2 ? ["chip chip-solid", "Executed"] : x.status === 3 ? ["chip chip-muted", "Not approved"] : x.status === 1 ? ["chip", "Approved · awaiting payout"] : x.confirms.length >= need.value ? ["chip chip-open", "Confirmed · delay to @" + x.not_before] : ["chip chip-open", "Awaiting confirms"];
		});
		const changeOut = computed(() => "#" + parseInt(pend.value.exec_ref.slice(66, 68) + pend.value.exec_ref.slice(64, 66), 16));
		return (_ctx, _cache) => {
			return !q.value ? (openBlock(), createElementBlock("div", { key: 0 }, [createVNode(_sfc_main$59, { title: "Proposal not found" }, {
				crumbs: withCtx(() => [createBaseVNode("a", { href: "#/proposals" }, "Proposals")]),
				_: 1
			}), createVNode(_sfc_main$58, null, {
				default: withCtx(() => [createVNode(_sfc_main$57, {
					icon: "search",
					title: "No proposal with this ID",
					text: unref(shortN)(__props.params.id, 16, 8)
				}, null, 8, ["text"])]),
				_: 1
			})])) : (openBlock(), createElementBlock("div", { key: 1 }, [createVNode(_sfc_main$59, { title: unref(reveal)(p.value.title) || "(untitled proposal)" }, {
				crumbs: withCtx(() => [
					createBaseVNode("a", { href: "#/proposals" }, "Proposals"),
					createBaseVNode("span", { class: "sep-dot" }, "/"),
					createBaseVNode("span", { class: "mono" }, toDisplayString(unref(shortN)(p.value.id, 8, 0)), 1)
				]),
				sub: withCtx(() => [
					createVNode(_sfc_main$52, { c: unref(statusChip)(q.value) }, null, 8, ["c"]),
					createBaseVNode("span", { class: "sep-dot" }, "·"),
					createBaseVNode("span", null, "by"),
					createVNode(_sfc_main$45, { id: p.value.author }, null, 8, ["id"]),
					createBaseVNode("span", { class: "sep-dot" }, "·"),
					createBaseVNode("span", { class: "mono muted" }, toDisplayString(unref(shortN)(p.value.id, 10, 4)), 1)
				]),
				_: 1
			}, 8, ["title"]), createBaseVNode("div", { class: "grid grid-side" }, [createBaseVNode("div", { class: "stack" }, [
				createVNode(_sfc_main$58, { title: "Request" }, {
					default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [createBaseVNode("div", { class: "request" }, [
						createBaseVNode("span", { class: "badge" }, "Spending proposal"),
						createBaseVNode("span", { class: "amount mono" }, toDisplayString(unref(zec)(p.value.amount)), 1),
						createBaseVNode("span", { class: "arrow" }, "→"),
						createBaseVNode("span", { class: "copyable" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(reveal)(p.value.to)), 1), createVNode(_sfc_main$54, {
							value: p.value.to,
							label: "recipient"
						}, null, 8, ["value"])])
					]), p.value.body ? (openBlock(), createElementBlock("p", {
						key: 0,
						class: "body-text section"
					}, toDisplayString(unref(reveal)(p.value.body)), 1)) : createCommentVNode("", true)])]),
					_: 1
				}),
				createVNode(_sfc_main$58, {
					title: "Phase",
					aside: "height " + __props.s.height
				}, {
					default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [createBaseVNode("ol", {
						class: "timeline",
						"aria-label": "Phases"
					}, [(openBlock(true), createElementBlock(Fragment, null, renderList(steps.value, (x) => {
						return openBlock(), createElementBlock("li", {
							key: x.name,
							class: normalizeClass("tl-step " + x.cls),
							"aria-current": x.cur ? "step" : void 0
						}, [
							createBaseVNode("span", {
								class: "tl-dot",
								"aria-hidden": "true"
							}),
							createBaseVNode("div", { class: "tl-name" }, toDisplayString(x.name), 1),
							createBaseVNode("div", { class: "tl-at mono" }, toDisplayString(x.at), 1)
						], 10, ["aria-current"]);
					}), 128))])])]),
					_: 1
				}, 8, ["aside"]),
				createVNode(_sfc_main$58, {
					title: "Tally",
					aside: enc.value ? "secret ballots" : "open ballots"
				}, {
					default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [p.value.result === 0 ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "sealed"
					}, [createBaseVNode("div", { class: "sealed-icon" }, [createVNode(_sfc_main$64, { name: "lock" })]), createBaseVNode("div", null, [createBaseVNode("div", { class: "sealed-title" }, toDisplayString(q.value.ph.idx === 0 ? "Voting has not opened yet" : "Sealed until the tally"), 1), createBaseVNode("div", { class: "sealed-text" }, toDisplayString(sealedText.value), 1)])])) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("div", { class: "verdict" }, [createBaseVNode("span", { class: "verdict-label" }, toDisplayString(verdict.value), 1), createBaseVNode("span", { class: "verdict-score mono" }, toDisplayString(p.value.yes) + " yes · " + toDisplayString(p.value.no) + " no · " + toDisplayString(p.value.abstain) + " abstain", 1)]), p.value.result === 1 || p.value.result === 2 ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "bars"
					}, [(openBlock(true), createElementBlock(Fragment, null, renderList(bars.value, (r) => {
						return openBlock(), createElementBlock("div", {
							key: r.label,
							class: "bar-row"
						}, [
							createBaseVNode("span", { class: "bar-label" }, toDisplayString(r.label), 1),
							createBaseVNode("div", {
								class: "track",
								role: "img",
								"aria-label": r.label + ": " + r.n + " of " + p.value.commits
							}, [createBaseVNode("div", { class: normalizeClass("fill w" + r.w + (r.cls ? " " + r.cls : "")) }, null, 2)], 8, ["aria-label"]),
							createBaseVNode("span", { class: "bar-num mono" }, toDisplayString(r.n) + " · " + toDisplayString(r.w) + "%", 1)
						]);
					}), 128))])) : createCommentVNode("", true)], 64)), createBaseVNode("div", { class: "quorum-line" }, [createBaseVNode("span", null, toDisplayString((enc.value ? "Encrypted ballots " : "Commitments ") + p.value.commits + " of " + p.value.eligible + " eligible"), 1), createBaseVNode("span", null, "Quorum " + toDisplayString(p.value.quorum) + toDisplayString(p.value.commits >= p.value.quorum ? " · met" : " · not met"), 1)])])]),
					_: 1
				}, 8, ["aside"]),
				!pend.value ? (openBlock(), createBlock(_sfc_main$58, {
					key: 0,
					title: "Treasury payout"
				}, {
					default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "muted" }, toDisplayString(noPayout.value), 1)])]),
					_: 1
				})) : (openBlock(), createBlock(_sfc_main$58, {
					key: 1,
					title: "Treasury payout",
					aside: "FROST " + need.value + "-of-" + nSeats.value,
					foot: "Validators confirm the decision on chain; the payout is signed by " + need.value + " of " + nSeats.value + " treasury seats after each signer replays the chain itself."
				}, {
					default: withCtx(() => [createBaseVNode("div", null, [createBaseVNode("div", { class: "card-body" }, [createBaseVNode("div", { class: "seats" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(__props.s.validators || [], (v, i) => {
						return openBlock(), createElementBlock("span", {
							key: i,
							class: normalizeClass(pend.value.confirms.indexOf(i) >= 0 ? "seat on" : "seat"),
							title: (pend.value.confirms.indexOf(i) >= 0 ? "confirmed by " : "not confirmed by ") + v
						}, "Seat #" + toDisplayString(i), 11, ["title"]);
					}), 128))])]), createBaseVNode("div", { class: "card-body flush" }, [createBaseVNode("dl", { class: "kv" }, [
						createBaseVNode("dt", null, "Status"),
						createBaseVNode("dd", null, [createVNode(_sfc_main$52, { c: payChip.value }, null, 8, ["c"])]),
						createBaseVNode("dt", null, "Amount"),
						createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(pend.value.amount)), 1)]),
						createBaseVNode("dt", null, "Recipient"),
						createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(reveal)(pend.value.to)), 1)]),
						createBaseVNode("dt", null, "Validator confirms"),
						createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(pend.value.confirms.length) + " / " + toDisplayString(need.value), 1)]),
						createBaseVNode("dt", null, "Not before height"),
						createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, "@" + toDisplayString(pend.value.not_before), 1)]),
						pend.value.exec_ref ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [
							createBaseVNode("dt", null, "Zcash txid"),
							createBaseVNode("dd", null, [createVNode(_sfc_main$53, {
								hex: pend.value.exec_ref.slice(0, 64),
								label: "Zcash txid",
								a: 10,
								b: 8
							}, null, 8, ["hex"])]),
							createBaseVNode("dt", null, "Change output"),
							createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(changeOut.value), 1)])
						], 64)) : createCommentVNode("", true)
					])])])]),
					_: 1
				}, 8, ["aside", "foot"]))
			]), createBaseVNode("div", { class: "stack" }, [createVNode(_sfc_main$58, { title: "Details" }, {
				default: withCtx(() => [createBaseVNode("div", { class: "card-body flush" }, [createBaseVNode("dl", { class: "kv" }, [
					createBaseVNode("dt", null, "Proposal ID"),
					createBaseVNode("dd", null, [createVNode(_sfc_main$53, {
						hex: p.value.id,
						label: "proposal ID",
						a: 8,
						b: 6
					}, null, 8, ["hex"])]),
					createBaseVNode("dt", null, "Author"),
					createBaseVNode("dd", null, [createVNode(_sfc_main$45, {
						id: p.value.author,
						ident: ""
					}, null, 8, ["id"])]),
					createBaseVNode("dt", null, "Method"),
					createBaseVNode("dd", null, [createBaseVNode("span", null, toDisplayString(enc.value ? "Encrypted ballots" : "Commit-reveal"), 1)]),
					createBaseVNode("dt", null, "Proposed at"),
					createBaseVNode("dd", null, [createBaseVNode("a", {
						href: "#/block/" + p.value.start,
						class: "link mono"
					}, "#" + toDisplayString(p.value.start), 9, ["href"])]),
					createBaseVNode("dt", null, "Eligibility snapshot"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, "@" + toDisplayString(p.value.snapshot), 1)]),
					createBaseVNode("dt", null, "Eligible nicks"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(p.value.eligible), 1)]),
					createBaseVNode("dt", null, "Quorum"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(p.value.quorum), 1)]),
					createBaseVNode("dt", null, "Ballots counted"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(p.value.commits), 1)]),
					createBaseVNode("dt", null, "Voting window"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, "[" + toDisplayString(p.value.vote_start) + ", " + toDisplayString(p.value.end) + ")", 1)]),
					createBaseVNode("dt", null, toDisplayString(enc.value ? "Shares until" : "Reveal until"), 1),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, "@" + toDisplayString(p.value.reveal_end), 1)]),
					createBaseVNode("dt", null, "Bond"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(p.value.bond)) + " · " + toDisplayString(unref(bondState)(p.value)), 1)]),
					p.value.watch ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("dt", null, "Watch"), createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(reveal)(p.value.watch)), 1)])], 64)) : createCommentVNode("", true)
				])])]),
				_: 1
			}), createVNode(_sfc_main$43, { icon: "lock" }, {
				default: withCtx(() => [createBaseVNode("strong", null, "Ballot secrecy. "), createTextVNode("Individual ballots and choices are never shown; only the tallied totals after the committee decrypts the sum.")]),
				_: 1
			})])])]));
		};
	}
};
// src/net/memberUi.js
/** Members table filter and sort, kept while navigating (as before). */
var memberUi = /* @__PURE__ */ reactive({
	filter: "",
	sort: {
		key: "registered",
		dir: 1
	}
});
// src/net/RoleBadges.vue
var _sfc_main$41 = {
	__name: "RoleBadges",
	props: {
		r: {
			type: Object,
			required: true
		},
		fallback: Boolean
	},
	setup(__props) {
		const has = (v) => v !== null && v !== void 0;
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock(Fragment, null, [
				has(__props.r.seat) ? (openBlock(), createElementBlock("span", {
					key: 0,
					class: "badge"
				}, "Validator #" + toDisplayString(__props.r.seat), 1)) : createCommentVNode("", true),
				has(__props.r.committee) ? (openBlock(), createElementBlock("span", {
					key: 1,
					class: "badge"
				}, "Committee " + toDisplayString(__props.r.committee), 1)) : createCommentVNode("", true),
				__props.r.banned ? (openBlock(), createElementBlock("span", {
					key: 2,
					class: "badge badge-inv"
				}, "Banned")) : createCommentVNode("", true),
				__props.fallback && !has(__props.r.seat) && !has(__props.r.committee) && !__props.r.banned ? (openBlock(), createElementBlock("span", {
					key: 3,
					class: "dim"
				}, "Member")) : createCommentVNode("", true)
			], 64);
		};
	}
};
// \0plugin-vue:export-helper
var _plugin_vue_export_helper_default = (sfc, props) => {
	const target = sfc.__vccOpts || sfc;
	for (const [key, val] of props) target[key] = val;
	return target;
};
var Members_default = /*#__PURE__*/ _plugin_vue_export_helper_default({
	__name: "Members",
	props: {
		s: {
			type: Object,
			required: true
		},
		m: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		function matchMember(r, q) {
			if (!q) return true;
			q = q.toLowerCase();
			if (r.nick !== null && r.nick.toLowerCase().indexOf(q) === 0) return true;
			return /^[0-9a-f]+$/.test(q) && r.id.indexOf(q) === 0;
		}
		const rows = computed(() => {
			const list = p.m.people.filter((r) => matchMember(r, memberUi.filter.trim()));
			const { key, dir } = memberUi.sort;
			const val = (r) => {
				if (key === "nick") return r.nick === null ? "￿" + r.id : r.nick.toLowerCase();
				if (key === "authored") return r.authored.length;
				if (key === "ballots") return r.ballots.length;
				return r.registered === null ? 1e400 : r.registered;
			};
			return list.sort((a, b) => {
				const x = val(a), y = val(b);
				return (x < y ? -1 : x > y ? 1 : a.id < b.id ? -1 : 1) * dir;
			});
		});
		const count = computed(() => rows.value.length === p.m.people.length ? plural(rows.value.length, "member") : rows.value.length + " of " + p.m.people.length);
		function onSort(k) {
			memberUi.sort = memberUi.sort.key === k ? {
				key: k,
				dir: -memberUi.sort.dir
			} : {
				key: k,
				dir: k === "nick" || k === "registered" ? 1 : -1
			};
		}
		const cols = [
			{
				label: "Member",
				sort: "nick"
			},
			{
				label: "ID",
				cls: "hide-sm"
			},
			{
				label: "Registered",
				sort: "registered",
				cls: "num"
			},
			{
				label: "Proposals",
				sort: "authored",
				cls: "num"
			},
			{
				label: "Open ballots",
				sort: "ballots",
				cls: "num hide-xs"
			},
			{
				label: "Role",
				cls: "hide-sm"
			}
		];
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", null, [
				createVNode(_sfc_main$59, {
					title: "Members",
					sub: "Identities are hybrid Ed25519 + ML-DSA-87 keys. One nick = one vote."
				}, {
					extra: withCtx(() => [createBaseVNode("div", null, [createBaseVNode("span", { class: "muted" }, toDisplayString(count.value), 1)])]),
					_: 1
				}),
				createBaseVNode("div", { class: "toolbar" }, [withDirectives(createBaseVNode("input", {
					"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => unref(memberUi).filter = $event),
					class: "field",
					type: "search",
					placeholder: "Filter by nick or ID prefix",
					"aria-label": "Filter members by nick or ID prefix",
					autocomplete: "off",
					spellcheck: "false"
				}, null, 512), [[vModelText, unref(memberUi).filter]])]),
				createBaseVNode("div", null, [createVNode(_sfc_main$58, null, {
					foot: withCtx(() => [
						createBaseVNode("strong", null, "Open ballots"),
						createTextVNode(" counts proposals not yet tallied on which the member’s nick has a ballot. Participation is public on the chain until the tally; "),
						createBaseVNode("strong", null, "the choice is secret"),
						createTextVNode(" and is never shown. Ballots are deleted from the state at the tally.")
					]),
					default: withCtx(() => [rows.value.length ? (openBlock(), createBlock(_sfc_main$49, {
						key: 0,
						cols,
						caption: "Members",
						sort: unref(memberUi).sort,
						onSort
					}, {
						default: withCtx(() => [(openBlock(true), createElementBlock(Fragment, null, renderList(rows.value, (r) => {
							return openBlock(), createElementBlock("tr", {
								key: r.id,
								class: "row-link",
								onClick: ($event) => unref(rowGo)($event, "#/member/" + r.id)
							}, [
								createBaseVNode("td", null, [createBaseVNode("div", { class: "cell" }, [createVNode(_sfc_main$65, { id: r.id }, null, 8, ["id"]), createBaseVNode("a", {
									href: "#/member/" + r.id,
									class: normalizeClass(r.nick !== null ? "link" : "link mono")
								}, toDisplayString(r.nick !== null ? unref(reveal)(r.nick) : unref(shortN)(r.id, 8, 4)), 11, ["href"])])]),
								createBaseVNode("td", { class: "hide-sm" }, [createVNode(_sfc_main$53, {
									hex: r.id,
									label: "member ID",
									a: 10,
									b: 4,
									dim: ""
								}, null, 8, ["hex"])]),
								createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(r.registered === null ? "—" : r.registered === 0 ? "genesis" : "@" + r.registered), 1)]),
								createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(r.authored.length), 1)]),
								createBaseVNode("td", { class: "num hide-xs" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(r.ballots.length), 1)]),
								createBaseVNode("td", { class: "hide-sm" }, [createBaseVNode("div", { class: "cell" }, [createVNode(_sfc_main$41, {
									r,
									fallback: ""
								}, null, 8, ["r"])])])
							], 8, ["onClick"]);
						}), 128))]),
						_: 1
					}, 8, ["sort"])) : (openBlock(), createBlock(_sfc_main$57, {
						key: 1,
						icon: "search",
						title: "No members match",
						text: "Search by nick prefix (case-insensitive) or a hex ID prefix."
					}))]),
					_: 1
				}), __props.m.nodes.length ? (openBlock(), createBlock(_sfc_main$58, {
					key: 0,
					id: "members-nodes",
					cls: "mt",
					title: "Validator nodes · " + __props.m.nodes.length
				}, {
					default: withCtx(() => [createBaseVNode("p", { class: "muted pad" }, "Not people: the nodes that sign the forum chain's blocks and hold the sealed arbiter pieces. On this network all of them run on one server, under one operator (see SECURITY.md, §1)."), createBaseVNode("ul", { class: "nodes pad" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(__props.m.nodes, (r) => {
						return openBlock(), createElementBlock("li", { key: r.id }, [createVNode(_sfc_main$65, { id: r.id }, null, 8, ["id"]), createBaseVNode("a", {
							href: "#/member/" + r.id,
							class: "link mono"
						}, "seat " + toDisplayString(r.seat) + " · " + toDisplayString(unref(shortN)(r.id, 8, 4)), 9, ["href"])]);
					}), 128))])]),
					_: 1
				}, 8, ["title"])) : createCommentVNode("", true)])
			]);
		};
	}
}, [["__scopeId", "data-v-78c1a939"]]);
// src/net/MessageCard.vue
var _sfc_main$39 = {
	__name: "MessageCard",
	props: {
		r: {
			type: Object,
			required: true
		},
		dir: {
			type: Object,
			required: true
		}
	},
	emits: ["lookup"],
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createBlock(_sfc_main$58, {
				title: "Message / start deal",
				aside: "deal directory",
				cls: "msg-card",
				foot: "Starting a deal is a request: the ZBOND window shows the chat ID in full and waits for y <id>."
			}, {
				default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "prose" }, [createBaseVNode("strong", null, "Different keys. "), createTextVNode("This governance identity and a deal-chat identity are separate keys, and nothing here links them. A directory record with the same nick may belong to someone else: compare the fingerprint with them over another channel.")]), createBaseVNode("div", { class: "dir-out" }, [__props.dir.state === "idle" ? (openBlock(), createElementBlock("button", {
					key: 0,
					type: "button",
					class: "btn",
					onClick: _cache[0] || (_cache[0] = ($event) => _ctx.$emit("lookup"))
				}, [createVNode(_sfc_main$64, { name: "search" }), createBaseVNode("span", null, toDisplayString(__props.r.nick !== null ? "Look up @" + unref(reveal)(__props.r.nick) + " in the deal directory" : "Look up in the deal directory"), 1)])) : __props.dir.state === "loading" ? (openBlock(), createElementBlock("div", { key: 1 }, [createBaseVNode("span", { class: "sk sk-line sk-w70" }), createBaseVNode("span", { class: "sk sk-line sk-w50" })])) : __props.dir.state === "nonick" ? (openBlock(), createBlock(_sfc_main$57, {
					key: 2,
					icon: "user",
					title: "No nick to look up",
					text: "This identity has no nick. Ask them for their chat ID and start a deal from Chats."
				})) : __props.dir.state === "error" ? (openBlock(), createBlock(_sfc_main$43, {
					key: 3,
					icon: "info"
				}, {
					default: withCtx(() => [createTextVNode("Directory search failed: " + toDisplayString(__props.dir.error), 1)]),
					_: 1
				})) : (openBlock(), createElementBlock(Fragment, { key: 4 }, [
					!__props.dir.results.length ? (openBlock(), createBlock(_sfc_main$57, {
						key: 0,
						icon: "search",
						title: "No directory record @" + __props.dir.nick,
						text: "No verified record with this nick in the deal directory. Ask them for their chat ID; the governance key cannot be used for chat."
					}, null, 8, ["title"])) : createCommentVNode("", true),
					(openBlock(true), createElementBlock(Fragment, null, renderList(__props.dir.results, (x) => {
						return openBlock(), createElementBlock("div", {
							key: x.id,
							class: normalizeClass(x.conflict.length ? "dir-rec conflict" : "dir-rec")
						}, [
							createBaseVNode("div", { class: "dir-title" }, "Directory record @" + toDisplayString(x.nick) + " — separate chat key, fingerprint", 1),
							createBaseVNode("div", { class: "dir-fp" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(x.fp.split(" "), (w, i) => {
								return openBlock(), createElementBlock("span", {
									key: i,
									class: "fpw"
								}, toDisplayString(w), 1);
							}), 128))]),
							createBaseVNode("div", { class: "mono dim dir-id" }, toDisplayString(x.id), 1),
							createBaseVNode("div", { class: "dir-badges" }, [
								createBaseVNode("span", { class: "chip chip-plain" }, "Signature verified by ZBOND"),
								x.conflict.length ? (openBlock(), createElementBlock("span", {
									key: 0,
									class: "chip chip-muted"
								}, "Nick conflict · " + toDisplayString(unref(plural)(x.conflict.length, "other key")), 1)) : createCommentVNode("", true),
								x.me ? (openBlock(), createElementBlock("span", {
									key: 1,
									class: "chip chip-solid"
								}, "Your own record")) : createCommentVNode("", true)
							]),
							!x.me ? (openBlock(), createElementBlock("div", {
								key: 0,
								class: "dir-act"
							}, [createBaseVNode("button", {
								type: "button",
								class: "btn btn-primary",
								onClick: ($event) => unref(openDealDialog)({
									id: x.id,
									nick: x.nick,
									conflict: x.conflict.length,
									fp: x.fp
								})
							}, [createVNode(_sfc_main$64, { name: "chat" }), createBaseVNode("span", null, "Start deal with this chat key")], 8, ["onClick"])])) : createCommentVNode("", true)
						], 2);
					}), 128)),
					__props.dir.invalid ? (openBlock(), createBlock(_sfc_main$43, {
						key: 1,
						icon: "info"
					}, {
						default: withCtx(() => [createTextVNode(toDisplayString(unref(plural)(__props.dir.invalid, "record")) + " claiming @" + toDisplayString(__props.dir.nick) + " failed verification and " + toDisplayString(__props.dir.invalid === 1 ? "is" : "are") + " not offered.", 1)]),
						_: 1
					})) : createCommentVNode("", true)
				], 64))])])]),
				_: 1
			});
		};
	}
};
// src/net/Member.vue
var _sfc_main$38 = {
	__name: "Member",
	props: {
		s: {
			type: Object,
			required: true
		},
		m: {
			type: Object,
			required: true
		},
		params: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const r = computed(() => p.m.byId[p.params.id] || null);
		const name = computed(() => r.value.nick !== null ? reveal(r.value.nick) : "Unnamed identity");
		const authored = computed(() => r.value.authored);
		const openN = computed(() => p.m.openProps.length);
		const cast = computed(() => r.value.ballots.filter((pid) => p.m.byPid[pid] && p.m.byPid[pid].p.result === 0).length);
		const bonds = computed(() => authored.value.reduce((a, q) => a + q.p.bond, 0));
		const passedN = computed(() => authored.value.filter((q) => q.p.result === 1).length);
		const fpGroups = computed(() => {
			const g = [];
			const h = r.value.edPk || "";
			for (let i = 0; i < 32 && i < h.length; i += 4) g.push(h.slice(i, i + 4));
			return g;
		});
		const stats = computed(() => {
			const a = authored.value, rr = r.value;
			return [
				{
					label: "Proposals passed",
					value: passedN.value + " / " + a.length,
					sub: a.length ? pct(rr.passed, a.length) + "% of authored" : "none authored",
					ratio: a.length ? pct(rr.passed, a.length) : 0
				},
				{
					label: "Participation",
					value: openN.value ? cast.value + " / " + openN.value : "—",
					sub: openN.value ? pct(cast.value, openN.value) + "% of open proposals" : "no open proposals",
					ratio: openN.value ? pct(cast.value, openN.value) : void 0
				},
				{
					label: "Member since",
					value: rr.registered === null ? "—" : rr.registered === 0 ? "Genesis" : "Block " + int(rr.registered),
					sub: rr.nameSince !== null && rr.nameSince !== void 0 ? "nick since block " + int(rr.nameSince) : "no nick"
				},
				{
					label: "Bonds posted",
					value: zec(bonds.value),
					sub: plural(a.length, "proposal")
				}
			];
		});
		const has = (v) => v !== null && v !== void 0;
		const dir = /* @__PURE__ */ ref({ state: "idle" });
		function lookup() {
			const rr = r.value;
			if (rr.nick === null) {
				dir.value = { state: "nonick" };
				return;
			}
			const nick = rr.nick.toLowerCase();
			dir.value = {
				state: "loading",
				nick,
				results: [],
				invalid: 0
			};
			api("GET", "/api/search?q=" + encodeURIComponent(nick)).then((j) => {
				if (dir.value.nick !== nick) return;
				dir.value = {
					state: "done",
					nick,
					results: (j.results || []).filter((x) => x.nick === nick),
					invalid: (j.invalid || []).filter((x) => x.nick === nick).length
				};
			}, (e) => {
				dir.value = {
					state: "error",
					nick,
					error: String(e.message || e)
				};
			});
		}
		return (_ctx, _cache) => {
			return !r.value ? (openBlock(), createElementBlock("div", { key: 0 }, [createVNode(_sfc_main$59, { title: "Member not found" }, {
				crumbs: withCtx(() => [createBaseVNode("a", { href: "#/members" }, "Members")]),
				_: 1
			}), createVNode(_sfc_main$58, null, {
				default: withCtx(() => [createVNode(_sfc_main$57, {
					icon: "user",
					title: "No identity with this ID",
					text: unref(shortN)(__props.params.id, 16, 8)
				}, null, 8, ["text"])]),
				_: 1
			})])) : (openBlock(), createElementBlock("div", { key: 1 }, [
				createBaseVNode("nav", {
					class: "crumbs",
					"aria-label": "Breadcrumb"
				}, [
					createBaseVNode("a", { href: "#/members" }, "Members"),
					createBaseVNode("span", { class: "sep-dot" }, "/"),
					createBaseVNode("span", null, toDisplayString(name.value), 1)
				]),
				createBaseVNode("div", { class: "profile-head" }, [
					createVNode(_sfc_main$65, {
						id: r.value.id,
						size: "lg"
					}, null, 8, ["id"]),
					createBaseVNode("div", { class: "profile-meta" }, [createBaseVNode("h1", { class: "page-title" }, toDisplayString(r.value.nick !== null ? "@" + name.value : name.value), 1), createBaseVNode("div", { class: "page-sub" }, [createVNode(_sfc_main$53, {
						hex: r.value.id,
						label: "identity ID",
						a: 12,
						b: 6,
						dim: ""
					}, null, 8, ["hex"]), createVNode(_sfc_main$41, { r: r.value }, null, 8, ["r"])])]),
					createBaseVNode("button", {
						type: "button",
						class: "btn btn-primary msg-btn",
						onClick: lookup
					}, [createVNode(_sfc_main$64, { name: "chat" }), createBaseVNode("span", null, "Message / start deal")])
				]),
				createBaseVNode("div", { class: "grid grid-side" }, [createBaseVNode("div", { class: "stack" }, [
					createVNode(_sfc_main$58, { title: "Public track record" }, {
						foot: withCtx(() => [createBaseVNode("strong", null, "Computed from the public log; anyone can recompute with zbond-verify. "), createTextVNode("This is not a consensus REP score. Participation counts only proposals not yet tallied, because ballots leave the state at the tally.")]),
						default: withCtx(() => [createBaseVNode("div", { class: "big-stats" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(stats.value, (b) => {
							return openBlock(), createElementBlock("div", {
								key: b.label,
								class: "big-stat"
							}, [
								createBaseVNode("div", { class: "kpi-label" }, toDisplayString(b.label), 1),
								createBaseVNode("div", { class: "kpi-value" }, toDisplayString(b.value), 1),
								b.sub ? (openBlock(), createElementBlock("div", {
									key: 0,
									class: "kpi-sub"
								}, toDisplayString(b.sub), 1)) : createCommentVNode("", true),
								b.ratio !== void 0 ? (openBlock(), createElementBlock("div", {
									key: 1,
									class: "ratio"
								}, [createBaseVNode("div", { class: normalizeClass("fill w" + b.ratio) }, null, 2)])) : createCommentVNode("", true)
							]);
						}), 128))])]),
						_: 1
					}),
					createVNode(_sfc_main$58, {
						title: "Proposals authored",
						aside: unref(plural)(authored.value.length, "proposal")
					}, {
						default: withCtx(() => [authored.value.length ? (openBlock(), createBlock(_sfc_main$49, {
							key: 0,
							cols: [
								{ label: "Proposal" },
								{
									label: "Amount",
									cls: "num"
								},
								{
									label: "Bond",
									cls: "num hide-xs"
								},
								{ label: "Outcome" }
							],
							caption: "Proposals authored"
						}, {
							default: withCtx(() => [(openBlock(true), createElementBlock(Fragment, null, renderList(authored.value, (q) => {
								return openBlock(), createElementBlock("tr", {
									key: q.p.id,
									class: "row-link",
									onClick: ($event) => unref(rowGo)($event, "#/proposal/" + q.p.id)
								}, [
									createBaseVNode("td", null, [createBaseVNode("a", {
										href: "#/proposal/" + q.p.id,
										class: "title-cell"
									}, toDisplayString(unref(reveal)(q.p.title) || "(untitled proposal)"), 9, ["href"])]),
									createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(q.p.amount)), 1)]),
									createBaseVNode("td", { class: "num hide-xs" }, [createBaseVNode("span", { class: "mono muted" }, toDisplayString(unref(zec)(q.p.bond, false)) + " · " + toDisplayString(unref(bondState)(q.p)), 1)]),
									createBaseVNode("td", null, [createVNode(_sfc_main$52, { c: unref(statusChip)(q) }, null, 8, ["c"])])
								], 8, ["onClick"]);
							}), 128))]),
							_: 1
						})) : (openBlock(), createBlock(_sfc_main$57, {
							key: 1,
							icon: "doc",
							title: "No proposals authored"
						}))]),
						_: 1
					}, 8, ["aside"]),
					createVNode(_sfc_main$58, { title: "Participation" }, {
						foot: withCtx(() => [createBaseVNode("strong", null, "Participation is public; the choice is secret. "), createTextVNode("Only whether this nick has a ballot on an open proposal is shown, as published in /status.")]),
						default: withCtx(() => [__props.m.openProps.length ? (openBlock(), createElementBlock("ul", {
							key: 0,
							class: "list"
						}, [(openBlock(true), createElementBlock(Fragment, null, renderList(__props.m.openProps, (q) => {
							return openBlock(), createElementBlock("li", {
								key: q.p.id,
								class: "list-row"
							}, [createBaseVNode("div", { class: "list-main" }, [createBaseVNode("a", {
								href: "#/proposal/" + q.p.id,
								class: "list-title"
							}, toDisplayString(unref(reveal)(q.p.title) || "(untitled proposal)"), 9, ["href"]), createBaseVNode("span", { class: "list-sub" }, "until @" + toDisplayString(q.p.reveal_end), 1)]), createBaseVNode("span", { class: normalizeClass(r.value.ballots.indexOf(q.p.id) >= 0 ? "chip" : "chip chip-muted") }, toDisplayString(r.value.ballots.indexOf(q.p.id) >= 0 ? "Ballot cast" : "No ballot"), 3)]);
						}), 128))])) : (openBlock(), createBlock(_sfc_main$57, {
							key: 1,
							icon: "lock",
							title: "No open proposals",
							text: "Participation is public only while a proposal is open."
						}))]),
						_: 1
					})
				]), createBaseVNode("div", { class: "stack" }, [createVNode(_sfc_main$39, {
					r: r.value,
					dir: dir.value,
					onLookup: lookup
				}, null, 8, ["r", "dir"]), createVNode(_sfc_main$58, { title: "Identity" }, {
					default: withCtx(() => [createBaseVNode("div", { class: "card-body flush" }, [createBaseVNode("dl", { class: "kv" }, [
						createBaseVNode("dt", null, "Identity ID"),
						createBaseVNode("dd", null, [createVNode(_sfc_main$53, {
							hex: r.value.id,
							label: "identity ID",
							a: 10,
							b: 8
						}, null, 8, ["hex"])]),
						createBaseVNode("dt", null, "Ed25519 key"),
						createBaseVNode("dd", null, [createBaseVNode("span", { class: "copyable" }, [createBaseVNode("span", {
							class: "fingerprint",
							title: r.value.edPk
						}, [(openBlock(true), createElementBlock(Fragment, null, renderList(fpGroups.value, (g, i) => {
							return openBlock(), createElementBlock("span", { key: i }, toDisplayString(g), 1);
						}), 128))], 8, ["title"]), createVNode(_sfc_main$54, {
							value: r.value.edPk,
							label: "Ed25519 public key"
						}, null, 8, ["value"])])]),
						createBaseVNode("dt", null, "ML-DSA-87 key"),
						createBaseVNode("dd", null, [createBaseVNode("span", { class: "muted" }, "2,592 bytes, bound into the ID")]),
						createBaseVNode("dt", null, "Nick"),
						createBaseVNode("dd", null, [r.value.nick !== null ? (openBlock(), createElementBlock("span", { key: 0 }, "@" + toDisplayString(unref(reveal)(r.value.nick)), 1)) : (openBlock(), createElementBlock("span", {
							key: 1,
							class: "dim"
						}, "none"))]),
						createBaseVNode("dt", null, "Name key"),
						createBaseVNode("dd", null, [r.value.nameKey ? (openBlock(), createBlock(_sfc_main$53, {
							key: 0,
							hex: r.value.nameKey,
							label: "name key",
							a: 8,
							b: 4,
							dim: ""
						}, null, 8, ["hex"])) : (openBlock(), createElementBlock("span", {
							key: 1,
							class: "dim"
						}, "—"))]),
						createBaseVNode("dt", null, "Registered"),
						createBaseVNode("dd", null, [r.value.registered === null ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createTextVNode("—")], 64)) : r.value.registered === 0 ? (openBlock(), createElementBlock("span", { key: 1 }, "Genesis")) : (openBlock(), createElementBlock("a", {
							key: 2,
							href: "#/block/" + r.value.registered,
							class: "link mono"
						}, "#" + toDisplayString(r.value.registered), 9, ["href"]))]),
						createBaseVNode("dt", null, "Nick since"),
						createBaseVNode("dd", null, [has(r.value.nameSince) ? (openBlock(), createElementBlock("a", {
							key: 0,
							href: "#/block/" + r.value.nameSince,
							class: "link mono"
						}, "#" + toDisplayString(r.value.nameSince), 9, ["href"])) : (openBlock(), createElementBlock("span", {
							key: 1,
							class: "dim"
						}, "—"))]),
						createBaseVNode("dt", null, "Fee credit"),
						createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(r.value.balance)), 1)])
					])])]),
					_: 1
				})])])
			]));
		};
	}
};
// src/net/Treasury.vue
var _sfc_main$37 = {
	__name: "Treasury",
	props: {
		s: {
			type: Object,
			required: true
		},
		m: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const t = computed(() => p.s.treasury || {});
		const inflows = computed(() => t.value.inflows || []);
		const pend = computed(() => (p.s.pending || []).slice().sort((a, b) => b.not_before - a.not_before));
		const KIND = {
			"proposal bond": "Proposal bond",
			"ballot fee": "Ballot fee",
			"payout change": "Payout change",
			deposit: "Deposit",
			unclaimed: "Unclaimed"
		};
		const inCols = [
			{ label: "Block" },
			{ label: "Kind" },
			{
				label: "Value",
				cls: "num"
			},
			{
				label: "Zcash txid",
				cls: "hide-sm"
			},
			{
				label: "Zcash height",
				cls: "num hide-xs"
			},
			{
				label: "State",
				cls: "hide-xs"
			}
		];
		const outCols = [
			{ label: "Proposal" },
			{
				label: "Amount",
				cls: "num"
			},
			{
				label: "Recipient",
				cls: "hide-sm"
			},
			{
				label: "Confirms",
				cls: "num hide-xs"
			},
			{ label: "Zcash txid" },
			{ label: "Status" }
		];
		const title = (x) => {
			const q = p.m.byPid[x.proposal];
			return q ? reveal(q.p.title) || "(untitled)" : shortN(x.proposal);
		};
		const inAside = computed(() => (t.value.inflow_count || 0) > inflows.value.length ? "latest " + inflows.value.length + " of " + t.value.inflow_count : plural(inflows.value.length, "output"));
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", null, [
				createVNode(_sfc_main$59, {
					title: "Treasury",
					sub: "Zcash treasury observed through its viewing key; spends need a FROST threshold of validator seats."
				}),
				createBaseVNode("div", { class: "kpis k4" }, [
					createVNode(_sfc_main$55, {
						label: "Balance",
						value: unref(zec)(t.value.balance, false),
						unit: "ZEC",
						sub: unref(plural)(t.value.outputs || 0, "output") + " in the treasury view"
					}, null, 8, ["value", "sub"]),
					createVNode(_sfc_main$55, {
						label: "Member credit",
						value: unref(zec)(t.value.liabilities, false),
						unit: "ZEC",
						sub: "liabilities to fee payers"
					}, null, 8, ["value"]),
					createVNode(_sfc_main$55, {
						label: "Reserved",
						value: unref(zec)(t.value.reserved, false),
						unit: "ZEC",
						sub: "approved, not yet paid"
					}, null, 8, ["value"]),
					createVNode(_sfc_main$55, {
						label: "Spent this quarter",
						value: unref(zec)(t.value.spent_q, false),
						unit: "ZEC",
						sub: "quarter " + unref(int)(t.value.quarter)
					}, null, 8, ["value", "sub"])
				]),
				createVNode(_sfc_main$58, {
					title: "Payouts",
					aside: unref(plural)(pend.value.length, "payout")
				}, {
					default: withCtx(() => [pend.value.length ? (openBlock(), createBlock(_sfc_main$49, {
						key: 0,
						cols: outCols,
						caption: "Payouts"
					}, {
						default: withCtx(() => [(openBlock(true), createElementBlock(Fragment, null, renderList(pend.value, (x) => {
							return openBlock(), createElementBlock("tr", {
								key: x.proposal,
								class: "row-link",
								onClick: ($event) => unref(rowGo)($event, "#/proposal/" + x.proposal)
							}, [
								createBaseVNode("td", null, [createBaseVNode("a", {
									href: "#/proposal/" + x.proposal,
									class: "title-cell"
								}, toDisplayString(title(x)), 9, ["href"])]),
								createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(x.amount)), 1)]),
								createBaseVNode("td", { class: "hide-sm" }, [createBaseVNode("span", { class: "mono muted" }, toDisplayString(unref(reveal)(unref(shortN)(x.to, 18, 6))), 1)]),
								createBaseVNode("td", { class: "num hide-xs" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(x.confirms.length) + " / " + toDisplayString(__props.s.confirm_need || 0), 1)]),
								createBaseVNode("td", null, [x.exec_ref ? (openBlock(), createBlock(_sfc_main$53, {
									key: 0,
									hex: x.exec_ref.slice(0, 64),
									label: "Zcash txid",
									a: 8,
									b: 4
								}, null, 8, ["hex"])) : (openBlock(), createElementBlock("span", {
									key: 1,
									class: "dim"
								}, "—"))]),
								createBaseVNode("td", null, [createVNode(_sfc_main$52, { c: unref(payoutChip)(x) }, null, 8, ["c"])])
							], 8, ["onClick"]);
						}), 128))]),
						_: 1
					})) : (openBlock(), createBlock(_sfc_main$57, {
						key: 1,
						icon: "vault",
						title: "No payouts yet",
						text: "A payout is created when a spending proposal passes."
					}))]),
					_: 1
				}, 8, ["aside"]),
				createVNode(_sfc_main$58, {
					title: "Inflows",
					aside: inAside.value
				}, {
					default: withCtx(() => [inflows.value.length ? (openBlock(), createBlock(_sfc_main$49, {
						key: 0,
						cols: inCols,
						caption: "Treasury inflows"
					}, {
						default: withCtx(() => [(openBlock(true), createElementBlock(Fragment, null, renderList(inflows.value, (z, i) => {
							return openBlock(), createElementBlock("tr", { key: i }, [
								createBaseVNode("td", null, [createBaseVNode("a", {
									href: "#/block/" + z.block,
									class: "link mono"
								}, "#" + toDisplayString(z.block), 9, ["href"])]),
								createBaseVNode("td", null, [z.change_of ? (openBlock(), createElementBlock("span", {
									key: 0,
									class: "cell"
								}, [createBaseVNode("span", { class: "badge" }, toDisplayString(KIND[z.kind] || z.kind), 1), createBaseVNode("a", {
									href: "#/proposal/" + z.change_of,
									class: "id-link mono"
								}, toDisplayString(unref(shortN)(z.change_of, 6, 0)), 9, ["href"])])) : (openBlock(), createElementBlock("span", {
									key: 1,
									class: "badge"
								}, toDisplayString(KIND[z.kind] || z.kind), 1))]),
								createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(zec)(z.value)), 1)]),
								createBaseVNode("td", { class: "hide-sm" }, [createVNode(_sfc_main$53, {
									hex: z.txid,
									label: "Zcash txid",
									a: 10,
									b: 4,
									dim: ""
								}, null, 8, ["hex"])]),
								createBaseVNode("td", { class: "num hide-xs" }, [createBaseVNode("span", { class: "mono muted" }, toDisplayString(unref(int)(z.zc_height)), 1)]),
								createBaseVNode("td", { class: "hide-xs" }, [createBaseVNode("span", { class: "muted" }, toDisplayString(z.spent ? "spent" : z.used ? "applied" : "unspent"), 1)])
							]);
						}), 128))]),
						_: 1
					})) : (openBlock(), createBlock(_sfc_main$57, {
						key: 1,
						icon: "vault",
						title: "No inflows yet",
						text: "Bonds, ballot fees and deposits appear once the treasury scan reports them in a block header."
					}))]),
					_: 1
				}, 8, ["aside"]),
				createBaseVNode("div", { class: "section" }, [createVNode(_sfc_main$43, { icon: "info" }, {
					default: withCtx(() => [createBaseVNode("strong", null, "How matching works. "), createTextVNode("The node scans the treasury with its viewing key and reports outputs in block headers (zc_in). A fee or bond is matched when a message names the output and its memo hash equals FeePay(chain, author, type, context, nonce). Payout change is matched by its Change memo. zbond-verify repeats this against your own scan.")]),
					_: 1
				})])
			]);
		};
	}
};
var Elections_default = /*#__PURE__*/ _plugin_vue_export_helper_default({
	__name: "Elections",
	props: { s: {
		type: Object,
		required: true
	} },
	setup(__props) {
		const p = __props;
		const e = /* @__PURE__ */ ref(null);
		const err = /* @__PURE__ */ ref("");
		function load() {
			return api("GET", "/api/elect").then((j) => {
				e.value = j;
				err.value = "";
			}, (x) => {
				err.value = String(x.message || x);
			});
		}
		onMounted(load);
		watch(() => p.s.height, load);
		const me = computed(() => e.value && e.value.me || null);
		const polls = computed(() => (e.value && e.value.polls || []).slice().sort((a, b) => b.open - a.open || b.opened - a.opened));
		const canStand = computed(() => me.value && !me.value.arbiter && !me.value.standing && !sent("/api/elect/stand") && (e.value.cold || me.value.deal_rep >= e.value.deals_needed));
		const left = (q) => Math.max(0, q.ends - e.value.height);
		const pts = (w) => (w / 10).toFixed(1).replace(/\.0$/, "");
		async function act(path, body) {
			await request(path, body);
			setTimeout(load, 800);
		}
		const cases = /* @__PURE__ */ ref({});
		async function readCase(q) {
			try {
				cases.value = {
					...cases.value,
					[q.case]: await api("GET", "/api/escrow/appeal-case?setup=" + q.case)
				};
			} catch (x) {
				cases.value = {
					...cases.value,
					[q.case]: { error: String(x && x.message || x) }
				};
			}
		}
		const kindText = (q) => q.kind === "stand" ? "stands as arbiter" : q.kind === "appeal" ? "appeal: overturn this arbiter's ruling?" : "recall vote";
		return (_ctx, _cache) => {
			return openBlock(), createBlock(_sfc_main$58, {
				title: "Elections",
				aside: "who may become an arbiter · STF §15.16–15.17",
				"data-test": "elections"
			}, {
				default: withCtx(() => [createBaseVNode("div", { class: "card-body elect" }, [err.value ? (openBlock(), createElementBlock("p", {
					key: 0,
					class: "q-err",
					role: "alert"
				}, toDisplayString(err.value), 1)) : !e.value ? (openBlock(), createElementBlock("p", {
					key: 1,
					class: "muted"
				}, "Reading your own copy of the forum chain…")) : !e.value.available ? (openBlock(), createElementBlock("p", {
					key: 2,
					class: "muted"
				}, toDisplayString(e.value.why), 1)) : (openBlock(), createElementBlock(Fragment, { key: 3 }, [
					e.value.cold ? (openBlock(), createElementBlock("p", {
						key: 0,
						class: "elect-cold",
						"data-test": "elect-cold"
					}, "Cold start: nobody can vote yet" + toDisplayString((e.value.arbiters || []).some((a) => !a.recalled) ? "" : " and no arbiter is serving") + ", so anyone may become an arbiter right now, without a vote. Parties then see a warning when an arbiter's stake does not cover their deal.", 1)) : createCommentVNode("", true),
					createBaseVNode("p", { class: "elect-lead" }, "New arbiters are elected by people who completed deals. Ballots are secret" + toDisplayString(e.value.zk ? " and zero-knowledge: a proof shows you may vote and how much your vote weighs by the formula, without your ID or which deals" : "") + ". A candidate wins with " + toDisplayString(unref(int)(e.value.quorum)) + " points of yes and at least ⅔ of the votes.", 1),
					createBaseVNode("div", {
						class: "elect-me",
						"data-test": "elect-me"
					}, [
						createBaseVNode("div", { class: "em-cell" }, [createBaseVNode("span", { class: "ds-l" }, "My deal reputation"), createBaseVNode("span", { class: "ds-v" }, toDisplayString(unref(plural)(me.value.deal_rep, "counterparty", "counterparties")), 1)]),
						createBaseVNode("div", { class: "em-cell" }, [createBaseVNode("span", { class: "ds-l" }, "Deals bound to my key"), createBaseVNode("span", {
							class: "ds-v",
							"data-test": "elect-bound"
						}, [createTextVNode(toDisplayString(me.value.bound), 1), me.value.unbound ? (openBlock(), createElementBlock("span", {
							key: 0,
							class: "muted"
						}, " · " + toDisplayString(me.value.unbound) + " not yet", 1)) : createCommentVNode("", true)])]),
						createBaseVNode("div", { class: "em-cell" }, [createBaseVNode("span", { class: "ds-l" }, "Status"), createBaseVNode("span", {
							class: "ds-v",
							"data-test": "elect-status"
						}, toDisplayString(me.value.arbiter ? "arbiter" : me.value.standing ? "standing for election" : "member"), 1)]),
						createBaseVNode("div", { class: "em-act" }, [me.value.unbound ? (openBlock(), createElementBlock("button", {
							key: 0,
							type: "button",
							class: "btn btn-sm",
							"data-test": "elect-bind",
							onClick: _cache[0] || (_cache[0] = ($event) => act("/api/elect/bind", {}))
						}, [createVNode(_sfc_main$68, { name: "key" }), createTextVNode("Bind my deals")])) : createCommentVNode("", true), canStand.value ? (openBlock(), createElementBlock("button", {
							key: 1,
							type: "button",
							class: "btn btn-sm btn-primary",
							"data-test": "elect-stand",
							onClick: _cache[1] || (_cache[1] = ($event) => act("/api/elect/stand", {}))
						}, [createVNode(_sfc_main$68, { name: "scale" }), createTextVNode(toDisplayString(e.value.cold ? "Become an arbiter" : "Stand as arbiter"), 1)])) : createCommentVNode("", true)])
					]),
					me.value.unbound ? (openBlock(), createElementBlock("p", {
						key: 1,
						class: "muted",
						"data-test": "elect-hint"
					}, "Bind your completed deals now: a vote counts only the deals bound before it opened.")) : createCommentVNode("", true),
					e.value.queued.binding || e.value.queued.votes ? (openBlock(), createElementBlock("p", {
						key: 2,
						class: "muted"
					}, "Posting in the background: " + toDisplayString(e.value.queued.binding ? "deal binds" : "") + toDisplayString(e.value.queued.binding && e.value.queued.votes ? ", " : "") + toDisplayString(e.value.queued.votes ? unref(plural)(e.value.queued.votes, "ballot") : "") + ".", 1)) : createCommentVNode("", true),
					e.value.note && !/ballot is on chain/.test(e.value.note) ? (openBlock(), createElementBlock("p", {
						key: 3,
						class: "muted",
						"data-test": "elect-note"
					}, toDisplayString(e.value.note), 1)) : createCommentVNode("", true),
					polls.value.length ? (openBlock(), createElementBlock("ul", {
						key: 4,
						class: "elect-polls"
					}, [(openBlock(true), createElementBlock(Fragment, null, renderList(polls.value, (q) => {
						return openBlock(), createElementBlock("li", {
							key: q.target + q.opened,
							class: "ep",
							"data-test": "poll-" + q.target.slice(0, 12)
						}, [
							createVNode(_sfc_main$65, { id: q.target }, null, 8, ["id"]),
							createBaseVNode("div", { class: "ep-who" }, [createBaseVNode("span", { class: "arb-name" }, [createTextVNode(toDisplayString(q.nick ? "@" + q.nick : unref(shortN)(q.target, 10, 6)), 1), q.mine ? (openBlock(), createElementBlock("span", {
								key: 0,
								class: "chip chip-plain"
							}, "you")) : createCommentVNode("", true)]), createBaseVNode("span", { class: "muted" }, toDisplayString(kindText(q)) + " · " + toDisplayString(unref(plural)(q.ballots, "ballot")) + " · " + toDisplayString(q.open ? unref(int)(left(q)) + " blocks left" : "closed"), 1)]),
							q.result ? (openBlock(), createElementBlock("div", {
								key: 0,
								class: "ep-res"
							}, "yes " + toDisplayString(pts(q.result.yes)) + " · no " + toDisplayString(pts(q.result.no)), 1)) : q.voted ? (openBlock(), createElementBlock("div", {
								key: 1,
								class: "ep-res",
								"data-test": "voted"
							}, [createVNode(_sfc_main$68, { name: "check" }), createTextVNode("You voted · secret")])) : q.sending ? (openBlock(), createElementBlock("div", {
								key: 2,
								class: "ep-res muted"
							}, "Sending your secret ballot…")) : q.open && !q.mine ? (openBlock(), createElementBlock("div", {
								key: 3,
								class: "ep-vote"
							}, [
								createBaseVNode("button", {
									type: "button",
									class: "btn btn-sm",
									"data-test": "vote-yes",
									onClick: ($event) => act("/api/elect/vote", {
										target: q.target,
										choice: "yes"
									})
								}, "Yes", 8, ["onClick"]),
								createBaseVNode("button", {
									type: "button",
									class: "btn btn-sm",
									"data-test": "vote-no",
									onClick: ($event) => act("/api/elect/vote", {
										target: q.target,
										choice: "no"
									})
								}, "No", 8, ["onClick"]),
								createBaseVNode("button", {
									type: "button",
									class: "btn btn-sm",
									onClick: ($event) => act("/api/elect/vote", {
										target: q.target,
										choice: "abstain"
									})
								}, "Abstain", 8, ["onClick"])
							])) : (openBlock(), createElementBlock("div", {
								key: 4,
								class: "ep-res muted"
							}, toDisplayString(q.open ? "votes are being cast" : "waiting for the tally"), 1)),
							q.kind === "appeal" && q.case ? (openBlock(), createElementBlock("div", {
								key: 5,
								class: "ep-case",
								"data-test": "case-" + q.case.slice(0, 12)
							}, [!cases.value[q.case] ? (openBlock(), createElementBlock("button", {
								key: 0,
								type: "button",
								class: "btn btn-sm",
								"data-test": "read-case",
								onClick: ($event) => readCase(q)
							}, "Read the case", 8, ["onClick"])) : cases.value[q.case].error ? (openBlock(), createElementBlock("p", {
								key: 1,
								class: "muted"
							}, toDisplayString(cases.value[q.case].error), 1)) : (openBlock(), createElementBlock("div", {
								key: 2,
								class: "case-box"
							}, [createBaseVNode("p", { class: "muted" }, "Deal of " + toDisplayString(cases.value[q.case].amount_zec) + " ZEC · buyer " + toDisplayString(cases.value[q.case].buyer_nick ? "@" + cases.value[q.case].buyer_nick : unref(shortN)(cases.value[q.case].buyer, 8, 4)) + " · seller " + toDisplayString(cases.value[q.case].seller_nick ? "@" + cases.value[q.case].seller_nick : unref(shortN)(cases.value[q.case].seller, 8, 4)) + " · ruling: " + toDisplayString(cases.value[q.case].ruling) + " · published by the " + toDisplayString(cases.value[q.case].published_by) + "; every message checked against both signatures. Yes = overturn: the arbiter loses its stake and its role, the appellant is paid back.", 1), createBaseVNode("ol", { class: "case-msgs" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(cases.value[q.case].messages, (m) => {
								return openBlock(), createElementBlock("li", { key: m.from + m.i }, [createBaseVNode("strong", null, toDisplayString(m.from) + ":", 1), createTextVNode(" " + toDisplayString(m.text), 1)]);
							}), 128))])]))], 8, ["data-test"])) : createCommentVNode("", true)
						], 8, ["data-test"]);
					}), 128))])) : (openBlock(), createElementBlock("p", {
						key: 5,
						class: "muted"
					}, "No election is open.")),
					(e.value.arbiters || []).length ? (openBlock(), createElementBlock("details", {
						key: 6,
						class: "elect-arbs"
					}, [
						createBaseVNode("summary", null, "Serving arbiters (" + toDisplayString(e.value.arbiters.filter((a) => !a.recalled).length) + ") · call a removal vote", 1),
						createBaseVNode("ul", { class: "elect-polls" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(e.value.arbiters, (a) => {
							return openBlock(), createElementBlock("li", {
								key: a.id,
								class: "ep",
								"data-test": "arb-" + a.id.slice(0, 12)
							}, [
								createVNode(_sfc_main$65, { id: a.id }, null, 8, ["id"]),
								createBaseVNode("div", { class: "ep-who" }, [createBaseVNode("span", { class: "arb-name" }, toDisplayString(a.nick ? "@" + a.nick : unref(shortN)(a.id, 10, 6)), 1), createBaseVNode("span", { class: "muted" }, toDisplayString(a.recalled ? "removed at block " + unref(int)(a.recalled) : a.cold ? "joined at cold start, no vote" : a.elected ? "elected" : "genesis arbiter") + toDisplayString(a.poll ? " · a vote about it is open" : ""), 1)]),
								!a.recalled && !a.poll && !unref(sent)("/api/elect/recall", a.id) && me.value.deal_rep >= e.value.deals_needed ? (openBlock(), createElementBlock("button", {
									key: 0,
									type: "button",
									class: "btn btn-sm",
									"data-test": "recall",
									onClick: ($event) => act("/api/elect/recall", { target: a.id })
								}, "Call a removal vote", 8, ["onClick"])) : createCommentVNode("", true)
							], 8, ["data-test"]);
						}), 128))]),
						createBaseVNode("p", { class: "muted" }, "Whoever calls the vote is public; the ballots are secret like any other.")
					])) : createCommentVNode("", true)
				], 64))])]),
				_: 1
			});
		};
	}
}, [["__scopeId", "data-v-90793092"]]);
// src/net/Arbiters.vue
var _sfc_main$35 = {
	__name: "Arbiters",
	props: {
		s: {
			type: Object,
			required: true
		},
		m: {
			type: Object,
			default: null
		},
		params: {
			type: Object,
			default: () => ({})
		}
	},
	setup(__props) {
		const p = __props;
		const setup = computed(() => HEX64.test(p.params.setup || "") ? p.params.setup : null);
		const c = /* @__PURE__ */ ref(null);
		const err = /* @__PURE__ */ ref("");
		const q = /* @__PURE__ */ ref(p.params.setup || "");
		const qErr = /* @__PURE__ */ ref("");
		function load() {
			return fetchJSON("/escrow/arbiters" + (setup.value ? "?setup=" + setup.value : "")).then((j) => {
				c.value = j;
				err.value = "";
			}, (e) => {
				err.value = String(e.message || e);
			});
		}
		onMounted(load);
		watch(() => [p.s.height, setup.value], load);
		const arbs = computed(() => c.value && c.value.arbiters || []);
		const deal = computed(() => c.value && c.value.deal || null);
		const ready = computed(() => arbs.value.filter((a) => a.state === "active" && a.fee_bp !== null).length);
		const staked = computed(() => arbs.value.filter((a) => [
			"active",
			"expiring",
			"pending"
		].includes(a.state)).reduce((t, a) => t + (a.stake_zat || 0), 0));
		const bp = (v) => typeof v === "number" ? (v / 100).toFixed(2).replace(/\.00$/, "") + " %" : "—";
		const STATE = {
			active: ["chip chip-solid", "Active"],
			expiring: ["chip chip-open", "Stake expiring"],
			pending: ["chip chip-open", "Stake pending"],
			slashed: ["chip chip-muted", "Slashed"],
			"no stake": ["chip chip-muted", "No stake"]
		};
		const stateChip = (a) => STATE[a.state] || ["chip", a.state];
		const scale = computed(() => Math.max(4 * (c.value && c.value.min_lock || 20), ...arbs.value.map((a) => a.margin > 0 ? a.margin : 0)));
		const marginW = (a) => a.margin > 0 ? Math.min(100, a.margin / scale.value * 100) : 0;
		const tickL = computed(() => Math.min(100, (c.value && c.value.min_lock || 0) / scale.value * 100));
		const need = (a) => {
			if (!c.value || c.value.rho_bp === null) return null;
			const amount = deal.value && deal.value.amount_zat ? deal.value.amount_zat : 0;
			return Math.max(c.value.s_min_zat || 0, Math.ceil((a.open_zat + amount) * c.value.rho_bp / 1e4));
		};
		const named = computed(() => deal.value && deal.value.named);
		const isNamed = (a) => named.value && named.value.name === a.name;
		function check() {
			const v = q.value.trim().toLowerCase();
			if (v && !HEX64.test(v)) {
				qErr.value = "A setup hash is 64 hex characters.";
				return;
			}
			qErr.value = "";
			location.hash = v ? "#/arbiters?setup=" + v : "#/arbiters";
		}
		const PHASE = {
			sealing: "Sealing",
			opened: "Open",
			disputed: "Dispute open",
			assigned: "Arbiter assigned",
			released: "Pieces released",
			done: "Done"
		};
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", null, [createVNode(_sfc_main$59, {
				title: "Arbiters",
				sub: "Who can judge a sealed escrow deal. Choose one together with your counterparty, or leave it to the chain's lottery."
			}), err.value && !c.value ? (openBlock(), createBlock(_sfc_main$58, { key: 0 }, {
				default: withCtx(() => [createVNode(_sfc_main$57, {
					icon: "info",
					title: "This node has no arbiter catalog",
					text: err.value
				}, null, 8, ["text"])]),
				_: 1
			})) : !c.value ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("div", { class: "kpis k4" }, [(openBlock(), createElementBlock(Fragment, null, renderList(4, (i) => {
				return createBaseVNode("div", {
					key: i,
					class: "kpi"
				}, [createBaseVNode("span", { class: "sk sk-line sk-w50" }), createBaseVNode("span", { class: "sk sk-big" })]);
			}), 64))]), createVNode(_sfc_main$58, { title: " " }, {
				default: withCtx(() => [createVNode(_sfc_main$56, { lines: 5 })]),
				_: 1
			})], 64)) : (openBlock(), createElementBlock(Fragment, { key: 2 }, [
				createBaseVNode("div", { class: "kpis k4" }, [
					createVNode(_sfc_main$55, {
						label: "Ready",
						value: ready.value + " / " + arbs.value.length,
						sub: "registered, fee set, live stake"
					}, null, 8, ["value"]),
					createVNode(_sfc_main$55, {
						label: "Staked on Zcash",
						value: unref(zec)(staked.value, false),
						unit: "ZEC",
						sub: "locked until the stake can return"
					}, null, 8, ["value"]),
					createVNode(_sfc_main$55, {
						label: "Minimum stake",
						value: unref(zec)(c.value.s_min_zat, false),
						unit: "ZEC",
						sub: "and " + bp(c.value.rho_bp) + " of open cases"
					}, null, 8, ["value", "sub"]),
					createVNode(_sfc_main$55, {
						label: "Zcash tip",
						value: unref(int)(c.value.zc_tip),
						sub: "a stake needs ≥ " + c.value.min_lock + " blocks left"
					}, null, 8, ["value", "sub"])
				]),
				createBaseVNode("section", {
					class: "card choose",
					"aria-labelledby": "choose-h"
				}, [
					createBaseVNode("div", { class: "card-head" }, [createBaseVNode("h2", {
						id: "choose-h",
						class: "card-title"
					}, [createVNode(_sfc_main$68, { name: "scale" }), createTextVNode("How the arbiter is chosen")])]),
					createBaseVNode("div", { class: "choose-grid" }, [
						createBaseVNode("div", { class: "way" }, [createBaseVNode("div", { class: "way-ico" }, [createVNode(_sfc_main$68, { name: "dice" })]), createBaseVNode("div", { class: "way-body" }, [createBaseVNode("div", { class: "way-title" }, [createTextVNode("Chain lottery "), createBaseVNode("span", { class: "way-tag" }, "default")]), createBaseVNode("p", null, "Drawn at the block after the dispute from that block's hash, among arbiters whose fee fits your cap and whose stake covers the case. Nobody knows it in advance, nobody can pick it.")])]),
						createBaseVNode("div", {
							class: "way-or",
							"aria-hidden": "true"
						}, [createBaseVNode("span", null, "or")]),
						createBaseVNode("div", { class: "way" }, [createBaseVNode("div", { class: "way-ico" }, [createVNode(_sfc_main$68, { name: "handshake" })]), createBaseVNode("div", { class: "way-body" }, [createBaseVNode("div", { class: "way-title" }, "Chosen by both of you"), createBaseVNode("p", null, "Both seals name the same arbiter; it consents on chain at its fee, which is then fixed for this deal. No consent, or a stake that cannot back the case at the dispute: the lottery takes over.")])])
					]),
					createBaseVNode("ul", { class: "choose-facts" }, [
						createBaseVNode("li", null, [createVNode(_sfc_main$68, { name: "eye-off" }), createBaseVNode("span", null, [createBaseVNode("strong", null, "Sealed until a dispute."), createTextVNode(" Whoever is chosen, the arbiter's key piece stays sealed to the validators and reaches it only after it is assigned.")])]),
						createBaseVNode("li", null, [createVNode(_sfc_main$68, { name: "coin" }), createBaseVNode("span", null, [createBaseVNode("strong", null, "Same stake, same penalty."), createTextVNode(" A chosen arbiter passes the same stake, margin and capacity checks; two different rulings on one deal burn its stake.")])]),
						createBaseVNode("li", null, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, [createBaseVNode("strong", null, "Choose someone you both trust."), createTextVNode(" One biased ruling is not provable and not slashable. If you do not know an arbiter, the lottery is the safer choice.")])])
					])
				]),
				createVNode(Elections_default, { s: __props.s }, null, 8, ["s"]),
				createVNode(_sfc_main$58, {
					title: "Check a deal",
					aside: "by its setup hash"
				}, {
					default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [
						createBaseVNode("form", {
							class: "deal-q",
							onSubmit: withModifiers(check, ["prevent"])
						}, [withDirectives(createBaseVNode("input", {
							"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => q.value = $event),
							class: "mono",
							autocomplete: "off",
							spellcheck: "false",
							placeholder: "setup hash · 64 hex characters",
							"aria-label": "Setup hash"
						}, null, 512), [[vModelText, q.value]]), createBaseVNode("button", {
							type: "submit",
							class: "btn btn-sm"
						}, "Check")], 32),
						qErr.value ? (openBlock(), createElementBlock("p", {
							key: 0,
							class: "q-err",
							role: "alert"
						}, toDisplayString(qErr.value), 1)) : setup.value && !deal.value ? (openBlock(), createElementBlock("p", {
							key: 1,
							class: "q-err"
						}, "No escrow with this setup hash on this chain.")) : createCommentVNode("", true),
						deal.value ? (openBlock(), createElementBlock("div", {
							key: 2,
							class: "deal-sum"
						}, [
							createBaseVNode("div", { class: "ds-cell" }, [createBaseVNode("span", { class: "ds-l" }, "Price"), createBaseVNode("span", { class: "ds-v" }, toDisplayString(unref(zec)(deal.value.amount_zat)), 1)]),
							createBaseVNode("div", { class: "ds-cell" }, [createBaseVNode("span", { class: "ds-l" }, "Fee cap"), createBaseVNode("span", { class: "ds-v" }, toDisplayString(bp(deal.value.arb_fee_cap_bp)), 1)]),
							createBaseVNode("div", { class: "ds-cell" }, [createBaseVNode("span", { class: "ds-l" }, "Phase"), createBaseVNode("span", { class: "ds-v" }, toDisplayString(PHASE[deal.value.phase] || deal.value.phase), 1)]),
							createBaseVNode("div", { class: "ds-cell wide" }, [createBaseVNode("span", { class: "ds-l" }, "Arbiter"), deal.value.assigned ? (openBlock(), createElementBlock("span", {
								key: 0,
								class: "ds-v"
							}, [
								createTextVNode(toDisplayString(deal.value.assigned.nick ? "@" + deal.value.assigned.nick : deal.value.assigned.name) + " ", 1),
								createBaseVNode("span", { class: normalizeClass(deal.value.assigned.by === "parties" ? "chip chip-solid" : "chip") }, toDisplayString(deal.value.assigned.by === "parties" ? "chosen by the parties" : "drawn by lottery"), 3),
								createBaseVNode("span", { class: "muted" }, "at " + toDisplayString(bp(deal.value.fee_bp)) + " · block " + toDisplayString(unref(int)(deal.value.assigned.height)), 1)
							])) : named.value ? (openBlock(), createElementBlock("span", {
								key: 1,
								class: "ds-v"
							}, [
								createTextVNode(toDisplayString(named.value.nick ? "@" + named.value.nick : named.value.name) + " ", 1),
								createBaseVNode("span", { class: normalizeClass(named.value.consent ? "chip chip-solid" : "chip chip-open") }, toDisplayString(named.value.consent ? "consented at " + bp(named.value.consent.fee_bp) : "awaiting consent"), 3),
								createBaseVNode("span", { class: "muted" }, toDisplayString(named.value.consent ? "block " + unref(int)(named.value.consent.height) : "do not deposit before it consents"), 1)
							])) : (openBlock(), createElementBlock("span", {
								key: 2,
								class: "ds-v"
							}, [createTextVNode("Chain lottery "), createBaseVNode("span", { class: "chip chip-plain" }, "none named")]))])
						])) : createCommentVNode("", true)
					])]),
					_: 1
				}),
				createBaseVNode("div", { class: "section" }, [createBaseVNode("div", { class: "arb-head" }, [createBaseVNode("h2", { class: "sec-title" }, "Registry"), createBaseVNode("span", { class: "muted" }, toDisplayString(unref(plural)(arbs.value.length, "arbiter")) + " in genesis" + toDisplayString(deal.value ? " · checked against this deal" : ""), 1)]), arbs.value.length ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "arb-grid"
				}, [(openBlock(true), createElementBlock(Fragment, null, renderList(arbs.value, (a) => {
					return openBlock(), createElementBlock("article", {
						key: a.id,
						class: normalizeClass(["arb", {
							off: ["slashed", "no stake"].includes(a.state),
							named: isNamed(a),
							yes: a.can_take === true,
							no: a.can_take === false
						}])
					}, [
						createBaseVNode("header", { class: "arb-top" }, [
							createVNode(_sfc_main$65, { id: a.id }, null, 8, ["id"]),
							createBaseVNode("div", { class: "arb-who" }, [createBaseVNode("span", {
								class: "arb-name",
								title: a.name
							}, toDisplayString(a.nick ? "@" + a.nick : a.name), 9, ["title"]), createBaseVNode("span", { class: "arb-id mono" }, [createTextVNode(toDisplayString(unref(shortN)(a.id, 10, 6)) + " ", 1), createVNode(_sfc_main$54, {
								value: a.id,
								label: "Copy arbiter ID"
							}, null, 8, ["value"])])]),
							createVNode(_sfc_main$52, { c: stateChip(a) }, null, 8, ["c"])
						]),
						createBaseVNode("div", { class: "arb-fee" }, [createBaseVNode("span", { class: "arb-fee-v" }, toDisplayString(bp(a.fee_bp)), 1), createBaseVNode("span", { class: "arb-fee-l" }, toDisplayString(a.fee_bp === null ? "not registered" : "of the deal price"), 1)]),
						createBaseVNode("dl", { class: "arb-kv" }, [
							createBaseVNode("dt", null, "Stake"),
							createBaseVNode("dd", { class: "mono" }, [createTextVNode(toDisplayString(a.stake_zat === null ? "—" : unref(zec)(a.stake_zat)), 1), a.acks !== null ? (openBlock(), createElementBlock("span", {
								key: 0,
								class: "muted"
							}, " · " + toDisplayString(a.acks) + " seat checks", 1)) : createCommentVNode("", true)]),
							createBaseVNode("dt", null, "Cases"),
							createBaseVNode("dd", null, [createTextVNode(toDisplayString(a.open_cases) + " open · " + toDisplayString(a.cases) + " total", 1), a.open_zat ? (openBlock(), createElementBlock("span", {
								key: 0,
								class: "muted"
							}, " · " + toDisplayString(unref(zec)(a.open_zat)) + " at stake", 1)) : createCommentVNode("", true)]),
							need(a) !== null && a.stake_zat !== null ? (openBlock(), createElementBlock("dt", { key: 0 }, "Capacity")) : createCommentVNode("", true),
							need(a) !== null && a.stake_zat !== null ? (openBlock(), createElementBlock("dd", { key: 1 }, [createTextVNode("needs " + toDisplayString(unref(zec)(need(a))), 1), createBaseVNode("span", { class: "muted" }, toDisplayString(deal.value ? " with this deal" : " for a new case"), 1)])) : createCommentVNode("", true),
							a.slashed_at !== null ? (openBlock(), createElementBlock("dt", { key: 2 }, "Slashed")) : createCommentVNode("", true),
							a.slashed_at !== null ? (openBlock(), createElementBlock("dd", { key: 3 }, "at block " + toDisplayString(unref(int)(a.slashed_at)), 1)) : createCommentVNode("", true)
						]),
						a.refund_after !== null ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "arb-margin"
						}, [createBaseVNode("div", { class: "m-row" }, [createBaseVNode("span", null, "Stake locked until Zcash #" + toDisplayString(unref(int)(a.refund_after)), 1), createBaseVNode("span", { class: "mono" }, toDisplayString(a.margin > 0 ? unref(int)(a.margin) + " left" : "unlocked"), 1)]), (openBlock(), createElementBlock("svg", {
							class: "m-bar",
							viewBox: "0 0 100 10",
							preserveAspectRatio: "none",
							role: "img",
							"aria-label": (a.margin > 0 ? a.margin : 0) + " blocks left, minimum " + c.value.min_lock
						}, [
							createBaseVNode("rect", {
								class: "m-track",
								x: "0",
								y: "2",
								width: "100",
								height: "6",
								rx: "3"
							}),
							createBaseVNode("rect", {
								class: normalizeClass(a.margin < c.value.min_lock ? "m-fill low" : "m-fill"),
								x: "0",
								y: "2",
								width: String(marginW(a)),
								height: "6",
								rx: "3"
							}, null, 10, ["width"]),
							createBaseVNode("line", {
								class: "m-tick",
								x1: String(tickL.value),
								x2: String(tickL.value),
								y1: "0",
								y2: "10"
							}, null, 8, ["x1", "x2"])
						], 8, ["aria-label"]))])) : createCommentVNode("", true),
						deal.value || isNamed(a) ? (openBlock(), createElementBlock("footer", {
							key: 1,
							class: "arb-foot"
						}, [isNamed(a) ? (openBlock(), createElementBlock("span", {
							key: 0,
							class: "arb-tag"
						}, [createVNode(_sfc_main$68, { name: "handshake" }), createTextVNode("named by both parties" + toDisplayString(named.value.consent ? " · consented" : " · no consent yet"), 1)])) : createCommentVNode("", true), a.can_take === true ? (openBlock(), createElementBlock("span", {
							key: 1,
							class: "arb-ok"
						}, [createVNode(_sfc_main$68, { name: "check" }), createTextVNode("can take this deal")])) : a.can_take === false ? (openBlock(), createElementBlock("span", {
							key: 2,
							class: "arb-no"
						}, [createVNode(_sfc_main$68, { name: "x" }), createTextVNode("cannot take this deal")])) : createCommentVNode("", true)])) : createCommentVNode("", true)
					], 2);
				}), 128))])) : (openBlock(), createBlock(_sfc_main$58, { key: 1 }, {
					default: withCtx(() => [createVNode(_sfc_main$57, {
						icon: "user",
						title: "No arbiters in genesis",
						text: "This chain has no sealed-escrow arbiter registry."
					})]),
					_: 1
				}))]),
				createBaseVNode("div", { class: "section" }, [createBaseVNode("div", {
					class: "note",
					role: "note"
				}, [createVNode(_sfc_main$68, { name: "info" }), createBaseVNode("span", null, [
					createBaseVNode("strong", null, "To choose an arbiter"),
					createTextVNode(" both parties post their seals with the same "),
					createBaseVNode("code", null, "--arbiter"),
					createTextVNode("; the arbiter answers "),
					createBaseVNode("code", null, "zbond escrow arb-accept"),
					createTextVNode(". A deposit waits for that consent ("),
					createBaseVNode("code", null, "check-opened"),
					createTextVNode(" refuses before it). The node can lie about this page: "),
					createBaseVNode("code", null, "zbond escrow arbiters --setup …"),
					createTextVNode(" repeats it from your own replay.")
				])])])
			], 64))]);
		};
	}
};
// src/net/Blocks.vue
var PAGE = 25;
var _sfc_main$34 = {
	__name: "Blocks",
	props: {
		s: {
			type: Object,
			required: true
		},
		params: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const before = /^\d+$/.test(p.params.before || "") ? parseInt(p.params.before, 10) : null;
		const data = /* @__PURE__ */ ref(null);
		let lastTip = -1;
		let seq = 0;
		function load() {
			const my = ++seq;
			fetchJSON("/block-list?limit=25" + (before !== null ? "&before=" + before : "")).then((j) => {
				if (my !== seq) return;
				const rows = j.blocks || [];
				const top = rows.length ? rows[0].height : 0;
				const bottom = rows.length ? rows[rows.length - 1].height : 0;
				const newer = before === null || top >= j.height ? null : "#/blocks" + (top + PAGE + 1 > j.height ? "" : "?before=" + (top + PAGE + 1));
				const older = bottom > 1 ? "#/blocks?before=" + bottom : null;
				data.value = {
					rows,
					top,
					bottom,
					height: j.height,
					newer,
					older
				};
			}, (e) => {
				if (my === seq) data.value = { error: String(e.message || e) };
			});
		}
		watch(() => p.s.height, (h) => {
			if (lastTip < 0 || before === null && h !== lastTip) {
				lastTip = h;
				load();
			}
		}, { immediate: true });
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", null, [createVNode(_sfc_main$59, {
				title: "Blocks",
				sub: "Certified devnet blocks. Each is signed by at least ⌈2n/3⌉ validators with hybrid Ed25519 + ML-DSA-87 signatures."
			}), createBaseVNode("div", null, [!data.value ? (openBlock(), createBlock(_sfc_main$58, { key: 0 }, {
				default: withCtx(() => [createVNode(_sfc_main$56, { lines: 8 })]),
				_: 1
			})) : data.value.error ? (openBlock(), createBlock(_sfc_main$58, { key: 1 }, {
				default: withCtx(() => [createVNode(_sfc_main$57, {
					icon: "info",
					title: "Could not load blocks",
					text: data.value.error
				}, null, 8, ["text"])]),
				_: 1
			})) : (openBlock(), createBlock(_sfc_main$58, { key: 2 }, {
				default: withCtx(() => [createBaseVNode("div", null, [data.value.rows.length ? (openBlock(), createBlock(_sfc_main$48, {
					key: 0,
					rows: data.value.rows
				}, null, 8, ["rows"])) : (openBlock(), createBlock(_sfc_main$57, {
					key: 1,
					icon: "cube",
					title: "No blocks yet"
				})), createBaseVNode("div", { class: "pager" }, [createBaseVNode("span", null, toDisplayString(data.value.rows.length ? "Blocks " + unref(int)(data.value.bottom) + "–" + unref(int)(data.value.top) + " of " + unref(int)(data.value.height) : "No blocks"), 1), createBaseVNode("div", { class: "pager-btns" }, [createBaseVNode("a", {
					href: data.value.newer || "#/blocks",
					class: "btn",
					"aria-disabled": data.value.newer ? void 0 : "true",
					tabindex: data.value.newer ? void 0 : "-1"
				}, [createVNode(_sfc_main$64, { name: "left" }), createTextVNode("Newer")], 8, [
					"href",
					"aria-disabled",
					"tabindex"
				]), createBaseVNode("a", {
					href: data.value.older || "#/blocks",
					class: "btn",
					"aria-disabled": data.value.older ? void 0 : "true",
					tabindex: data.value.older ? void 0 : "-1"
				}, [createTextVNode("Older"), createVNode(_sfc_main$64, { name: "right" })], 8, [
					"href",
					"aria-disabled",
					"tabindex"
				])])])])]),
				_: 1
			}))])]);
		};
	}
};
// src/net/Block.vue
var _sfc_main$33 = {
	__name: "Block",
	props: {
		s: {
			type: Object,
			required: true
		},
		params: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const h = /^\d+$/.test(p.params.h || "") ? parseInt(p.params.h, 10) : NaN;
		const b = /* @__PURE__ */ ref(null);
		const err = /* @__PURE__ */ ref(null);
		let loaded = false, loading = false, seenTip = -1;
		function load() {
			if (loading || isNaN(h)) return;
			loading = true;
			fetchJSON("/block?h=" + h).then((x) => {
				loaded = true;
				loading = false;
				err.value = null;
				b.value = x;
			}, (e) => {
				loading = false;
				err.value = String(e.message || e);
			});
		}
		watch(() => p.s.height, (tip) => {
			if (isNaN(h) || seenTip === tip) return;
			seenTip = tip;
			if (!loaded || h >= tip - 1) load();
		}, { immediate: true });
		const prevH = computed(() => b.value.height > 1 ? b.value.height - 1 : null);
		const nextH = computed(() => b.value.height < b.value.tip ? b.value.height + 1 : null);
		const kinds = computed(() => {
			const k = {};
			(b.value.messages || []).forEach((x) => {
				k[x.type_name] = (k[x.type_name] || 0) + 1;
			});
			return Object.keys(k).sort().map((n) => n + (k[n] > 1 ? " ×" + k[n] : ""));
		});
		const msgs = computed(() => b.value.messages || []);
		const withheld = computed(() => msgs.value.some((x) => x.author_withheld));
		const cols = [
			{
				label: "#",
				cls: "num"
			},
			{ label: "Type" },
			{
				label: "Message ID",
				cls: "hide-sm"
			},
			{ label: "Author" },
			{
				label: "Proposal",
				cls: "hide-xs"
			},
			{
				label: "Bytes",
				cls: "num hide-sm"
			}
		];
		return (_ctx, _cache) => {
			return isNaN(unref(h)) ? (openBlock(), createElementBlock("div", { key: 0 }, [createVNode(_sfc_main$59, { title: "Block not found" }, {
				crumbs: withCtx(() => [createBaseVNode("a", { href: "#/blocks" }, "Blocks")]),
				_: 1
			}), createVNode(_sfc_main$58, null, {
				default: withCtx(() => [createVNode(_sfc_main$57, {
					icon: "cube",
					title: "Invalid block height"
				})]),
				_: 1
			})])) : err.value && !b.value ? (openBlock(), createElementBlock("div", { key: 1 }, [createVNode(_sfc_main$59, { title: "Block #" + unref(h) }, {
				crumbs: withCtx(() => [createBaseVNode("a", { href: "#/blocks" }, "Blocks")]),
				_: 1
			}, 8, ["title"]), createVNode(_sfc_main$58, null, {
				default: withCtx(() => [createVNode(_sfc_main$57, {
					icon: "cube",
					title: "Block not found",
					text: err.value
				}, null, 8, ["text"])]),
				_: 1
			})])) : !b.value ? (openBlock(), createElementBlock("div", { key: 2 }, [createBaseVNode("div", null, [createVNode(_sfc_main$59, { title: "Block #" + unref(h) }, null, 8, ["title"]), createVNode(_sfc_main$58, null, {
				default: withCtx(() => [createVNode(_sfc_main$56, { lines: 8 })]),
				_: 1
			})])])) : (openBlock(), createElementBlock("div", { key: 3 }, [createVNode(_sfc_main$59, { title: "Block #" + unref(int)(b.value.height) }, {
				crumbs: withCtx(() => [
					createBaseVNode("a", { href: "#/blocks" }, "Blocks"),
					createBaseVNode("span", { class: "sep-dot" }, "/"),
					createBaseVNode("span", { class: "mono" }, "#" + toDisplayString(b.value.height), 1)
				]),
				sub: withCtx(() => [createVNode(_sfc_main$53, {
					hex: b.value.block_hash,
					label: "block hash",
					a: 12,
					b: 6,
					dim: ""
				}, null, 8, ["hex"])]),
				extra: withCtx(() => [createBaseVNode("div", { class: "pager-btns" }, [createBaseVNode("a", {
					href: prevH.value ? "#/block/" + prevH.value : "#/blocks",
					class: "btn",
					"aria-disabled": prevH.value ? void 0 : "true",
					tabindex: prevH.value ? void 0 : "-1"
				}, [createVNode(_sfc_main$64, { name: "left" }), createTextVNode("Previous")], 8, [
					"href",
					"aria-disabled",
					"tabindex"
				]), createBaseVNode("a", {
					href: nextH.value ? "#/block/" + nextH.value : "#/blocks",
					class: "btn",
					"aria-disabled": nextH.value ? void 0 : "true",
					tabindex: nextH.value ? void 0 : "-1"
				}, [createTextVNode("Next"), createVNode(_sfc_main$64, { name: "right" })], 8, [
					"href",
					"aria-disabled",
					"tabindex"
				])])]),
				_: 1
			}, 8, ["title"]), createBaseVNode("div", { class: "grid grid-side" }, [createBaseVNode("div", { class: "stack" }, [createVNode(_sfc_main$58, {
				title: "Messages",
				aside: unref(plural)(msgs.value.length, "message"),
				foot: withheld.value ? "Ballot messages are listed without their author here: participation is public on the chain only until the tally, and the choice is always secret." : ""
			}, {
				default: withCtx(() => [msgs.value.length ? (openBlock(), createBlock(_sfc_main$49, {
					key: 0,
					cols,
					caption: "Messages"
				}, {
					default: withCtx(() => [(openBlock(true), createElementBlock(Fragment, null, renderList(msgs.value, (x) => {
						return openBlock(), createElementBlock("tr", { key: x.index }, [
							createBaseVNode("td", { class: "num" }, [createBaseVNode("span", { class: "mono dim" }, toDisplayString(x.index), 1)]),
							createBaseVNode("td", null, [createBaseVNode("span", { class: "cell" }, [createBaseVNode("span", null, toDisplayString(x.type_name), 1), x.type_hex ? (openBlock(), createElementBlock("span", {
								key: 0,
								class: "mono dim"
							}, toDisplayString(x.type_hex), 1)) : createCommentVNode("", true)])]),
							createBaseVNode("td", { class: "hide-sm" }, [x.msg_id ? (openBlock(), createBlock(_sfc_main$53, {
								key: 0,
								hex: x.msg_id,
								label: "message ID",
								a: 8,
								b: 4,
								dim: ""
							}, null, 8, ["hex"])) : (openBlock(), createElementBlock("span", {
								key: 1,
								class: "dim"
							}, "—"))]),
							createBaseVNode("td", null, [x.author ? (openBlock(), createBlock(_sfc_main$45, {
								key: 0,
								id: x.author
							}, null, 8, ["id"])) : (openBlock(), createElementBlock("span", {
								key: 1,
								class: "dim"
							}, toDisplayString(x.author_withheld ? "Not shown · ballot" : "—"), 1))]),
							createBaseVNode("td", { class: "hide-xs" }, [x.proposal ? (openBlock(), createElementBlock("a", {
								key: 0,
								href: "#/proposal/" + x.proposal,
								class: "id-link mono"
							}, toDisplayString(unref(shortN)(x.proposal, 8, 0)), 9, ["href"])) : (openBlock(), createElementBlock("span", {
								key: 1,
								class: "dim"
							}, "—"))]),
							createBaseVNode("td", { class: "num hide-sm" }, [createBaseVNode("span", { class: "mono dim" }, toDisplayString(unref(int)(x.bytes)), 1)])
						]);
					}), 128))]),
					_: 1
				})) : (openBlock(), createBlock(_sfc_main$57, {
					key: 1,
					icon: "cube",
					title: "Empty block",
					text: "No messages were included at this height."
				}))]),
				_: 1
			}, 8, ["aside", "foot"])]), createBaseVNode("div", { class: "stack" }, [createVNode(_sfc_main$58, { title: "Summary" }, {
				default: withCtx(() => [createBaseVNode("div", { class: "card-body flush" }, [createBaseVNode("dl", { class: "kv" }, [
					createBaseVNode("dt", null, "Height"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(int)(b.value.height)), 1)]),
					createBaseVNode("dt", null, "Block hash"),
					createBaseVNode("dd", null, [createVNode(_sfc_main$53, {
						hex: b.value.block_hash,
						label: "block hash",
						a: 12,
						b: 8
					}, null, 8, ["hex"])]),
					createBaseVNode("dt", null, "Parent"),
					createBaseVNode("dd", null, [prevH.value ? (openBlock(), createBlock(_sfc_main$53, {
						key: 0,
						hex: b.value.prev,
						label: "parent hash",
						a: 12,
						b: 8,
						href: "#/block/" + prevH.value
					}, null, 8, ["hex", "href"])) : (openBlock(), createBlock(_sfc_main$53, {
						key: 1,
						hex: b.value.prev,
						label: "parent (chain ID)",
						a: 12,
						b: 8
					}, null, 8, ["hex"]))]),
					createBaseVNode("dt", null, "State root"),
					createBaseVNode("dd", null, [createVNode(_sfc_main$53, {
						hex: b.value.state_root,
						label: "state root",
						a: 12,
						b: 8
					}, null, 8, ["hex"])]),
					createBaseVNode("dt", null, "Messages root"),
					createBaseVNode("dd", null, [createVNode(_sfc_main$53, {
						hex: b.value.msgs_root,
						label: "messages root",
						a: 12,
						b: 8,
						dim: ""
					}, null, 8, ["hex"])]),
					createBaseVNode("dt", null, "Zcash tip"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(unref(int)(b.value.zc_tip)), 1)]),
					createBaseVNode("dt", null, "Zcash in / spent"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "mono" }, toDisplayString(b.value.zc_in) + " / " + toDisplayString(b.value.zc_spent), 1)]),
					createBaseVNode("dt", null, "Certificate"),
					createBaseVNode("dd", null, [createBaseVNode("span", { class: "cell" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(b.value.cert_seats || [], (x) => {
						return openBlock(), createElementBlock("span", {
							key: x,
							class: "badge"
						}, "Seat #" + toDisplayString(x), 1);
					}), 128))])]),
					createBaseVNode("dt", null, "Message types"),
					createBaseVNode("dd", null, [kinds.value.length ? (openBlock(), createElementBlock("span", {
						key: 0,
						class: "cell"
					}, [(openBlock(true), createElementBlock(Fragment, null, renderList(kinds.value, (k) => {
						return openBlock(), createElementBlock("span", {
							key: k,
							class: "badge"
						}, toDisplayString(k), 1);
					}), 128))])) : (openBlock(), createElementBlock("span", {
						key: 1,
						class: "dim"
					}, "none"))])
				])])]),
				_: 1
			})])])]));
		};
	}
};
// src/views/NetView.vue
var _sfc_main$32 = {
	__name: "NetView",
	setup(__props) {
		const VIEWS = {
			overview: _sfc_main$46,
			proposals: _sfc_main$44,
			proposal: _sfc_main$42,
			members: Members_default,
			member: _sfc_main$38,
			treasury: _sfc_main$37,
			arbiters: _sfc_main$35,
			blocks: _sfc_main$34,
			block: _sfc_main$33
		};
		const TITLES = {
			overview: "Overview",
			proposals: "Proposals",
			proposal: "Proposal",
			members: "Members",
			member: "Member",
			treasury: "Treasury",
			arbiters: "Arbiters",
			blocks: "Blocks",
			block: "Block"
		};
		const TABS = [
			["overview", "Overview"],
			["proposals", "Proposals"],
			["members", "Members"],
			["treasury", "Treasury"],
			["arbiters", "Arbiters"],
			["blocks", "Blocks"]
		];
		const comp = computed(() => VIEWS[st.route.name]);
		const props = computed(() => {
			const n = st.route.name;
			const p = { s: S.value };
			if (!["blocks", "block"].includes(n)) p.m = M.value;
			if ([
				"proposals",
				"proposal",
				"member",
				"arbiters",
				"blocks",
				"block"
			].includes(n)) p.params = st.route.params;
			return p;
		});
		const section = /* @__PURE__ */ ref(null);
		watch(() => st.route.name, () => {
			if (section.value) section.value.scrollTop = 0;
		});
		watch(() => st.route.key, () => {
			document.title = TITLES[st.route.name] + " · ZBOND";
			setActive(true);
		}, { immediate: true });
		onMounted(() => setActive(true));
		onBeforeUnmount(() => setActive(false));
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				id: "view-net",
				ref_key: "section",
				ref: section,
				class: "view view-page net",
				"aria-label": "Network"
			}, [createBaseVNode("nav", {
				class: "net-tabs",
				"aria-label": "Network sections"
			}, [(openBlock(), createElementBlock(Fragment, null, renderList(TABS, (t) => {
				return createBaseVNode("button", {
					key: t[0],
					type: "button",
					class: "net-tab",
					"data-view": t[0],
					"aria-current": unref(navView) === t[0] ? "page" : void 0,
					onClick: ($event) => unref(go)(t[0])
				}, toDisplayString(t[1]), 9, [
					"data-view",
					"aria-current",
					"onClick"
				]);
			}), 64))]), createBaseVNode("div", { class: "net-page" }, [createBaseVNode("div", {
				class: "net-prov",
				role: "note"
			}, [createVNode(_sfc_main$68, { name: "info" }), createBaseVNode("span", null, [
				createTextVNode("Data from node "),
				createBaseVNode("span", {
					id: "net-prov-node",
					class: "mono"
				}, toDisplayString(unref(nodeAddr) || "none"), 1),
				createTextVNode(", "),
				createBaseVNode("strong", null, "unverified"),
				createTextVNode("; verify with "),
				createBaseVNode("code", null, "zbond-verify"),
				createTextVNode(". The node can lie: ZBOND only forwards read-only requests and shows its answers as text.")
			])]), createBaseVNode("div", { id: "net-view" }, [!unref(nodeUrl) ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createVNode(_sfc_main$59, {
				title: "Network",
				sub: "Governance devnet, read through a local node."
			}), createVNode(_sfc_main$58, null, {
				default: withCtx(() => [createBaseVNode("div", { class: "card-body" }, [createVNode(_sfc_main$57, {
					icon: "cube",
					title: "No node configured",
					text: "ZBOND was started without --node, so there is nothing to show here. Chats work without a node."
				}), createBaseVNode("div", { class: "cmd" }, [createBaseVNode("code", null, "zbondd --home ~/.zbond --relay ~/.zbond-relay --node http://127.0.0.1:7650")])])]),
				_: 1
			})], 64)) : unref(S) ? (openBlock(), createBlock(resolveDynamicComponent(comp.value), mergeProps({ key: unref(st).route.key }, props.value), null, 16)) : unref(net).err ? (openBlock(), createElementBlock(Fragment, { key: 2 }, [createVNode(_sfc_main$59, { title: TITLES[unref(st).route.name] || "Network" }, null, 8, ["title"]), createVNode(_sfc_main$58, null, {
				default: withCtx(() => [createVNode(_sfc_main$57, {
					icon: "info",
					title: "The node does not answer",
					text: unref(net).err + ". Retrying."
				}, null, 8, ["text"])]),
				_: 1
			})], 64)) : (openBlock(), createElementBlock(Fragment, { key: 3 }, [
				createBaseVNode("div", { class: "page-head" }, [createBaseVNode("div", null, [createBaseVNode("span", { class: "sk sk-big sk-w30" }), createBaseVNode("span", { class: "sk sk-line sk-w50" })])]),
				createBaseVNode("div", { class: "kpis" }, [(openBlock(), createElementBlock(Fragment, null, renderList(6, (i) => {
					return createBaseVNode("div", {
						key: i,
						class: "kpi"
					}, [createBaseVNode("span", { class: "sk sk-line sk-w50" }), createBaseVNode("span", { class: "sk sk-big" })]);
				}), 64))]),
				createBaseVNode("div", { class: "grid grid-2" }, [createVNode(_sfc_main$58, { title: " " }, {
					default: withCtx(() => [createVNode(_sfc_main$56, { lines: 6 })]),
					_: 1
				}), createVNode(_sfc_main$58, { title: " " }, {
					default: withCtx(() => [createVNode(_sfc_main$56, { lines: 6 })]),
					_: 1
				})]),
				createBaseVNode("p", {
					class: "sr-only",
					role: "status"
				}, "Loading")
			], 64))])])], 512);
		};
	}
};
// src/components/DealList.vue
var _sfc_main$31 = {
	__name: "DealList",
	setup(__props) {
		const YOU = {
			buyer: "you buy",
			seller: "you sell",
			arbiter: "you judge"
		};
		function preview(m, d) {
			if (!m) return "";
			const who = m.mine ? "You: " : (d.link && d.link.arbiter ? peerLabel(d) : personName(d.peer_nick, d.peer)) + ": ";
			if (m.kind === 4) return who + "transcript anchor";
			if (m.kind === 5) return who + "presented deal history";
			if (m.kind === 6) {
				let l = m.answered ? "answered the dispute" : escLabel(m);
				if (d.link && d.link.arbiter && !m.mine && l === "opened a dispute") l = "sent their side of the dispute";
				if (d.link && d.link.arbiter && m.mine && l === "asked for the payout") l = "sent the ruling to be co-signed";
				if (d.link && d.link.arbiter && m.mine && l === "arbiter’s ruling") l = "decided the dispute";
				return l === "payout sent" ? "Payout sent" : who + (l || "safe payment in progress");
			}
			if (m.kind === 1 && m.typed) {
				if (m.typed.type === "terms") return who + "offered " + m.typed.amount + " ZEC";
				if (m.typed.type === "accept") return who + "agreed to the price";
				return who + "invalid terms message";
			}
			return who + (m.hidden ? "⚠ " : "") + m.safe_text.replace(/\s+/g, " ");
		}
		function sub(d) {
			if (d.escrow_done) return {
				text: "Done · " + outcomeDone(d.escrow_done),
				attn: false
			};
			if (d.peer_anchor) return {
				text: "The other side wants to seal the chat history — review",
				attn: true
			};
			if (d.terms && d.terms.current && !d.terms.me_accepted) return {
				text: "New terms wait for your acceptance",
				attn: true
			};
			if (!d.session) return {
				text: d.role === "buyer" ? "No session yet — open it" : "Waiting for the buyer to open the session",
				attn: false
			};
			const p = st.previews[d.deal];
			if (!p || !p.last) return {
				text: "Chat open · no messages yet",
				attn: false
			};
			return {
				text: preview(p.last, d),
				attn: !!p.last.hidden
			};
		}
		function marks(d) {
			const t = d.terms || {};
			if (d.escrow_done) return [
				"done",
				"done",
				"done",
				"done"
			];
			return [
				true,
				!!(t.current || t.conflict),
				!!t.both,
				!!d.anchor_k
			].map((on, i) => i === 1 && t.conflict ? "alert" : on ? "done" : "");
		}
		const arb = (d) => !!(d.link && d.link.arbiter);
		const shown = computed(() => {
			const list = st.deals.filter((d) => !hiddenLink(d)), out = [], seen = /* @__PURE__ */ new Set();
			for (const d of list) {
				if (seen.has(d.deal)) continue;
				if (!arb(d)) {
					out.push({
						d,
						head: false
					});
					continue;
				}
				list.filter((x) => arb(x) && x.link.main === d.link.main).sort((a, b) => (a.link.side === "buyer" ? -1 : 1) - (b.link.side === "buyer" ? -1 : 1)).forEach((x, i) => {
					seen.add(x.deal);
					out.push({
						d: x,
						head: i === 0
					});
				});
			}
			return out;
		});
		function unread(d) {
			return unreadOf(d);
		}
		return (_ctx, _cache) => {
			const _component_Btn = resolveComponent("Btn");
			return openBlock(), createElementBlock("ul", {
				id: "deals",
				class: "deal-list",
				"aria-label": "Deal list"
			}, [!unref(st).dealsLoaded ? (openBlock(), createElementBlock(Fragment, { key: 0 }, renderList(4, (i) => {
				return createBaseVNode("li", {
					key: i,
					class: "skeleton sk-row"
				});
			}), 64)) : unref(st).dealsError ? (openBlock(), createElementBlock("li", {
				key: 1,
				class: "list-empty",
				role: "alert"
			}, [
				createVNode(_sfc_main$68, { name: "warn" }),
				createBaseVNode("p", null, "Could not load your deals."),
				createBaseVNode("span", { class: "hint" }, toDisplayString(unref(st).dealsError), 1),
				createVNode(_component_Btn, {
					cls: "btn btn-sm",
					label: "Retry",
					onClick: unref(refresh)
				}, null, 8, ["onClick"])
			])) : !shown.value.length ? (openBlock(), createElementBlock("li", {
				key: 2,
				class: "list-empty"
			}, [createVNode(_sfc_main$68, { name: "deals" }), createBaseVNode("p", null, "No deals yet.")])) : (openBlock(true), createElementBlock(Fragment, { key: 3 }, renderList(shown.value, ({ d, head }) => {
				return openBlock(), createElementBlock(Fragment, { key: d.deal }, [head ? (openBlock(), createElementBlock("li", {
					key: 0,
					class: "case-head"
				}, [
					createVNode(_sfc_main$68, { name: "scale" }),
					createBaseVNode("span", null, toDisplayString(unref(caseTitle)(d)), 1),
					createBaseVNode("span", { class: "case-you" }, "you judge")
				])) : createCommentVNode("", true), createBaseVNode("li", { class: normalizeClass({ "case-chat": arb(d) }) }, [createBaseVNode("button", {
					type: "button",
					class: normalizeClass({
						deal: true,
						sel: d.deal === unref(st).current
					}),
					"aria-current": d.deal === unref(st).current ? "true" : void 0,
					onClick: ($event) => unref(select)(d.deal)
				}, [
					createVNode(_sfc_main$67, { text: arb(d) ? d.peer_nick || d.link.side : unref(caseTitle)(d) }, null, 8, ["text"]),
					createBaseVNode("span", { class: "deal-main" }, [
						createBaseVNode("span", { class: "deal-top" }, [createBaseVNode("span", { class: "deal-title" }, toDisplayString(arb(d) ? "Chat with the " + d.link.side : unref(caseTitle)(d)), 1), unref(st).previews[d.deal] && unref(st).previews[d.deal].last ? (openBlock(), createElementBlock("span", {
							key: 0,
							class: "deal-time"
						}, toDisplayString(unref(fmtWhen)(unref(st).previews[d.deal].last.time)), 1)) : createCommentVNode("", true)]),
						createBaseVNode("span", { class: normalizeClass({
							"deal-sub": true,
							attn: sub(d).attn
						}) }, toDisplayString(sub(d).text), 3),
						createBaseVNode("span", { class: "deal-meta" }, [
							createBaseVNode("span", null, toDisplayString(unref(personName)(d.peer_nick, d.peer)), 1),
							!(d.link && d.link.arbiter) ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("span", { class: "sep" }), createBaseVNode("span", { class: "role" }, toDisplayString(YOU[unref(roleOf)(d)] || unref(roleOf)(d)), 1)], 64)) : createCommentVNode("", true),
							!d.link ? (openBlock(), createElementBlock("span", {
								key: 1,
								class: "mini-steps",
								title: "Created · terms proposed · accepted by both · anchored"
							}, [(openBlock(true), createElementBlock(Fragment, null, renderList(marks(d), (c, i) => {
								return openBlock(), createElementBlock("i", {
									key: i,
									class: normalizeClass(c || void 0)
								}, null, 2);
							}), 128))])) : createCommentVNode("", true)
						])
					]),
					createBaseVNode("span", { class: "deal-side" }, [unread(d) > 0 ? (openBlock(), createElementBlock("span", {
						key: 0,
						class: "unread",
						"aria-label": unread(d) + " new"
					}, toDisplayString(unread(d)), 9, ["aria-label"])) : createCommentVNode("", true)])
				], 10, ["aria-current", "onClick"])], 2)], 64);
			}), 128))]);
		};
	}
};
// src/components/Badge.vue
var _sfc_main$30 = {
	__name: "Badge",
	props: {
		text: {
			type: String,
			default: ""
		},
		cls: {
			type: String,
			default: ""
		},
		icon: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("span", { class: normalizeClass(__props.cls ? "badge " + __props.cls : "badge") }, [__props.icon ? (openBlock(), createBlock(_sfc_main$68, {
				key: 0,
				name: __props.icon
			}, null, 8, ["name"])) : createCommentVNode("", true), createTextVNode(toDisplayString(__props.text), 1)], 2);
		};
	}
};
// src/components/DisclosureMenu.vue
var _sfc_main$29 = {
	__name: "DisclosureMenu",
	props: {
		deal: {
			type: String,
			required: true
		},
		session: {
			type: Boolean,
			default: false
		}
	},
	setup(__props) {
		const p = __props;
		const det = /* @__PURE__ */ ref(null);
		const juror = /* @__PURE__ */ ref("");
		const ask = /* @__PURE__ */ ref("");
		async function disclose() {
			if (await request("/api/disclose", {
				deal: p.deal,
				juror: juror.value.trim()
			})) det.value.open = false;
		}
		async function doIt() {
			const what = ask.value;
			try {
				await api("POST", "/api/chat/" + what, { deal: p.deal });
				st.msgs = null;
				if (what === "delete") st.current = null;
				notice(what === "delete" ? "Chat deleted from this device" : "Chat cleared on this device");
				ask.value = "";
				det.value.open = false;
				refresh();
			} catch (e) {
				notice(e.message, true);
			}
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("details", {
				ref_key: "det",
				ref: det,
				class: "menu",
				onToggle: _cache[4] || (_cache[4] = (e) => {
					if (!e.target.open) ask.value = "";
				})
			}, [createBaseVNode("summary", {
				class: "icon-btn",
				"aria-label": "Chat menu",
				title: "Chat menu",
				"data-test": "chat-menu"
			}, [createVNode(_sfc_main$68, { name: "dots" })]), createBaseVNode("div", { class: "menu-pop" }, [!ask.value ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("button", {
				type: "button",
				class: "menu-item",
				"data-test": "chat-clear",
				onClick: _cache[0] || (_cache[0] = ($event) => ask.value = "clear")
			}, [createVNode(_sfc_main$68, { name: "x" }), createBaseVNode("span", null, "Clear messages on this device")]), createBaseVNode("button", {
				type: "button",
				class: "menu-item danger",
				"data-test": "chat-delete",
				onClick: _cache[1] || (_cache[1] = ($event) => ask.value = "delete")
			}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, "Delete chat from this device")])], 64)) : (openBlock(), createElementBlock("div", {
				key: 1,
				class: "menu-ask",
				role: "alert"
			}, [
				createBaseVNode("strong", null, toDisplayString(ask.value === "clear" ? "Clear all messages here?" : "Delete this chat here?"), 1),
				createBaseVNode("p", { class: "sub" }, toDisplayString(ask.value === "clear" ? "Your messages and theirs go from this device. The price and the safe stay, so the deal goes on. The other person keeps their copy." : "The chat, its messages and its keys go from this device. You can’t read it again. The other person keeps their copy. A deal whose safe holds money can’t be deleted."), 1),
				createBaseVNode("div", { class: "row" }, [createVNode(_sfc_main$61, {
					cls: "btn btn-sm btn-danger",
					label: ask.value === "clear" ? "Yes, clear" : "Yes, delete",
					"data-test": "chat-confirm",
					onClick: doIt
				}, null, 8, ["label"]), createVNode(_sfc_main$61, {
					cls: "btn btn-sm",
					label: "Cancel",
					onClick: _cache[2] || (_cache[2] = ($event) => ask.value = "")
				})])
			])), __props.session && !ask.value ? (openBlock(), createElementBlock(Fragment, { key: 2 }, [
				createBaseVNode("hr"),
				createBaseVNode("h3", null, [createVNode(_sfc_main$68, { name: "scale" }), createTextVNode("Show this chat to the arbiter")]),
				createBaseVNode("p", { class: "sub" }, "Only after a dispute is opened and this arbiter is on its panel. You see exactly what is shown before you approve."),
				createBaseVNode("label", {
					class: "visually-hidden",
					for: "juror-" + __props.deal.slice(0, 8)
				}, "Arbiter ID", 8, ["for"]),
				withDirectives(createBaseVNode("input", {
					id: "juror-" + __props.deal.slice(0, 8),
					"onUpdate:modelValue": _cache[3] || (_cache[3] = ($event) => juror.value = $event),
					class: "mono",
					placeholder: "arbiter ID (64 hex)",
					autocomplete: "off",
					spellcheck: "false"
				}, null, 8, ["id"]), [[vModelText, juror.value]]),
				createVNode(_sfc_main$61, {
					cls: "btn btn-sm",
					label: "Show to the arbiter",
					icon: "shield",
					onClick: disclose
				})
			], 64)) : createCommentVNode("", true)])], 544);
		};
	}
};
// src/components/DealHead.vue
var _sfc_main$28 = {
	__name: "DealHead",
	setup(__props) {
		const cpTitle = (d) => "Counterparty ID " + d.peer + (d.peer_nick ? " · directory profile @" + d.peer_nick + " (signature verified by ZBOND)" : " · no directory profile");
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("header", {
				id: "deal-head",
				class: "deal-head"
			}, [createBaseVNode("button", {
				type: "button",
				class: "icon-btn back",
				"aria-label": "Back to deals",
				onClick: _cache[0] || (_cache[0] = ($event) => unref(st).viewChat = false)
			}, [createVNode(_sfc_main$68, { name: "back" })]), !unref(curDeal) ? (openBlock(), createElementBlock("div", {
				key: 0,
				class: "head-main"
			}, [createBaseVNode("div", { class: "head-meta" }, toDisplayString(!unref(st).dealsLoaded ? "Loading…" : unref(st).deals.length ? "Select a deal" : "No deals yet"), 1)])) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [
				createVNode(_sfc_main$67, { text: unref(caseTitle)(unref(curDeal)) }, null, 8, ["text"]),
				createBaseVNode("div", { class: "head-main" }, [createBaseVNode("div", { class: "head-title" }, [createBaseVNode("h2", null, toDisplayString(unref(chatTitle)(unref(curDeal))), 1), createVNode(_sfc_main$30, {
					text: unref(roleOf)(unref(curDeal)) === "buyer" ? "You buy" : unref(roleOf)(unref(curDeal)) === "seller" ? "You sell" : "Arbiter",
					cls: "badge-quiet role"
				}, null, 8, ["text"])]), createBaseVNode("div", { class: "head-meta" }, [
					createBaseVNode("span", {
						class: "cp",
						title: cpTitle(unref(curDeal))
					}, [
						createVNode(_sfc_main$67, { text: unref(curDeal).peer_nick || unref(curDeal).peer }, null, 8, ["text"]),
						createBaseVNode("span", { class: "cp-name" }, toDisplayString(unref(personName)(unref(curDeal).peer_nick, unref(curDeal).peer)), 1),
						unref(curDeal).peer_nick ? (openBlock(), createBlock(_sfc_main$68, {
							key: 0,
							name: "badge"
						})) : createCommentVNode("", true)
					], 8, ["title"]),
					createBaseVNode("span", { class: "sep" }),
					unref(curDeal).session ? (openBlock(), createElementBlock("span", {
						key: 0,
						title: "DC-1 session: ML-KEM-1024 + X25519, messages signed with Ed25519 + ML-DSA-87"
					}, "private chat")) : (openBlock(), createElementBlock("span", { key: 1 }, "No session")),
					createBaseVNode("span", { class: "sep peer-id" }),
					createBaseVNode("span", {
						class: "mono peer-id",
						title: unref(curDeal).link && unref(curDeal).link.main ? "deal " + unref(curDeal).link.main + " (this chat " + unref(curDeal).deal + ")" : "deal " + unref(curDeal).deal
					}, "deal " + toDisplayString(unref(short)(unref(curDeal).link && unref(curDeal).link.main ? unref(curDeal).link.main : unref(curDeal).deal)), 9, ["title"])
				])]),
				unref(curDeal).session && !unref(curDeal).link ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "head-actions"
				}, [(!unref(st).esc || unref(st).esc.phase === "NONE" || unref(st).esc.error) && !(unref(curDeal).terms && unref(curDeal).terms.both) ? (openBlock(), createBlock(_sfc_main$61, {
					key: 0,
					cls: "btn btn-sm",
					label: "Change price",
					icon: "file",
					title: "Propose new terms — approve in the secure window",
					onClick: _cache[1] || (_cache[1] = ($event) => unref(openTermsDialog)())
				})) : createCommentVNode("", true), unref(curDeal).peer_anchor ? (openBlock(), createBlock(_sfc_main$61, {
					key: 1,
					cls: "btn btn-sm btn-attn",
					label: "Co-sign the chat seal",
					icon: "anchor",
					title: "The other person sealed this chat as proof. Review and co-sign it in the " + (unref(false) ? "secure window" : "ZBOND window"),
					onClick: _cache[2] || (_cache[2] = ($event) => unref(request)("/api/anchor", { deal: unref(curDeal).deal }))
				}, null, 8, ["title"])) : createCommentVNode("", true)])) : createCommentVNode("", true),
				(openBlock(), createBlock(_sfc_main$29, {
					key: unref(curDeal).deal,
					deal: unref(curDeal).deal,
					session: !!unref(curDeal).session && !unref(curDeal).link
				}, null, 8, ["deal", "session"]))
			], 64))]);
		};
	}
};
// src/components/SafeText.vue
var _sfc_main$27 = {
	__name: "SafeText",
	props: {
		text: {
			type: String,
			default: ""
		},
		hidden: Boolean,
		tag: {
			type: String,
			default: "pre"
		},
		cls: {
			type: String,
			default: ""
		}
	},
	setup(__props) {
		const p = __props;
		const segs = computed(() => p.hidden ? chipSegments(p.text) : null);
		const chipTitle = (t) => "Hidden character " + t.slice(1, -1) + " (invisible or text-direction control)";
		return (_ctx, _cache) => {
			return openBlock(), createBlock(resolveDynamicComponent(__props.tag), { class: normalizeClass(__props.cls || void 0) }, {
				default: withCtx(() => [segs.value ? (openBlock(true), createElementBlock(Fragment, { key: 0 }, renderList(segs.value, (s, i) => {
					return openBlock(), createElementBlock(Fragment, { key: i }, [s.chip ? (openBlock(), createElementBlock("span", {
						key: 0,
						class: "hidden-mark",
						title: chipTitle(s.text)
					}, toDisplayString(s.text), 9, ["title"])) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [createTextVNode(toDisplayString(s.text), 1)], 64))], 64);
				}), 128)) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [createTextVNode(toDisplayString(__props.text), 1)], 64))]),
				_: 1
			}, 8, ["class"]);
		};
	}
};
// src/components/TermsMessage.vue
var _sfc_main$26 = {
	__name: "TermsMessage",
	props: {
		m: {
			type: Object,
			required: true
		},
		peer: {
			type: String,
			default: "They"
		}
	},
	setup(__props) {
		const p = __props;
		const t = computed(() => p.m.typed || { type: "invalid" });
		const who = computed(() => p.m.mine ? "You" : p.peer);
		const terms = computed(() => {
			const d = curDeal.value;
			return st.dstate && d && st.dstate.deal === d.deal ? st.dstate.terms : null;
		});
		const both = computed(() => !!(terms.value && terms.value.accepted && terms.value.accepted.buyer && terms.value.accepted.seller));
		const mineDone = computed(() => !!(terms.value && terms.value.me_accepted));
		const canAccept = computed(() => t.value.current && terms.value && terms.value.current && !mineDone.value);
		function accept() {
			request("/api/accept", {
				deal: curDeal.value.deal,
				terms_hash: terms.value.current.hash
			});
		}
		return (_ctx, _cache) => {
			return t.value.type === "accept" ? (openBlock(), createElementBlock("li", {
				key: 0,
				class: normalizeClass({
					sysmsg: true,
					void: !t.value.counts
				}),
				title: t.value.counts ? "Counts for the current terms" : "References older terms: no longer counts"
			}, [
				createVNode(_sfc_main$68, { name: t.value.counts ? "check" : "history" }, null, 8, ["name"]),
				createBaseVNode("span", { title: t.value.fp }, toDisplayString(who.value) + " accepted the price", 9, ["title"]),
				createBaseVNode("span", { class: "t" }, toDisplayString(unref(fmtTime)(__props.m.time)), 1)
			], 10, ["title"])) : t.value.type !== "terms" ? (openBlock(), createElementBlock("li", {
				key: 1,
				class: "sysmsg flag"
			}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(who.value) + " sent an invalid terms message" + toDisplayString(t.value.orphan ? " (revision without a predecessor)" : "") + " — not counted", 1)])) : !t.value.current ? (openBlock(), createElementBlock("li", {
				key: 2,
				class: "sysmsg void",
				title: "A newer offer replaced this one"
			}, [
				createVNode(_sfc_main$68, { name: "history" }),
				createBaseVNode("span", null, toDisplayString(who.value === "You" ? "Your" : who.value + "’s") + " earlier offer · " + toDisplayString(t.value.amount) + " ZEC · replaced", 1),
				createBaseVNode("span", { class: "t" }, toDisplayString(unref(fmtTime)(__props.m.time)), 1)
			])) : (openBlock(), createElementBlock("li", {
				key: 3,
				class: normalizeClass("tcard " + (__props.m.mine ? "mine" : "peer"))
			}, [
				createBaseVNode("div", { class: "tcard-cap" }, [createVNode(_sfc_main$68, { name: "coin" }), createBaseVNode("span", null, toDisplayString(__props.m.mine ? "Your price offer" : "Price offer"), 1)]),
				createBaseVNode("div", { class: "amt tnum" }, [createTextVNode(toDisplayString(t.value.amount), 1), createBaseVNode("span", null, "ZEC")]),
				t.value.description ? (openBlock(), createBlock(_sfc_main$27, {
					key: 0,
					cls: "desc",
					text: t.value.description,
					hidden: t.value.hidden
				}, null, 8, ["text", "hidden"])) : createCommentVNode("", true),
				createBaseVNode("div", { class: "tcard-sub" }, [createVNode(_sfc_main$68, { name: "calendar" }), createBaseVNode("span", null, "deliver by " + toDisplayString(unref(fmtDate)(t.value.deadline)), 1)]),
				canAccept.value ? (openBlock(), createElementBlock("button", {
					key: 1,
					id: "accept-price",
					type: "button",
					class: "btn btn-sm btn-primary tcard-go",
					onClick: accept
				}, "Accept " + toDisplayString(t.value.amount) + " ZEC", 1)) : createCommentVNode("", true),
				createBaseVNode("div", { class: "tcard-foot" }, [
					both.value ? (openBlock(), createElementBlock("span", {
						key: 0,
						class: "ok"
					}, [createVNode(_sfc_main$68, { name: "check" }), createTextVNode("Both agreed")])) : mineDone.value ? (openBlock(), createElementBlock("span", { key: 1 }, "Waiting for " + toDisplayString(__props.m.mine ? __props.peer : "them") + " to accept", 1)) : !canAccept.value ? (openBlock(), createElementBlock("span", { key: 2 }, "Not agreed yet")) : createCommentVNode("", true),
					createBaseVNode("span", { class: "grow" }),
					createBaseVNode("span", { class: "tcard-time" }, toDisplayString(unref(fmtTime)(__props.m.time)), 1)
				])
			], 2));
		};
	}
};
// src/components/HistoryCard.vue
var _sfc_main$25 = {
	__name: "HistoryCard",
	props: {
		m: {
			type: Object,
			required: true
		},
		c: {
			type: Object,
			default: null
		},
		d: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		const p = __props;
		const good = computed(() => p.c && !p.c.error && p.c.items.every((i) => i.ok));
		const who = computed(() => p.m.mine ? "You presented" : (p.d.peer_nick ? "@" + p.d.peer_nick : "Counterparty") + " presented");
		const verdict = computed(() => {
			const c = p.c;
			return "Verified: " + c.deals + " deal" + (c.deals === 1 ? "" : "s") + " with " + c.counterparties + " distinct counterpart" + (c.counterparties === 1 ? "y" : "ies") + " since " + fmtDate(c.since);
		});
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("li", { class: normalizeClass({
				rep: true,
				bad: !good.value,
				mine: __props.m.mine
			}) }, [
				createBaseVNode("div", { class: "rep-head" }, [createVNode(_sfc_main$68, { name: "badge" }), createBaseVNode("div", null, [createBaseVNode("h4", null, "Verifiable deal history"), createBaseVNode("div", { class: "sub" }, toDisplayString(who.value) + " · " + toDisplayString(unref(fmtTime)(__props.m.time)), 1)])]),
				createBaseVNode("div", { class: "rep-verdict" }, [!__props.c ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("span", { class: "seal no" }, [createVNode(_sfc_main$68, { name: "hourglass" })]), createBaseVNode("div", null, [createBaseVNode("div", { class: "v" }, "Verifying…")])], 64)) : __props.c.error ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("span", { class: "seal no" }, [createVNode(_sfc_main$68, { name: "x" })]), createBaseVNode("div", null, [createBaseVNode("div", { class: "v" }, toDisplayString(__props.c.have < __props.c.n ? "Incomplete: " + __props.c.have + " of " + __props.c.n + " parts received" : "Not verified"), 1), createBaseVNode("div", { class: "sub" }, toDisplayString(__props.c.error), 1)])], 64)) : (openBlock(), createElementBlock(Fragment, { key: 2 }, [createBaseVNode("span", { class: normalizeClass({
					seal: true,
					no: !(__props.c.deals > 0)
				}) }, [createVNode(_sfc_main$68, { name: __props.c.deals > 0 ? "check" : "x" }, null, 8, ["name"])], 2), createBaseVNode("div", null, [createBaseVNode("div", { class: "v" }, toDisplayString(verdict.value), 1), createBaseVNode("div", { class: "sub" }, "Every deal counted here is signed by both sides; your app checked the signatures.")])], 64))]),
				__props.c && __props.c.items.length ? (openBlock(), createElementBlock("ul", {
					key: 0,
					class: "rep-items"
				}, [(openBlock(true), createElementBlock(Fragment, null, renderList(__props.c.items, (it, i) => {
					return openBlock(), createElementBlock("li", {
						key: i,
						class: normalizeClass({
							"rep-item": true,
							fail: !it.ok
						})
					}, [
						createVNode(_sfc_main$68, { name: it.ok ? "check" : "x" }, null, 8, ["name"]),
						createBaseVNode("span", {
							class: "what",
							title: "deal " + it.deal + "\ncounterparty " + it.counterparty
						}, [createBaseVNode("span", null, "Deal " + toDisplayString(unref(short)(it.deal)) + " with " + toDisplayString(unref(personName)(it.counterparty_nick, it.counterparty)), 1), !it.ok ? (openBlock(), createElementBlock("span", {
							key: 0,
							class: "why"
						}, toDisplayString(it.reason) + " (" + toDisplayString(it.code) + ")", 1)) : createCommentVNode("", true)], 8, ["title"]),
						createBaseVNode("span", { class: "k" }, "anchor #" + toDisplayString(it.k) + " · " + toDisplayString(it.n0 + it.n1) + " msgs", 1)
					], 2);
				}), 128))])) : createCommentVNode("", true),
				createBaseVNode("div", { class: "rep-foot" }, "Proof made from deals both sides signed. It is not the forum’s reputation score. It shows which deals and with whom, never what was written. The start date is what this person says.")
			], 2);
		};
	}
};
// src/components/DealProgress.vue
var _sfc_main$24 = {
	__name: "DealProgress",
	props: {
		hint: {
			type: String,
			default: ""
		},
		act: {
			type: Object,
			default: null
		}
	},
	emits: ["sheet"],
	setup(__props, { emit: __emit }) {
		const p = __props;
		const emit = __emit;
		const open = /* @__PURE__ */ ref(false);
		const FINAL = [
			"RELEASED",
			"REFUNDED",
			"COMPENSATED"
		];
		const d = computed(() => curDeal.value);
		const e = computed(() => st.esc && d.value && (st.esc.deal === d.value.deal || d.value.link && st.esc.deal === d.value.link.main) ? st.esc : null);
		const ds = computed(() => st.dstate && d.value && st.dstate.deal === d.value.deal ? st.dstate : null);
		const price = computed(() => e.value && e.value.setup && e.value.setup.amount || ds.value && ds.value.terms && ds.value.terms.current && ds.value.terms.current.amount || "");
		const appeal = computed(() => e.value && e.value.sealed && e.value.forum && e.value.forum.appeal || null);
		const steps = computed(() => {
			const x = d.value;
			if (!x || x.link) return [];
			const E = e.value || {};
			const ph = E.phase || "NONE";
			const fin = FINAL.includes(ph) || !!x.escrow_done;
			const buyer = x.role === "buyer";
			const who = personName(x.peer_nick, x.peer);
			const disputes = (E.disputes || []).length > 0 || !!x.dispute;
			const funded = !!E.funded || ["FUNDED", "SIGNING"].includes(ph) || fin;
			const safe = funded || ph !== "NONE" && ph !== "SETUP" && ph !== "FAILED";
			const s = [
				{
					key: "started",
					title: "Deal started",
					text: buyer ? "You asked " + who + " to sell" + (x.title ? " “" + x.title + "”" : "") : who + " wants to buy" + (x.title ? " “" + x.title + "”" : ""),
					done: true
				},
				{
					key: "price",
					title: x.terms && x.terms.both || safe ? "Price agreed" : "Agree on the price",
					text: price.value ? price.value + " ZEC, accepted by both of you" : "Both of you accept the same price in the chat",
					done: !!(x.terms && x.terms.both) || safe
				},
				{
					key: "safe",
					title: safe ? "Safe set up" : "Set up the safe",
					text: "Money in it moves only when 2 of 3 agree",
					done: safe
				},
				{
					key: "paid",
					title: funded ? buyer ? "You paid into the safe" : "The buyer paid into the safe" : buyer ? "You pay into the safe" : "The buyer pays into the safe",
					text: funded ? price.value ? price.value + " ZEC is locked in the safe" : "The money is locked in the safe" : E.paid_tx ? "Payment sent, waiting for the Zcash network to confirm it" : "Nothing is in the safe yet: 0 ZEC",
					done: funded
				}
			];
			if (!disputes) {
				const sent = itemSent.value || fin;
				s.push({
					key: "sent",
					title: buyer ? sent ? "The seller sent the item" : "The seller sends the item" : sent ? "You sent the item" : "You send the item",
					text: buyer ? "Got it? Then pay the seller" : "Tell the buyer in the chat when it is on its way",
					done: sent
				});
			} else {
				s.push({
					key: "dispute",
					title: "Dispute opened",
					text: "The money stays in the safe; an arbiter decides",
					done: true
				});
				s.push({
					key: "ruled",
					title: E.ruling || fin ? "Arbiter decided" : "The arbiter decides",
					text: E.ruling ? outcomeText(E.ruling.outcome || E.ruling) : "The arbiter reads the chat you both show and decides",
					done: !!E.ruling || fin
				});
			}
			s.push({
				key: "done",
				title: fin ? "Deal completed" : "Deal completes",
				text: E.result && E.result.outcome ? outcomeDone(E.result.outcome) : ph === "RELEASED" ? "The money went to the seller" : ph === "REFUNDED" ? "The money went back to the buyer" : "The money leaves the safe",
				done: fin
			});
			if (ph === "FAILED") {
				const c = s.find((y) => !y.done);
				if (c) c.alert = true;
			}
			return s;
		});
		const cur = computed(() => steps.value.findIndex((x) => !x.done));
		const onPrice = computed(() => cur.value >= 0 && steps.value[cur.value].key === "price");
		const curHint = computed(() => {
			if (!onPrice.value) return p.hint;
			const x = d.value, t = x.terms || {};
			const who = personName(x.peer_nick, x.peer);
			if (t.me_accepted) return "Waiting for " + who + " to accept your price in the chat below.";
			if (t.current) return "Accept the price in the chat below, or offer another one.";
			return "Offer a price in the chat below.";
		});
		const act = computed(() => onPrice.value ? null : p.act);
		const shown = computed(() => open.value ? steps.value : steps.value.filter((_, i) => i === cur.value || cur.value < 0 && i === steps.value.length - 1));
		watch(() => d.value && d.value.deal, () => {
			open.value = false;
		});
		function primary() {
			const a = act.value;
			if (!a) return;
			if (a.sheet) {
				emit("sheet");
				return;
			}
			request("/api/escrow/" + a.path, Object.assign({ deal: st.esc.deal }, a.extra || {}));
		}
		function startDispute() {
			disputing.value = true;
			emit("sheet");
		}
		const canDispute = computed(() => !!(e.value && e.value.can && e.value.can.dispute && !(e.value.disputes || []).length));
		return (_ctx, _cache) => {
			return steps.value.length ? (openBlock(), createElementBlock("section", {
				key: 0,
				id: "deal-progress",
				class: normalizeClass(["dp", { open: open.value }]),
				"aria-label": "Deal progress"
			}, [createBaseVNode("button", {
				type: "button",
				class: "dp-head",
				"aria-expanded": String(open.value),
				onClick: _cache[0] || (_cache[0] = ($event) => open.value = !open.value)
			}, [
				createBaseVNode("span", { class: "dp-count" }, toDisplayString(cur.value < 0 ? "Done" : "Step " + (cur.value + 1) + " of " + steps.value.length), 1),
				createBaseVNode("span", { class: "dp-head-t" }, toDisplayString(d.value.title || "Deal") + toDisplayString(price.value ? " · " + price.value + " ZEC" : ""), 1),
				createVNode(_sfc_main$68, { name: open.value ? "chevron-up" : "chevron-down" }, null, 8, ["name"])
			], 8, ["aria-expanded"]), createBaseVNode("ol", { class: "dp-steps" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(shown.value, (x, i) => {
				return openBlock(), createElementBlock("li", {
					key: x.key,
					class: normalizeClass({
						done: x.done,
						now: steps.value.indexOf(x) === cur.value,
						alert: x.alert
					})
				}, [createBaseVNode("span", {
					class: "dp-mark",
					"aria-hidden": "true"
				}, [x.done ? (openBlock(), createBlock(_sfc_main$68, {
					key: 0,
					name: "check"
				})) : (openBlock(), createElementBlock("span", {
					key: 1,
					class: "dp-dot"
				}))]), createBaseVNode("div", { class: "dp-body" }, [
					createBaseVNode("strong", { class: "dp-t" }, toDisplayString(x.title), 1),
					createBaseVNode("span", { class: "dp-x" }, toDisplayString(steps.value.indexOf(x) === cur.value && curHint.value ? curHint.value : x.text), 1),
					steps.value.indexOf(x) === cur.value || cur.value < 0 && i === shown.value.length - 1 ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "dp-acts"
					}, [
						act.value ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							id: "dp-act",
							cls: "btn btn-primary",
							label: act.value.label,
							icon: act.value.icon || "",
							onClick: primary
						}, null, 8, ["label", "icon"])) : createCommentVNode("", true),
						canDispute.value ? (openBlock(), createBlock(_sfc_main$61, {
							key: 1,
							id: "dp-dispute",
							cls: "btn btn-sm",
							label: "Something wrong? Open a dispute",
							icon: "warn",
							onClick: startDispute
						})) : createCommentVNode("", true),
						appeal.value && (appeal.value.can_appeal || appeal.value.appeal) ? (openBlock(), createBlock(_sfc_main$61, {
							key: 2,
							id: "dp-appeal",
							cls: "btn btn-sm",
							label: appeal.value.appeal ? "Appeal: see the vote" : "Disagree with the ruling? Appeal",
							icon: "scale",
							onClick: _cache[1] || (_cache[1] = ($event) => emit("sheet"))
						}, null, 8, ["label"])) : createCommentVNode("", true),
						unref(escrowOn) && e.value ? (openBlock(), createBlock(_sfc_main$61, {
							key: 3,
							id: "deal-safe-open",
							cls: "btn btn-sm btn-ghost",
							label: "All safe options",
							icon: "shield",
							onClick: _cache[2] || (_cache[2] = ($event) => emit("sheet"))
						})) : createCommentVNode("", true)
					])) : createCommentVNode("", true)
				])], 2);
			}), 128))])], 2)) : createCommentVNode("", true);
		};
	}
};
// src/components/Fingerprint.vue
var _sfc_main$23 = {
	__name: "Fingerprint",
	props: {
		fp: {
			type: String,
			default: ""
		},
		cls: {
			type: String,
			default: "fpw-line"
		}
	},
	setup(__props) {
		const p = __props;
		const words = computed(() => (p.fp || "").split(" ").filter(Boolean));
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", { class: normalizeClass(__props.cls) }, [(openBlock(true), createElementBlock(Fragment, null, renderList(words.value, (w, i) => {
				return openBlock(), createElementBlock("span", {
					key: i,
					class: "fpw"
				}, toDisplayString(w), 1);
			}), 128))], 2);
		};
	}
};
// src/components/Alert.vue
var _sfc_main$22 = {
	__name: "Alert",
	props: { msg: {
		type: String,
		default: ""
	} },
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("p", {
				class: "alert",
				role: "alert",
				hidden: !__props.msg
			}, [__props.msg ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(__props.msg), 1)], 64)) : createCommentVNode("", true)], 8, ["hidden"]);
		};
	}
};
// src/components/EscrowPanel.vue
var _sfc_main$21 = {
	__name: "EscrowPanel",
	setup(__props) {
		const e = computed(() => st.esc && st.esc.deal === escDeal.value ? st.esc : null);
		const w = computed(() => st.wallet);
		const can = computed(() => maskCan(e.value && e.value.can, escDeal.value));
		const waitingChain = computed(() => !!e.value && sentDone(escDeal.value));
		const arbiter = /* @__PURE__ */ ref("");
		const knownPeople = computed(() => knownNicks(st.deals, curDeal.value, st.prof && st.prof.profile ? st.prof.profile.nick : null));
		const arbErr = /* @__PURE__ */ ref("");
		const reason = /* @__PURE__ */ ref("");
		watch(() => st.esc && st.esc.deal, () => {
			disputing.value = false;
		});
		const setDisputing = (v) => {
			disputing.value = v;
			if (v) nextTick(() => {
				const t = document.getElementById("esc-reason"), b = document.getElementById("esc-dispute-send");
				if (t) t.focus({ preventScroll: true });
				if (b) b.scrollIntoView({
					block: "nearest",
					behavior: "smooth"
				});
			});
		};
		const PHASES = [
			"SETUP",
			"FUNDING",
			"FUNDED",
			"SIGNING",
			"RELEASED",
			"REFUNDED",
			"COMPENSATED"
		];
		const FINAL = [
			"RELEASED",
			"REFUNDED",
			"COMPENSATED"
		];
		const collateral = /* @__PURE__ */ ref("");
		const damage = /* @__PURE__ */ ref("");
		const damageErr = /* @__PURE__ */ ref("");
		function zat(txt) {
			const m = /^(\d{1,8})(?:\.(\d{1,8}))?$/.exec(String(txt).trim());
			if (!m) return null;
			return Number(m[1]) * 1e8 + Number((m[2] || "").padEnd(8, "0"));
		}
		const sealed = computed(() => isSealed(e.value, st.info));
		const F = computed(() => e.value && e.value.sealed && e.value.forum || null);
		const AP = computed(() => {
			const a = F.value && F.value.appeal;
			if (!a) return null;
			return {
				...a,
				can_appeal: a.can_appeal && !sent("/api/escrow/appeal", escDeal.value),
				cover: a.cover && {
					...a.cover,
					can_set: a.cover.can_set && !sent("/api/escrow/cover", escDeal.value)
				}
			};
		});
		/** The drawn arbiter's name: the party's own (hidden) link chat to it carries the directory name. */
		const arbName = computed(() => {
			const a = F.value && F.value.arbiter;
			if (!a) return "";
			const d = st.deals.find((x) => x.peer === a && x.peer_nick);
			return d ? "@" + d.peer_nick : "";
		});
		const steps = computed(() => e.value ? sealSteps(e.value, arbName.value) : []);
		const sealErr = computed(() => {
			if (!can.value.seal) return "";
			const x = [...e.value && e.value.events || []].reverse().find((t) => /EscrowSeal: /.test(t));
			const m = x && /EscrowSeal: (.+)$/.exec(x);
			return m ? "The forum chain did not take your last seal (" + m[1] + "). Seal again." : "";
		});
		const depositLocked = computed(() => !!(F.value && e.value.seat === 1 && e.value.agreed && !e.value.funded && !F.value.deposit_allowed && !e.value.disputes.length));
		const offReason = computed(() => st.info && st.info.escrow && st.info.escrow.reason || "not in this build");
		const cover = /* @__PURE__ */ ref({
			staked: false,
			best_zat: 0,
			best: "0"
		});
		async function loadCover() {
			try {
				cover.value = await api("GET", "/api/escrow/cover");
			} catch (x) {}
		}
		loadCover();
		const STAKE = computed(() => sealed.value && cover.value.staked ? cover.value.best : "0");
		/** zat of a "1.5" ZEC string (display only) */
		function zatOf(v) {
			const n = Number(String(v || "").replace(/[^0-9.]/g, ""));
			return Math.round(n * 1e8);
		}
		const curTerms = computed(() => st.dstate && st.dstate.terms && st.dstate.terms.current || null);
		const termsZat = computed(() => curTerms.value ? zatOf(curTerms.value.amount) : 0);
		const isMain = computed(() => !!(st.info && st.info.escrow && st.info.escrow.network === "main"));
		const dealCapZat = computed(() => st.info && st.info.escrow && st.info.escrow.deal_cap_zat || 0);
		const capLeft = computed(() => dealCapZat.value ? Math.max(0, dealCapZat.value - termsZat.value) / 1e8 : 0);
		const covered = (amt) => sealed.value && cover.value.staked && cover.value.best_zat >= amt;
		function create() {
			const a = arbiter.value.trim().replace(/^@/, "").toLowerCase();
			if (!a && !sealed.value) {
				arbErr.value = "Type the name of the arbiter you both agreed on.";
				return;
			}
			const who = sealed.value ? {} : HEX64.test(a) ? { arbiter: a } : { arbiter_nick: a };
			let c = 0;
			if (collateral.value.trim() !== "") {
				c = zat(collateral.value);
				if (c === null) {
					arbErr.value = "Collateral: an amount in ZEC, like 0.5 (up to 8 decimals).";
					return;
				}
			}
			if (isMain.value && dealCapZat.value && termsZat.value + c > dealCapZat.value) {
				arbErr.value = "On the Zcash mainnet a deal holds at most " + dealCapZat.value / 1e8 + " ZEC together with the seller’s guarantee: the price is " + (curTerms.value ? curTerms.value.amount : "?") + " ZEC, so the guarantee can be at most " + capLeft.value + " ZEC.";
				return;
			}
			arbErr.value = "";
			request("/api/escrow/create", {
				deal: escDeal.value,
				...who,
				collateral_zat: c,
				pay: true
			});
		}
		async function sent$1() {
			try {
				await api("POST", "/api/send", {
					deal: escDeal.value,
					text: "I’ve sent the item. It is on its way."
				});
				notice("Told the buyer the item is on its way");
			} catch (x) {
				notice(x.message, true);
			}
		}
		const act = (path, extra) => request("/api/escrow/" + path, Object.assign({ deal: escDeal.value }, extra || {}));
		const side = /* @__PURE__ */ ref("");
		async function sendSide() {
			if (await openDispute(escDeal.value, side.value)) side.value = "";
		}
		async function dispute() {
			const r = await openDispute(escDeal.value, reason.value);
			if (r) {
				reason.value = "";
				disputing.value = false;
				if (r === "sent") act("disclose");
			}
		}
		const tr = /* @__PURE__ */ ref(null);
		let trTimer = null;
		async function loadTr() {
			if (!e.value || e.value.seat !== 3 || !e.value.disputes.length) {
				tr.value = null;
				return;
			}
			try {
				tr.value = await api("GET", "/api/escrow/transcript?deal=" + e.value.deal);
			} catch (x) {
				tr.value = null;
			}
		}
		watch(() => e.value && e.value.seat === 3 && e.value.disputes.length ? e.value.deal : "", (d) => {
			clearInterval(trTimer);
			trTimer = null;
			tr.value = null;
			if (d) {
				loadTr();
				trTimer = setInterval(loadTr, 5e3);
			}
		}, { immediate: true });
		onUnmounted(() => clearInterval(trTimer));
		function compensate() {
			const d = zat(damage.value);
			if (!d) {
				damageErr.value = "Compensation: an amount in ZEC above 0.";
				return;
			}
			if (d > e.value.setup.collateral_zat) {
				damageErr.value = "At most the collateral (" + e.value.setup.collateral + " ZEC).";
				return;
			}
			damageErr.value = "";
			act("outcome", { outcome: "compensate:" + d });
		}
		const notes = computed(() => e.value && e.value.chain && e.value.chain.notes || []);
		const next = computed(() => {
			const t = escNext(e.value, itemSent.value, !!(curDeal.value && curDeal.value.terms && curDeal.value.terms.both), disputing.value, st.info);
			return t && t.replace(" in the Safe payment card", " below");
		});
		/** The arbiter has not joined (maybe declined: that is silent). No money can be in this safe yet, so the buyer may
		*  simply start the same purchase again as a new deal and pick someone else there. */
		const noArbiter = computed(() => !!e.value && !sealed.value && e.value.seat === 1 && e.value.phase === "SETUP" && e.value.dkg && !e.value.dkg.joined.includes("arbiter") && !!e.value.invite && !!curDeal.value && !!curDeal.value.peer);
		const restarted = /* @__PURE__ */ ref({});
		async function startAgain() {
			const d = curDeal.value, i = e.value.invite;
			if (restarted.value[d.deal]) return;
			restarted.value[d.deal] = true;
			const t = st.dstate && st.dstate.deal === d.deal && st.dstate.terms && st.dstate.terms.current;
			const days = t && t.deadline ? Math.min(365, Math.max(1, Math.round((t.deadline - Date.now() / 1e3) / 86400))) : void 0;
			if (await request("/api/start", {
				peer: d.peer,
				title: d.title || "Deal",
				amount: String(i.amount).replace(/[^0-9.]/g, ""),
				days
			})) notice("A new deal with the same seller, item and price waits for your approval. Choose another arbiter there.");
			else restarted.value[d.deal] = false;
		}
		/** The payout waiting for my signature, in my own words (I am the one who gets the money, or not). */
		function forMe(o, seat) {
			if (seat === 1 && o === "refund") return "you get your money back";
			if (seat === 1 && /^compensate:/.test(o || "")) return "you get your money back, plus compensation";
			if (seat === 2 && o === "release") return "the money goes to you";
			return outcomeText(o);
		}
		const reqLine = computed(() => {
			const r = e.value && e.value.request;
			if (!r) return "";
			if (r.from === "arbiter") return "The arbiter decided: " + forMe(r.outcome, e.value.seat) + ".";
			if (r.from === "buyer" && r.outcome === "release") return e.value.seat === 2 ? "The buyer confirmed they got the item: the money goes to you." : "The buyer confirmed they got the item.";
			if (r.from === "seller" && r.outcome === "refund") return e.value.seat === 1 ? "The seller agreed to give your money back." : "The seller agreed to refund the buyer.";
			return "The " + r.from + " asks to " + outcomeText(r.outcome) + ".";
		});
		const signLabel = computed(() => {
			const r = e.value && e.value.request;
			if (!r) return "Sign";
			const s = e.value.seat;
			if (s === 1 && r.outcome !== "release") return "Get my money back";
			if (s === 2 && r.outcome === "release") return "Receive the money";
			return "Sign: " + outcomeText(r.outcome);
		});
		const outcome = computed(() => e.value && e.value.result && e.value.result.outcome || curDeal.value && curDeal.value.escrow_done || null);
		const onWay = computed(() => !!(e.value && e.value.result && e.value.result.chain && e.value.result.chain.mined === false));
		const done = computed(() => !!e.value && (FINAL.includes(e.value.phase) || !!outcome.value));
		const step = computed(() => {
			const x = e.value;
			if (!x) return 0;
			if (FINAL.includes(x.phase) || outcome.value) return 5;
			if (x.phase === "FUNDED" || x.phase === "SIGNING") return 4;
			if (x.agreed) return 3;
			return x.phase === "NONE" ? can.value.create ? 2 : 1 : 2;
		});
		const STEPS = computed(() => [
			"Price",
			"Safe",
			"Pay",
			e.value && e.value.disputes && e.value.disputes.length ? "Dispute" : "Deliver",
			outcome.value && outcome.value !== "release" ? "Closed" : "Done"
		]);
		const box = /* @__PURE__ */ ref(null);
		const debug = /[?&]debug\b/.test(location.search) || /[?&]debug\b/.test(location.hash) || !!globalThis.__zbondWalk;
		watch(step, (n, o) => {
			if (!box.value || n === o) return;
			for (let el = box.value.parentElement; el; el = el.parentElement) if (el.scrollHeight > el.clientHeight && /(auto|scroll)/.test(getComputedStyle(el).overflowY)) {
				el.scrollTo({
					top: 0,
					behavior: "smooth"
				});
				break;
			}
		});
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				id: "escrow",
				ref_key: "box",
				ref: box,
				class: "card"
			}, [createBaseVNode("div", { class: "card-head" }, [
				createVNode(_sfc_main$68, { name: "escrow" }),
				createBaseVNode("h3", null, "Safe payment"),
				e.value && e.value.phase === "FAILED" ? (openBlock(), createBlock(_sfc_main$30, {
					key: 0,
					id: "esc-phase",
					text: e.value.phase,
					cls: FINAL.includes(e.value.phase) ? "badge-solid" : e.value.phase === "FAILED" ? "badge-alert" : "badge-quiet"
				}, null, 8, ["text", "cls"])) : createCommentVNode("", true)
			]), createBaseVNode("div", { class: "card-body esc" }, [!unref(escrowOn) ? (openBlock(), createElementBlock("div", {
				key: 0,
				class: "empty-inline"
			}, [createBaseVNode("span", { id: "esc-off" }, "Escrow: " + toDisplayString(offReason.value), 1)])) : e.value && e.value.error ? (openBlock(), createBlock(_sfc_main$22, {
				key: 1,
				msg: e.value.error
			}, null, 8, ["msg"])) : !e.value ? (openBlock(), createElementBlock("div", {
				key: 2,
				class: "skeleton sk-card"
			})) : (openBlock(), createElementBlock(Fragment, { key: 3 }, [
				createBaseVNode("ol", {
					class: "esc-progress",
					"aria-label": "Deal steps"
				}, [(openBlock(true), createElementBlock(Fragment, null, renderList(STEPS.value, (x, i) => {
					return openBlock(), createElementBlock("li", {
						key: x,
						class: normalizeClass({
							on: i + 1 === step.value,
							past: i + 1 < step.value
						})
					}, toDisplayString(i + 1) + " " + toDisplayString(x), 3);
				}), 128))]),
				done.value ? (openBlock(), createElementBlock("div", {
					key: 0,
					id: "esc-done",
					class: normalizeClass(["esc-done", { back: outcome.value !== "release" }])
				}, [createVNode(_sfc_main$68, { name: outcome.value === "release" ? "check" : "shield" }, null, 8, ["name"]), createBaseVNode("div", null, [createBaseVNode("strong", null, toDisplayString(outcome.value === "release" ? e.value.seat === 2 ? "Paid to you" : "Deal complete" : outcome.value === "refund" ? e.value.seat === 1 ? "Refunded to you" : "Refunded to the buyer" : "Deal closed by the arbiter") + toDisplayString(onWay.value ? " · sent, confirming" : ""), 1), createBaseVNode("p", null, [
					createTextVNode(toDisplayString(outcome.value === "release" ? e.value.seat === 2 ? "The money is yours: it was sent from the safe to your wallet." : "The money was sent from the safe to the seller." : outcome.value === "refund" ? e.value.seat === 1 ? "Your money came back from the safe to your wallet." : e.value.seat === 2 ? "The money went back to the buyer, so this deal pays you nothing. If you already sent the item, ask the buyer in the chat to send it back." : "The money went back to the buyer." : "The buyer got the payment back plus compensation; the rest of the guarantee went to the seller.") + " ", 1),
					e.value.result && e.value.result.chain && e.value.result.chain.value ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createTextVNode(toDisplayString(outcome.value === "release" ? e.value.seat === 2 ? "You got" : "The seller got" : outcome.value === "refund" ? e.value.seat === 1 ? "You got back" : "The buyer got back" : "Paid out:") + " " + toDisplayString(e.value.result.chain.value) + " ZEC (the price minus a tiny network fee).", 1)], 64)) : createCommentVNode("", true),
					e.value.seat !== 3 && outcome.value === "release" === (e.value.seat === 2) ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [createTextVNode(" It shows in your balance within a few minutes.")], 64)) : createCommentVNode("", true)
				])])], 2)) : createCommentVNode("", true),
				done.value && e.value.seat !== 3 && unref(curDeal) && unref(curDeal).session && !unref(curDeal).link ? (openBlock(), createElementBlock("details", {
					key: 1,
					id: "esc-proof",
					class: "esc-opt"
				}, [
					createBaseVNode("summary", null, "Proof that this deal happened"),
					createBaseVNode("p", { class: "card-note" }, toDisplayString(unref(curDeal).anchor_k ? "You both sealed this chat (seal #" + unref(curDeal).anchor_k + "). It counts in your Profile under “Deals you can prove”." : "Seal the chat history: you sign how many messages there were, the other person co-signs, and the deal counts in both your Profiles as proven. Nothing you wrote is revealed."), 1),
					!unref(curDeal).anchor_k && !unref(sent)("/api/anchor", unref(curDeal).deal) ? (openBlock(), createBlock(_sfc_main$61, {
						key: 0,
						id: "esc-seal",
						cls: "btn btn-sm",
						label: "Seal the chat as proof",
						icon: "shield",
						title: "The other person co-signs it — approve in the secure window",
						onClick: _cache[0] || (_cache[0] = ($event) => unref(request)("/api/anchor", { deal: unref(curDeal).deal }))
					})) : createCommentVNode("", true)
				])) : createCommentVNode("", true),
				done.value && e.value.result && e.value.result.chain && e.value.result.chain.receipts && e.value.result.chain.receipts.length ? (openBlock(), createElementBlock("details", {
					key: 2,
					id: "esc-receipts",
					class: "esc-opt"
				}, [
					createBaseVNode("summary", null, "Proof of payment for someone else"),
					createBaseVNode("p", { class: "card-note" }, "Copy the proof and send it to whoever needs it. They see only this one payment (amount, address, memo), nothing else about the deal, and check it on the Zcash chain."),
					(openBlock(true), createElementBlock(Fragment, null, renderList(e.value.result.chain.receipts, (r) => {
						return openBlock(), createElementBlock("div", {
							key: r.action,
							class: "esc-receipt"
						}, [
							createBaseVNode("span", { class: "lbl" }, toDisplayString(r.value) + " ZEC to the " + toDisplayString(r.to.replace(" payout", "").replace(" refund", "").replace(" fee", "")), 1),
							createVNode(_sfc_main$61, {
								cls: "btn btn-sm",
								label: "Copy proof",
								icon: "copy",
								onClick: ($event) => unref(copy)(r.cmd, "Proof of payment")
							}, null, 8, ["onClick"]),
							createBaseVNode("details", { class: "esc-opt" }, [createBaseVNode("summary", null, "For experts: what is copied"), createBaseVNode("code", { class: "mono esc-cmd" }, toDisplayString(r.cmd), 1)])
						]);
					}), 128))
				])) : createCommentVNode("", true),
				!done.value ? (openBlock(), createElementBlock(Fragment, { key: 3 }, [
					e.value.prepay && !e.value.paid_tx ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "esc-cover ok",
						"data-test": "prepay",
						role: "status"
					}, [
						createBaseVNode("strong", null, "Your " + toDisplayString(e.value.prepay) + " ZEC go into the safe by themselves", 1),
						createBaseVNode("span", null, "You already approved this payment. It is sent as soon as the seller joins and your app has checked the safe. Nothing more to press."),
						e.value.prepay_err ? (openBlock(), createElementBlock("span", {
							key: 0,
							class: "bad-text"
						}, "Waiting: " + toDisplayString(e.value.prepay_err), 1)) : createCommentVNode("", true)
					])) : e.value.paid_tx && e.value.phase === "FUNDING" ? (openBlock(), createElementBlock("div", {
						key: 1,
						class: "esc-cover ok",
						"data-test": "paid",
						role: "status"
					}, [createBaseVNode("strong", null, "Paid. The money is on its way into the safe"), createBaseVNode("span", null, "It shows here in a few minutes. Don’t pay again.")])) : createCommentVNode("", true),
					createBaseVNode("p", { class: "card-note" }, toDisplayString(sealed.value ? "Money in the safe moves only when 2 of 3 agree: you two, or one of you and an arbiter drawn by lot after a dispute." : "Money in the safe moves only when 2 of 3 people agree: buyer, seller, arbiter."), 1),
					createBaseVNode("p", {
						id: "esc-next",
						class: "esc-next"
					}, [createVNode(_sfc_main$68, { name: "info" }), createBaseVNode("span", null, toDisplayString(next.value), 1)]),
					noArbiter.value && !restarted.value[unref(curDeal).deal] ? (openBlock(), createBlock(_sfc_main$61, {
						key: 2,
						id: "esc-again",
						cls: "btn btn-sm",
						label: "Start again with another arbiter",
						icon: "plus",
						title: "Opens a new deal with the same seller, item and price; nothing was paid into this safe",
						onClick: startAgain
					})) : createCommentVNode("", true),
					e.value.seat !== 3 && w.value ? (openBlock(), createElementBlock("div", {
						key: 3,
						class: "esc-block"
					}, [createBaseVNode("span", { class: "lbl" }, "Your wallet"), w.value.exists ? (openBlock(), createElementBlock("dl", {
						key: 0,
						class: "kv"
					}, [createBaseVNode("dt", { title: "Address: " + w.value.ua }, "Balance", 8, ["title"]), createBaseVNode("dd", { class: "tnum" }, [createTextVNode(toDisplayString(w.value.balance != null ? w.value.balance + " ZEC" : "—"), 1), w.value.error ? (openBlock(), createElementBlock("span", {
						key: 0,
						class: "card-note"
					}, " · " + toDisplayString(w.value.error), 1)) : e.value.seat === 2 && !(w.value.balance_zat > 0) && !(e.value.setup && e.value.setup.collateral_zat) ? (openBlock(), createElementBlock("span", {
						key: 1,
						class: "card-note"
					}, " · no guarantee was asked for in this deal, so you pay nothing in; the arbiter can award the buyer only what a seller put in as a guarantee")) : e.value.seat === 2 && e.value.setup && e.value.setup.collateral_zat ? (openBlock(), createElementBlock("span", {
						key: 2,
						class: "card-note"
					}, " · the buyer asked for a guarantee of " + toDisplayString(e.value.setup.collateral) + " ZEC: you put it into the safe first; for proven damage the arbiter can give the buyer part of it", 1)) : createCommentVNode("", true)])])) : (openBlock(), createElementBlock("p", {
						key: 1,
						class: "card-note"
					}, "Setting up your wallet on this device…"))])) : createCommentVNode("", true),
					can.value.create ? (openBlock(), createElementBlock("div", {
						key: 4,
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, "Set up the safe for this deal"),
						sealed.value ? (openBlock(), createElementBlock("div", {
							key: 0,
							id: "esc-sealed-note",
							class: "arb-pick"
						}, [createBaseVNode("span", { class: "arb-pick-ico" }, [createVNode(_sfc_main$68, { name: "shield" })]), createBaseVNode("span", null, [
							createTextVNode("Your money goes into a safe that opens only when you and the seller agree. "),
							createBaseVNode("strong", null, "No arbiter is chosen now."),
							createTextVNode(" If you open a dispute, the forum network draws one by lot. Until then nobody else holds a key to this safe.")
						])])) : (openBlock(), createElementBlock("div", {
							key: 1,
							class: "arb-pick"
						}, [createBaseVNode("span", { class: "arb-pick-ico" }, [createVNode(_sfc_main$68, { name: "handshake" })]), createBaseVNode("span", null, "Your money goes into a safe that opens only when 2 of 3 people agree: you, the seller, and an arbiter you both trust. If all goes well the arbiter does nothing.")])),
						!sealed.value ? (openBlock(), createElementBlock("div", {
							key: 2,
							class: "field"
						}, [
							createBaseVNode("label", { for: "esc-arbiter" }, [createTextVNode("Arbiter "), createBaseVNode("span", { class: "opt" }, "decides only if you two disagree")]),
							createBaseVNode("div", { class: "input-affix pre" }, [createBaseVNode("span", { class: "affix" }, "@"), withDirectives(createBaseVNode("input", {
								id: "esc-arbiter",
								"onUpdate:modelValue": _cache[1] || (_cache[1] = ($event) => arbiter.value = $event),
								autocomplete: "off",
								spellcheck: "false",
								placeholder: "name"
							}, null, 512), [[vModelText, arbiter.value]])]),
							knownPeople.value.length ? (openBlock(), createElementBlock("span", {
								key: 0,
								class: "arb-known"
							}, [createBaseVNode("span", { class: "card-note" }, "People you know:"), (openBlock(true), createElementBlock(Fragment, null, renderList(knownPeople.value, (n) => {
								return openBlock(), createElementBlock("button", {
									key: n,
									type: "button",
									class: "btn btn-sm",
									onClick: ($event) => arbiter.value = n
								}, "@" + toDisplayString(n), 9, ["onClick"]);
							}), 128))])) : createCommentVNode("", true),
							createBaseVNode("span", { class: "card-note" }, "Type the name of someone you both trust. Don’t know anyone? Ask the seller in the chat whom they would accept.")
						])) : createCommentVNode("", true),
						!collateral.value.trim() ? (openBlock(), createElementBlock("p", {
							key: 3,
							id: "esc-no-guarantee",
							class: "card-note"
						}, [createBaseVNode("strong", null, "No guarantee from the seller."), createTextVNode(" If the seller cheats, nothing of the seller’s can compensate you: ask for one below.")])) : createCommentVNode("", true),
						createBaseVNode("details", { class: "esc-opt" }, [createBaseVNode("summary", null, "Ask the seller for a guarantee (optional)"), createBaseVNode("div", { class: "field" }, [
							createBaseVNode("label", { for: "esc-collateral" }, [createTextVNode("Seller’s guarantee "), createBaseVNode("span", { class: "opt" }, "ZEC")]),
							withDirectives(createBaseVNode("input", {
								id: "esc-collateral",
								"onUpdate:modelValue": _cache[2] || (_cache[2] = ($event) => collateral.value = $event),
								class: "tnum",
								inputmode: "decimal",
								autocomplete: "off",
								placeholder: "0 = none"
							}, null, 512), [[vModelText, collateral.value]]),
							createBaseVNode("span", { class: "card-note" }, "The seller puts it into the same safe before you pay. It goes back to the seller unless the arbiter gives you part of it for damage."),
							isMain.value && dealCapZat.value ? (openBlock(), createElementBlock("p", {
								key: 0,
								class: "card-note"
							}, "Mainnet: the price plus the guarantee stays at or below " + toDisplayString(dealCapZat.value / 1e8) + " ZEC, so this guarantee can be at most " + toDisplayString(capLeft.value) + " ZEC.", 1)) : createCommentVNode("", true)
						])]),
						covered(termsZat.value) ? (openBlock(), createElementBlock("div", {
							key: 4,
							class: "esc-cover ok",
							"data-test": "arb-cover"
						}, [
							createBaseVNode("strong", null, "The arbiter guarantees this deal with their own money."),
							createBaseVNode("span", null, "If you two argue, an arbiter is drawn by lot to decide. Only one who has locked up at least this deal’s amount can be drawn. If they decide unfairly, that money pays you back."),
							createBaseVNode("span", null, "Their fee, at most " + toDisplayString(cover.value.fee_max_bp / 100) + " % of the deal, is paid only if there is a dispute.", 1)
						])) : (openBlock(), createElementBlock("div", {
							key: 5,
							class: "esc-cover",
							role: "alert",
							"data-test": "arb-cover"
						}, [
							createBaseVNode("strong", null, "No money guarantee from the arbiter"),
							createBaseVNode("span", null, "If you two argue, an arbiter decides. " + toDisplayString(sealed.value ? cover.value.staked ? "Arbiters here have locked up at most " + STAKE.value + " ZEC, less than this deal." : "Arbiters here have locked up no money." : "The arbiter you name has locked up no money.") + " If they decide unfairly, " + toDisplayString(cover.value.staked && sealed.value ? "you get back at most " + STAKE.value + " ZEC" : "nothing pays you back") + ".", 1),
							createBaseVNode("span", null, "Your money is still safe from the other side: neither of you can take it alone. You can go ahead.")
						])),
						createVNode(_sfc_main$22, { msg: arbErr.value }, null, 8, ["msg"]),
						createVNode(_sfc_main$61, {
							id: "esc-create",
							cls: "btn btn-sm btn-primary",
							label: termsZat.value ? "Pay " + curTerms.value.amount + " ZEC safely" : "Set up the safe",
							icon: "shield",
							title: "One approval: the safe is set up and your payment goes in by itself once the seller joins",
							onClick: create
						}, null, 8, ["label"])
					])) : e.value.phase === "NONE" && e.value.seat === 1 ? (openBlock(), createElementBlock("div", {
						key: 5,
						class: "empty-inline"
					}, [createBaseVNode("span", null, toDisplayString(w.value && !w.value.exists ? "Create your wallet first (Home page)." : "First you both agree on the price."), 1)])) : createCommentVNode("", true),
					e.value.invite && !e.value.agreed && !e.value.setup ? (openBlock(), createElementBlock("div", {
						key: 6,
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, toDisplayString(e.value.seat === 1 ? "Your safe" : "The safe the buyer proposes"), 1),
						createBaseVNode("dl", { class: "kv" }, [
							createBaseVNode("dt", null, "To pay in"),
							createBaseVNode("dd", { class: "tnum" }, toDisplayString(e.value.invite.amount) + " ZEC", 1),
							e.value.invite.collateral_zat ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("dt", null, "Collateral"), createBaseVNode("dd", { class: "tnum" }, toDisplayString(e.value.invite.collateral) + " ZEC from the seller", 1)], 64)) : createCommentVNode("", true),
							createBaseVNode("dt", null, "Arbiter"),
							createBaseVNode("dd", { title: e.value.invite.arbiter }, toDisplayString(sealed.value ? "none yet: drawn by lot if there is a dispute" : e.value.invite.arbiter_nick ? "@" + e.value.invite.arbiter_nick : unref(short)(e.value.invite.arbiter)), 9, ["title"])
						]),
						(can.value.join || e.value.seat === 2) && covered(e.value.invite.amount_zat || zatOf(e.value.invite.amount)) ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "esc-cover ok",
							"data-test": "arb-cover-join"
						}, [createBaseVNode("strong", null, "The arbiter guarantees this deal with their own money.")])) : can.value.join || e.value.seat === 2 ? (openBlock(), createElementBlock("div", {
							key: 1,
							class: "esc-cover",
							role: "alert",
							"data-test": "arb-cover-join"
						}, [createBaseVNode("strong", null, "No money guarantee from the arbiter"), createBaseVNode("span", null, "If you two argue and the arbiter decides unfairly, no money of theirs pays you back. Neither of you can take the money alone. You can go ahead.")])) : createCommentVNode("", true),
						can.value.join ? (openBlock(), createBlock(_sfc_main$61, {
							key: 2,
							id: "esc-join",
							cls: "btn btn-sm btn-primary",
							label: "Join the safe",
							icon: "handshake",
							title: "Approve in the ZBOND window",
							onClick: _cache[3] || (_cache[3] = ($event) => act("join"))
						})) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					e.value.setup && (can.value.confirm_setup || !e.value.agreed) ? (openBlock(), createElementBlock("div", {
						key: 7,
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, "The safe is ready"),
						createBaseVNode("dl", { class: "kv" }, [
							createBaseVNode("dt", null, "To pay in"),
							createBaseVNode("dd", { class: "tnum" }, toDisplayString(e.value.setup.amount) + " ZEC", 1),
							e.value.invite ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("dt", null, "Arbiter"), createBaseVNode("dd", { title: e.value.invite.arbiter }, toDisplayString(sealed.value ? "none yet: drawn by lot if there is a dispute" : e.value.invite.arbiter_nick ? "@" + e.value.invite.arbiter_nick : unref(short)(e.value.invite.arbiter)), 9, ["title"])], 64)) : createCommentVNode("", true),
							e.value.setup.collateral_zat ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("dt", null, "Collateral"), createBaseVNode("dd", { class: "tnum" }, toDisplayString(e.value.setup.collateral) + " ZEC (seller)", 1)], 64)) : createCommentVNode("", true)
						]),
						can.value.confirm_setup ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							id: "esc-confirm",
							cls: "btn btn-sm btn-primary",
							label: "Confirm the safe",
							icon: "check",
							title: "Approve it in the secure window",
							onClick: _cache[4] || (_cache[4] = ($event) => act("confirm-setup"))
						})) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					F.value && e.value.agreed && (steps.value.length || can.value.seal || F.value.error) ? (openBlock(), createElementBlock("div", {
						key: 8,
						id: "esc-seal-box",
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, toDisplayString(e.value.seat === 3 ? "Your case" : F.value.dispute_open || F.value.my_dispute_approved ? "Dispute on the forum chain" : "Arbiter seat"), 1),
						can.value.seal ? (openBlock(), createElementBlock("p", {
							key: 0,
							class: "card-note"
						}, "The arbiter’s key piece is locked away with the forum validators. Nobody can use it unless one of you opens a dispute; then the forum network draws an arbiter by lot.")) : createCommentVNode("", true),
						can.value.seal ? (openBlock(), createBlock(_sfc_main$61, {
							key: 1,
							id: "esc-seal-seat",
							cls: "btn btn-sm btn-primary",
							label: "Seal the arbiter seat",
							icon: "shield",
							title: "Posted on the forum chain, signed by you — approve in the secure window",
							onClick: _cache[5] || (_cache[5] = ($event) => act("seal"))
						})) : createCommentVNode("", true),
						F.value.error ? (openBlock(), createBlock(_sfc_main$22, {
							key: 2,
							msg: "Can’t read the forum chain: " + F.value.error
						}, null, 8, ["msg"])) : createCommentVNode("", true),
						sealErr.value ? (openBlock(), createBlock(_sfc_main$22, {
							key: 3,
							msg: sealErr.value
						}, null, 8, ["msg"])) : createCommentVNode("", true),
						steps.value.length ? (openBlock(), createElementBlock("ol", {
							key: 4,
							class: "esc-seal-steps",
							"aria-label": "Sealed arbiter seat"
						}, [(openBlock(true), createElementBlock(Fragment, null, renderList(steps.value, (x) => {
							return openBlock(), createElementBlock("li", {
								key: x.id,
								class: normalizeClass(x.state),
								"data-step": x.id
							}, [createVNode(_sfc_main$68, { name: x.state === "done" ? "check" : x.state === "now" ? "hourglass" : "lock" }, null, 8, ["name"]), createBaseVNode("span", null, toDisplayString(x.text), 1)], 10, ["data-step"]);
						}), 128))])) : createCommentVNode("", true),
						depositLocked.value ? (openBlock(), createBlock(_sfc_main$61, {
							key: 5,
							id: "esc-deposit-locked",
							cls: "btn btn-sm",
							label: "Pay " + e.value.setup.amount + " ZEC into the safe",
							icon: "coin",
							disabled: "",
							title: "Adding money unlocks after " + F.value.acks_needed + " validator checks"
						}, null, 8, ["label", "title"])) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					e.value.chain && !FINAL.includes(e.value.phase) ? (openBlock(), createElementBlock("div", {
						key: 9,
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, "In the safe"),
						e.value.chain.error ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "alert"
						}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(e.value.chain.error), 1)])) : (openBlock(), createElementBlock("dl", {
							key: 1,
							class: "kv"
						}, [
							createBaseVNode("dt", null, "In the safe"),
							createBaseVNode("dd", {
								id: "esc-unspent",
								class: "tnum"
							}, toDisplayString(e.value.chain.unspent) + " ZEC", 1),
							createBaseVNode("dt", null, "Paid by the buyer"),
							createBaseVNode("dd", { class: "tnum" }, toDisplayString(e.value.chain.deposited) + " ZEC", 1),
							e.value.setup && e.value.setup.collateral_zat ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("dt", null, "Collateral"), createBaseVNode("dd", {
								id: "esc-coll-in",
								class: "tnum"
							}, toDisplayString(e.value.chain.collateral) + " of " + toDisplayString(e.value.setup.collateral) + " ZEC", 1)], 64)) : createCommentVNode("", true)
						])),
						can.value.wait_collateral ? (openBlock(), createElementBlock("p", {
							key: 2,
							id: "esc-wait-coll",
							class: "card-note"
						}, "Waiting for the seller's collateral. You can pay once it is confirmed in the escrow.")) : createCommentVNode("", true),
						can.value.deposit_collateral ? (openBlock(), createBlock(_sfc_main$61, {
							key: 3,
							id: "esc-deposit-coll",
							cls: "btn btn-sm btn-primary",
							label: "Deposit collateral " + e.value.setup.collateral + " ZEC",
							icon: "coin",
							title: "Moves money from your wallet — approve in the ZBOND window",
							onClick: _cache[6] || (_cache[6] = ($event) => act("deposit"))
						}, null, 8, ["label"])) : createCommentVNode("", true),
						can.value.deposit ? (openBlock(), createBlock(_sfc_main$61, {
							key: 4,
							id: "esc-deposit",
							cls: "btn btn-sm btn-primary",
							label: "Pay " + e.value.setup.amount + " ZEC into the safe",
							icon: "coin",
							title: "Moves money from your wallet — approve in the ZBOND window",
							onClick: _cache[7] || (_cache[7] = ($event) => act("deposit"))
						}, null, 8, ["label"])) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					e.value.request && !FINAL.includes(e.value.phase) ? (openBlock(), createElementBlock("div", {
						key: 10,
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, "Payout"),
						createBaseVNode("p", { class: "esc-line" }, toDisplayString(reqLine.value), 1),
						can.value.cosign ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							id: "esc-cosign",
							cls: "btn btn-sm btn-attn",
							label: signLabel.value,
							icon: "key",
							title: "ZBOND checks the PCZT on its own copy; approve in the ZBOND window",
							onClick: _cache[8] || (_cache[8] = ($event) => act("cosign", { pczt_hash: e.value.request.pczt_hash }))
						}, null, 8, ["label"])) : e.value.request.mine ? (openBlock(), createElementBlock("p", {
							key: 1,
							class: "card-note"
						}, "The " + toDisplayString(e.value.request.to) + "’s app checks it and adds the second signature by itself.", 1)) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					can.value.release || e.value.seat === 2 && e.value.phase === "FUNDED" && !e.value.disputes.length ? (openBlock(), createElementBlock("div", {
						key: 11,
						class: "esc-actions"
					}, [e.value.seat === 2 && e.value.phase === "FUNDED" && !e.value.disputes.length && !unref(itemSent) ? (openBlock(), createBlock(_sfc_main$61, {
						key: 0,
						id: "esc-sent",
						cls: "btn btn-sm btn-primary",
						label: "I’ve sent the item",
						icon: "send",
						onClick: sent$1
					})) : createCommentVNode("", true), can.value.release && !unref(disputing) && !e.value.disputes.length ? (openBlock(), createBlock(_sfc_main$61, {
						key: 1,
						id: "esc-release",
						cls: !unref(itemSent) ? "btn btn-sm" : "btn btn-sm btn-primary",
						label: "I got it — pay the seller",
						icon: "check",
						title: "Pays the seller — approve in the ZBOND window",
						onClick: _cache[9] || (_cache[9] = ($event) => act("outcome", { outcome: "release" }))
					}, null, 8, ["cls"])) : createCommentVNode("", true)])) : createCommentVNode("", true),
					e.value.disputes.length || e.value.ruling ? (openBlock(), createElementBlock("div", {
						key: 12,
						id: "esc-dispute-box",
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, "Dispute"),
						(openBlock(true), createElementBlock(Fragment, null, renderList(e.value.disputes, (d, i) => {
							return openBlock(), createElementBlock("p", {
								key: i,
								class: "esc-line"
							}, toDisplayString(d.by === (e.value.seat === 1 ? "buyer" : e.value.seat === 2 ? "seller" : "") ? "You" : d.by[0].toUpperCase() + d.by.slice(1)) + ": " + toDisplayString(d.reason), 1);
						}), 128)),
						e.value.ruling ? (openBlock(), createElementBlock("p", {
							key: 0,
							class: "esc-line"
						}, "Arbiter’s ruling: " + toDisplayString(unref(outcomeText)(e.value.ruling)), 1)) : createCommentVNode("", true),
						can.value.dispute && e.value.disputes.length ? (openBlock(), createElementBlock("div", {
							key: 1,
							class: "esc-side"
						}, [createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "esc-side" }, [createTextVNode("Your side "), createBaseVNode("span", { class: "opt" }, "sent to the other side and the arbiter")]), withDirectives(createBaseVNode("textarea", {
							id: "esc-side",
							"onUpdate:modelValue": _cache[10] || (_cache[10] = ($event) => side.value = $event),
							maxlength: "500",
							rows: "3",
							autocomplete: "off",
							placeholder: "What happened, in a sentence or two"
						}, null, 512), [[vModelText, side.value]])]), createVNode(_sfc_main$61, {
							id: "esc-side-send",
							cls: "btn btn-sm",
							label: "Send your side",
							icon: "send",
							disabled: !side.value.trim(),
							onClick: sendSide
						}, null, 8, ["disabled"])])) : createCommentVNode("", true),
						can.value.disclose && !e.value.ruling ? (openBlock(), createElementBlock(Fragment, { key: 2 }, [createBaseVNode("p", { class: "card-note" }, toDisplayString(e.value.shared ? "You showed this deal’s chat to the arbiter. Share again to add newer messages." : "The arbiter sees only the chat that each of you chooses to show. Show your copy, signed by both of you, so they decide on what was really said."), 1), createVNode(_sfc_main$61, {
							id: "esc-disclose",
							cls: e.value.shared ? "btn btn-sm" : "btn btn-sm btn-primary",
							label: e.value.shared ? "Share the chat again" : "Show our chat to the arbiter",
							icon: "shield",
							title: "Every message of this deal chat, signed: approve in the ZBOND window",
							onClick: _cache[11] || (_cache[11] = ($event) => act("disclose"))
						}, null, 8, ["cls", "label"])], 64)) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					e.value.seat === 3 && e.value.disputes.length && tr.value ? (openBlock(), createElementBlock("div", {
						key: 13,
						id: "esc-transcript",
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, "What they wrote to each other"),
						createBaseVNode("p", { class: "card-note" }, toDisplayString(tr.value.shared_by.length ? "Shown by the " + tr.value.shared_by.join(" and the ") + ". Signed by both: nobody can change or drop a message." : "Not shown yet: the buyer and the seller each choose to show you their chat.") + toDisplayString(tr.value.shared_by.length === 1 ? " The " + (tr.value.shared_by[0] === "buyer" ? "seller" : "buyer") + " has not shown theirs yet." : ""), 1),
						tr.value.conflict ? (openBlock(), createBlock(_sfc_main$22, {
							key: 0,
							msg: "The two copies differ: one side shows messages the other never had. Decide carefully."
						})) : createCommentVNode("", true),
						tr.value.messages.length ? (openBlock(), createElementBlock("ol", {
							key: 1,
							class: "esc-transcript"
						}, [(openBlock(true), createElementBlock(Fragment, null, renderList(tr.value.messages, (m) => {
							return openBlock(), createElementBlock("li", {
								key: m.from + m.i,
								class: normalizeClass("esc-said " + m.from)
							}, [createBaseVNode("span", { class: "who" }, toDisplayString(m.from === "buyer" ? "Buyer" : "Seller"), 1), createBaseVNode("span", { class: "what" }, toDisplayString(m.text), 1)], 2);
						}), 128))])) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					can.value.rule ? (openBlock(), createElementBlock("div", {
						key: 14,
						class: "esc-actions"
					}, [
						can.value.rule ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							id: "esc-rule-release",
							cls: "btn btn-sm",
							label: "Seller gets the money",
							icon: "scale",
							title: "Your ruling — approve in the ZBOND window",
							onClick: _cache[12] || (_cache[12] = ($event) => act("outcome", { outcome: "release" }))
						})) : createCommentVNode("", true),
						can.value.rule ? (openBlock(), createBlock(_sfc_main$61, {
							key: 1,
							id: "esc-rule-refund",
							cls: "btn btn-sm",
							label: "Buyer gets it back",
							icon: "scale",
							title: "Your ruling — approve in the ZBOND window",
							onClick: _cache[13] || (_cache[13] = ($event) => act("outcome", { outcome: "refund" }))
						})) : createCommentVNode("", true),
						can.value.rule && e.value.setup && e.value.setup.collateral_zat ? (openBlock(), createElementBlock(Fragment, { key: 2 }, [withDirectives(createBaseVNode("input", {
							id: "esc-damage",
							"onUpdate:modelValue": _cache[14] || (_cache[14] = ($event) => damage.value = $event),
							class: "tnum esc-damage",
							inputmode: "decimal",
							autocomplete: "off",
							placeholder: "≤ " + e.value.setup.collateral + " ZEC",
							"aria-label": "Compensation to the buyer, ZEC"
						}, null, 8, ["placeholder"]), [[vModelText, damage.value]]), createVNode(_sfc_main$61, {
							id: "esc-rule-comp",
							cls: "btn btn-sm",
							label: "Buyer gets it back + compensation",
							icon: "scale",
							title: "Refund the buyer's payment plus this amount from the seller's collateral — approve in the ZBOND window",
							onClick: compensate
						})], 64)) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					(can.value.agree_refund || can.value.dispute && !e.value.disputes.length || can.value.release && e.value.disputes.length) && e.value.phase === "FUNDED" && !e.value.ruling ? (openBlock(), createElementBlock("details", {
						key: 15,
						class: "esc-opt"
					}, [createBaseVNode("summary", null, toDisplayString(e.value.disputes.length ? "Settle it between you instead?" : "Problem with this deal? Open a dispute"), 1), createBaseVNode("div", { class: "esc-actions" }, [
						can.value.release && e.value.disputes.length ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							id: "esc-release",
							cls: "btn btn-sm",
							label: "Pay the seller anyway",
							icon: "check",
							title: "Pays the seller — approve in the secure window",
							onClick: _cache[15] || (_cache[15] = ($event) => act("outcome", { outcome: "release" }))
						})) : createCommentVNode("", true),
						can.value.agree_refund ? (openBlock(), createBlock(_sfc_main$61, {
							key: 1,
							id: "esc-refund",
							cls: "btn btn-sm",
							label: "Agree to refund",
							icon: "back",
							title: "Pays the buyer back — approve in the secure window",
							onClick: _cache[16] || (_cache[16] = ($event) => act("outcome", { outcome: "refund" }))
						})) : createCommentVNode("", true),
						can.value.dispute && !unref(disputing) && !e.value.disputes.length ? (openBlock(), createBlock(_sfc_main$61, {
							key: 2,
							id: "esc-dispute",
							cls: "btn btn-sm",
							label: sealed.value ? "Open a dispute: an arbiter is drawn by lot" : "Ask the arbiter to decide",
							icon: "warn",
							onClick: _cache[17] || (_cache[17] = ($event) => setDisputing(true))
						}, null, 8, ["label"])) : createCommentVNode("", true)
					])])) : createCommentVNode("", true),
					createVNode(_sfc_main$22, { msg: damageErr.value }, null, 8, ["msg"]),
					unref(disputing) ? (openBlock(), createElementBlock("div", {
						key: 16,
						class: "esc-block"
					}, [createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "esc-reason" }, [createTextVNode("What went wrong? "), createBaseVNode("span", { class: "opt" }, toDisplayString(sealed.value ? "the other side reads it, and the arbiter once drawn" : "the other side and the arbiter read it"), 1)]), withDirectives(createBaseVNode("textarea", {
						id: "esc-reason",
						"onUpdate:modelValue": _cache[18] || (_cache[18] = ($event) => reason.value = $event),
						rows: "3",
						maxlength: "500",
						autocomplete: "off"
					}, null, 512), [[vModelText, reason.value]])]), createBaseVNode("div", { class: "esc-actions" }, [createVNode(_sfc_main$61, {
						id: "esc-dispute-send",
						cls: "btn btn-sm btn-primary",
						label: "Send dispute",
						icon: "send",
						title: sealed.value ? "Recorded on the forum chain — approve in the secure window" : void 0,
						onClick: dispute
					}, null, 8, ["title"]), createVNode(_sfc_main$61, {
						cls: "btn btn-sm",
						label: "Cancel",
						onClick: _cache[19] || (_cache[19] = ($event) => setDisputing(false))
					})])])) : createCommentVNode("", true),
					e.value.result ? (openBlock(), createElementBlock("div", {
						key: 17,
						class: "esc-block"
					}, [createBaseVNode("span", { class: "lbl" }, "Payout · " + toDisplayString(unref(outcomeDone)(e.value.result.outcome)) + " · sent by the " + toDisplayString(e.value.result.by), 1), createBaseVNode("dl", { class: "kv" }, [
						createBaseVNode("dt", null, "txid"),
						createBaseVNode("dd", {
							id: "esc-txid",
							class: "mono",
							title: e.value.result.txid
						}, toDisplayString(e.value.result.txid), 9, ["title"]),
						createBaseVNode("dt", null, "On chain"),
						createBaseVNode("dd", null, toDisplayString(e.value.result.chain.mined ? "mined at " + e.value.result.chain.height + " · " + e.value.result.chain.value + " ZEC to the " + (e.value.result.outcome === "release" ? "seller" : e.value.result.outcome === "refund" ? "buyer" : "buyer and seller") : "not seen yet by your lightwalletd"), 1)
					])])) : createCommentVNode("", true),
					AP.value && AP.value.cover && AP.value.cover.can_set ? (openBlock(), createElementBlock("div", {
						key: 18,
						id: "esc-cover",
						class: "esc-block"
					}, [
						createBaseVNode("span", { class: "lbl" }, "Arbiter's guarantee"),
						createBaseVNode("p", { class: "card-note" }, "If you open a dispute, the arbiter drawn by lot must hold a stake of at least " + toDisplayString(AP.value.cover.need_pct) + " % of this deal. If its ruling is then overturned on appeal, you are paid back from that stake. You may both accept an arbiter with a smaller stake (down to 50 %): more arbiters can take the case, but compensation can be lower.", 1),
						AP.value.cover.theirs ? (openBlock(), createElementBlock("p", {
							key: 0,
							class: "card-note"
						}, "The other side accepts " + toDisplayString(AP.value.cover.theirs / 100) + " %.", 1)) : createCommentVNode("", true),
						createVNode(_sfc_main$61, {
							id: "esc-cover-50",
							cls: "btn btn-sm",
							label: "Accept a 50 % stake",
							icon: "shield",
							title: "Posted on the forum chain — approve in the secure window",
							onClick: _cache[20] || (_cache[20] = ($event) => act("cover", { cover: 5e3 }))
						})
					])) : createCommentVNode("", true),
					AP.value && (AP.value.can_appeal || AP.value.appeal) ? (openBlock(), createElementBlock("div", {
						key: 19,
						id: "esc-appeal",
						class: "esc-block"
					}, [createBaseVNode("span", { class: "lbl" }, "Appeal" + toDisplayString(AP.value.ruling ? " · ruling: " + AP.value.ruling : ""), 1), AP.value.appeal ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [!AP.value.appeal.result ? (openBlock(), createElementBlock("p", {
						key: 0,
						id: "esc-appeal-open",
						class: "card-note"
					}, "Appealed. Members with completed deals vote in secret until forum block " + toDisplayString(AP.value.appeal.vote_ends) + "; they read the chat you published and check it against both your signatures.", 1)) : AP.value.appeal.result.upheld ? (openBlock(), createElementBlock("p", {
						key: 1,
						id: "esc-appeal-upheld",
						class: "card-note"
					}, [
						createBaseVNode("strong", null, "The appeal was upheld."),
						createTextVNode(" The arbiter is removed and its whole stake is slashed; the other side lost this deal's reputation. "),
						AP.value.appeal.owed ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createTextVNode(" The court pool pays " + toDisplayString(AP.value.appeal.by_me ? "you" : "the appellant") + " " + toDisplayString(AP.value.appeal.owed_zec) + " ZEC to " + toDisplayString(AP.value.appeal.payout_address) + " · validators signed " + toDisplayString(AP.value.appeal.sigs) + " of " + toDisplayString(AP.value.appeal.sigs_needed) + ".", 1)], 64)) : createCommentVNode("", true)
					])) : (openBlock(), createElementBlock("p", {
						key: 2,
						id: "esc-appeal-rejected",
						class: "card-note"
					}, "The appeal was not upheld: the ruling stands."))], 64)) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("p", { class: "card-note" }, "Do you think the arbiter ruled unfairly, or worked with the other side? Appeal until forum block " + toDisplayString(AP.value.appeal_until) + ". Your whole chat in this deal is published for the voters (it cannot be taken back). If they agree with you, the arbiter loses its stake and its role, and you are paid back up to the deal amount.", 1), createVNode(_sfc_main$61, {
						id: "esc-appeal-btn",
						cls: "btn btn-sm btn-attn",
						label: "Appeal the ruling",
						icon: "scale",
						title: "Publishes the deal chat and opens a vote — approve in the secure window",
						onClick: _cache[21] || (_cache[21] = ($event) => act("appeal"))
					})], 64))])) : createCommentVNode("", true),
					waitingChain.value ? (openBlock(), createElementBlock("p", {
						key: 20,
						id: "esc-sent",
						class: "card-note"
					}, [createVNode(_sfc_main$68, { name: "check" }), createTextVNode(" Approved and sent. It shows here once the forum chain has it in a block and this device has checked it (usually under a minute).")])) : createCommentVNode("", true),
					e.value.errors.length ? (openBlock(), createElementBlock("div", {
						key: 21,
						class: "esc-block"
					}, [(openBlock(true), createElementBlock(Fragment, null, renderList(e.value.errors, (x, i) => {
						return openBlock(), createElementBlock("div", {
							key: i,
							class: "alert"
						}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(x), 1)]);
					}), 128))])) : createCommentVNode("", true)
				], 64)) : createCommentVNode("", true),
				unref(debug) ? (openBlock(), createElementBlock("details", {
					key: 4,
					class: "esc-events esc-tech"
				}, [
					createBaseVNode("summary", null, "Raw state of the safe (debug)"),
					createBaseVNode("p", { class: "card-note" }, "FROST 2-of-3 on Zcash " + toDisplayString(e.value.network) + " (Ironwood pool) · " + toDisplayString(e.value.chain_src), 1),
					F.value && !F.value.error ? (openBlock(), createElementBlock("dl", {
						key: 0,
						class: "kv"
					}, [
						createBaseVNode("dt", null, "Arbiter's key"),
						createBaseVNode("dd", null, "locked with " + toDisplayString(F.value.validators) + " forum validators; " + toDisplayString(F.value.t_seal) + " of them together can hand it to the drawn arbiter, only after a dispute · forum block " + toDisplayString(F.value.height), 1),
						createBaseVNode("dt", null, "Validators who checked the lock"),
						createBaseVNode("dd", null, toDisplayString((F.value.acks_seats || []).join(", ") || "—") + toDisplayString(F.value.naks && F.value.naks.length ? " · refused: " + F.value.naks.join(", ") : ""), 1),
						F.value.arbiter ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [
							createBaseVNode("dt", null, "Arbiter drawn by lot"),
							createBaseVNode("dd", {
								class: "mono",
								title: F.value.arbiter
							}, toDisplayString(unref(short)(F.value.arbiter)) + " (forum block " + toDisplayString(F.value.assigned_height) + ")", 9, ["title"]),
							createBaseVNode("dt", null, "Key parts handed to the arbiter"),
							createBaseVNode("dd", null, toDisplayString(F.value.releases) + " of " + toDisplayString(F.value.releases_needed), 1)
						], 64)) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					createBaseVNode("ol", {
						class: "esc-steps",
						"aria-label": "Safe stages (raw)"
					}, [(openBlock(), createElementBlock(Fragment, null, renderList(PHASES, (p) => {
						return createBaseVNode("li", {
							key: p,
							class: normalizeClass({
								on: p === e.value.phase,
								past: PHASES.indexOf(p) < PHASES.indexOf(e.value.phase)
							})
						}, toDisplayString(p), 3);
					}), 64))]),
					createBaseVNode("dl", { class: "kv" }, [
						createBaseVNode("dt", null, "In the deal"),
						createBaseVNode("dd", null, toDisplayString(e.value.dkg.joined.join(", ") || "—"), 1),
						createBaseVNode("dt", null, "Made their part of the key"),
						createBaseVNode("dd", null, toDisplayString(e.value.dkg.round1.join(", ") || "—"), 1),
						createBaseVNode("dt", null, "My part of the key"),
						createBaseVNode("dd", null, toDisplayString(e.value.dkg.share ? "saved on this device" : "not yet"), 1),
						createBaseVNode("dt", null, "Safe approved by"),
						createBaseVNode("dd", null, toDisplayString(e.value.dkg.acks.join(", ") || "—"), 1),
						e.value.setup ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [
							createBaseVNode("dt", null, "Safe's fingerprint"),
							createBaseVNode("dd", null, toDisplayString(e.value.setup.fp), 1),
							createBaseVNode("dt", null, "Safe's address"),
							createBaseVNode("dd", {
								class: "mono",
								title: e.value.setup.escrow_ua
							}, toDisplayString(e.value.setup.escrow_ua_short), 9, ["title"]),
							createBaseVNode("dt", null, "Safe's public key"),
							createBaseVNode("dd", {
								class: "mono",
								title: e.value.setup.group_vk
							}, toDisplayString(unref(short)(e.value.setup.group_vk)), 9, ["title"])
						], 64)) : createCommentVNode("", true),
						e.value.chain && !e.value.chain.error ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("dt", null, "Zcash block now"), createBaseVNode("dd", { class: "tnum" }, toDisplayString(e.value.chain.tip), 1)], 64)) : createCommentVNode("", true)
					]),
					notes.value.length ? (openBlock(), createElementBlock("table", {
						key: 1,
						class: "esc-notes"
					}, [createBaseVNode("thead", null, [createBaseVNode("tr", null, [
						createBaseVNode("th", null, "txid"),
						createBaseVNode("th", null, "height"),
						createBaseVNode("th", null, "conf."),
						createBaseVNode("th", null, "value")
					])]), createBaseVNode("tbody", null, [(openBlock(true), createElementBlock(Fragment, null, renderList(notes.value, (n) => {
						return openBlock(), createElementBlock("tr", { key: n.txid }, [
							createBaseVNode("td", {
								class: "mono",
								title: n.txid
							}, toDisplayString(unref(short)(n.txid)), 9, ["title"]),
							createBaseVNode("td", { class: "tnum" }, toDisplayString(n.height), 1),
							createBaseVNode("td", { class: "tnum" }, toDisplayString(n.confirmations), 1),
							createBaseVNode("td", { class: "tnum" }, toDisplayString(n.value) + toDisplayString(n.spent ? " · spent" : ""), 1)
						]);
					}), 128))])])) : createCommentVNode("", true),
					(openBlock(true), createElementBlock(Fragment, null, renderList((e.value.events || []).slice(-12), (x, i) => {
						return openBlock(), createElementBlock("p", {
							key: i,
							class: "esc-line mono"
						}, toDisplayString(x), 1);
					}), 128))
				])) : createCommentVNode("", true)
			], 64))])], 512);
		};
	}
};
// src/components/ChatPane.vue
var _sfc_main$20 = {
	__name: "ChatPane",
	setup(__props) {
		const sheet = /* @__PURE__ */ ref(false);
		watch(() => disputing.value, (v) => {
			if (v) sheet.value = true;
		});
		watch(() => curDeal.value && curDeal.value.deal, () => {
			sheet.value = false;
		});
		const peerWho = computed(() => {
			const d = curDeal.value;
			return !d ? "They" : d.link && d.link.arbiter ? peerLabel(d) : personName(d.peer_nick, d.peer);
		});
		const escRuling = computed(() => {
			const d = curDeal.value, e = st.esc;
			return d && !d.link && e && e.seat !== 3 && e.ruling ? outcomeText(e.ruling) : "";
		});
		const escClosed = computed(() => st.esc && st.esc.result && st.esc.result.outcome ? outcomeDone(st.esc.result.outcome) : "");
		const scroller = /* @__PURE__ */ ref(null);
		const text = /* @__PURE__ */ ref(null);
		const draft = /* @__PURE__ */ ref("");
		const sending = /* @__PURE__ */ ref(false);
		const banner = computed(() => {
			const d = curDeal.value;
			if (st.offline) return "offline";
			if (d && d.peer_anchor) return "anchor";
			return "";
		});
		const empty = computed(() => {
			const d = curDeal.value;
			if (!d) {
				if (!st.dealsLoaded) {
					if (st.dealsError) return {
						glyph: "warn",
						title: "Could not load your deals",
						text: st.dealsError,
						btn: "retry"
					};
					return {
						glyph: "hourglass",
						title: "Loading deals…",
						text: "Talking to ZBOND on 127.0.0.1.",
						wait: true
					};
				}
				if (!st.deals.length) return {
					glyph: "deals",
					title: "No deals yet",
					text: "Name the seller, what you buy and the price: the money waits in a safe until you get it. Or find someone in Search.",
					btn: "new"
				};
				return {
					glyph: "chat",
					title: "Select a deal",
					text: "Pick a conversation on the left."
				};
			}
			if (!d.session) {
				if (d.role === "buyer") return {
					glyph: "lock",
					title: "Open a post-quantum session",
					text: "First contact: ZBOND checks the seller’s signed address certificate and runs an ML-KEM-1024 + X25519 handshake. You approve it in the ZBOND window.",
					btn: "open"
				};
				return {
					glyph: "hourglass",
					title: "Waiting for the buyer",
					text: "The buyer opens the session. Messages appear here as soon as the handshake arrives.",
					wait: true
				};
			}
			if (st.msgs && st.msgs.deal === d.deal && !st.msgs.list.length) return {
				glyph: "lock",
				title: "End-to-end encrypted",
				text: "ZBOND encrypts every message to your counterparty only, with post-quantum keys. Say hello, then propose terms."
			};
			return null;
		});
		/** Rows to render: day separators and messages; the history card is shown once per card (at its first part). */
		const rows = computed(() => {
			const d = curDeal.value;
			if (!d || !d.session || !st.msgs || st.msgs.deal !== d.deal) return [];
			const cards = st.dstate && st.dstate.deal === d.deal ? st.dstate.cards : null;
			const out = [];
			let day = "";
			let disputed = false;
			const arbLink = !!(d.link && st.esc && st.esc.seat === 3);
			for (const m of st.msgs.list) {
				const dd = (/* @__PURE__ */ new Date(m.time * 1e3)).toDateString();
				if (dd !== day) {
					day = dd;
					out.push({
						key: "day" + dd,
						day: fmtDay(m.time)
					});
				}
				const key = m.d + ":" + m.i + ":" + m.fp;
				if (m.kind === 5) {
					if (!(m.typed || {}).first) continue;
					out.push({
						key,
						m,
						card: cards ? cards.find((x) => x.d === m.d && x.first_i === m.i) || null : null
					});
				} else if (m.kind === 6) {
					let esc = escLabel(m);
					if (esc === "opened a dispute") {
						if (disputed) esc = "answered the dispute";
						disputed = true;
					}
					let who = null;
					if (arbLink) {
						if (m.mine && esc === "asked for the payout") esc = "sent the decision";
						else if (!m.mine && esc === "opened a dispute") esc = "sent their side of the dispute";
						else if (m.mine && esc === "arbiter’s ruling") esc = "decided the dispute";
					}
					if (esc === "payout sent") who = "Safe";
					if (esc) out.push({
						key,
						m,
						esc,
						who
					});
				} else if (m.kind === 1 && m.typed && m.typed.type === "accept" && out.length && out[out.length - 1].m && out[out.length - 1].m.kind === 1 && out[out.length - 1].m.typed && out[out.length - 1].m.typed.type === "terms" && out[out.length - 1].m.mine === m.mine) continue;
				else out.push({
					key,
					m
				});
			}
			return out;
		});
		function covered(d, m) {
			if (!d || !d.anchor_k) return false;
			return m.i < (m.d === 0 ? d.anchor_n0 : d.anchor_n1);
		}
		let shownDeal = null;
		watch(() => [st.msgs, st.dstate && st.dstate.cards], () => {
			const sc = scroller.value;
			if (!sc || !st.msgs) return;
			const atBottom = shownDeal !== st.msgs.deal || sc.scrollTop + sc.clientHeight >= sc.scrollHeight - 60;
			shownDeal = st.msgs.deal;
			if (atBottom) nextTick(() => {
				sc.scrollTop = sc.scrollHeight;
			});
		}, { flush: "pre" });
		function grow() {
			if (text.value) text.value.rows = Math.min(6, Math.max(1, draft.value.split("\n").length));
		}
		async function send() {
			const t = draft.value;
			if (!t.trim() || !st.current) return;
			sending.value = true;
			try {
				await api("POST", "/api/send", {
					deal: st.current,
					text: t
				});
				draft.value = "";
				await showSent();
				nextTick(grow);
			} catch (e) {
				notice(e.message, true);
			} finally {
				sending.value = false;
				nextTick(() => text.value && text.value.focus());
			}
			refresh();
		}
		function onKey(e) {
			if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
				e.preventDefault();
				send();
			}
		}
		/** The one button for the current step, next to the sentence that asks for it. */
		const escAct = computed(() => {
			const e = st.esc;
			if (!escHint.value || !e || !e.can) return null;
			const c = maskCan(e.can, e.deal);
			if (c.create) return {
				label: "Set up the safe",
				sheet: true,
				icon: "shield"
			};
			if (c.confirm_setup) return {
				label: "Confirm the safe",
				path: "confirm-setup",
				icon: "check"
			};
			if (c.rule) return {
				label: "Decide the case",
				sheet: true,
				icon: "scale"
			};
			if (c.join) return {
				label: "Join the safe",
				path: "join"
			};
			if (c.seal) return {
				label: "Seal the arbiter seat",
				path: "seal"
			};
			if (c.deposit) return {
				label: "Pay " + e.setup.amount + " ZEC",
				path: "deposit"
			};
			if (c.deposit_collateral) return {
				label: "Pay the guarantee",
				path: "deposit"
			};
			if (c.cosign && e.request) return {
				label: e.seat === 2 && e.request.outcome === "release" ? "Receive the money" : e.seat === 1 && e.request.outcome === "refund" ? "Get my money back" : "Sign",
				path: "cosign",
				extra: { pczt_hash: e.request.pczt_hash }
			};
			if (c.disclose && !e.shared) return {
				label: "Show our chat to the arbiter",
				path: "disclose"
			};
			if (c.release && !e.disputes.length && itemSent.value && !disputing.value) return {
				label: "I got it — pay the seller",
				path: "outcome",
				extra: { outcome: "release" }
			};
			return null;
		});
		const escHint = computed(() => {
			const d = curDeal.value;
			if (!d || d.link && st.esc && st.esc.seat !== 3 || d.escrow_done || !st.esc || st.esc.error || !st.esc.can) return "";
			return escNext(st.esc, itemSent.value, !!(curDeal.value && curDeal.value.terms && curDeal.value.terms.both), disputing.value, st.info);
		});
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				class: "chat-col",
				"aria-label": "Conversation"
			}, [
				createBaseVNode("div", {
					id: "banner",
					class: normalizeClass({
						banner: true,
						err: banner.value === "offline"
					}),
					hidden: !banner.value
				}, [banner.value === "offline" ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(unref(false) ? "The app on this page stopped answering. Retrying… If this stays, reload the page." : "Cannot reach ZBOND on 127.0.0.1. Retrying…"), 1)], 64)) : banner.value === "anchor" ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [
					createVNode(_sfc_main$68, { name: "anchor" }),
					createBaseVNode("span", null, toDisplayString(peerWho.value) + " asks you to co-sign a proof of this chat (it shows only how many messages there were, never what was written). Nothing is signed on its own: review it in the " + toDisplayString(unref(false) ? "secure window" : "ZBOND window") + ".", 1),
					createVNode(_sfc_main$61, {
						id: "anchor-cosign",
						cls: "btn btn-sm btn-primary",
						label: "Review and co-sign",
						onClick: _cache[0] || (_cache[0] = ($event) => unref(request)("/api/anchor", { deal: unref(curDeal).deal }))
					})
				], 64)) : createCommentVNode("", true)], 10, ["hidden"]),
				!banner.value && unref(curDeal) && !unref(curDeal).link ? (openBlock(), createBlock(_sfc_main$24, {
					key: 0,
					hint: escHint.value,
					act: escAct.value,
					onSheet: _cache[1] || (_cache[1] = ($event) => sheet.value = true)
				}, null, 8, ["hint", "act"])) : createCommentVNode("", true),
				!banner.value && escHint.value && unref(curDeal) && unref(curDeal).link ? (openBlock(), createElementBlock("div", {
					key: 1,
					id: "next-banner",
					class: "next-banner"
				}, [
					createVNode(_sfc_main$68, { name: "info" }),
					createBaseVNode("span", null, toDisplayString(escHint.value), 1),
					escAct.value && !escAct.value.sheet ? (openBlock(), createBlock(_sfc_main$61, {
						key: 0,
						id: "next-act",
						cls: "btn btn-sm btn-primary",
						label: escAct.value.label,
						onClick: _cache[2] || (_cache[2] = ($event) => unref(request)("/api/escrow/" + escAct.value.path, Object.assign({ deal: unref(st).esc.deal }, escAct.value.extra || {})))
					}, null, 8, ["label"])) : unref(st).esc.can.create || unref(st).esc.phase !== "NONE" ? (openBlock(), createElementBlock("button", {
						key: 1,
						id: "next-open",
						type: "button",
						class: "btn btn-sm btn-primary",
						onClick: _cache[3] || (_cache[3] = ($event) => sheet.value = true)
					}, toDisplayString(unref(st).esc.can.create ? "Set up the safe" : unref(st).esc.seat === 3 ? "Open the case" : "See the safe"), 1)) : createCommentVNode("", true)
				])) : createCommentVNode("", true),
				createBaseVNode("div", {
					id: "scroller",
					ref_key: "scroller",
					ref: scroller,
					class: "scroller",
					tabindex: "-1"
				}, [createBaseVNode("ol", {
					id: "messages",
					class: "messages",
					"aria-live": "polite",
					"aria-relevant": "additions"
				}, [
					(openBlock(true), createElementBlock(Fragment, null, renderList(rows.value, (r) => {
						return openBlock(), createElementBlock(Fragment, { key: r.key }, [r.day ? (openBlock(), createElementBlock("li", {
							key: 0,
							class: "day"
						}, toDisplayString(r.day), 1)) : r.m.kind === 4 ? (openBlock(), createElementBlock("li", {
							key: 1,
							class: "sysmsg",
							title: "fingerprint " + r.m.fp
						}, [
							createVNode(_sfc_main$68, { name: "anchor" }),
							createBaseVNode("span", null, toDisplayString(r.m.mine ? "You" : "Counterparty") + " · transcript anchor record", 1),
							createBaseVNode("span", { class: "t" }, toDisplayString(unref(fmtTime)(r.m.time)), 1)
						], 8, ["title"])) : r.esc ? (openBlock(), createElementBlock("li", {
							key: 2,
							class: "sysmsg esc-sys"
						}, [
							createVNode(_sfc_main$68, { name: "shield" }),
							createBaseVNode("span", null, toDisplayString(r.who || (r.m.mine ? "You" : peerWho.value)) + " · " + toDisplayString(r.esc), 1),
							createBaseVNode("span", { class: "t" }, toDisplayString(unref(fmtTime)(r.m.time)), 1)
						])) : r.m.kind === 1 ? (openBlock(), createBlock(_sfc_main$26, {
							key: 3,
							m: r.m,
							peer: peerWho.value
						}, null, 8, ["m", "peer"])) : r.m.kind === 5 ? (openBlock(), createBlock(_sfc_main$25, {
							key: 4,
							m: r.m,
							c: r.card,
							d: unref(curDeal)
						}, null, 8, [
							"m",
							"c",
							"d"
						])) : (openBlock(), createElementBlock("li", {
							key: 5,
							class: normalizeClass({
								msg: true,
								mine: r.m.mine,
								flagged: r.m.hidden
							}),
							tabindex: "-1"
						}, [createBaseVNode("div", { class: "bubble" }, [
							r.m.hidden ? (openBlock(), createElementBlock("div", {
								key: 0,
								class: "warn-chip",
								title: "This message contains invisible or text-direction characters. They are shown as ⟦U+XXXX⟧."
							}, [createVNode(_sfc_main$68, { name: "warn" }), createTextVNode("Hidden characters revealed")])) : createCommentVNode("", true),
							createVNode(_sfc_main$27, {
								cls: "body",
								text: r.m.safe_text,
								hidden: r.m.hidden
							}, null, 8, ["text", "hidden"]),
							createBaseVNode("div", { class: "meta" }, [
								createBaseVNode("span", null, toDisplayString(unref(fmtTime)(r.m.time)), 1),
								covered(unref(curDeal), r.m) ? (openBlock(), createElementBlock("span", {
									key: 0,
									title: "Covered by transcript anchor #" + unref(curDeal).anchor_k
								}, [createVNode(_sfc_main$68, { name: "anchor" })], 8, ["title"])) : createCommentVNode("", true),
								r.m.mine ? (openBlock(), createElementBlock("span", {
									key: 1,
									title: "Encrypted by ZBOND and posted to the relay"
								}, [createVNode(_sfc_main$68, { name: "checks" })])) : createCommentVNode("", true)
							])
						])], 2))], 64);
					}), 128)),
					escRuling.value ? (openBlock(), createElementBlock("li", {
						key: 0,
						id: "esc-ruling",
						class: "sysmsg esc-sys"
					}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, "The arbiter decided · " + toDisplayString(escRuling.value), 1)])) : createCommentVNode("", true),
					escClosed.value ? (openBlock(), createElementBlock("li", {
						key: 1,
						id: "esc-closed",
						class: "sysmsg esc-sys"
					}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, toDisplayString(unref(st).esc.result.outcome === "release" ? "Deal complete" : "Deal closed") + " · " + toDisplayString(escClosed.value), 1)])) : createCommentVNode("", true)
				]), createBaseVNode("div", {
					id: "chat-empty",
					class: "chat-empty",
					hidden: !empty.value
				}, [empty.value ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "empty-card"
				}, [
					createBaseVNode("div", { class: "empty-glyph" }, [createVNode(_sfc_main$68, {
						name: empty.value.glyph,
						cls: empty.value.wait ? "spin" : ""
					}, null, 8, ["name", "cls"])]),
					createBaseVNode("h3", null, toDisplayString(empty.value.title), 1),
					createBaseVNode("p", null, toDisplayString(empty.value.text), 1),
					empty.value.btn === "new" ? (openBlock(), createBlock(_sfc_main$61, {
						key: 0,
						cls: "btn btn-primary",
						label: "New deal",
						icon: "plus",
						onClick: _cache[4] || (_cache[4] = ($event) => unref(go)("home"))
					})) : empty.value.btn === "retry" ? (openBlock(), createBlock(_sfc_main$61, {
						key: 1,
						cls: "btn btn-primary",
						label: "Retry",
						onClick: unref(refresh)
					}, null, 8, ["onClick"])) : empty.value.btn === "open" ? (openBlock(), createBlock(_sfc_main$61, {
						key: 2,
						cls: "btn btn-primary",
						label: "Open PQ session",
						icon: "lock",
						onClick: _cache[5] || (_cache[5] = ($event) => unref(request)("/api/open", { deal: unref(curDeal).deal }))
					})) : createCommentVNode("", true)
				])) : createCommentVNode("", true)], 8, ["hidden"])], 512),
				sheet.value && unref(curDeal) ? (openBlock(), createElementBlock("div", {
					key: 2,
					id: "safe-sheet",
					class: "sheet-wrap",
					onClick: _cache[7] || (_cache[7] = withModifiers(($event) => sheet.value = false, ["self"]))
				}, [createBaseVNode("div", {
					class: "sheet",
					role: "dialog",
					"aria-modal": "true",
					"aria-label": "Safe payment"
				}, [createBaseVNode("div", { class: "sheet-head" }, [createBaseVNode("strong", null, "Safe payment"), createBaseVNode("button", {
					id: "safe-sheet-close",
					type: "button",
					class: "icon-btn",
					"aria-label": "Close",
					onClick: _cache[6] || (_cache[6] = ($event) => sheet.value = false)
				}, [createVNode(_sfc_main$68, { name: "x" })])]), createBaseVNode("div", { class: "sheet-body" }, [createVNode(_sfc_main$21)])])])) : createCommentVNode("", true),
				createBaseVNode("div", {
					id: "composer",
					class: "composer",
					hidden: !(unref(curDeal) && unref(curDeal).session)
				}, [createBaseVNode("div", { class: "composer-box" }, [
					createBaseVNode("label", {
						for: "text",
						class: "visually-hidden"
					}, "Message"),
					withDirectives(createBaseVNode("textarea", {
						id: "text",
						ref_key: "text",
						ref: text,
						"onUpdate:modelValue": _cache[8] || (_cache[8] = ($event) => draft.value = $event),
						rows: "1",
						maxlength: "8000",
						placeholder: "Write a private message…",
						onInput: grow,
						onKeydown: onKey
					}, null, 544), [[vModelText, draft.value]]),
					createBaseVNode("button", {
						id: "send",
						type: "button",
						class: "btn btn-primary btn-icon",
						"aria-label": "Send message",
						disabled: sending.value,
						onClick: send
					}, [createVNode(_sfc_main$68, { name: "send" })], 8, ["disabled"])
				]), createBaseVNode("p", { class: "composer-hint" }, toDisplayString(unref(st).esc && unref(st).esc.shared ? "Only you and the other person can read this chat — and the arbiter, since you showed it to them." : "Only you and the other person can read this chat."), 1)], 8, ["hidden"])
			]);
		};
	}
};
// src/components/Card.vue
var _sfc_main$19 = {
	__name: "Card",
	props: {
		title: {
			type: String,
			required: true
		},
		icon: {
			type: String,
			required: true
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", { class: "card" }, [
				createBaseVNode("div", { class: "card-head" }, [
					createVNode(_sfc_main$68, { name: __props.icon }, null, 8, ["name"]),
					createBaseVNode("h3", null, toDisplayString(__props.title), 1),
					renderSlot(_ctx.$slots, "aside")
				]),
				_ctx.$slots.default ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "card-body"
				}, [renderSlot(_ctx.$slots, "default")])) : createCommentVNode("", true),
				renderSlot(_ctx.$slots, "after"),
				_ctx.$slots.foot ? (openBlock(), createElementBlock("div", {
					key: 1,
					class: "card-foot"
				}, [renderSlot(_ctx.$slots, "foot")])) : createCommentVNode("", true)
			]);
		};
	}
};
// src/components/StatusStepper.vue
var _sfc_main$18 = {
	__name: "StatusStepper",
	props: { steps: {
		type: Array,
		required: true
	} },
	setup(__props) {
		const p = __props;
		const STATE = {
			done: "done",
			current: "next",
			todo: "not yet",
			alert: "attention",
			escrow: "not connected"
		};
		const WORDS = {
			SETUP: "setting up the shared key",
			FUNDING: "waiting for the payment",
			FUNDED: "money locked: 2 of 3 must sign a payout",
			SIGNING: "payout being signed",
			RELEASED: "paid to the seller",
			REFUNDED: "returned to the buyer",
			COMPENSATED: "buyer compensated from the collateral",
			FAILED: "cannot be used: see the Escrow card"
		};
		function setupWords(e) {
			if (!e.agreed) return e.seat === 1 ? "waiting for the seller to press “Join the safe”" : "press “Join the safe” to go on";
			return "both apps are making the safe’s key: keep both open (about a minute)";
		}
		const FINAL = [
			"RELEASED",
			"REFUNDED",
			"COMPENSATED"
		];
		const rows = computed(() => {
			const steps = p.steps.slice();
			const at = steps.findIndex((s) => s.key === "anchored");
			const ph = st.esc && st.esc.phase;
			const row = !escrowOn.value ? {
				key: "escrow",
				label: "Escrow: not connected in this build",
				state: "escrow",
				detail: "No funds are locked by this demo. Nothing here represents an escrow."
			} : {
				key: "escrow",
				label: "Escrow" + (ph && ph !== "NONE" ? "" : ": not created yet"),
				state: FINAL.includes(ph) ? "done" : ph === "FAILED" ? "alert" : ph && ph !== "NONE" ? "current" : "todo",
				detail: (ph === "SETUP" ? setupWords(st.esc) : ph && WORDS[ph]) || "optional · details in the Escrow card"
			};
			steps.splice(at < 0 ? steps.length : at, 0, row);
			return steps.map((s, i) => ({
				...s,
				n: String(i + 1)
			}));
		});
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("ol", { class: "stepper" }, [(openBlock(true), createElementBlock(Fragment, null, renderList(rows.value, (s) => {
				return openBlock(), createElementBlock("li", {
					key: s.key,
					class: normalizeClass("step " + s.state),
					"aria-label": s.label + " — " + (STATE[s.state] || s.state)
				}, [
					createBaseVNode("span", { class: "step-dot" }, [s.state === "done" ? (openBlock(), createBlock(_sfc_main$68, {
						key: 0,
						name: "check"
					})) : s.state === "alert" ? (openBlock(), createBlock(_sfc_main$68, {
						key: 1,
						name: "warn"
					})) : s.state === "escrow" ? (openBlock(), createBlock(_sfc_main$68, {
						key: 2,
						name: "escrow"
					})) : (openBlock(), createElementBlock(Fragment, { key: 3 }, [createTextVNode(toDisplayString(s.n), 1)], 64))]),
					createBaseVNode("span", { class: "step-label" }, toDisplayString(s.label), 1),
					createBaseVNode("span", { class: "step-detail" }, toDisplayString(s.detail), 1)
				], 10, ["aria-label"]);
			}), 128))]);
		};
	}
};
// src/components/TermsPanel.vue
var _sfc_main$17 = {
	__name: "TermsPanel",
	props: {
		d: {
			type: Object,
			required: true
		},
		st: {
			type: Object,
			required: true
		}
	},
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", { class: "card" }, [
				createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "coin" }), createBaseVNode("h3", null, "Price")]),
				createBaseVNode("div", { class: "card-body" }, [!__props.st.session ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "empty-inline"
				}, [createBaseVNode("span", null, "Connecting the private chat…")])) : __props.st.terms.conflict.length ? (openBlock(), createElementBlock("div", {
					key: 1,
					class: "alert"
				}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, "Both sides proposed revision " + toDisplayString(__props.st.terms.max_rev) + " at the same time. Propose a new revision to resolve it.", 1)])) : !__props.st.terms.current ? (openBlock(), createElementBlock("div", {
					key: 2,
					class: "empty-inline"
				}, [createBaseVNode("span", null, "No price yet. The buyer proposes it; the seller accepts it.")])) : (openBlock(), createElementBlock(Fragment, { key: 3 }, [
					createBaseVNode("div", { class: "terms-amount" }, [createBaseVNode("span", { class: "big" }, toDisplayString(__props.st.terms.current.amount), 1), createBaseVNode("span", { class: "unit" }, "ZEC")]),
					createBaseVNode("dl", { class: "kv" }, [
						createBaseVNode("dt", null, "Deliver by"),
						createBaseVNode("dd", null, toDisplayString(unref(fmtDate)(__props.st.terms.current.deadline)), 1),
						createBaseVNode("dt", null, "What"),
						createBaseVNode("dd", null, [createVNode(_sfc_main$27, {
							cls: "desc",
							text: __props.st.terms.current.description || "—",
							hidden: __props.st.terms.current.hidden
						}, null, 8, ["text", "hidden"])])
					]),
					createBaseVNode("div", { class: "accepts" }, [(openBlock(), createElementBlock(Fragment, null, renderList(["buyer", "seller"], (role) => {
						return createVNode(_sfc_main$30, {
							key: role,
							text: (role === __props.d.role ? "You" : unref(personName)(__props.d.peer_nick, __props.d.peer)) + (__props.st.terms.accepted[role] ? " agreed" : role === __props.d.role ? " have not agreed yet" : " has not agreed yet"),
							cls: __props.st.terms.accepted[role] ? "badge-solid" : "badge-dash",
							icon: __props.st.terms.accepted[role] ? "check" : "hourglass"
						}, null, 8, [
							"text",
							"cls",
							"icon"
						]);
					}), 64))])
				], 64))]),
				__props.st.session ? (openBlock(), createElementBlock("div", {
					key: 0,
					class: "card-foot"
				}, [__props.st.terms.conflict.length ? (openBlock(), createBlock(_sfc_main$61, {
					key: 0,
					cls: "btn btn-sm btn-primary",
					label: "Propose revision " + (__props.st.terms.max_rev + 1),
					icon: "file",
					onClick: _cache[0] || (_cache[0] = ($event) => unref(openTermsDialog)())
				}, null, 8, ["label"])) : !__props.st.terms.current ? (openBlock(), createBlock(_sfc_main$61, {
					key: 1,
					cls: "btn btn-sm btn-primary",
					label: "Propose terms",
					icon: "file",
					onClick: _cache[1] || (_cache[1] = ($event) => unref(openTermsDialog)())
				})) : (openBlock(), createElementBlock(Fragment, { key: 2 }, [!__props.st.terms.me_accepted ? (openBlock(), createBlock(_sfc_main$61, {
					key: 0,
					cls: "btn btn-sm btn-primary",
					label: "Accept the price",
					icon: "check",
					title: "Agree to this price. No money moves; you check it again when you join the safe",
					onClick: _cache[2] || (_cache[2] = ($event) => unref(request)("/api/accept", {
						deal: __props.d.deal,
						terms_hash: __props.st.terms.current.hash
					}))
				})) : createCommentVNode("", true), (!unref(st).esc || unref(st).esc.phase === "NONE" || unref(st).esc.error) && !__props.st.terms.both ? (openBlock(), createBlock(_sfc_main$61, {
					key: 1,
					cls: "btn btn-sm",
					label: "Change price",
					icon: "file",
					onClick: _cache[3] || (_cache[3] = ($event) => unref(openTermsDialog)(__props.st.terms.current))
				})) : createCommentVNode("", true)], 64))])) : createCommentVNode("", true)
			]);
		};
	}
};
// src/components/Inspector.vue
var _sfc_main$16 = {
	__name: "Inspector",
	setup(__props) {
		const ds = computed(() => curDeal.value && st.dstate && st.dstate.deal === curDeal.value.deal ? st.dstate : null);
		const hist = computed(() => st.prof && st.prof.history);
		const sent = computed(() => (ds.value.cards || []).filter((c) => c.from === "me").length);
		const canPresent = computed(() => !!(ds.value.session && hist.value && hist.value.deals));
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("aside", {
				id: "inspector",
				class: "inspector",
				"aria-label": "Terms and status"
			}, [unref(curDeal) ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [!ds.value ? (openBlock(), createElementBlock(Fragment, { key: 0 }, renderList(3, (i) => {
				return createBaseVNode("div", {
					key: i,
					class: "skeleton sk-card"
				});
			}), 64)) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [
				unref(curDeal).link ? (openBlock(), createBlock(_sfc_main$19, {
					key: 0,
					title: "Chat with the " + unref(curDeal).link.side,
					icon: "link"
				}, {
					default: withCtx(() => [createBaseVNode("p", { class: "card-note" }, [createTextVNode("Only you and the " + toDisplayString(unref(curDeal).link.side) + " see this chat. ", 1), unref(st).esc && unref(st).esc.disputes && unref(st).esc.disputes.length ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createTextVNode(" There is a dispute: what the buyer and the seller wrote to each other is in the Safe payment card below.")], 64)) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [createTextVNode(" The buyer and the seller have their own chat, which you can’t see unless there is a dispute.")], 64))])]),
					_: 1
				}, 8, ["title"])) : createCommentVNode("", true),
				!unref(curDeal).link ? (openBlock(), createBlock(_sfc_main$17, {
					key: 1,
					d: unref(curDeal),
					st: ds.value
				}, null, 8, ["d", "st"])) : createCommentVNode("", true),
				createBaseVNode("details", { class: "insp-more" }, [
					createBaseVNode("summary", null, "More about this deal"),
					!unref(curDeal).link ? (openBlock(), createBlock(_sfc_main$19, {
						key: 0,
						title: "Status",
						icon: "checks"
					}, {
						default: withCtx(() => [createVNode(_sfc_main$18, { steps: ds.value.steps }, null, 8, ["steps"])]),
						_: 1
					})) : createCommentVNode("", true),
					!unref(curDeal).link ? (openBlock(), createBlock(_sfc_main$19, {
						key: 1,
						title: "Verifiable deal history",
						icon: "badge"
					}, {
						foot: withCtx(() => [createVNode(_sfc_main$61, {
							cls: "btn btn-sm",
							label: "Present to counterparty",
							icon: "shield",
							disabled: !canPresent.value,
							title: !hist.value || !hist.value.deals ? "No co-signed anchors yet" : void 0,
							onClick: _cache[0] || (_cache[0] = ($event) => unref(openPresentDialog)())
						}, null, 8, ["disabled", "title"])]),
						default: withCtx(() => [createBaseVNode("p", { class: "card-note" }, "Show this person your past deals signed by both sides. Their app checks the signatures."), hist.value ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "honest"
						}, [createVNode(_sfc_main$68, { name: "history" }), createBaseVNode("span", { class: "tnum" }, toDisplayString(hist.value.deals) + " anchored deals · " + toDisplayString(hist.value.counterparties) + " counterparties" + toDisplayString(sent.value ? " · presented here " + sent.value + "×" : ""), 1)])) : createCommentVNode("", true)]),
						_: 1
					})) : createCommentVNode("", true),
					createVNode(_sfc_main$19, {
						title: "Details",
						icon: "info"
					}, {
						default: withCtx(() => [createBaseVNode("dl", { class: "kv" }, [
							createBaseVNode("dt", null, "Deal ID"),
							createBaseVNode("dd", { class: "mono" }, [createBaseVNode("span", { title: unref(curDeal).deal }, toDisplayString(unref(curDeal).deal), 9, ["title"])]),
							createBaseVNode("dt", null, "Counterparty"),
							createBaseVNode("dd", { class: "mono" }, [createBaseVNode("span", { title: unref(curDeal).peer }, toDisplayString(unref(curDeal).peer), 9, ["title"])]),
							createBaseVNode("dt", null, "Chat records"),
							createBaseVNode("dd", { title: "messages, terms and deal steps" }, toDisplayString(unref(curDeal).n0 || 0) + " buyer · " + toDisplayString(unref(curDeal).n1 || 0) + " seller", 1),
							ds.value.anchor ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("dt", null, "Anchor"), createBaseVNode("dd", null, "#" + toDisplayString(ds.value.anchor.k) + " covers " + toDisplayString(ds.value.anchor.n0) + " + " + toDisplayString(ds.value.anchor.n1), 1)], 64)) : createCommentVNode("", true)
						])]),
						_: 1
					})
				])
			], 64))], 64)) : createCommentVNode("", true)]);
		};
	}
};
// src/views/DealsView.vue
var _sfc_main$15 = {
	__name: "DealsView",
	setup(__props) {
		function beArbiter() {
			if (/[?&]debug\b/.test(location.search) || globalThis.__zbondDebug) {
				openArbitrateDialog();
				return;
			}
			go("profile");
			setTimeout(() => {
				const el = document.getElementById("profile-stake") || document.getElementById("profile-arbiter");
				if (el) el.scrollIntoView({ block: "start" });
			}, 300);
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				id: "view-deals",
				class: "view view-deals",
				"aria-label": "Deals"
			}, [createBaseVNode("div", { class: "list-pane" }, [createBaseVNode("header", { class: "pane-head" }, [createBaseVNode("h1", { class: "nowrap" }, "My deals"), createBaseVNode("div", { class: "pane-actions" }, [createBaseVNode("button", {
				id: "new-deal",
				type: "button",
				class: "btn btn-sm",
				"aria-haspopup": "dialog",
				onClick: _cache[0] || (_cache[0] = ($event) => unref(go)("home"))
			}, [createVNode(_sfc_main$68, { name: "plus" }), createBaseVNode("span", null, "New deal")]), unref(escrowOn) ? (openBlock(), createElementBlock("button", {
				key: 0,
				id: "arbitrate",
				type: "button",
				class: "btn btn-sm",
				title: "Judge disputes of other people’s deals for a fee",
				onClick: beArbiter
			}, [createVNode(_sfc_main$68, { name: "scale" }), createBaseVNode("span", null, "Be an arbiter")])) : createCommentVNode("", true)])]), createVNode(_sfc_main$31)]), createBaseVNode("div", {
				id: "deal-page",
				class: normalizeClass({
					"deal-page": true,
					"no-deal": !unref(curDeal)
				})
			}, [
				createVNode(_sfc_main$28),
				createBaseVNode("div", {
					id: "deal-tabs",
					class: "deal-tabs",
					role: "tablist",
					"aria-label": "Deal sections",
					hidden: !unref(curDeal)
				}, [createBaseVNode("button", {
					id: "tab-chat",
					type: "button",
					role: "tab",
					class: "tab",
					"aria-selected": String(!unref(st).detailsTab),
					onClick: _cache[1] || (_cache[1] = ($event) => unref(st).detailsTab = false)
				}, "Chat", 8, ["aria-selected"]), createBaseVNode("button", {
					id: "tab-details",
					type: "button",
					role: "tab",
					class: "tab",
					"aria-selected": String(unref(st).detailsTab),
					onClick: _cache[2] || (_cache[2] = ($event) => unref(st).detailsTab = true)
				}, "Terms & details", 8, ["aria-selected"])], 8, ["hidden"]),
				createBaseVNode("div", {
					id: "deal-body",
					class: normalizeClass({
						"deal-body": true,
						"show-details": unref(st).detailsTab
					})
				}, [createVNode(_sfc_main$20), createVNode(_sfc_main$16)], 2)
			], 2)]);
		};
	}
};
// src/vendor/qrcode.js
/**
* qrcode
* @param typeNumber 1 to 40
* @param errorCorrectionLevel 'L','M','Q','H'
*/
var qrcode = function(typeNumber, errorCorrectionLevel) {
	const PAD0 = 236;
	const PAD1 = 17;
	let _typeNumber = typeNumber;
	const _errorCorrectionLevel = QRErrorCorrectionLevel[errorCorrectionLevel];
	let _modules = null;
	let _moduleCount = 0;
	let _dataCache = null;
	const _dataList = [];
	const _this = {};
	const makeImpl = function(test, maskPattern) {
		_moduleCount = _typeNumber * 4 + 17;
		_modules = function(moduleCount) {
			const modules = new Array(moduleCount);
			for (let row = 0; row < moduleCount; row += 1) {
				modules[row] = new Array(moduleCount);
				for (let col = 0; col < moduleCount; col += 1) modules[row][col] = null;
			}
			return modules;
		}(_moduleCount);
		setupPositionProbePattern(0, 0);
		setupPositionProbePattern(_moduleCount - 7, 0);
		setupPositionProbePattern(0, _moduleCount - 7);
		setupPositionAdjustPattern();
		setupTimingPattern();
		setupTypeInfo(test, maskPattern);
		if (_typeNumber >= 7) setupTypeNumber(test);
		if (_dataCache == null) _dataCache = createData(_typeNumber, _errorCorrectionLevel, _dataList);
		mapData(_dataCache, maskPattern);
	};
	const setupPositionProbePattern = function(row, col) {
		for (let r = -1; r <= 7; r += 1) {
			if (row + r <= -1 || _moduleCount <= row + r) continue;
			for (let c = -1; c <= 7; c += 1) {
				if (col + c <= -1 || _moduleCount <= col + c) continue;
				if (0 <= r && r <= 6 && (c == 0 || c == 6) || 0 <= c && c <= 6 && (r == 0 || r == 6) || 2 <= r && r <= 4 && 2 <= c && c <= 4) _modules[row + r][col + c] = true;
				else _modules[row + r][col + c] = false;
			}
		}
	};
	const getBestMaskPattern = function() {
		let minLostPoint = 0;
		let pattern = 0;
		for (let i = 0; i < 8; i += 1) {
			makeImpl(true, i);
			const lostPoint = QRUtil.getLostPoint(_this);
			if (i == 0 || minLostPoint > lostPoint) {
				minLostPoint = lostPoint;
				pattern = i;
			}
		}
		return pattern;
	};
	const setupTimingPattern = function() {
		for (let r = 8; r < _moduleCount - 8; r += 1) {
			if (_modules[r][6] != null) continue;
			_modules[r][6] = r % 2 == 0;
		}
		for (let c = 8; c < _moduleCount - 8; c += 1) {
			if (_modules[6][c] != null) continue;
			_modules[6][c] = c % 2 == 0;
		}
	};
	const setupPositionAdjustPattern = function() {
		const pos = QRUtil.getPatternPosition(_typeNumber);
		for (let i = 0; i < pos.length; i += 1) for (let j = 0; j < pos.length; j += 1) {
			const row = pos[i];
			const col = pos[j];
			if (_modules[row][col] != null) continue;
			for (let r = -2; r <= 2; r += 1) for (let c = -2; c <= 2; c += 1) if (r == -2 || r == 2 || c == -2 || c == 2 || r == 0 && c == 0) _modules[row + r][col + c] = true;
			else _modules[row + r][col + c] = false;
		}
	};
	const setupTypeNumber = function(test) {
		const bits = QRUtil.getBCHTypeNumber(_typeNumber);
		for (let i = 0; i < 18; i += 1) {
			const mod = !test && (bits >> i & 1) == 1;
			_modules[Math.floor(i / 3)][i % 3 + _moduleCount - 8 - 3] = mod;
		}
		for (let i = 0; i < 18; i += 1) {
			const mod = !test && (bits >> i & 1) == 1;
			_modules[i % 3 + _moduleCount - 8 - 3][Math.floor(i / 3)] = mod;
		}
	};
	const setupTypeInfo = function(test, maskPattern) {
		const data = _errorCorrectionLevel << 3 | maskPattern;
		const bits = QRUtil.getBCHTypeInfo(data);
		for (let i = 0; i < 15; i += 1) {
			const mod = !test && (bits >> i & 1) == 1;
			if (i < 6) _modules[i][8] = mod;
			else if (i < 8) _modules[i + 1][8] = mod;
			else _modules[_moduleCount - 15 + i][8] = mod;
		}
		for (let i = 0; i < 15; i += 1) {
			const mod = !test && (bits >> i & 1) == 1;
			if (i < 8) _modules[8][_moduleCount - i - 1] = mod;
			else if (i < 9) _modules[8][15 - i - 1 + 1] = mod;
			else _modules[8][15 - i - 1] = mod;
		}
		_modules[_moduleCount - 8][8] = !test;
	};
	const mapData = function(data, maskPattern) {
		let inc = -1;
		let row = _moduleCount - 1;
		let bitIndex = 7;
		let byteIndex = 0;
		const maskFunc = QRUtil.getMaskFunction(maskPattern);
		for (let col = _moduleCount - 1; col > 0; col -= 2) {
			if (col == 6) col -= 1;
			while (true) {
				for (let c = 0; c < 2; c += 1) if (_modules[row][col - c] == null) {
					let dark = false;
					if (byteIndex < data.length) dark = (data[byteIndex] >>> bitIndex & 1) == 1;
					if (maskFunc(row, col - c)) dark = !dark;
					_modules[row][col - c] = dark;
					bitIndex -= 1;
					if (bitIndex == -1) {
						byteIndex += 1;
						bitIndex = 7;
					}
				}
				row += inc;
				if (row < 0 || _moduleCount <= row) {
					row -= inc;
					inc = -inc;
					break;
				}
			}
		}
	};
	const createBytes = function(buffer, rsBlocks) {
		let offset = 0;
		let maxDcCount = 0;
		let maxEcCount = 0;
		const dcdata = new Array(rsBlocks.length);
		const ecdata = new Array(rsBlocks.length);
		for (let r = 0; r < rsBlocks.length; r += 1) {
			const dcCount = rsBlocks[r].dataCount;
			const ecCount = rsBlocks[r].totalCount - dcCount;
			maxDcCount = Math.max(maxDcCount, dcCount);
			maxEcCount = Math.max(maxEcCount, ecCount);
			dcdata[r] = new Array(dcCount);
			for (let i = 0; i < dcdata[r].length; i += 1) dcdata[r][i] = 255 & buffer.getBuffer()[i + offset];
			offset += dcCount;
			const rsPoly = QRUtil.getErrorCorrectPolynomial(ecCount);
			const modPoly = qrPolynomial(dcdata[r], rsPoly.getLength() - 1).mod(rsPoly);
			ecdata[r] = new Array(rsPoly.getLength() - 1);
			for (let i = 0; i < ecdata[r].length; i += 1) {
				const modIndex = i + modPoly.getLength() - ecdata[r].length;
				ecdata[r][i] = modIndex >= 0 ? modPoly.getAt(modIndex) : 0;
			}
		}
		let totalCodeCount = 0;
		for (let i = 0; i < rsBlocks.length; i += 1) totalCodeCount += rsBlocks[i].totalCount;
		const data = new Array(totalCodeCount);
		let index = 0;
		for (let i = 0; i < maxDcCount; i += 1) for (let r = 0; r < rsBlocks.length; r += 1) if (i < dcdata[r].length) {
			data[index] = dcdata[r][i];
			index += 1;
		}
		for (let i = 0; i < maxEcCount; i += 1) for (let r = 0; r < rsBlocks.length; r += 1) if (i < ecdata[r].length) {
			data[index] = ecdata[r][i];
			index += 1;
		}
		return data;
	};
	const createData = function(typeNumber, errorCorrectionLevel, dataList) {
		const rsBlocks = QRRSBlock.getRSBlocks(typeNumber, errorCorrectionLevel);
		const buffer = qrBitBuffer();
		for (let i = 0; i < dataList.length; i += 1) {
			const data = dataList[i];
			buffer.put(data.getMode(), 4);
			buffer.put(data.getLength(), QRUtil.getLengthInBits(data.getMode(), typeNumber));
			data.write(buffer);
		}
		let totalDataCount = 0;
		for (let i = 0; i < rsBlocks.length; i += 1) totalDataCount += rsBlocks[i].dataCount;
		if (buffer.getLengthInBits() > totalDataCount * 8) throw "code length overflow. (" + buffer.getLengthInBits() + ">" + totalDataCount * 8 + ")";
		if (buffer.getLengthInBits() + 4 <= totalDataCount * 8) buffer.put(0, 4);
		while (buffer.getLengthInBits() % 8 != 0) buffer.putBit(false);
		while (true) {
			if (buffer.getLengthInBits() >= totalDataCount * 8) break;
			buffer.put(PAD0, 8);
			if (buffer.getLengthInBits() >= totalDataCount * 8) break;
			buffer.put(PAD1, 8);
		}
		return createBytes(buffer, rsBlocks);
	};
	_this.addData = function(data, mode) {
		mode = mode || "Byte";
		let newData = null;
		switch (mode) {
			case "Numeric":
				newData = qrNumber(data);
				break;
			case "Alphanumeric":
				newData = qrAlphaNum(data);
				break;
			case "Byte":
				newData = qr8BitByte(data);
				break;
			case "Kanji":
				newData = qrKanji(data);
				break;
			default: throw "mode:" + mode;
		}
		_dataList.push(newData);
		_dataCache = null;
	};
	_this.isDark = function(row, col) {
		if (row < 0 || _moduleCount <= row || col < 0 || _moduleCount <= col) throw row + "," + col;
		return _modules[row][col];
	};
	_this.getModuleCount = function() {
		return _moduleCount;
	};
	_this.make = function() {
		if (_typeNumber < 1) {
			let typeNumber = 1;
			for (; typeNumber < 40; typeNumber++) {
				const rsBlocks = QRRSBlock.getRSBlocks(typeNumber, _errorCorrectionLevel);
				const buffer = qrBitBuffer();
				for (let i = 0; i < _dataList.length; i++) {
					const data = _dataList[i];
					buffer.put(data.getMode(), 4);
					buffer.put(data.getLength(), QRUtil.getLengthInBits(data.getMode(), typeNumber));
					data.write(buffer);
				}
				let totalDataCount = 0;
				for (let i = 0; i < rsBlocks.length; i++) totalDataCount += rsBlocks[i].dataCount;
				if (buffer.getLengthInBits() <= totalDataCount * 8) break;
			}
			_typeNumber = typeNumber;
		}
		makeImpl(false, getBestMaskPattern());
	};
	return _this;
};
qrcode.stringToBytes = function(s) {
	const bytes = [];
	for (let i = 0; i < s.length; i += 1) {
		const c = s.charCodeAt(i);
		bytes.push(c & 255);
	}
	return bytes;
};
var QRMode = {
	MODE_NUMBER: 1,
	MODE_ALPHA_NUM: 2,
	MODE_8BIT_BYTE: 4,
	MODE_KANJI: 8
};
var QRErrorCorrectionLevel = {
	L: 1,
	M: 0,
	Q: 3,
	H: 2
};
var QRMaskPattern = {
	PATTERN000: 0,
	PATTERN001: 1,
	PATTERN010: 2,
	PATTERN011: 3,
	PATTERN100: 4,
	PATTERN101: 5,
	PATTERN110: 6,
	PATTERN111: 7
};
var QRUtil = function() {
	const PATTERN_POSITION_TABLE = [
		[],
		[6, 18],
		[6, 22],
		[6, 26],
		[6, 30],
		[6, 34],
		[
			6,
			22,
			38
		],
		[
			6,
			24,
			42
		],
		[
			6,
			26,
			46
		],
		[
			6,
			28,
			50
		],
		[
			6,
			30,
			54
		],
		[
			6,
			32,
			58
		],
		[
			6,
			34,
			62
		],
		[
			6,
			26,
			46,
			66
		],
		[
			6,
			26,
			48,
			70
		],
		[
			6,
			26,
			50,
			74
		],
		[
			6,
			30,
			54,
			78
		],
		[
			6,
			30,
			56,
			82
		],
		[
			6,
			30,
			58,
			86
		],
		[
			6,
			34,
			62,
			90
		],
		[
			6,
			28,
			50,
			72,
			94
		],
		[
			6,
			26,
			50,
			74,
			98
		],
		[
			6,
			30,
			54,
			78,
			102
		],
		[
			6,
			28,
			54,
			80,
			106
		],
		[
			6,
			32,
			58,
			84,
			110
		],
		[
			6,
			30,
			58,
			86,
			114
		],
		[
			6,
			34,
			62,
			90,
			118
		],
		[
			6,
			26,
			50,
			74,
			98,
			122
		],
		[
			6,
			30,
			54,
			78,
			102,
			126
		],
		[
			6,
			26,
			52,
			78,
			104,
			130
		],
		[
			6,
			30,
			56,
			82,
			108,
			134
		],
		[
			6,
			34,
			60,
			86,
			112,
			138
		],
		[
			6,
			30,
			58,
			86,
			114,
			142
		],
		[
			6,
			34,
			62,
			90,
			118,
			146
		],
		[
			6,
			30,
			54,
			78,
			102,
			126,
			150
		],
		[
			6,
			24,
			50,
			76,
			102,
			128,
			154
		],
		[
			6,
			28,
			54,
			80,
			106,
			132,
			158
		],
		[
			6,
			32,
			58,
			84,
			110,
			136,
			162
		],
		[
			6,
			26,
			54,
			82,
			110,
			138,
			166
		],
		[
			6,
			30,
			58,
			86,
			114,
			142,
			170
		]
	];
	const G15 = 1335;
	const G18 = 7973;
	const G15_MASK = 21522;
	const _this = {};
	const getBCHDigit = function(data) {
		let digit = 0;
		while (data != 0) {
			digit += 1;
			data >>>= 1;
		}
		return digit;
	};
	_this.getBCHTypeInfo = function(data) {
		let d = data << 10;
		while (getBCHDigit(d) - getBCHDigit(G15) >= 0) d ^= G15 << getBCHDigit(d) - getBCHDigit(G15);
		return (data << 10 | d) ^ G15_MASK;
	};
	_this.getBCHTypeNumber = function(data) {
		let d = data << 12;
		while (getBCHDigit(d) - getBCHDigit(G18) >= 0) d ^= G18 << getBCHDigit(d) - getBCHDigit(G18);
		return data << 12 | d;
	};
	_this.getPatternPosition = function(typeNumber) {
		return PATTERN_POSITION_TABLE[typeNumber - 1];
	};
	_this.getMaskFunction = function(maskPattern) {
		switch (maskPattern) {
			case QRMaskPattern.PATTERN000: return function(i, j) {
				return (i + j) % 2 == 0;
			};
			case QRMaskPattern.PATTERN001: return function(i, j) {
				return i % 2 == 0;
			};
			case QRMaskPattern.PATTERN010: return function(i, j) {
				return j % 3 == 0;
			};
			case QRMaskPattern.PATTERN011: return function(i, j) {
				return (i + j) % 3 == 0;
			};
			case QRMaskPattern.PATTERN100: return function(i, j) {
				return (Math.floor(i / 2) + Math.floor(j / 3)) % 2 == 0;
			};
			case QRMaskPattern.PATTERN101: return function(i, j) {
				return i * j % 2 + i * j % 3 == 0;
			};
			case QRMaskPattern.PATTERN110: return function(i, j) {
				return (i * j % 2 + i * j % 3) % 2 == 0;
			};
			case QRMaskPattern.PATTERN111: return function(i, j) {
				return (i * j % 3 + (i + j) % 2) % 2 == 0;
			};
			default: throw "bad maskPattern:" + maskPattern;
		}
	};
	_this.getErrorCorrectPolynomial = function(errorCorrectLength) {
		let a = qrPolynomial([1], 0);
		for (let i = 0; i < errorCorrectLength; i += 1) a = a.multiply(qrPolynomial([1, QRMath.gexp(i)], 0));
		return a;
	};
	_this.getLengthInBits = function(mode, type) {
		if (1 <= type && type < 10) switch (mode) {
			case QRMode.MODE_NUMBER: return 10;
			case QRMode.MODE_ALPHA_NUM: return 9;
			case QRMode.MODE_8BIT_BYTE: return 8;
			case QRMode.MODE_KANJI: return 8;
			default: throw "mode:" + mode;
		}
		else if (type < 27) switch (mode) {
			case QRMode.MODE_NUMBER: return 12;
			case QRMode.MODE_ALPHA_NUM: return 11;
			case QRMode.MODE_8BIT_BYTE: return 16;
			case QRMode.MODE_KANJI: return 10;
			default: throw "mode:" + mode;
		}
		else if (type < 41) switch (mode) {
			case QRMode.MODE_NUMBER: return 14;
			case QRMode.MODE_ALPHA_NUM: return 13;
			case QRMode.MODE_8BIT_BYTE: return 16;
			case QRMode.MODE_KANJI: return 12;
			default: throw "mode:" + mode;
		}
		else throw "type:" + type;
	};
	_this.getLostPoint = function(qrcode) {
		const moduleCount = qrcode.getModuleCount();
		let lostPoint = 0;
		for (let row = 0; row < moduleCount; row += 1) for (let col = 0; col < moduleCount; col += 1) {
			let sameCount = 0;
			const dark = qrcode.isDark(row, col);
			for (let r = -1; r <= 1; r += 1) {
				if (row + r < 0 || moduleCount <= row + r) continue;
				for (let c = -1; c <= 1; c += 1) {
					if (col + c < 0 || moduleCount <= col + c) continue;
					if (r == 0 && c == 0) continue;
					if (dark == qrcode.isDark(row + r, col + c)) sameCount += 1;
				}
			}
			if (sameCount > 5) lostPoint += 3 + sameCount - 5;
		}
		for (let row = 0; row < moduleCount - 1; row += 1) for (let col = 0; col < moduleCount - 1; col += 1) {
			let count = 0;
			if (qrcode.isDark(row, col)) count += 1;
			if (qrcode.isDark(row + 1, col)) count += 1;
			if (qrcode.isDark(row, col + 1)) count += 1;
			if (qrcode.isDark(row + 1, col + 1)) count += 1;
			if (count == 0 || count == 4) lostPoint += 3;
		}
		for (let row = 0; row < moduleCount; row += 1) for (let col = 0; col < moduleCount - 6; col += 1) if (qrcode.isDark(row, col) && !qrcode.isDark(row, col + 1) && qrcode.isDark(row, col + 2) && qrcode.isDark(row, col + 3) && qrcode.isDark(row, col + 4) && !qrcode.isDark(row, col + 5) && qrcode.isDark(row, col + 6)) lostPoint += 40;
		for (let col = 0; col < moduleCount; col += 1) for (let row = 0; row < moduleCount - 6; row += 1) if (qrcode.isDark(row, col) && !qrcode.isDark(row + 1, col) && qrcode.isDark(row + 2, col) && qrcode.isDark(row + 3, col) && qrcode.isDark(row + 4, col) && !qrcode.isDark(row + 5, col) && qrcode.isDark(row + 6, col)) lostPoint += 40;
		let darkCount = 0;
		for (let col = 0; col < moduleCount; col += 1) for (let row = 0; row < moduleCount; row += 1) if (qrcode.isDark(row, col)) darkCount += 1;
		const ratio = Math.abs(100 * darkCount / moduleCount / moduleCount - 50) / 5;
		lostPoint += ratio * 10;
		return lostPoint;
	};
	return _this;
}();
var QRMath = function() {
	const EXP_TABLE = new Array(256);
	const LOG_TABLE = new Array(256);
	for (let i = 0; i < 8; i += 1) EXP_TABLE[i] = 1 << i;
	for (let i = 8; i < 256; i += 1) EXP_TABLE[i] = EXP_TABLE[i - 4] ^ EXP_TABLE[i - 5] ^ EXP_TABLE[i - 6] ^ EXP_TABLE[i - 8];
	for (let i = 0; i < 255; i += 1) LOG_TABLE[EXP_TABLE[i]] = i;
	const _this = {};
	_this.glog = function(n) {
		if (n < 1) throw "glog(" + n + ")";
		return LOG_TABLE[n];
	};
	_this.gexp = function(n) {
		while (n < 0) n += 255;
		while (n >= 256) n -= 255;
		return EXP_TABLE[n];
	};
	return _this;
}();
var qrPolynomial = function(num, shift) {
	if (typeof num.length == "undefined") throw num.length + "/" + shift;
	const _num = function() {
		let offset = 0;
		while (offset < num.length && num[offset] == 0) offset += 1;
		const _num = new Array(num.length - offset + shift);
		for (let i = 0; i < num.length - offset; i += 1) _num[i] = num[i + offset];
		return _num;
	}();
	const _this = {};
	_this.getAt = function(index) {
		return _num[index];
	};
	_this.getLength = function() {
		return _num.length;
	};
	_this.multiply = function(e) {
		const num = new Array(_this.getLength() + e.getLength() - 1);
		for (let i = 0; i < _this.getLength(); i += 1) for (let j = 0; j < e.getLength(); j += 1) num[i + j] ^= QRMath.gexp(QRMath.glog(_this.getAt(i)) + QRMath.glog(e.getAt(j)));
		return qrPolynomial(num, 0);
	};
	_this.mod = function(e) {
		if (_this.getLength() - e.getLength() < 0) return _this;
		const ratio = QRMath.glog(_this.getAt(0)) - QRMath.glog(e.getAt(0));
		const num = new Array(_this.getLength());
		for (let i = 0; i < _this.getLength(); i += 1) num[i] = _this.getAt(i);
		for (let i = 0; i < e.getLength(); i += 1) num[i] ^= QRMath.gexp(QRMath.glog(e.getAt(i)) + ratio);
		return qrPolynomial(num, 0).mod(e);
	};
	return _this;
};
var QRRSBlock = function() {
	const RS_BLOCK_TABLE = [
		[
			1,
			26,
			19
		],
		[
			1,
			26,
			16
		],
		[
			1,
			26,
			13
		],
		[
			1,
			26,
			9
		],
		[
			1,
			44,
			34
		],
		[
			1,
			44,
			28
		],
		[
			1,
			44,
			22
		],
		[
			1,
			44,
			16
		],
		[
			1,
			70,
			55
		],
		[
			1,
			70,
			44
		],
		[
			2,
			35,
			17
		],
		[
			2,
			35,
			13
		],
		[
			1,
			100,
			80
		],
		[
			2,
			50,
			32
		],
		[
			2,
			50,
			24
		],
		[
			4,
			25,
			9
		],
		[
			1,
			134,
			108
		],
		[
			2,
			67,
			43
		],
		[
			2,
			33,
			15,
			2,
			34,
			16
		],
		[
			2,
			33,
			11,
			2,
			34,
			12
		],
		[
			2,
			86,
			68
		],
		[
			4,
			43,
			27
		],
		[
			4,
			43,
			19
		],
		[
			4,
			43,
			15
		],
		[
			2,
			98,
			78
		],
		[
			4,
			49,
			31
		],
		[
			2,
			32,
			14,
			4,
			33,
			15
		],
		[
			4,
			39,
			13,
			1,
			40,
			14
		],
		[
			2,
			121,
			97
		],
		[
			2,
			60,
			38,
			2,
			61,
			39
		],
		[
			4,
			40,
			18,
			2,
			41,
			19
		],
		[
			4,
			40,
			14,
			2,
			41,
			15
		],
		[
			2,
			146,
			116
		],
		[
			3,
			58,
			36,
			2,
			59,
			37
		],
		[
			4,
			36,
			16,
			4,
			37,
			17
		],
		[
			4,
			36,
			12,
			4,
			37,
			13
		],
		[
			2,
			86,
			68,
			2,
			87,
			69
		],
		[
			4,
			69,
			43,
			1,
			70,
			44
		],
		[
			6,
			43,
			19,
			2,
			44,
			20
		],
		[
			6,
			43,
			15,
			2,
			44,
			16
		],
		[
			4,
			101,
			81
		],
		[
			1,
			80,
			50,
			4,
			81,
			51
		],
		[
			4,
			50,
			22,
			4,
			51,
			23
		],
		[
			3,
			36,
			12,
			8,
			37,
			13
		],
		[
			2,
			116,
			92,
			2,
			117,
			93
		],
		[
			6,
			58,
			36,
			2,
			59,
			37
		],
		[
			4,
			46,
			20,
			6,
			47,
			21
		],
		[
			7,
			42,
			14,
			4,
			43,
			15
		],
		[
			4,
			133,
			107
		],
		[
			8,
			59,
			37,
			1,
			60,
			38
		],
		[
			8,
			44,
			20,
			4,
			45,
			21
		],
		[
			12,
			33,
			11,
			4,
			34,
			12
		],
		[
			3,
			145,
			115,
			1,
			146,
			116
		],
		[
			4,
			64,
			40,
			5,
			65,
			41
		],
		[
			11,
			36,
			16,
			5,
			37,
			17
		],
		[
			11,
			36,
			12,
			5,
			37,
			13
		],
		[
			5,
			109,
			87,
			1,
			110,
			88
		],
		[
			5,
			65,
			41,
			5,
			66,
			42
		],
		[
			5,
			54,
			24,
			7,
			55,
			25
		],
		[
			11,
			36,
			12,
			7,
			37,
			13
		],
		[
			5,
			122,
			98,
			1,
			123,
			99
		],
		[
			7,
			73,
			45,
			3,
			74,
			46
		],
		[
			15,
			43,
			19,
			2,
			44,
			20
		],
		[
			3,
			45,
			15,
			13,
			46,
			16
		],
		[
			1,
			135,
			107,
			5,
			136,
			108
		],
		[
			10,
			74,
			46,
			1,
			75,
			47
		],
		[
			1,
			50,
			22,
			15,
			51,
			23
		],
		[
			2,
			42,
			14,
			17,
			43,
			15
		],
		[
			5,
			150,
			120,
			1,
			151,
			121
		],
		[
			9,
			69,
			43,
			4,
			70,
			44
		],
		[
			17,
			50,
			22,
			1,
			51,
			23
		],
		[
			2,
			42,
			14,
			19,
			43,
			15
		],
		[
			3,
			141,
			113,
			4,
			142,
			114
		],
		[
			3,
			70,
			44,
			11,
			71,
			45
		],
		[
			17,
			47,
			21,
			4,
			48,
			22
		],
		[
			9,
			39,
			13,
			16,
			40,
			14
		],
		[
			3,
			135,
			107,
			5,
			136,
			108
		],
		[
			3,
			67,
			41,
			13,
			68,
			42
		],
		[
			15,
			54,
			24,
			5,
			55,
			25
		],
		[
			15,
			43,
			15,
			10,
			44,
			16
		],
		[
			4,
			144,
			116,
			4,
			145,
			117
		],
		[
			17,
			68,
			42
		],
		[
			17,
			50,
			22,
			6,
			51,
			23
		],
		[
			19,
			46,
			16,
			6,
			47,
			17
		],
		[
			2,
			139,
			111,
			7,
			140,
			112
		],
		[
			17,
			74,
			46
		],
		[
			7,
			54,
			24,
			16,
			55,
			25
		],
		[
			34,
			37,
			13
		],
		[
			4,
			151,
			121,
			5,
			152,
			122
		],
		[
			4,
			75,
			47,
			14,
			76,
			48
		],
		[
			11,
			54,
			24,
			14,
			55,
			25
		],
		[
			16,
			45,
			15,
			14,
			46,
			16
		],
		[
			6,
			147,
			117,
			4,
			148,
			118
		],
		[
			6,
			73,
			45,
			14,
			74,
			46
		],
		[
			11,
			54,
			24,
			16,
			55,
			25
		],
		[
			30,
			46,
			16,
			2,
			47,
			17
		],
		[
			8,
			132,
			106,
			4,
			133,
			107
		],
		[
			8,
			75,
			47,
			13,
			76,
			48
		],
		[
			7,
			54,
			24,
			22,
			55,
			25
		],
		[
			22,
			45,
			15,
			13,
			46,
			16
		],
		[
			10,
			142,
			114,
			2,
			143,
			115
		],
		[
			19,
			74,
			46,
			4,
			75,
			47
		],
		[
			28,
			50,
			22,
			6,
			51,
			23
		],
		[
			33,
			46,
			16,
			4,
			47,
			17
		],
		[
			8,
			152,
			122,
			4,
			153,
			123
		],
		[
			22,
			73,
			45,
			3,
			74,
			46
		],
		[
			8,
			53,
			23,
			26,
			54,
			24
		],
		[
			12,
			45,
			15,
			28,
			46,
			16
		],
		[
			3,
			147,
			117,
			10,
			148,
			118
		],
		[
			3,
			73,
			45,
			23,
			74,
			46
		],
		[
			4,
			54,
			24,
			31,
			55,
			25
		],
		[
			11,
			45,
			15,
			31,
			46,
			16
		],
		[
			7,
			146,
			116,
			7,
			147,
			117
		],
		[
			21,
			73,
			45,
			7,
			74,
			46
		],
		[
			1,
			53,
			23,
			37,
			54,
			24
		],
		[
			19,
			45,
			15,
			26,
			46,
			16
		],
		[
			5,
			145,
			115,
			10,
			146,
			116
		],
		[
			19,
			75,
			47,
			10,
			76,
			48
		],
		[
			15,
			54,
			24,
			25,
			55,
			25
		],
		[
			23,
			45,
			15,
			25,
			46,
			16
		],
		[
			13,
			145,
			115,
			3,
			146,
			116
		],
		[
			2,
			74,
			46,
			29,
			75,
			47
		],
		[
			42,
			54,
			24,
			1,
			55,
			25
		],
		[
			23,
			45,
			15,
			28,
			46,
			16
		],
		[
			17,
			145,
			115
		],
		[
			10,
			74,
			46,
			23,
			75,
			47
		],
		[
			10,
			54,
			24,
			35,
			55,
			25
		],
		[
			19,
			45,
			15,
			35,
			46,
			16
		],
		[
			17,
			145,
			115,
			1,
			146,
			116
		],
		[
			14,
			74,
			46,
			21,
			75,
			47
		],
		[
			29,
			54,
			24,
			19,
			55,
			25
		],
		[
			11,
			45,
			15,
			46,
			46,
			16
		],
		[
			13,
			145,
			115,
			6,
			146,
			116
		],
		[
			14,
			74,
			46,
			23,
			75,
			47
		],
		[
			44,
			54,
			24,
			7,
			55,
			25
		],
		[
			59,
			46,
			16,
			1,
			47,
			17
		],
		[
			12,
			151,
			121,
			7,
			152,
			122
		],
		[
			12,
			75,
			47,
			26,
			76,
			48
		],
		[
			39,
			54,
			24,
			14,
			55,
			25
		],
		[
			22,
			45,
			15,
			41,
			46,
			16
		],
		[
			6,
			151,
			121,
			14,
			152,
			122
		],
		[
			6,
			75,
			47,
			34,
			76,
			48
		],
		[
			46,
			54,
			24,
			10,
			55,
			25
		],
		[
			2,
			45,
			15,
			64,
			46,
			16
		],
		[
			17,
			152,
			122,
			4,
			153,
			123
		],
		[
			29,
			74,
			46,
			14,
			75,
			47
		],
		[
			49,
			54,
			24,
			10,
			55,
			25
		],
		[
			24,
			45,
			15,
			46,
			46,
			16
		],
		[
			4,
			152,
			122,
			18,
			153,
			123
		],
		[
			13,
			74,
			46,
			32,
			75,
			47
		],
		[
			48,
			54,
			24,
			14,
			55,
			25
		],
		[
			42,
			45,
			15,
			32,
			46,
			16
		],
		[
			20,
			147,
			117,
			4,
			148,
			118
		],
		[
			40,
			75,
			47,
			7,
			76,
			48
		],
		[
			43,
			54,
			24,
			22,
			55,
			25
		],
		[
			10,
			45,
			15,
			67,
			46,
			16
		],
		[
			19,
			148,
			118,
			6,
			149,
			119
		],
		[
			18,
			75,
			47,
			31,
			76,
			48
		],
		[
			34,
			54,
			24,
			34,
			55,
			25
		],
		[
			20,
			45,
			15,
			61,
			46,
			16
		]
	];
	const qrRSBlock = function(totalCount, dataCount) {
		const _this = {};
		_this.totalCount = totalCount;
		_this.dataCount = dataCount;
		return _this;
	};
	const _this = {};
	const getRsBlockTable = function(typeNumber, errorCorrectionLevel) {
		switch (errorCorrectionLevel) {
			case QRErrorCorrectionLevel.L: return RS_BLOCK_TABLE[(typeNumber - 1) * 4 + 0];
			case QRErrorCorrectionLevel.M: return RS_BLOCK_TABLE[(typeNumber - 1) * 4 + 1];
			case QRErrorCorrectionLevel.Q: return RS_BLOCK_TABLE[(typeNumber - 1) * 4 + 2];
			case QRErrorCorrectionLevel.H: return RS_BLOCK_TABLE[(typeNumber - 1) * 4 + 3];
			default: return;
		}
	};
	_this.getRSBlocks = function(typeNumber, errorCorrectionLevel) {
		const rsBlock = getRsBlockTable(typeNumber, errorCorrectionLevel);
		if (typeof rsBlock == "undefined") throw "bad rs block @ typeNumber:" + typeNumber + "/errorCorrectionLevel:" + errorCorrectionLevel;
		const length = rsBlock.length / 3;
		const list = [];
		for (let i = 0; i < length; i += 1) {
			const count = rsBlock[i * 3 + 0];
			const totalCount = rsBlock[i * 3 + 1];
			const dataCount = rsBlock[i * 3 + 2];
			for (let j = 0; j < count; j += 1) list.push(qrRSBlock(totalCount, dataCount));
		}
		return list;
	};
	return _this;
}();
var qrBitBuffer = function() {
	const _buffer = [];
	let _length = 0;
	const _this = {};
	_this.getBuffer = function() {
		return _buffer;
	};
	_this.getAt = function(index) {
		const bufIndex = Math.floor(index / 8);
		return (_buffer[bufIndex] >>> 7 - index % 8 & 1) == 1;
	};
	_this.put = function(num, length) {
		for (let i = 0; i < length; i += 1) _this.putBit((num >>> length - i - 1 & 1) == 1);
	};
	_this.getLengthInBits = function() {
		return _length;
	};
	_this.putBit = function(bit) {
		const bufIndex = Math.floor(_length / 8);
		if (_buffer.length <= bufIndex) _buffer.push(0);
		if (bit) _buffer[bufIndex] |= 128 >>> _length % 8;
		_length += 1;
	};
	return _this;
};
var qrNumber = function(data) {
	const _mode = QRMode.MODE_NUMBER;
	const _data = data;
	const _this = {};
	_this.getMode = function() {
		return _mode;
	};
	_this.getLength = function(buffer) {
		return _data.length;
	};
	_this.write = function(buffer) {
		const data = _data;
		let i = 0;
		while (i + 2 < data.length) {
			buffer.put(strToNum(data.substring(i, i + 3)), 10);
			i += 3;
		}
		if (i < data.length) {
			if (data.length - i == 1) buffer.put(strToNum(data.substring(i, i + 1)), 4);
			else if (data.length - i == 2) buffer.put(strToNum(data.substring(i, i + 2)), 7);
		}
	};
	const strToNum = function(s) {
		let num = 0;
		for (let i = 0; i < s.length; i += 1) num = num * 10 + chatToNum(s.charAt(i));
		return num;
	};
	const chatToNum = function(c) {
		if ("0" <= c && c <= "9") return c.charCodeAt(0) - "0".charCodeAt(0);
		throw "illegal char :" + c;
	};
	return _this;
};
var qrAlphaNum = function(data) {
	const _mode = QRMode.MODE_ALPHA_NUM;
	const _data = data;
	const _this = {};
	_this.getMode = function() {
		return _mode;
	};
	_this.getLength = function(buffer) {
		return _data.length;
	};
	_this.write = function(buffer) {
		const s = _data;
		let i = 0;
		while (i + 1 < s.length) {
			buffer.put(getCode(s.charAt(i)) * 45 + getCode(s.charAt(i + 1)), 11);
			i += 2;
		}
		if (i < s.length) buffer.put(getCode(s.charAt(i)), 6);
	};
	const getCode = function(c) {
		if ("0" <= c && c <= "9") return c.charCodeAt(0) - "0".charCodeAt(0);
		else if ("A" <= c && c <= "Z") return c.charCodeAt(0) - "A".charCodeAt(0) + 10;
		else switch (c) {
			case " ": return 36;
			case "$": return 37;
			case "%": return 38;
			case "*": return 39;
			case "+": return 40;
			case "-": return 41;
			case ".": return 42;
			case "/": return 43;
			case ":": return 44;
			default: throw "illegal char :" + c;
		}
	};
	return _this;
};
var qr8BitByte = function(data) {
	const _mode = QRMode.MODE_8BIT_BYTE;
	const _bytes = qrcode.stringToBytes(data);
	const _this = {};
	_this.getMode = function() {
		return _mode;
	};
	_this.getLength = function(buffer) {
		return _bytes.length;
	};
	_this.write = function(buffer) {
		for (let i = 0; i < _bytes.length; i += 1) buffer.put(_bytes[i], 8);
	};
	return _this;
};
var qrKanji = function(data) {
	const _mode = QRMode.MODE_KANJI;
	const stringToBytes = qrcode.stringToBytes;
	(function(c, code) {
		const test = stringToBytes(c);
		if (test.length != 2 || (test[0] << 8 | test[1]) != code) throw "sjis not supported.";
	})("友", 38726);
	const _bytes = stringToBytes(data);
	const _this = {};
	_this.getMode = function() {
		return _mode;
	};
	_this.getLength = function(buffer) {
		return ~~(_bytes.length / 2);
	};
	_this.write = function(buffer) {
		const data = _bytes;
		let i = 0;
		while (i + 1 < data.length) {
			let c = (255 & data[i]) << 8 | 255 & data[i + 1];
			if (33088 <= c && c <= 40956) c -= 33088;
			else if (57408 <= c && c <= 60351) c -= 49472;
			else throw "illegal char at " + (i + 1) + "/" + c;
			c = (c >>> 8 & 255) * 192 + (c & 255);
			buffer.put(c, 13);
			i += 2;
		}
		if (i < data.length) throw "illegal char at " + (i + 1);
	};
	return _this;
};
qrcode.stringToBytes;
// src/components/QrCode.vue
var _sfc_main$14 = {
	__name: "QrCode",
	props: {
		text: {
			type: String,
			required: true
		},
		label: {
			type: String,
			default: "QR code"
		}
	},
	setup(__props) {
		const props = __props;
		const qr = computed(() => {
			try {
				const q = qrcode(0, "M");
				q.addData(props.text, "Byte");
				q.make();
				const n = q.getModuleCount();
				let d = "";
				for (let r = 0; r < n; r++) for (let c = 0; c < n; c++) if (q.isDark(r, c)) d += `M${c + 4} ${r + 4}h1v1h-1z`;
				return {
					size: n + 8,
					d
				};
			} catch (e) {
				return null;
			}
		});
		return (_ctx, _cache) => {
			return qr.value ? (openBlock(), createElementBlock("svg", {
				key: 0,
				class: "qr",
				viewBox: "0 0 " + qr.value.size + " " + qr.value.size,
				role: "img",
				"aria-label": __props.label,
				"shape-rendering": "crispEdges"
			}, [createBaseVNode("rect", {
				width: qr.value.size,
				height: qr.value.size,
				fill: "#fff"
			}, null, 8, ["width", "height"]), createBaseVNode("path", {
				d: qr.value.d,
				fill: "#000"
			}, null, 8, ["d"])], 8, ["viewBox", "aria-label"])) : createCommentVNode("", true);
		};
	}
};
var UsdPrice_default = /*#__PURE__*/ _plugin_vue_export_helper_default({
	__name: "UsdPrice",
	props: /*@__PURE__*/ mergeModels({ idp: {
		type: String,
		required: true
	} }, {
		"modelValue": {
			type: String,
			default: ""
		},
		"modelModifiers": {}
	}),
	emits: ["update:modelValue"],
	setup(__props, { expose: __expose }) {
		const zecAmount = useModel(__props, "modelValue");
		const props = __props;
		const usd = /* @__PURE__ */ ref("");
		const rate = /* @__PURE__ */ ref("");
		const note = /* @__PURE__ */ ref("");
		const busy = /* @__PURE__ */ ref(false);
		const approx = computed(() => rate.value && zecAmount.value ? usdForZec(zecAmount.value.trim().replace(",", "."), rate.value) : null);
		watch([usd, rate], () => {
			if (!usd.value.trim()) return;
			const z = zecForUsd(usd.value.replace(",", "."), rate.value.replace(",", "."));
			if (z) zecAmount.value = z;
		});
		function clear() {
			usd.value = "";
		}
		__expose({ clear });
		async function getRate() {
			note.value = "";
			busy.value = true;
			const ac = new AbortController();
			const timer = setTimeout(() => ac.abort(), 8e3);
			try {
				let j = null;
				j = await api("GET", "/api/rate");
				const v = parseRate(j);
				if (!v) throw new Error("no rate");
				rate.value = v;
				const at = typeof j.at === "number" ? (/* @__PURE__ */ new Date(j.at * 1e3)).toLocaleTimeString([], {
					hour: "numeric",
					minute: "2-digit"
				}) : "";
				note.value = "Rate from ZBOND’s cache" + (typeof j.source === "string" ? " (" + j.source.slice(0, 40) + (at ? ", " + at : "") + ")" : "") + ". Your browser contacted no price service. Check it before you offer.";
			} catch (e) {
				note.value = "ZBOND has no fresh rate. Type the USD price of 1 ZEC yourself.";
			} finally {
				clearTimeout(timer);
				busy.value = false;
			}
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", { class: "usd-price" }, [
				createBaseVNode("div", { class: "usd-row" }, [
					createBaseVNode("label", { for: props.idp + "-usd" }, [createTextVNode("In USD"), createBaseVNode("div", { class: "input-affix" }, [withDirectives(createBaseVNode("input", {
						id: props.idp + "-usd",
						"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => usd.value = $event),
						class: "num",
						inputmode: "decimal",
						autocomplete: "off",
						placeholder: "optional"
					}, null, 8, ["id"]), [[vModelText, usd.value]]), createBaseVNode("span", { class: "affix" }, "USD")])], 8, ["for"]),
					createBaseVNode("label", { for: props.idp + "-rate" }, [createTextVNode("1 ZEC ="), createBaseVNode("div", { class: "input-affix" }, [withDirectives(createBaseVNode("input", {
						id: props.idp + "-rate",
						"onUpdate:modelValue": _cache[1] || (_cache[1] = ($event) => rate.value = $event),
						class: "num",
						inputmode: "decimal",
						autocomplete: "off",
						placeholder: "rate"
					}, null, 8, ["id"]), [[vModelText, rate.value]]), createBaseVNode("span", { class: "affix" }, "USD")])], 8, ["for"]),
					createBaseVNode("button", {
						id: props.idp + "-getrate",
						type: "button",
						class: "btn btn-sm",
						disabled: busy.value,
						onClick: getRate
					}, [createVNode(_sfc_main$68, { name: "coin" }), createBaseVNode("span", null, toDisplayString(busy.value ? "Getting…" : "Get rate"), 1)], 8, ["id", "disabled"])
				]),
				note.value ? (openBlock(), createElementBlock("p", {
					key: 0,
					id: props.idp + "-rate-note",
					class: "card-note"
				}, toDisplayString(note.value), 9, ["id"])) : createCommentVNode("", true),
				approx.value ? (openBlock(), createElementBlock("p", {
					key: 1,
					id: props.idp + "-approx",
					class: "card-note"
				}, toDisplayString(zecAmount.value) + " ZEC ≈ $" + toDisplayString(approx.value) + " at this rate. The deal is in ZEC; the USD figure is not part of it.", 9, ["id"])) : createCommentVNode("", true)
			]);
		};
	}
}, [["__scopeId", "data-v-5412e327"]]);
// src/views/HomeView.vue
var _sfc_main$12 = {
	__name: "HomeView",
	setup(__props) {
		const askNotify = /* @__PURE__ */ ref(notifySupported() && Notification.permission === "default");
		async function notifyYes() {
			askNotify.value = false;
			await setNotify(true);
		}
		function notifyNo() {
			askNotify.value = false;
		}
		const name = /* @__PURE__ */ ref("");
		const me = computed(() => st.prof && st.prof.profile ? st.prof.profile.nick : null);
		async function saveName() {
			const n = name.value.trim().replace(/^@/, "").toLowerCase();
			if (!/^[a-z][a-z0-9_]{2,31}$/.test(n)) {
				notice("A name is 3–32 letters a–z, digits or _, starting with a letter.", true);
				return;
			}
			if (await request("/api/profile", { nick: n })) name.value = "";
		}
		const showAddr = /* @__PURE__ */ ref(false);
		const faucetZat = /* @__PURE__ */ ref(null);
		const faucetBusy = /* @__PURE__ */ ref(false);
		const faucetDone = /* @__PURE__ */ ref(false);
		const faucetFrom = /* @__PURE__ */ ref(0);
		faucetInfo().then((z) => {
			faucetZat.value = z;
		});
		async function getCoins() {
			if (!w.value || !w.value.ua) return;
			faucetBusy.value = true;
			try {
				faucetFrom.value = w.value.balance_zat || 0;
				await faucet(w.value.ua);
				faucetDone.value = true;
				notice("Free test coins requested.");
			} catch (e) {
				notice("No test coins right now: " + e.message, true);
			} finally {
				faucetBusy.value = false;
			}
		}
		const buying = /* @__PURE__ */ ref(false);
		const w = computed(() => st.wallet);
		const f = /* @__PURE__ */ ref({
			seller: "",
			what: "",
			price: "",
			days: 30
		});
		const usdBox = /* @__PURE__ */ ref(null);
		const sellerErr = /* @__PURE__ */ ref("");
		const starting = /* @__PURE__ */ ref(false);
		/** Start deal: check the seller before asking, and keep the form values if anything goes wrong.
		*  A nick must be in the directory; a 64-hex ID is taken as given. */
		async function startDeal() {
			if (starting.value) return;
			sellerErr.value = "";
			const seller = f.value.seller.trim().replace(/^@/, "").toLowerCase();
			if (!seller) {
				sellerErr.value = "Who are you buying from? Type their name.";
				return;
			}
			const byId = /^[0-9a-f]{64}$/.test(seller);
			if (!byId && !/^[a-z][a-z0-9_]{2,31}$/.test(seller)) {
				sellerErr.value = "A seller is a name like @anna (3–32 letters, digits or _), or a 64-character ID.";
				return;
			}
			starting.value = true;
			try {
				if (!byId) {
					let found;
					try {
						found = ((await api("GET", "/api/search?q=" + encodeURIComponent(seller))).results || []).some((x) => x.nick === seller);
					} catch (e) {
						sellerErr.value = "Could not check the directory: " + e.message;
						return;
					}
					if (!found) {
						sellerErr.value = "No one with that name is in the directory. Check the spelling, or ask them for their ID.";
						return;
					}
				}
				if (await request("/api/start", {
					...byId ? { peer: seller } : { nick: seller },
					title: f.value.what,
					amount: f.value.price.trim().replace(",", "."),
					days: Math.min(365, Math.max(1, Math.round(Number(f.value.days) || 30)))
				})) {
					f.value = {
						seller: "",
						what: "",
						price: "",
						days: 30
					};
					if (usdBox.value) usdBox.value.clear();
					buying.value = false;
				} else sellerErr.value = "The deal did not start. Check the name and your connection, then try again.";
			} finally {
				starting.value = false;
			}
		}
		function cancelDeal() {
			buying.value = false;
			sellerErr.value = "";
		}
		async function retryWallet() {
			st.walletError = null;
			await loadWallet();
		}
		watch(() => st.buyFrom, (b) => {
			if (!b) return;
			f.value = {
				...f.value,
				seller: b.seller
			};
			buying.value = true;
			st.buyFrom = null;
			nextTick(() => {
				const x = document.getElementById("start-what");
				if (x) {
					x.scrollIntoView({ block: "center" });
					x.focus();
				}
			});
		}, { immediate: true });
		async function judge(c) {
			await request("/api/escrow/case-accept", { link: c.link });
		}
		/** Say no to a case: local only, nothing is sent; the buyer picks someone else. */
		async function noCase(c) {
			try {
				await api("POST", "/api/escrow/case-decline", { link: c.link });
				await refresh();
				notice("Declined. Nothing is sent. Without you no money can go into their safe; they can start again with another arbiter.");
			} catch (e) {
				notice(e.message, true);
			}
		}
		/** Hide an invitation here (nothing is sent); with `block`, every one from that person. */
		const blocking = /* @__PURE__ */ ref(null);
		async function decline(inv, block) {
			if (block && blocking.value !== inv.deal) {
				blocking.value = inv.deal;
				return;
			}
			blocking.value = null;
			try {
				await api("POST", "/api/invitation/decline", {
					deal: inv.deal,
					block
				});
				st.invites = (st.invites || []).filter((x) => x.deal !== inv.deal && !(block && x.buyer === inv.buyer));
				await refresh();
				notice(block ? "Blocked. You won’t see their requests again." : "Hidden. They are not told.");
			} catch (e) {
				notice(e.message, true);
			}
		}
		async function accept(inv) {
			await request("/api/invitation/accept", { deal: inv.deal });
		}
		const deals = computed(() => st.deals.filter((d) => !hiddenLink(d) && !st.cases.some((c) => c.link === d.deal)));
		function open(d) {
			select(d.deal);
			go("deals");
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				id: "view-home",
				class: "view view-page",
				"aria-labelledby": "home-h"
			}, [createBaseVNode("div", { class: "page home" }, [
				createBaseVNode("header", { class: "page-head" }, [createBaseVNode("h1", { id: "home-h" }, toDisplayString(me.value ? "Hi, @" + me.value : "Welcome"), 1), createBaseVNode("p", { class: "sub" }, "Buy and sell safely: the money waits in a shared safe until the buyer gets what they paid for.")]),
				(openBlock(true), createElementBlock(Fragment, null, renderList(unref(st).cases, (c) => {
					return openBlock(), createElementBlock("section", {
						key: c.link,
						class: "card home-card attn home-case"
					}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "scale" }), createBaseVNode("h3", null, "Be the arbiter for " + toDisplayString(unref(personName)(c.buyer_nick, c.buyer)) + " and " + toDisplayString(unref(personName)(c.seller_nick, c.seller)) + "?", 1)]), createBaseVNode("div", { class: "card-body" }, [
						createBaseVNode("p", { class: "hint" }, toDisplayString(unref(personName)(c.buyer_nick, c.buyer)) + " buys from " + toDisplayString(unref(personName)(c.seller_nick, c.seller)) + " for " + toDisplayString(c.amount) + " ZEC. If they disagree, you decide who gets the money. You never hold the money and can’t take it. Nothing to do unless someone opens a dispute.", 1),
						createBaseVNode("p", { class: "hint" }, "You don’t see what they trade or what they write to each other unless there is a dispute. There is no fee for this in this version."),
						createBaseVNode("div", { class: "home-actions" }, [createVNode(_sfc_main$61, {
							cls: "btn btn-primary",
							label: "Accept",
							icon: "handshake",
							onClick: ($event) => judge(c)
						}, null, 8, ["onClick"]), createVNode(_sfc_main$61, {
							cls: "btn home-case-decline",
							label: "Decline",
							title: "Nothing is sent; without you no money can go into their safe",
							onClick: ($event) => noCase(c)
						}, null, 8, ["onClick"])])
					])]);
				}), 128)),
				(openBlock(true), createElementBlock(Fragment, null, renderList(unref(st).invites, (inv) => {
					return openBlock(), createElementBlock("section", {
						key: inv.deal,
						class: "card home-card attn home-invite"
					}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "chat" }), createBaseVNode("h3", null, toDisplayString(unref(personName)(inv.nick, inv.buyer)) + " sent you a private request", 1)]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "hint" }, "Open it to see what it is. Only you can read it. Nothing is agreed or paid yet."), createBaseVNode("div", { class: "home-actions" }, [
						createVNode(_sfc_main$61, {
							cls: "btn btn-primary",
							label: "Open chat with " + unref(personName)(inv.nick, inv.buyer),
							icon: "chat",
							onClick: ($event) => accept(inv)
						}, null, 8, ["label", "onClick"]),
						createVNode(_sfc_main$61, {
							cls: "btn home-decline",
							label: "Not interested",
							onClick: ($event) => decline(inv, false)
						}, null, 8, ["onClick"]),
						createVNode(_sfc_main$61, {
							cls: "btn btn-sm home-block",
							label: blocking.value === inv.deal ? "Yes, block " + unref(personName)(inv.nick, inv.buyer) : "Block",
							title: "Hide every request from this person",
							onClick: ($event) => decline(inv, true)
						}, null, 8, ["label", "onClick"]),
						blocking.value === inv.deal ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							cls: "btn btn-sm",
							label: "Cancel",
							onClick: _cache[0] || (_cache[0] = ($event) => blocking.value = null)
						})) : createCommentVNode("", true)
					])])]);
				}), 128)),
				deals.value.length ? (openBlock(), createElementBlock("section", {
					key: 0,
					id: "home-deals",
					class: "card home-card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "deals" }), createBaseVNode("h3", null, "My deals")]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("ul", {
					class: "home-list",
					role: "list"
				}, [(openBlock(true), createElementBlock(Fragment, null, renderList(deals.value, (d) => {
					return openBlock(), createElementBlock("li", { key: d.deal }, [createBaseVNode("button", {
						type: "button",
						class: "home-deal",
						onClick: ($event) => open(d)
					}, [
						createVNode(_sfc_main$67, { text: unref(caseTitle)(d) || d.peer }, null, 8, ["text"]),
						createBaseVNode("span", { class: "hd-main" }, [createBaseVNode("span", { class: "hd-title" }, toDisplayString(unref(caseTitle)(d) || "Deal"), 1), createBaseVNode("span", { class: "hd-sub" }, toDisplayString(d.link ? "you judge · chat with the " + d.link.side + "," : d.role === "buyer" ? "buying from" : "selling to") + " " + toDisplayString(unref(personName)(d.peer_nick, d.peer)), 1)]),
						createBaseVNode("span", { class: normalizeClass({
							"hd-status": true,
							attn: unref(dealStatus)(d).attn
						}) }, toDisplayString(unref(dealStatus)(d).text), 3)
					], 8, ["onClick"])]);
				}), 128))])])])) : createCommentVNode("", true),
				askNotify.value && unref(st).prof ? (openBlock(), createElementBlock("section", {
					key: 1,
					id: "home-notify",
					class: "card home-card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "chat" }), createBaseVNode("h3", null, "Get notified about new messages?")]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "hint" }, "A notification on this device when someone writes to you or sends a deal request. It says who wrote, never what. You can change it in Profile."), createBaseVNode("div", { class: "home-actions" }, [createVNode(_sfc_main$61, {
					id: "home-notify-yes",
					cls: "btn btn-primary",
					label: "Turn on",
					icon: "check",
					onClick: notifyYes
				}), createVNode(_sfc_main$61, {
					id: "home-notify-no",
					cls: "btn",
					label: "Not now",
					onClick: notifyNo
				})])])])) : createCommentVNode("", true),
				unref(st).prof && !me.value ? (openBlock(), createElementBlock("section", {
					key: 2,
					id: "home-name",
					class: "card home-card attn"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "user" }), createBaseVNode("h3", null, "What should people call you?")]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "hint" }, "Others will find you by this name."), createBaseVNode("div", { class: "inline-form" }, [createBaseVNode("div", { class: "input-affix pre" }, [createBaseVNode("span", { class: "affix" }, "@"), withDirectives(createBaseVNode("input", {
					id: "home-nick",
					"onUpdate:modelValue": _cache[1] || (_cache[1] = ($event) => name.value = $event),
					placeholder: "your name, e.g. alice",
					autocomplete: "off",
					spellcheck: "false",
					maxlength: "32",
					"aria-label": "Your name",
					onKeydown: withKeys(saveName, ["enter"])
				}, null, 544), [[vModelText, name.value]])]), createVNode(_sfc_main$61, {
					id: "home-save-name",
					cls: "btn btn-primary",
					label: "Save name",
					onClick: saveName
				})])])])) : createCommentVNode("", true),
				unref(escrowOn) ? (openBlock(), createElementBlock("section", {
					key: 3,
					id: "home-money",
					class: "card home-card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "bank" }), createBaseVNode("h3", null, "My money")]), createBaseVNode("div", { class: "card-body" }, [!w.value && unref(st).walletError ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("div", {
					class: "alert",
					role: "alert"
				}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, "Your wallet is created with your account, but it did not load: " + toDisplayString(unref(st).walletError), 1)]), createVNode(_sfc_main$61, {
					cls: "btn btn-sm",
					label: "Retry",
					onClick: retryWallet
				})], 64)) : !w.value ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("p", { class: "hint" }, "Your wallet is created with your account. The address to receive test ZEC appears here as soon as it loads."), createBaseVNode("div", { class: "skeleton sk-line" })], 64)) : !w.value.exists ? (openBlock(), createElementBlock("p", {
					key: 2,
					class: "hint"
				}, "Your wallet is created with your account. The address to receive test ZEC will appear here.")) : (openBlock(), createElementBlock(Fragment, { key: 3 }, [
					createBaseVNode("div", { class: "home-balance" }, [createBaseVNode("span", {
						id: "home-bal",
						class: "n"
					}, toDisplayString(w.value.balance != null ? w.value.balance : "…"), 1), createBaseVNode("span", { class: "u" }, "ZEC")]),
					w.value.error ? (openBlock(), createElementBlock("p", {
						key: 0,
						class: "hint"
					}, "Balance not available right now.")) : createCommentVNode("", true),
					w.value.network === "main" ? (openBlock(), createElementBlock("p", {
						key: 1,
						id: "home-mainnet",
						class: "hint"
					}, "Real ZEC on the Zcash mainnet. This is early software without an outside audit: a deal holds at most 0.1 ZEC, and keep only small amounts here.")) : createCommentVNode("", true),
					faucetZat.value && w.value.network !== "main" && !faucetDone.value ? (openBlock(), createBlock(_sfc_main$61, {
						key: 2,
						id: "home-faucet",
						cls: "btn btn-primary",
						label: faucetBusy.value ? "Sending…" : "Get free test coins",
						icon: "coin",
						disabled: faucetBusy.value,
						title: "This test version gives you free test ZEC to try a deal. The gateway learns your wallet address.",
						onClick: getCoins
					}, null, 8, ["label", "disabled"])) : createCommentVNode("", true),
					!faucetZat.value && w.value.network !== "main" ? (openBlock(), createElementBlock("p", {
						key: 3,
						id: "home-faucet-public",
						class: "hint"
					}, "Free test coins: open faucet.testnet.valargroup.dev or fauzec.com in your browser and paste your address from “Add money”.")) : createCommentVNode("", true),
					faucetDone.value && !(unref(st).deals || []).length ? (openBlock(), createElementBlock("p", {
						key: 4,
						class: "hint"
					}, toDisplayString((w.value.balance_zat || 0) > faucetFrom.value ? "Test coins arrived. You can start a deal." : "Free test coins are on the way. They show up here in a few minutes."), 1)) : createCommentVNode("", true),
					!showAddr.value ? (openBlock(), createBlock(_sfc_main$61, {
						key: 5,
						id: "home-add",
						cls: faucetZat.value && w.value.network !== "main" ? "btn" : "btn btn-primary",
						label: "Add money",
						icon: "plus",
						onClick: _cache[2] || (_cache[2] = ($event) => showAddr.value = true)
					}, null, 8, ["cls"])) : createCommentVNode("", true),
					showAddr.value ? (openBlock(), createElementBlock("div", {
						key: 6,
						id: "home-addr",
						class: "home-addr"
					}, [
						w.value.network !== "main" ? (openBlock(), createElementBlock("p", {
							key: 0,
							class: "hint"
						}, "This is a test version: use free test coins only. Never send real ZEC here.")) : (openBlock(), createElementBlock("p", { key: 1 }, "Send ZEC (Zcash) to this address from any Zcash wallet or exchange. It shows up here in a few minutes. Don’t have ZEC yet? Buy it on an exchange that lists Zcash, then withdraw it to this address.")),
						w.value.network !== "main" ? (openBlock(), createElementBlock("p", { key: 2 }, "Send test ZEC to this address from a test wallet or faucet. It shows up here in a few minutes.")) : createCommentVNode("", true),
						createVNode(_sfc_main$14, {
							id: "home-qr",
							text: "zcash:" + w.value.ua,
							label: "Scan with a Zcash wallet to send money here"
						}, null, 8, ["text"]),
						createBaseVNode("code", { class: "mono" }, toDisplayString(w.value.ua), 1),
						createVNode(_sfc_main$61, {
							cls: "btn btn-sm",
							label: "Copy address",
							icon: "copy",
							onClick: _cache[3] || (_cache[3] = ($event) => unref(copy)(w.value.ua, "Address"))
						}),
						createVNode(_sfc_main$61, {
							id: "home-add-done",
							cls: "btn btn-sm",
							label: "Close",
							onClick: _cache[4] || (_cache[4] = ($event) => showAddr.value = false)
						})
					])) : createCommentVNode("", true)
				], 64))])])) : createCommentVNode("", true),
				me.value ? (openBlock(), createElementBlock("section", {
					key: 4,
					id: "home-sell",
					class: "card home-card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "coin" }), createBaseVNode("h3", null, "Selling something?")]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "hint" }, [
					createTextVNode("Tell the buyer your name: "),
					createBaseVNode("strong", null, "@" + toDisplayString(me.value), 1),
					createTextVNode(". They start the deal, and it shows up here for you.")
				]), createVNode(_sfc_main$61, {
					cls: "btn btn-sm",
					label: "Copy my name",
					icon: "copy",
					onClick: _cache[5] || (_cache[5] = ($event) => unref(copy)("@" + me.value, "Name"))
				})])])) : createCommentVNode("", true),
				!deals.value.length || buying.value ? (openBlock(), createElementBlock("section", {
					key: 5,
					id: "home-start",
					class: "card home-card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "plus" }), createBaseVNode("h3", null, "Buy something")]), createBaseVNode("div", { class: "card-body" }, [
					createBaseVNode("div", { class: "home-form" }, [
						createBaseVNode("label", null, [createTextVNode("Seller’s name"), createBaseVNode("div", { class: "input-affix pre" }, [createBaseVNode("span", { class: "affix" }, "@"), withDirectives(createBaseVNode("input", {
							id: "start-seller",
							"onUpdate:modelValue": _cache[6] || (_cache[6] = ($event) => f.value.seller = $event),
							placeholder: "their name",
							autocomplete: "off",
							spellcheck: "false"
						}, null, 512), [[vModelText, f.value.seller]])])]),
						createBaseVNode("label", null, [createTextVNode("What are you buying?"), withDirectives(createBaseVNode("input", {
							id: "start-what",
							"onUpdate:modelValue": _cache[7] || (_cache[7] = ($event) => f.value.what = $event),
							placeholder: "e.g. a used laptop",
							maxlength: "200"
						}, null, 512), [[vModelText, f.value.what]])]),
						createBaseVNode("label", null, [createTextVNode("Price"), createBaseVNode("div", { class: "input-affix" }, [withDirectives(createBaseVNode("input", {
							id: "start-price",
							"onUpdate:modelValue": _cache[8] || (_cache[8] = ($event) => f.value.price = $event),
							inputmode: "decimal",
							placeholder: "1.5"
						}, null, 512), [[vModelText, f.value.price]]), createBaseVNode("span", { class: "affix" }, "ZEC")])]),
						createVNode(UsdPrice_default, {
							ref_key: "usdBox",
							ref: usdBox,
							modelValue: f.value.price,
							"onUpdate:modelValue": _cache[9] || (_cache[9] = ($event) => f.value.price = $event),
							idp: "start"
						}, null, 8, ["modelValue"]),
						createBaseVNode("label", null, [createTextVNode("Delivered within"), createBaseVNode("div", { class: "input-affix" }, [withDirectives(createBaseVNode("input", {
							id: "start-days",
							"onUpdate:modelValue": _cache[10] || (_cache[10] = ($event) => f.value.days = $event),
							type: "number",
							min: "1",
							max: "365",
							inputmode: "numeric"
						}, null, 512), [[vModelText, f.value.days]]), createBaseVNode("span", { class: "affix" }, "days")])])
					]),
					createBaseVNode("p", { class: "hint" }, toDisplayString(unref(st).info && unref(st).info.node ? "Next the seller accepts your price in a private chat. No arbiter is needed: if you two disagree, the forum network draws one by lot." : "Next the seller accepts your price in a private chat, and you pick an arbiter you both trust (they only step in if you disagree)."), 1),
					sellerErr.value ? (openBlock(), createElementBlock("p", {
						key: 0,
						class: "alert",
						role: "alert"
					}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(sellerErr.value), 1)])) : createCommentVNode("", true),
					createBaseVNode("div", { class: "inline-form" }, [createVNode(_sfc_main$61, {
						id: "start-go",
						cls: "btn btn-primary",
						label: starting.value ? "Starting…" : "Start deal",
						icon: "handshake",
						disabled: starting.value,
						onClick: startDeal
					}, null, 8, ["label", "disabled"]), buying.value || starting.value || sellerErr.value ? (openBlock(), createBlock(_sfc_main$61, {
						key: 0,
						cls: "btn",
						label: "Cancel",
						onClick: cancelDeal
					})) : createCommentVNode("", true)])
				])])) : createCommentVNode("", true),
				deals.value.length && !buying.value ? (openBlock(), createElementBlock("p", {
					key: 6,
					class: "home-more"
				}, [createVNode(_sfc_main$61, {
					id: "home-buy",
					cls: "btn",
					label: "Buy something new",
					icon: "plus",
					onClick: _cache[11] || (_cache[11] = ($event) => buying.value = true)
				})])) : createCommentVNode("", true)
			])]);
		};
	}
};
// src/views/SearchView.vue
var _sfc_main$11 = {
	__name: "SearchView",
	setup(__props) {
		const q = /* @__PURE__ */ ref(null);
		let timer = null;
		function onInput() {
			clearTimeout(timer);
			timer = setTimeout(() => runSearch(st.search.input), 220);
		}
		onMounted(() => q.value.focus());
		const s = st.search;
		const ident = (n, one, many) => n + " " + (n === 1 ? one : many);
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				id: "view-search",
				class: "view view-page",
				"aria-labelledby": "search-h"
			}, [createBaseVNode("div", { class: "page" }, [
				createBaseVNode("header", { class: "page-head" }, [createBaseVNode("h1", { id: "search-h" }, "Search"), createBaseVNode("p", { class: "sub" }, "Find a counterparty by username or ID in the deal directory (chat keys, separate from governance identities). Every record's signature is checked by ZBOND before it is shown.")]),
				createBaseVNode("div", { class: "search-box" }, [
					createVNode(_sfc_main$68, { name: "search" }),
					createBaseVNode("label", {
						for: "q",
						class: "visually-hidden"
					}, "Username or ID"),
					withDirectives(createBaseVNode("input", {
						id: "q",
						ref_key: "q",
						ref: q,
						"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => unref(s).input = $event),
						type: "search",
						autocomplete: "off",
						spellcheck: "false",
						maxlength: "64",
						placeholder: "@username, or an ID (at least 8 hex characters)",
						onInput
					}, null, 544), [[vModelText, unref(s).input]])
				]),
				createBaseVNode("div", {
					id: "search-out",
					class: "search-out",
					"aria-live": "polite"
				}, [unref(s).loading && !unref(s).data ? (openBlock(), createElementBlock(Fragment, { key: 0 }, renderList(3, (i) => {
					return createBaseVNode("div", {
						key: i,
						class: "skeleton sk-card"
					});
				}), 64)) : unref(s).data && unref(s).data.error ? (openBlock(), createElementBlock("div", {
					key: 1,
					class: "alert",
					role: "alert"
				}, [
					createVNode(_sfc_main$68, { name: "warn" }),
					createBaseVNode("span", null, toDisplayString(unref(s).data.error), 1),
					createVNode(_sfc_main$61, {
						cls: "btn btn-sm",
						label: "Retry",
						onClick: _cache[1] || (_cache[1] = ($event) => unref(runSearch)(unref(s).q))
					})
				])) : unref(s).data ? (openBlock(), createElementBlock(Fragment, { key: 2 }, [
					createBaseVNode("div", { class: "res-meta" }, [
						createBaseVNode("span", { class: "tnum" }, toDisplayString(ident(unref(s).data.results.length, "verified result", "verified results")), 1),
						createBaseVNode("span", { class: "sep" }),
						createBaseVNode("span", null, toDisplayString(unref(s).data.query ? unref(s).data.id_search ? "nick or ID prefix “" + unref(s).data.query + "”" : "nick prefix “" + unref(s).data.query + "”" : "whole directory"), 1),
						createBaseVNode("span", { class: "sep" }),
						createBaseVNode("span", { class: "tnum" }, toDisplayString(unref(s).data.total_records) + " records checked", 1)
					]),
					!unref(s).data.results.length && !unref(s).data.invalid.length ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "search-empty"
					}, [
						createVNode(_sfc_main$68, { name: "search" }),
						createBaseVNode("strong", null, toDisplayString(unref(s).data.query ? "Nothing found for “" + unref(s).data.query + "”" : "No one found"), 1),
						createBaseVNode("span", null, toDisplayString(unref(s).data.query && /^[0-9a-f]{1,7}$/.test(unref(s).data.query) ? "ID search needs at least 8 hex characters." : "Usernames are lowercase letters, digits and _. Ask your counterparty for their ID."), 1),
						createVNode(_sfc_main$61, {
							cls: "btn btn-sm",
							label: "Search again",
							onClick: _cache[2] || (_cache[2] = ($event) => unref(runSearch)(unref(s).q))
						})
					])) : createCommentVNode("", true),
					(openBlock(true), createElementBlock(Fragment, null, renderList(unref(s).data.results, (x) => {
						return openBlock(), createElementBlock("article", {
							key: x.id,
							class: normalizeClass({
								res: true,
								conflict: x.conflict.length
							})
						}, [
							createVNode(_sfc_main$67, {
								text: x.nick,
								cls: x.me ? "av-inv" : ""
							}, null, 8, ["text", "cls"]),
							createBaseVNode("div", { class: "res-main" }, [
								createBaseVNode("div", { class: "res-name" }, [
									createBaseVNode("strong", null, "@" + toDisplayString(x.nick), 1),
									createVNode(_sfc_main$30, {
										text: "Signature verified",
										cls: "badge-quiet",
										icon: "badge"
									}),
									x.me ? (openBlock(), createBlock(_sfc_main$30, {
										key: 0,
										text: "You",
										cls: "badge-solid"
									})) : createCommentVNode("", true)
								]),
								unref(s).data.id_search && x.id.startsWith(unref(s).data.query) ? (openBlock(), createElementBlock("div", {
									key: 0,
									class: "res-id"
								}, [createBaseVNode("b", null, toDisplayString(x.id.slice(0, unref(s).data.query.length)), 1), createTextVNode(toDisplayString(x.id.slice(unref(s).data.query.length)), 1)])) : (openBlock(), createElementBlock("div", {
									key: 1,
									class: "res-id"
								}, toDisplayString(x.id), 1)),
								createBaseVNode("div", { class: "res-fp" }, [createBaseVNode("span", { class: "l" }, "chat key"), createVNode(_sfc_main$23, { fp: x.fp }, null, 8, ["fp"])]),
								createBaseVNode("div", { class: "res-sub" }, [
									createBaseVNode("span", null, "Profile since " + toDisplayString(unref(fmtDate)(x.created_at)), 1),
									x.deals_with ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("span", { class: "sep" }), createBaseVNode("span", { class: "tnum" }, toDisplayString(ident(x.deals_with, "deal", "deals")) + " with you", 1)], 64)) : createCommentVNode("", true),
									x.superseded ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [createBaseVNode("span", { class: "sep" }), createBaseVNode("span", null, toDisplayString(ident(x.superseded, "older record", "older records")), 1)], 64)) : createCommentVNode("", true)
								])
							]),
							createBaseVNode("div", { class: "res-actions" }, [createVNode(_sfc_main$61, {
								cls: "btn btn-sm",
								label: "Copy ID",
								icon: "copy",
								onClick: ($event) => unref(copy)(x.id, "ID")
							}, null, 8, ["onClick"]), !x.me ? (openBlock(), createBlock(_sfc_main$61, {
								key: 0,
								cls: "btn btn-sm btn-primary",
								label: "Start deal",
								icon: "handshake",
								onClick: ($event) => unref(openDealDialog)({
									id: x.id,
									nick: x.nick,
									conflict: x.conflict.length,
									fp: x.fp
								})
							}, null, 8, ["onClick"])) : createCommentVNode("", true)]),
							x.conflict.length ? (openBlock(), createElementBlock("div", {
								key: 0,
								class: "res-warn"
							}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("div", null, [
								createBaseVNode("strong", null, "Nick conflict. "),
								createTextVNode("@" + toDisplayString(x.nick) + " is also claimed by " + toDisplayString(ident(x.conflict.length, "other identity", "other identities")) + ". This demo directory has no consensus on who owns a name — confirm the full ID with your counterparty over another channel.", 1),
								(openBlock(true), createElementBlock(Fragment, null, renderList(x.conflict, (o) => {
									return openBlock(), createElementBlock("div", {
										key: o,
										class: "mono"
									}, toDisplayString(o), 1);
								}), 128))
							])])) : createCommentVNode("", true)
						], 2);
					}), 128)),
					unref(s).data.invalid.length || unref(s).data.unreadable.length ? (openBlock(), createElementBlock(Fragment, { key: 1 }, [
						createBaseVNode("div", { class: "section-label" }, "Records that failed verification"),
						(openBlock(true), createElementBlock(Fragment, null, renderList(unref(s).data.invalid, (x, i) => {
							return openBlock(), createElementBlock("article", {
								key: i,
								class: "res invalid"
							}, [createBaseVNode("span", { class: "avatar av-dash" }, [createVNode(_sfc_main$68, { name: "warn" })]), createBaseVNode("div", { class: "res-main" }, [
								createBaseVNode("div", { class: "res-name" }, [createBaseVNode("strong", null, toDisplayString(x.nick ? "Claims @" + x.nick : "Unnamed record"), 1), createVNode(_sfc_main$30, {
									text: "Not verified · " + x.code,
									cls: "badge-alert",
									icon: "warn"
								}, null, 8, ["text"])]),
								createBaseVNode("div", { class: "res-sub" }, toDisplayString(x.reason) + ". It is shown so nothing is hidden from you — do not trust it.", 1),
								x.id ? (openBlock(), createElementBlock("div", {
									key: 0,
									class: "res-id"
								}, "claims ID " + toDisplayString(x.id), 1)) : createCommentVNode("", true),
								createBaseVNode("div", { class: "res-id" }, "file " + toDisplayString(x.file), 1)
							])]);
						}), 128)),
						unref(s).data.unreadable.length ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "alert"
						}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, toDisplayString(ident(unref(s).data.unreadable.length, "unreadable record", "unreadable records")) + " in the directory (no nick or ID could be read): " + toDisplayString(unref(s).data.unreadable.join(", ")), 1)])) : createCommentVNode("", true)
					], 64)) : createCommentVNode("", true)
				], 64)) : createCommentVNode("", true)])
			])]);
		};
	}
};
// src/passkey.js
var b64u = (u8) => btoa(String.fromCharCode(...u8)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
function unb64u(s) {
	s = String(s).replace(/-/g, "+").replace(/_/g, "/");
	while (s.length % 4) s += "=";
	return Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
}
var supported = () => !!(globalThis.PublicKeyCredential && navigator.credentials);
/** {registered, fp, offered, usable_here} from zbondd, refreshed with load(). */
var pk = /* @__PURE__ */ reactive({
	loaded: false,
	registered: false,
	fp: null,
	offered: null,
	usable_here: false
});
async function load() {
	try {
		Object.assign(pk, await api("GET", "/api/passkey"), { loaded: true });
	} catch (_) {
		pk.loaded = true;
	}
}
/** Makes a passkey (ES256, user verification) and offers it to zbondd → the check words to compare in the console. */
async function offer() {
	const rpId = location.hostname;
	const cred = await navigator.credentials.create({ publicKey: {
		rp: {
			name: "ZBOND",
			id: rpId
		},
		user: {
			id: crypto.getRandomValues(/* @__PURE__ */ new Uint8Array(16)),
			name: "zbond@" + rpId,
			displayName: "ZBOND desktop"
		},
		challenge: crypto.getRandomValues(/* @__PURE__ */ new Uint8Array(32)),
		pubKeyCredParams: [{
			type: "public-key",
			alg: -7
		}],
		authenticatorSelection: {
			userVerification: "required",
			residentKey: "preferred"
		},
		attestation: "none",
		timeout: 12e4
	} });
	if (!cred) throw new Error("passkey: not created");
	const r = cred.response;
	if (r.getPublicKeyAlgorithm && r.getPublicKeyAlgorithm() !== -7) throw new Error("passkey: the authenticator offers no ES256 key");
	const spki = r.getPublicKey && r.getPublicKey();
	if (!spki) throw new Error("passkey: this browser does not expose the public key");
	const j = await api("POST", "/api/passkey/offer", {
		id: b64u(new Uint8Array(cred.rawId)),
		spki: b64u(new Uint8Array(spki)),
		rpId
	});
	await load();
	return j.fp;
}
/** The full text and check words of confirmation `id`, with a fresh challenge for it. */
async function review(id) {
	return api("GET", "/api/passkey/challenge?id=" + encodeURIComponent(id));
}
/** Signs challenge `c` (from review) and approves (or declines) confirmation `id` with it. */
async function decide(id, c, approve) {
	const cred = await navigator.credentials.get({ publicKey: {
		challenge: unb64u(c.challenge),
		rpId: c.rpId,
		allowCredentials: [{
			type: "public-key",
			id: unb64u(c.credId)
		}],
		userVerification: "required",
		timeout: 12e4
	} });
	if (!cred) throw new Error("passkey: cancelled");
	const r = cred.response;
	return api("POST", "/api/passkey/approve", {
		id,
		approve,
		assertion: {
			id: b64u(new Uint8Array(cred.rawId)),
			authData: b64u(new Uint8Array(r.authenticatorData)),
			clientData: b64u(new Uint8Array(r.clientDataJSON)),
			sig: b64u(new Uint8Array(r.signature))
		}
	});
}
// src/views/ProfileView.vue
var _sfc_main$10 = {
	__name: "ProfileView",
	setup(__props) {
		const SW = "ZBOND window";
		const notifs = /* @__PURE__ */ ref(false);
		const pkMsg = /* @__PURE__ */ ref("");
		const pkBusy = /* @__PURE__ */ ref(false);
		load();
		async function setUpPasskey() {
			pkMsg.value = "";
			pkBusy.value = true;
			try {
				const fp = await offer();
				pkMsg.value = "Check words " + fp + ". Type  passkey yes  in the ZBOND window to use it.";
				const until = Date.now() + 3e5;
				const t = setInterval(async () => {
					await load();
					if (pk.registered || Date.now() > until) {
						clearInterval(t);
						if (pk.registered) pkMsg.value = "";
					}
				}, 3e3);
			} catch (e) {
				pkMsg.value = e.message;
			} finally {
				pkBusy.value = false;
			}
		}
		const priv = /* @__PURE__ */ ref({
			onTor: false,
			onion: null,
			proxied: false
		});
		privacyInfo().then((p) => {
			priv.value = {
				...priv.value,
				...p
			};
		});
		async function toggleNotify() {
			notifs.value = await setNotify(!notifs.value);
			if (!notifs.value && notifySupported() && Notification.permission === "denied") notice("Your browser blocks notifications for this site: allow them in the site settings, then try again.", true);
			else notice(notifs.value ? "Notifications on: you get one when someone writes to you." : "Notifications off.");
		}
		const showAddr = /* @__PURE__ */ ref(false);
		onMounted(() => {
			notifs.value = notifyOn();
		});
		onMounted(loadWallet);
		setInterval(() => {
			if (document.getElementById("profile-wallet")) loadWallet();
		}, 15e3);
		/** The name card could not be read: say so and offer another try instead of two empty skeletons. */
		async function retryProfile() {
			st.profError = null;
			await loadProfile();
		}
		const nick = /* @__PURE__ */ ref("");
		const showSend = /* @__PURE__ */ ref(false);
		const sendTo = /* @__PURE__ */ ref("");
		const sendZec = /* @__PURE__ */ ref("");
		async function sendOut() {
			const z = Number(String(sendZec.value).replace(",", "."));
			if (!(z > 0) || !sendTo.value.trim()) {
				notice("Enter the address and an amount above zero.", true);
				return;
			}
			const zat = Math.round(z * 1e8);
			if (await request("/api/wallet/send", {
				to: sendTo.value.trim(),
				zat
			})) {
				showSend.value = false;
				sendTo.value = "";
				sendZec.value = "";
				loadWallet();
			}
		}
		async function publish() {
			const n = nick.value.trim().replace(/^@/, "").toLowerCase();
			if (!/^[a-z][a-z0-9_]{2,31}$/.test(n)) {
				notice("Username: 3–32 characters, a–z, 0–9 and _, starting with a letter.", true);
				return;
			}
			if (await request("/api/profile", { nick: n })) nick.value = "";
		}
		const panicAsk = /* @__PURE__ */ ref(false);
		async function panic() {
			if (await request("/api/erase", {})) panicAsk.value = false;
		}
		const blocked = /* @__PURE__ */ ref([]);
		async function loadBlocked() {
			try {
				blocked.value = await api("GET", "/api/blocked");
			} catch (e) {
				blocked.value = [];
			}
		}
		async function unblock(b) {
			try {
				await api("POST", "/api/unblock", { id: b.id });
				notice("Unblocked. You’ll see their new requests again.");
			} catch (e) {
				notice(e.message, true);
			}
			await loadBlocked();
		}
		onMounted(loadBlocked);
		const arbKeys = () => JSON.stringify(st.prof.keys);
		const stk = /* @__PURE__ */ ref(null);
		async function loadStake() {
			try {
				stk.value = await api("GET", "/api/escrow/stake");
			} catch (e) {
				stk.value = null;
			}
		}
		onMounted(loadStake);
		setInterval(() => {
			if (document.getElementById("profile-stake")) loadStake();
		}, 1e4);
		const feePct = /* @__PURE__ */ ref("");
		const stakeZec = /* @__PURE__ */ ref("");
		const lockBlocks = /* @__PURE__ */ ref("");
		async function setFee() {
			const p = Number(String(feePct.value).replace(",", "."));
			const bp = Math.round(p * 100);
			if (!(bp >= 1 && bp <= stk.value.rules.fee_max_bp)) {
				notice("Fee: 0.01 … " + stk.value.rules.fee_max_bp / 100 + " % of a deal.", true);
				return;
			}
			if (await request("/api/escrow/arb-register", { fee_bp: bp })) {
				feePct.value = "";
				loadStake();
			}
		}
		async function deposit() {
			const m = /^(\d+)(?:[.,](\d{1,8}))?$/.exec(String(stakeZec.value).trim());
			if (!m) {
				notice("Stake: an amount in ZEC, like 1.5.", true);
				return;
			}
			if (await request("/api/escrow/stake", {
				zat: Number(m[1]) * 1e8 + Number((m[2] || "").padEnd(8, "0")),
				blocks: Number(lockBlocks.value) || Math.max(stk.value.rules.min_lock * 2, 1200)
			})) {
				stakeZec.value = "";
				loadStake();
			}
		}
		async function refund() {
			if (await request("/api/escrow/stake-refund", {})) loadStake();
		}
		const STATE = {
			active: "Active: you can be drawn",
			checking: "Validators are checking it on Zcash",
			refused: "Refused by the validators",
			unlocked: "Unlocked: you can take it back",
			slashed: "Burnt (two different rulings)"
		};
		const others = (n) => n + " other identit" + (n === 1 ? "y" : "ies");
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				id: "view-profile",
				class: "view view-page",
				"aria-labelledby": "profile-h"
			}, [createBaseVNode("div", { class: "page" }, [createBaseVNode("header", { class: "page-head" }, [createBaseVNode("h1", { id: "profile-h" }, "My profile"), createBaseVNode("p", { class: "sub" }, "Your name card that others find you by, and the deals you can prove to others.")]), createBaseVNode("div", {
				id: "profile-out",
				class: "profile-out"
			}, [!unref(st).prof ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [unref(st).profError ? (openBlock(), createElementBlock("div", {
				key: 0,
				class: "alert",
				role: "alert"
			}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, "Your profile did not load: " + toDisplayString(unref(st).profError), 1)])) : createCommentVNode("", true), unref(st).profError ? (openBlock(), createElementBlock("div", {
				key: 1,
				class: "inline-form"
			}, [createVNode(_sfc_main$61, {
				cls: "btn btn-primary btn-sm",
				label: "Retry",
				onClick: retryProfile
			})])) : (openBlock(), createElementBlock(Fragment, { key: 2 }, renderList(2, (i) => {
				return createBaseVNode("div", {
					key: i,
					class: "skeleton sk-card"
				});
			}), 64))], 64)) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [
				createVNode(_sfc_main$19, {
					title: "Directory profile",
					icon: "user"
				}, {
					default: withCtx(() => [
						createBaseVNode("div", { class: "prof-id" }, [
							createVNode(_sfc_main$67, {
								text: unref(st).prof.profile ? unref(st).prof.profile.nick : unref(st).prof.id,
								cls: unref(st).prof.profile ? "av-lg av-inv" : "av-lg av-dash"
							}, null, 8, ["text", "cls"]),
							createBaseVNode("div", { class: "who" }, [
								createBaseVNode("strong", null, toDisplayString(unref(st).prof.profile ? "@" + unref(st).prof.profile.nick : "No public username yet"), 1),
								createBaseVNode("span", { class: "sub" }, toDisplayString(unref(st).prof.profile ? "Published " + unref(fmtDate)(unref(st).prof.profile.created_at) + " · signed by you" : "Publish a signed profile so counterparties can find you by name."), 1),
								createBaseVNode("span", { class: "mono" }, toDisplayString(unref(st).prof.id), 1)
							]),
							createVNode(_sfc_main$61, {
								cls: "btn btn-sm",
								label: "Copy ID",
								icon: "copy",
								onClick: _cache[0] || (_cache[0] = ($event) => unref(copy)(unref(st).prof.id, "ID"))
							})
						]),
						unref(st).prof.conflict.length ? (openBlock(), createElementBlock("div", {
							key: 0,
							class: "alert"
						}, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("span", null, "Your username is also claimed by " + toDisplayString(others(unref(st).prof.conflict.length)) + ". Searchers see a conflict warning; share your full ID to be sure.", 1)])) : createCommentVNode("", true),
						createBaseVNode("div", { class: "inline-form" }, [createBaseVNode("div", { class: "input-affix pre" }, [createBaseVNode("span", { class: "affix" }, "@"), withDirectives(createBaseVNode("input", {
							id: "nick",
							"onUpdate:modelValue": _cache[1] || (_cache[1] = ($event) => nick.value = $event),
							placeholder: unref(st).prof.profile ? "new username" : "username",
							autocomplete: "off",
							spellcheck: "false",
							maxlength: "32",
							"aria-label": "Username",
							onKeydown: withKeys(publish, ["enter"])
						}, null, 40, ["placeholder"]), [[vModelText, nick.value]])]), createVNode(_sfc_main$61, {
							cls: "btn btn-primary",
							label: unref(st).prof.profile ? "Update" : "Publish",
							icon: "shield",
							onClick: publish
						}, null, 8, ["label"])]),
						createBaseVNode("p", { class: "card-note" }, "Your name, ID, public keys and the date, signed with your key on this device and put in the public directory so people can find you. You approve publishing in the " + toDisplayString(unref(SW)) + ".", 1)
					]),
					_: 1
				}),
				unref(notifySupported)() ? (openBlock(), createElementBlock("section", {
					key: 0,
					id: "profile-notify",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [
					createVNode(_sfc_main$68, { name: "chat" }),
					createBaseVNode("h3", null, "Notifications"),
					createVNode(_sfc_main$30, {
						text: notifs.value ? "On" : "Off",
						cls: notifs.value ? "badge-solid" : "badge-quiet"
					}, null, 8, ["text", "cls"])
				]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "hint" }, "Get a notification on this device when someone writes to you or sends you a deal request. It says only who wrote, not what. It works while ZBOND is open, also in a background tab; with it closed, nothing arrives (there is no push server that would learn when you get messages)."), createBaseVNode("div", { class: "inline-form" }, [createVNode(_sfc_main$61, {
					id: "profile-notify-toggle",
					cls: "btn btn-sm",
					label: notifs.value ? "Turn off" : "Turn on notifications",
					icon: "chat",
					onClick: toggleNotify
				}, null, 8, ["label"])])])])) : createCommentVNode("", true),
				!unref(false) && unref(st).wallet && unref(st).wallet.exists ? (openBlock(), createElementBlock("section", {
					key: 1,
					id: "profile-net",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [
					createVNode(_sfc_main$68, { name: "grid" }),
					createBaseVNode("h3", null, "Zcash network"),
					createVNode(_sfc_main$30, {
						text: unref(st).wallet.network === "main" ? "Mainnet · real ZEC" : "Testnet",
						cls: unref(st).wallet.network === "main" ? "badge-warn" : "badge-quiet"
					}, null, 8, ["text", "cls"])
				]), createBaseVNode("div", { class: "card-body" }, [unref(st).wallet.network === "main" ? (openBlock(), createElementBlock("p", {
					key: 0,
					class: "hint"
				}, "You are on the Zcash mainnet: your wallet holds real ZEC. Your name and keys are the same on both networks; your testnet wallet is kept.")) : (openBlock(), createElementBlock("p", {
					key: 1,
					class: "hint"
				}, "You are on the Zcash testnet: coins are free and worth nothing. Your name and keys are the same on both networks.")), createBaseVNode("p", { class: "hint" }, [
					createTextVNode("To switch, type "),
					createBaseVNode("code", null, toDisplayString(unref(st).wallet.network === "main" ? "net test" : "net main real-zec"), 1),
					createTextVNode(" in the ZBOND window, then start ZBOND again. The page cannot switch it for you.")
				])])])) : createCommentVNode("", true),
				createBaseVNode("section", {
					id: "profile-privacy",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("h3", null, "Hide your IP address")]), createBaseVNode("div", { class: "card-body" }, [unref(false) ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [priv.value.onTor ? (openBlock(), createElementBlock("p", {
					key: 0,
					class: "hint"
				}, "You opened ZBOND over Tor: this server does not see your IP address.")) : priv.value.onion ? (openBlock(), createElementBlock("p", {
					key: 1,
					class: "hint"
				}, [
					createTextVNode("This server sees your IP address and when you are online (never your chats or money). To hide it, open "),
					createBaseVNode("code", null, toDisplayString(["http", "://"].join("")) + toDisplayString(priv.value.onion), 1),
					createTextVNode(" in Tor Browser and sign in there with your recovery key.")
				])) : (openBlock(), createElementBlock("p", {
					key: 2,
					class: "hint"
				}, "This server sees your IP address and when you are online (never your chats or money). To hide it, use a ZBOND site with an onion address in Tor Browser, or run your own gateway or the desktop app with Tor."))], 64)) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [priv.value.proxied ? (openBlock(), createElementBlock("p", {
					key: 0,
					class: "hint"
				}, "ZBOND reaches lightwalletd, the price service and the faucet through Tor or your proxy: they do not see your IP address.")) : (openBlock(), createElementBlock("p", {
					key: 1,
					class: "hint"
				}, [
					createTextVNode("lightwalletd sees your IP address. To hide it, start ZBOND with "),
					createBaseVNode("code", null, "--tor"),
					createTextVNode(" (Tor listening on 127.0.0.1:9050) or "),
					createBaseVNode("code", null, "--proxy socks5h://HOST:PORT"),
					createTextVNode(".")
				]))], 64))])]),
				!unref(false) ? (openBlock(), createElementBlock("section", {
					key: 2,
					id: "profile-passkey",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [
					createVNode(_sfc_main$68, { name: "lock" }),
					createBaseVNode("h3", null, "Passkey"),
					createVNode(_sfc_main$30, {
						text: unref(pk).registered ? "On · " + unref(pk).fp : "Off",
						cls: unref(pk).registered ? "badge-solid" : "badge-quiet"
					}, null, 8, ["text", "cls"])
				]), createBaseVNode("div", { class: "card-body" }, [
					createBaseVNode("p", { class: "hint" }, [
						createTextVNode("With a passkey you approve payments and signatures here, with your fingerprint, face or PIN, after reading the same text and check words the ZBOND window shows. Typing "),
						createBaseVNode("code", null, "y <id>"),
						createTextVNode(" in the ZBOND window keeps working.")
					]),
					!unref(pk).usable_here ? (openBlock(), createElementBlock("p", {
						key: 0,
						class: "hint"
					}, [
						createTextVNode("Browsers allow passkeys only on a named host: open ZBOND at "),
						createBaseVNode("code", null, toDisplayString(["http", "://"].join("")) + "localhost:PORT", 1),
						createTextVNode(" instead of 127.0.0.1.")
					])) : !unref(supported)() ? (openBlock(), createElementBlock("p", {
						key: 1,
						class: "hint"
					}, "This browser has no passkeys.")) : !unref(pk).registered ? (openBlock(), createElementBlock("div", {
						key: 2,
						class: "inline-form"
					}, [createVNode(_sfc_main$61, {
						id: "profile-passkey-setup",
						cls: "btn btn-sm",
						label: pkBusy.value ? "Waiting for the passkey…" : "Set up a passkey",
						icon: "lock",
						disabled: pkBusy.value,
						onClick: setUpPasskey
					}, null, 8, ["label", "disabled"])])) : (openBlock(), createElementBlock("p", {
						key: 3,
						class: "hint"
					}, [
						createTextVNode("To remove it, type "),
						createBaseVNode("code", null, "passkey off"),
						createTextVNode(" in the ZBOND window.")
					])),
					pkMsg.value ? (openBlock(), createElementBlock("p", {
						key: 4,
						id: "profile-passkey-msg",
						class: "hint"
					}, toDisplayString(pkMsg.value), 1)) : createCommentVNode("", true)
				])])) : createCommentVNode("", true),
				!unref(false) ? (openBlock(), createElementBlock("section", {
					key: 3,
					id: "profile-recovery",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "lock" }), createBaseVNode("h3", null, "Recovery key")]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "hint" }, [
					createTextVNode("Your 64-character recovery key brings back your account and money on any device. Type "),
					createBaseVNode("code", null, "seed"),
					createTextVNode(" in the ZBOND window to see it, and write it down. It is never shown in this page.")
				]), createBaseVNode("p", { class: "hint" }, [
					createTextVNode("To restore it: "),
					createBaseVNode("code", null, "zbond-chat --home DIR init --seed KEY"),
					createTextVNode(", or “I have a recovery key” on the web version.")
				])])])) : createCommentVNode("", true),
				unref(false) ? (openBlock(), createElementBlock("section", {
					key: 4,
					id: "profile-net",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [
					createVNode(_sfc_main$68, { name: "grid" }),
					createBaseVNode("h3", null, "Zcash network"),
					createVNode(_sfc_main$30, {
						text: unref(st).wallet && unref(st).wallet.network === "main" ? "Mainnet · real ZEC" : "Testnet",
						cls: unref(st).wallet && unref(st).wallet.network === "main" ? "badge-warn" : "badge-quiet"
					}, null, 8, ["text", "cls"])
				]), createBaseVNode("div", { class: "card-body" }, [
					unref(st).wallet && unref(st).wallet.network === "main" ? (openBlock(), createElementBlock("p", {
						key: 0,
						class: "hint"
					}, "You are on the Zcash mainnet: your wallet holds real ZEC. Your name and keys are the same on both networks; your testnet wallet is kept.")) : (openBlock(), createElementBlock("p", {
						key: 1,
						class: "hint"
					}, "You are on the Zcash testnet: coins are free and worth nothing. Switch to mainnet to get a wallet with real ZEC under the same name.")),
					createBaseVNode("div", { class: "inline-form" }, [createVNode(_sfc_main$61, {
						id: "profile-net-switch",
						cls: "btn btn-sm",
						label: unref(st).wallet && unref(st).wallet.network === "main" ? "Switch to testnet" : "Switch to mainnet (real ZEC)",
						icon: "lock",
						onClick: _cache[2] || (_cache[2] = ($event) => unref(openNetSwitch)())
					}, null, 8, ["label"])]),
					createBaseVNode("p", { class: "hint" }, "You confirm the switch in the secure window, then sign in again with your password.")
				])])) : createCommentVNode("", true),
				unref(st).wallet && unref(st).wallet.exists ? (openBlock(), createElementBlock("section", {
					key: 5,
					id: "profile-wallet",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [
					createVNode(_sfc_main$68, { name: "bank" }),
					createBaseVNode("h3", null, "My wallet"),
					createVNode(_sfc_main$30, {
						text: unref(st).wallet.network === "main" ? "Zcash" : "Zcash testnet",
						cls: "badge-quiet"
					}, null, 8, ["text"])
				]), createBaseVNode("div", { class: "card-body" }, [
					createBaseVNode("div", { class: "home-balance" }, [createBaseVNode("span", {
						id: "profile-bal",
						class: "n"
					}, toDisplayString(unref(st).wallet.balance != null ? unref(st).wallet.balance : "…"), 1), createBaseVNode("span", { class: "u" }, "ZEC")]),
					unref(st).wallet.error ? (openBlock(), createElementBlock("p", {
						key: 0,
						class: "hint"
					}, "Balance not available right now.")) : createCommentVNode("", true),
					stk.value && stk.value.stake ? (openBlock(), createElementBlock("p", {
						key: 1,
						class: "hint"
					}, "Plus " + toDisplayString(stk.value.stake.value) + " ZEC locked as your arbiter stake.", 1)) : createCommentVNode("", true),
					createBaseVNode("p", { class: "hint" }, [
						createTextVNode("Address "),
						createBaseVNode("span", { class: "mono" }, toDisplayString(unref(st).wallet.ua_short), 1),
						createTextVNode(". Shielded: only you see this balance. It comes from your account’s secret, so your account backup brings it back.")
					]),
					createBaseVNode("div", { class: "inline-form" }, [
						createVNode(_sfc_main$61, {
							cls: "btn btn-sm",
							label: "Copy address",
							icon: "copy",
							onClick: _cache[3] || (_cache[3] = ($event) => unref(copy)(unref(st).wallet.ua, "Address"))
						}),
						!showAddr.value ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							id: "profile-add",
							cls: "btn btn-sm",
							label: "Add money",
							icon: "plus",
							onClick: _cache[4] || (_cache[4] = ($event) => showAddr.value = true)
						})) : createCommentVNode("", true),
						!showSend.value ? (openBlock(), createBlock(_sfc_main$61, {
							key: 1,
							id: "profile-send",
							cls: "btn btn-sm",
							label: "Send",
							icon: "send",
							onClick: _cache[5] || (_cache[5] = ($event) => showSend.value = true)
						})) : createCommentVNode("", true)
					]),
					showSend.value ? (openBlock(), createElementBlock("div", {
						key: 2,
						id: "profile-send-form",
						class: "home-form"
					}, [
						createBaseVNode("label", null, [createTextVNode("To (a Zcash unified address)" + toDisplayString(unref(st).wallet.network === "main" ? " — real ZEC" : ""), 1), withDirectives(createBaseVNode("input", {
							"onUpdate:modelValue": _cache[6] || (_cache[6] = ($event) => sendTo.value = $event),
							class: "mono",
							autocomplete: "off",
							spellcheck: "false",
							placeholder: unref(st).wallet.network === "main" ? "u1…" : "utest1…"
						}, null, 8, ["placeholder"]), [[vModelText, sendTo.value]])]),
						createBaseVNode("label", null, [createTextVNode("Amount"), createBaseVNode("span", { class: "input-affix" }, [withDirectives(createBaseVNode("input", {
							"onUpdate:modelValue": _cache[7] || (_cache[7] = ($event) => sendZec.value = $event),
							inputmode: "decimal",
							placeholder: "0.01"
						}, null, 512), [[vModelText, sendZec.value]]), createBaseVNode("span", { class: "affix" }, "ZEC")])]),
						createBaseVNode("div", { class: "inline-form" }, [createVNode(_sfc_main$61, {
							cls: "btn btn-primary btn-sm",
							label: "Send",
							onClick: _cache[8] || (_cache[8] = ($event) => sendOut())
						}), createVNode(_sfc_main$61, {
							cls: "btn btn-sm",
							label: "Cancel",
							onClick: _cache[9] || (_cache[9] = ($event) => showSend.value = false)
						})]),
						createBaseVNode("p", { class: "hint" }, "You approve it in the secure window, which shows the address and amount again. The network fee comes on top.")
					])) : createCommentVNode("", true),
					showAddr.value ? (openBlock(), createElementBlock("div", {
						key: 3,
						class: "home-addr"
					}, [
						unref(st).wallet.network !== "main" ? (openBlock(), createElementBlock("p", {
							key: 0,
							class: "hint"
						}, "This is a test version: send test ZEC only, never real ZEC.")) : createCommentVNode("", true),
						createVNode(_sfc_main$14, {
							text: "zcash:" + unref(st).wallet.ua,
							label: "Scan with a Zcash wallet to send money here"
						}, null, 8, ["text"]),
						createBaseVNode("code", { class: "mono" }, toDisplayString(unref(st).wallet.ua), 1),
						createVNode(_sfc_main$61, {
							cls: "btn btn-sm",
							label: "Close",
							onClick: _cache[10] || (_cache[10] = ($event) => showAddr.value = false)
						})
					])) : createCommentVNode("", true)
				])])) : createCommentVNode("", true),
				createBaseVNode("section", { class: "card" }, [
					createBaseVNode("div", { class: "card-head" }, [
						createVNode(_sfc_main$68, { name: "badge" }),
						createBaseVNode("h3", null, "Deals you can prove"),
						createVNode(_sfc_main$30, {
							text: "Local proof",
							cls: "badge-quiet"
						})
					]),
					createBaseVNode("div", { class: "stats" }, [
						createBaseVNode("div", { class: "stat" }, [createBaseVNode("span", { class: "n" }, toDisplayString(unref(st).prof.history.deals), 1), createBaseVNode("span", { class: "l" }, "Proven deals")]),
						createBaseVNode("div", { class: "stat" }, [createBaseVNode("span", { class: "n" }, toDisplayString(unref(st).prof.history.counterparties), 1), createBaseVNode("span", { class: "l" }, "Different people")]),
						createBaseVNode("div", { class: "stat" }, [createBaseVNode("span", { class: "n" }, toDisplayString(unref(st).prof.history.since ? unref(fmtDate)(unref(st).prof.history.since) : "—"), 1), createBaseVNode("span", { class: "l" }, "First activity")])
					]),
					!unref(st).prof.history.items.length ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "card-body"
					}, [createBaseVNode("div", { class: "empty-inline" }, [createBaseVNode("span", null, "None yet. When a deal is done, press “Seal the chat as proof” on its Safe payment card; once the other person co-signs, the deal shows here. To prove a payment itself, use “Proof of payment for someone else” on the same card.")])])) : (openBlock(), createElementBlock("table", {
						key: 1,
						class: "table"
					}, [createBaseVNode("thead", null, [createBaseVNode("tr", null, [
						createBaseVNode("th", null, "Deal"),
						createBaseVNode("th", null, "Counterparty"),
						createBaseVNode("th", { class: "hide-sm" }, "Role"),
						createBaseVNode("th", { class: "r" }, "Seal"),
						createBaseVNode("th", {
							class: "r hide-sm",
							title: "messages, terms and deal steps"
						}, "Chat records")
					])]), createBaseVNode("tbody", null, [(openBlock(true), createElementBlock(Fragment, null, renderList(unref(st).prof.history.items, (it) => {
						return openBlock(), createElementBlock("tr", { key: it.deal }, [
							createBaseVNode("td", { title: it.deal }, [createBaseVNode("div", { class: "t1" }, toDisplayString(it.title || ((unref(st).deals || []).find((d) => d.deal === it.deal) || {}).title || "New deal"), 1), createBaseVNode("div", { class: "t2 mono" }, toDisplayString(unref(short)(it.deal)), 1)], 8, ["title"]),
							createBaseVNode("td", { title: it.counterparty }, [createBaseVNode("div", { class: "t1" }, toDisplayString(unref(personName)(it.counterparty_nick, it.counterparty)), 1), createBaseVNode("div", { class: "t2 mono" }, toDisplayString(unref(short)(it.counterparty)), 1)], 8, ["title"]),
							createBaseVNode("td", { class: "role hide-sm" }, toDisplayString(it.my_role), 1),
							createBaseVNode("td", { class: "r" }, "#" + toDisplayString(it.k), 1),
							createBaseVNode("td", { class: "r hide-sm" }, toDisplayString(it.n0 + it.n1), 1)
						]);
					}), 128))])])),
					createBaseVNode("div", { class: "card-body" }, [createBaseVNode("div", { class: "callout" }, [createVNode(_sfc_main$68, { name: "eye-off" }), createBaseVNode("div", null, [createBaseVNode("strong", null, "What presenting reveals"), createBaseVNode("p", null, "The deal IDs, the IDs of the people you dealt with, and how many messages each deal had. Never what you wrote. You show it from a deal’s page and approve it in the " + toDisplayString(unref(SW)) + ".", 1)])]), createBaseVNode("p", { class: "card-note" }, "Each proof is signed by both people in the deal, and whoever receives it checks both signatures. It does not prove amounts, or that the other people are really different people.")])
				]),
				unref(st).prof.keys ? (openBlock(), createElementBlock("section", {
					key: 6,
					id: "profile-arbiter",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("h3", null, "Be an arbiter")]), createBaseVNode("div", { class: "card-body" }, [
					createBaseVNode("p", { class: "hint" }, "Arbiters are drawn by lot, only for deals that go to a dispute. To be in the draw, the forum network must list your public keys. Send them to whoever runs the arbiter registry."),
					createBaseVNode("div", { class: "inline-form" }, [createVNode(_sfc_main$61, {
						cls: "btn btn-sm",
						label: "Copy my arbiter keys",
						icon: "copy",
						onClick: _cache[11] || (_cache[11] = ($event) => unref(copy)(arbKeys(), "Arbiter keys"))
					})]),
					createBaseVNode("p", { class: "card-note" }, "Public keys only. Nothing here lets anyone sign or read for you."),
					createBaseVNode("code", {
						id: "arb-keys",
						hidden: ""
					}, toDisplayString(arbKeys()), 1)
				])])) : createCommentVNode("", true),
				stk.value && stk.value.available ? (openBlock(), createElementBlock("section", {
					key: 7,
					id: "profile-stake",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [
					createVNode(_sfc_main$68, { name: "coin" }),
					createBaseVNode("h3", null, "My arbiter fee and stake"),
					createVNode(_sfc_main$30, {
						id: "stake-net",
						text: stk.value.network === "main" ? "Mainnet stake · real ZEC" : "Testnet stake",
						cls: stk.value.network === "main" ? "badge-warn" : "badge-quiet"
					}, null, 8, ["text", "cls"])
				]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "card-note" }, "Your testnet stake and your mainnet stake are two separate deposits: each lives on its own network’s forum chain and covers only that network’s deals. Switch the network to see or deposit the other one."), !stk.value.arbiter ? (openBlock(), createElementBlock("p", {
					key: 0,
					class: "hint"
				}, "You are not an arbiter on this forum chain yet. Stand in Network → Elections first; then set your fee and deposit your stake here.")) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [
					createBaseVNode("p", { class: "hint" }, "The lottery draws you only for deals your free stake covers (" + toDisplayString(stk.value.rules.rho_bp / 100) + " % of your open cases must stay covered) and only if your fee fits the deal. Signing two different rulings on one deal burns your stake.", 1),
					createBaseVNode("dl", { class: "kv" }, [
						createBaseVNode("dt", null, "Fee"),
						createBaseVNode("dd", null, toDisplayString(stk.value.reg ? stk.value.reg.fee_bp / 100 + " % of a deal, paid only when you rule on a dispute" : "not set: you cannot be drawn"), 1),
						createBaseVNode("dt", null, "Stake"),
						createBaseVNode("dd", null, toDisplayString(stk.value.stake ? stk.value.stake.value + " ZEC · " + (STATE[stk.value.stake.state] || stk.value.stake.state) + " · " + stk.value.stake.acks + " of " + stk.value.stake.needed + " validator checks" : stk.value.pending ? stk.value.pending.value + " ZEC paid · " + stk.value.pending.note : "none"), 1),
						stk.value.stake ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [
							createBaseVNode("dt", null, "Locked until"),
							createBaseVNode("dd", null, "Zcash block " + toDisplayString(stk.value.stake.refund_after) + toDisplayString(stk.value.stake.blocks_left ? " (" + stk.value.stake.blocks_left + " blocks left)" : ""), 1),
							createBaseVNode("dt", null, "Free stake"),
							createBaseVNode("dd", null, toDisplayString((stk.value.free_zat / 1e8).toFixed(8).replace(/0+$/, "").replace(/\.$/, "")) + " ZEC", 1)
						], 64)) : createCommentVNode("", true),
						createBaseVNode("dt", null, "Rules"),
						createBaseVNode("dd", null, "at least " + toDisplayString(stk.value.rules.s_min) + " ZEC, locked ≥ " + toDisplayString(stk.value.rules.min_lock) + " Zcash blocks; fee ≤ " + toDisplayString(stk.value.rules.fee_max_bp / 100) + " %", 1)
					]),
					createBaseVNode("div", { class: "inline-form" }, [withDirectives(createBaseVNode("input", {
						id: "stake-fee",
						"onUpdate:modelValue": _cache[12] || (_cache[12] = ($event) => feePct.value = $event),
						inputmode: "decimal",
						placeholder: "fee, %",
						"aria-label": "My fee in percent"
					}, null, 512), [[vModelText, feePct.value]]), createVNode(_sfc_main$61, {
						id: "stake-fee-go",
						cls: "btn btn-sm",
						label: stk.value.reg ? "Change my fee" : "Set my fee",
						icon: "check",
						onClick: setFee
					}, null, 8, ["label"])]),
					!stk.value.stake && !stk.value.pending ? (openBlock(), createElementBlock("div", {
						key: 0,
						class: "inline-form"
					}, [
						withDirectives(createBaseVNode("input", {
							id: "stake-amount",
							"onUpdate:modelValue": _cache[13] || (_cache[13] = ($event) => stakeZec.value = $event),
							inputmode: "decimal",
							placeholder: "stake, ZEC (≥ " + stk.value.rules.s_min + ")",
							"aria-label": "Stake in ZEC"
						}, null, 8, ["placeholder"]), [[vModelText, stakeZec.value]]),
						withDirectives(createBaseVNode("input", {
							id: "stake-blocks",
							"onUpdate:modelValue": _cache[14] || (_cache[14] = ($event) => lockBlocks.value = $event),
							inputmode: "numeric",
							placeholder: "lock, Zcash blocks (default 1200 ≈ 1 day)",
							"aria-label": "Lock in Zcash blocks"
						}, null, 512), [[vModelText, lockBlocks.value]]),
						createVNode(_sfc_main$61, {
							id: "stake-go",
							cls: "btn btn-sm btn-primary",
							label: "Deposit my stake",
							icon: "coin",
							title: "Moves money from your wallet: approve in the " + unref(SW),
							onClick: deposit
						}, null, 8, ["title"])
					])) : createCommentVNode("", true),
					stk.value.can_refund ? (openBlock(), createElementBlock("div", {
						key: 1,
						class: "inline-form"
					}, [createVNode(_sfc_main$61, {
						id: "stake-refund",
						cls: "btn btn-sm",
						label: "Take my stake back",
						icon: "coin",
						onClick: refund
					})])) : createCommentVNode("", true),
					createBaseVNode("p", { class: "card-note" }, "This is money you lock up as a guarantee that you judge fairly. Anyone can see the amount, but not your deals. After the lock ends, only you can take it back. It is taken from you only if you give two different decisions in one deal.")
				], 64))])])) : createCommentVNode("", true),
				createBaseVNode("section", {
					id: "profile-panic",
					class: "card danger-card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "warn" }), createBaseVNode("h3", null, "Erase this device")]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "card-note" }, "Erases this account from this device at once: keys, wallet, chats, deals. Nothing is left to read. Other people keep their copies of your chats."), !panicAsk.value ? (openBlock(), createBlock(_sfc_main$61, {
					key: 0,
					id: "panic",
					cls: "btn btn-sm btn-danger",
					label: "Erase everything on this device",
					icon: "warn",
					onClick: _cache[15] || (_cache[15] = ($event) => panicAsk.value = true)
				})) : (openBlock(), createElementBlock("div", {
					key: 1,
					class: "menu-ask",
					role: "alert"
				}, [
					createBaseVNode("strong", null, "Erase everything here?"),
					createBaseVNode("p", { class: "sub" }, "Money in your wallet is lost unless you have your account backup (seed). This can’t be undone. You confirm in the " + toDisplayString(unref(SW)) + ".", 1),
					createBaseVNode("div", { class: "row" }, [createVNode(_sfc_main$61, {
						id: "panic-yes",
						cls: "btn btn-sm btn-danger",
						label: "Yes, erase",
						onClick: panic
					}), createVNode(_sfc_main$61, {
						cls: "btn btn-sm",
						label: "Cancel",
						onClick: _cache[16] || (_cache[16] = ($event) => panicAsk.value = false)
					})])
				]))])]),
				blocked.value.length ? (openBlock(), createElementBlock("section", {
					key: 8,
					id: "profile-blocked",
					class: "card"
				}, [createBaseVNode("div", { class: "card-head" }, [createVNode(_sfc_main$68, { name: "eye-off" }), createBaseVNode("h3", null, "Blocked people")]), createBaseVNode("div", { class: "card-body" }, [createBaseVNode("p", { class: "hint" }, "You don’t see requests from them. They are not told."), createBaseVNode("ul", {
					class: "home-list",
					role: "list"
				}, [(openBlock(true), createElementBlock(Fragment, null, renderList(blocked.value, (b) => {
					return openBlock(), createElementBlock("li", {
						key: b.id,
						class: "blocked-row"
					}, [createBaseVNode("span", null, [createTextVNode(toDisplayString(unref(personName)(b.nick, b.id)) + " ", 1), createBaseVNode("span", { class: "mono hint" }, toDisplayString(unref(short)(b.id)), 1)]), createVNode(_sfc_main$61, {
						cls: "btn btn-sm",
						label: "Unblock",
						onClick: ($event) => unblock(b)
					}, null, 8, ["onClick"])]);
				}), 128))])])])) : createCommentVNode("", true)
			], 64))])])]);
		};
	}
};
var PasskeyApprove_default = /*#__PURE__*/ _plugin_vue_export_helper_default({
	__name: "PasskeyApprove",
	props: { id: {
		type: Number,
		required: true
	} },
	setup(__props) {
		const props = __props;
		const c = /* @__PURE__ */ ref(null);
		const busy = /* @__PURE__ */ ref(false);
		const err = /* @__PURE__ */ ref("");
		async function open() {
			err.value = "";
			busy.value = true;
			try {
				c.value = await review(props.id);
			} catch (e) {
				err.value = e.message;
			} finally {
				busy.value = false;
			}
		}
		async function go(approve) {
			err.value = "";
			busy.value = true;
			try {
				await decide(props.id, c.value, approve);
				c.value = null;
			} catch (e) {
				err.value = e.message;
				c.value = null;
			} finally {
				busy.value = false;
			}
		}
		return (_ctx, _cache) => {
			return unref(pk).registered ? (openBlock(), createElementBlock("div", {
				key: 0,
				class: "pk-approve"
			}, [!c.value ? (openBlock(), createElementBlock("button", {
				key: 0,
				id: "pk-review-" + props.id,
				type: "button",
				class: "btn btn-sm btn-primary",
				disabled: busy.value,
				onClick: open
			}, [createVNode(_sfc_main$68, { name: "lock" }), createBaseVNode("span", null, "Review and approve with passkey")], 8, ["id", "disabled"])) : (openBlock(), createElementBlock(Fragment, { key: 1 }, [
				createBaseVNode("pre", {
					id: "pk-text-" + props.id,
					class: "pk-text"
				}, toDisplayString(c.value.display), 9, ["id"]),
				createBaseVNode("p", { class: "hint" }, [
					createTextVNode("Check words: "),
					createBaseVNode("strong", null, toDisplayString(c.value.fp), 1),
					createTextVNode(" (the ZBOND window shows the same).")
				]),
				createBaseVNode("div", { class: "pk-row" }, [createBaseVNode("button", {
					id: "pk-yes-" + props.id,
					type: "button",
					class: "btn btn-sm btn-primary",
					disabled: busy.value,
					onClick: _cache[0] || (_cache[0] = ($event) => go(true))
				}, [createVNode(_sfc_main$68, { name: "check" }), createBaseVNode("span", null, "Approve with passkey")], 8, ["id", "disabled"]), createBaseVNode("button", {
					id: "pk-no-" + props.id,
					type: "button",
					class: "btn btn-sm",
					disabled: busy.value,
					onClick: _cache[1] || (_cache[1] = ($event) => go(false))
				}, [createBaseVNode("span", null, "Decline")], 8, ["id", "disabled"])])
			], 64)), err.value ? (openBlock(), createElementBlock("p", {
				key: 2,
				class: "hint bad"
			}, toDisplayString(err.value), 1)) : createCommentVNode("", true)])) : createCommentVNode("", true);
		};
	}
}, [["__scopeId", "data-v-d54bb13e"]]);
// src/views/ConfirmsView.vue
var _sfc_main$8 = {
	__name: "ConfirmsView",
	setup(__props) {
		load();
		async function retry() {
			if (st.syncError) {
				refresh();
				return;
			}
			await loadPending();
		}
		const STATE = {
			waiting: ["badge-solid", "Waiting"],
			done: ["badge-quiet", "Approved"],
			declined: ["badge-dash", "Declined"],
			failed: ["badge-alert", "Refused"],
			expired: ["badge-dash", "Expired"]
		};
		const list = computed(() => st.pendings.slice().reverse());
		const badge = (x) => STATE[x.state] || ["badge-dash", x.state];
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("section", {
				id: "view-confirms",
				class: "view view-page",
				"aria-labelledby": "confirms-h"
			}, [createBaseVNode("div", { class: "page" }, [createBaseVNode("header", { class: "page-head" }, [
				createBaseVNode("h1", { id: "confirms-h" }, "Approvals"),
				unref(false) ? (openBlock(), createElementBlock("p", {
					key: 0,
					class: "sub"
				}, "Anything that moves money or speaks for you waits in the secure window. Read it there, then press Approve.")) : (openBlock(), createElementBlock("p", {
					key: 1,
					class: "sub"
				}, [
					createTextVNode("Privileged actions wait in the ZBOND window. Read them there, then type "),
					createBaseVNode("code", null, "y <id>"),
					createTextVNode(" to approve or "),
					createBaseVNode("code", null, "n <id>"),
					createTextVNode(" to decline"),
					unref(pk).registered ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createTextVNode(", or approve here with your passkey")], 64)) : createCommentVNode("", true),
					createTextVNode(".")
				])),
				unref(false) ? (openBlock(), createElementBlock("p", { key: 2 }, [createBaseVNode("button", {
					type: "button",
					class: "btn btn-primary btn-sm",
					onClick: _cache[0] || (_cache[0] = ($event) => unref(openTrusted)())
				}, "Open the secure window")])) : createCommentVNode("", true)
			]), createBaseVNode("ul", {
				id: "pending",
				class: "pending-list"
			}, [!unref(st).pendingLoaded ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [unref(st).pendingError || unref(st).syncError ? (openBlock(), createElementBlock("li", {
				key: 0,
				class: "pend-empty",
				role: "alert"
			}, [
				createVNode(_sfc_main$68, { name: "warn" }),
				createBaseVNode("strong", null, "Could not load approvals"),
				createBaseVNode("span", null, toDisplayString(unref(st).pendingError || unref(st).syncError), 1),
				createVNode(_sfc_main$61, {
					cls: "btn btn-sm",
					label: "Retry",
					onClick: retry
				})
			])) : (openBlock(), createElementBlock(Fragment, { key: 1 }, renderList(3, (i) => {
				return createBaseVNode("li", {
					key: i,
					class: "skeleton sk-card"
				});
			}), 64))], 64)) : !list.value.length ? (openBlock(), createElementBlock("li", {
				key: 1,
				class: "pend-empty"
			}, [
				createVNode(_sfc_main$68, { name: "inbox" }),
				createBaseVNode("strong", null, "Nothing to approve"),
				createBaseVNode("span", null, "Requests you make appear here and in the secure window.")
			])) : (openBlock(true), createElementBlock(Fragment, { key: 2 }, renderList(list.value, (x) => {
				return openBlock(), createElementBlock("li", {
					key: x.id,
					class: normalizeClass("pend " + x.state)
				}, [
					createBaseVNode("span", { class: "pend-id" }, "#" + toDisplayString(x.id), 1),
					createBaseVNode("span", {
						class: "pend-what",
						title: x.what
					}, toDisplayString(unref(plainAction)(x.what)), 9, ["title"]),
					createVNode(_sfc_main$30, {
						text: badge(x)[1],
						cls: badge(x)[0]
					}, null, 8, ["text", "cls"]),
					!unref(false) && x.state === "waiting" ? (openBlock(), createBlock(PasskeyApprove_default, {
						key: 0,
						id: x.id
					}, null, 8, ["id"])) : createCommentVNode("", true),
					x.detail ? (openBlock(), createElementBlock("div", {
						key: 1,
						class: normalizeClass({
							"pend-detail": true,
							bad: x.state === "failed"
						}),
						title: x.detail
					}, toDisplayString(x.state === "failed" ? x.detail : unref(plainDetail)(x.detail, x.what)), 11, ["title"])) : createCommentVNode("", true)
				], 2);
			}), 128))])])]);
		};
	}
};
// src/components/ApproveToast.vue
var _sfc_main$7 = {
	__name: "ApproveToast",
	setup(__props) {
		const place = () => "ZBOND window";
		load();
		const waiting = computed(() => st.pendings.filter((x) => x.state === "waiting" && !st.dismissed[x.id]));
		function sync() {
			const w = waiting.value;
			if (w.length) {
				const x = w[w.length - 1];
				if (st.toast.id !== x.id || st.toast.until) st.toast = {
					id: x.id,
					until: 0
				};
				return;
			}
			if (st.toast.id === null) return;
			const y = st.pendings.find((p) => p.id === st.toast.id);
			if (y && y.state !== "waiting" && !st.dismissed[y.id]) {
				if (!st.toast.until) {
					st.toast.until = Date.now() + (y.state === "done" ? 8e3 : 6e3);
					st.now = Date.now();
				}
				if (st.now < st.toast.until) return;
			}
			st.toast = {
				id: null,
				until: 0
			};
		}
		watch(() => [
			st.pendings,
			st.dismissed,
			st.now,
			st.toast.id
		], sync, {
			deep: true,
			immediate: true
		});
		const x = computed(() => st.toast.id === null ? null : st.pendings.find((p) => p.id === st.toast.id) || null);
		const bad = computed(() => x.value && [
			"failed",
			"declined",
			"expired"
		].includes(x.value.state));
		const title = computed(() => {
			const s = x.value.state;
			if (s === "waiting") return "Approve it in the " + place();
			return s === "done" ? "Approved" : s === "failed" ? "It did not work" : s === "declined" ? "Declined" : "Request " + s;
		});
		const glyph = computed(() => x.value.state === "waiting" ? "terminal" : x.value.state === "done" ? "check" : "warn");
		function hide() {
			st.dismissed[x.value.id] = true;
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", {
				id: "approve",
				class: normalizeClass({
					approve: true,
					waiting: x.value && x.value.state === "waiting",
					bad: bad.value
				}),
				role: "status",
				"aria-live": "polite",
				hidden: !x.value
			}, [x.value ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("div", { class: "ap-head" }, [
				createBaseVNode("div", { class: "ap-glyph" }, [createVNode(_sfc_main$68, { name: glyph.value }, null, 8, ["name"])]),
				createBaseVNode("div", null, [createBaseVNode("div", { class: "ap-title" }, toDisplayString(title.value), 1), createBaseVNode("div", { class: "ap-what" }, toDisplayString(unref(plainAction)(x.value.what)), 1)]),
				createBaseVNode("button", {
					type: "button",
					class: "icon-btn ap-close",
					"aria-label": "Hide",
					onClick: hide
				}, [createVNode(_sfc_main$68, { name: "x" })])
			]), x.value.state === "waiting" ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [
				unref(false) ? (openBlock(), createElementBlock("button", {
					key: 0,
					type: "button",
					class: "btn btn-primary btn-sm ap-open",
					onClick: _cache[0] || (_cache[0] = ($event) => unref(openTrusted)())
				}, "Open the secure window")) : (openBlock(), createElementBlock("div", {
					key: 1,
					class: "ap-cmd"
				}, [
					createBaseVNode("span", null, "Read it in the " + toDisplayString(place()) + ", then type", 1),
					createBaseVNode("kbd", null, "y " + toDisplayString(x.value.id), 1),
					createBaseVNode("span", null, "there, or"),
					createBaseVNode("kbd", null, "n " + toDisplayString(x.value.id), 1)
				])),
				!unref(false) ? (openBlock(), createBlock(PasskeyApprove_default, {
					key: 2,
					id: x.value.id
				}, null, 8, ["id"])) : createCommentVNode("", true),
				waiting.value.length > 1 ? (openBlock(), createElementBlock("div", {
					key: 3,
					class: "ap-more"
				}, toDisplayString(waiting.value.length - 1) + " more waiting — see Approvals.", 1)) : createCommentVNode("", true)
			], 64)) : x.value.detail && x.value.state !== "done" ? (openBlock(), createElementBlock("div", {
				key: 1,
				class: "ap-detail"
			}, toDisplayString(x.value.detail), 1)) : createCommentVNode("", true)], 64)) : createCommentVNode("", true)], 10, ["hidden"]);
		};
	}
};
// src/components/TrustedPanel.vue
var _sfc_main$6 = {
	__name: "TrustedPanel",
	setup(__props) {
		const tp = /* @__PURE__ */ reactive({
			mode: approveMode(),
			open: false,
			need: false,
			asked: false,
			locked: false
		});
		let frame = null;
		function onMsg(e) {
			if (e.origin !== location.origin || !frame || e.source !== frame.contentWindow) return;
			const m = e.data || {};
			if (m.t !== "zbond-trusted") return;
			if (m.wantPort) {
				const p = trustedPort();
				if (p) frame.contentWindow.postMessage({ t: "zbond-port" }, location.origin, [p]);
				return;
			}
			if (m.close) {
				tp.open = false;
				return;
			}
			if (m.height) {
				if (frame) {
					const h = [
						200,
						260,
						320,
						380,
						440,
						500,
						560,
						620,
						680,
						740
					].find((x) => x >= m.height) || 740;
					frame.className = "tpanel-frame fh-" + h;
				}
				return;
			}
			tp.need = !!m.need;
			if (typeof m.locked === "boolean") tp.locked = m.locked;
			tp.open = tp.need && (!m.setup || tp.asked);
		}
		watch(() => tp.open && tp.mode === "page", (v) => document.documentElement.classList.toggle("tp-open", v), { immediate: true });
		onMounted(() => window.addEventListener("message", onMsg));
		onBeforeUnmount(() => window.removeEventListener("message", onMsg));
		return (_ctx, _cache) => {
			return tp.mode === "page" ? (openBlock(), createElementBlock("section", {
				key: 0,
				id: "trusted-panel",
				class: normalizeClass({
					tpanel: true,
					open: tp.open
				}),
				"aria-label": "Approvals"
			}, [createBaseVNode("div", {
				class: "tpanel-card",
				role: "dialog",
				"aria-modal": "true",
				"aria-label": "Secure window"
			}, [createBaseVNode("header", { class: "tpanel-head" }, [
				createVNode(_sfc_main$68, { name: "lock" }),
				createBaseVNode("span", { class: "t" }, "Secure window"),
				createBaseVNode("span", { class: "mute" }, toDisplayString(tp.locked ? "locked" : tp.need ? "waiting for you" : "nothing to approve"), 1),
				createBaseVNode("button", {
					type: "button",
					class: "tpanel-x",
					"aria-label": "Close",
					title: "Close (it comes back when something needs you)",
					onClick: _cache[0] || (_cache[0] = ($event) => tp.open = false)
				}, "✕")
			]), createBaseVNode("iframe", {
				ref: (el) => {
					/* @__PURE__ */ isRef(frame) ? frame.value = el : frame = el;
				},
				id: "trusted-frame",
				class: "tpanel-frame",
				src: "./trusted.html?embed=1",
				title: "Secure window",
				hidden: !tp.open
			}, null, 8, ["hidden"])])], 2)) : createCommentVNode("", true);
		};
	}
};
// src/components/Notice.vue
var _sfc_main$5 = {
	__name: "Notice",
	setup(__props) {
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("div", {
				id: "notice",
				class: normalizeClass({
					notice: true,
					bad: unref(st).notice && unref(st).notice.bad
				}),
				role: "status",
				"aria-live": "polite",
				hidden: !unref(st).notice
			}, [unref(st).notice ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createVNode(_sfc_main$68, { name: unref(st).notice.bad ? "warn" : "check" }, null, 8, ["name"]), createBaseVNode("span", null, toDisplayString(unref(st).notice.msg), 1)], 64)) : createCommentVNode("", true)], 10, ["hidden"]);
		};
	}
};
// src/dialogs/NewDealDialog.vue
var _sfc_main$4 = {
	__name: "NewDealDialog",
	setup(__props) {
		const sendLabel = "Request in ZBOND";
		const dlg = /* @__PURE__ */ ref(null);
		const titleIn = /* @__PURE__ */ ref(null);
		const title = /* @__PURE__ */ ref("");
		const role = /* @__PURE__ */ ref("buyer");
		const deal = /* @__PURE__ */ ref("");
		const peerId = /* @__PURE__ */ ref("");
		const peer = /* @__PURE__ */ ref(null);
		const error = /* @__PURE__ */ ref("");
		const busy = /* @__PURE__ */ ref(false);
		function randomDeal() {
			const b = crypto.getRandomValues(/* @__PURE__ */ new Uint8Array(32));
			deal.value = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
		}
		watch(() => st.dialog.deal, (req) => {
			if (!req) return;
			peer.value = req.peer;
			error.value = "";
			if (peer.value) peerId.value = peer.value.id;
			if (!deal.value) randomDeal();
			if (!dlg.value.open) dlg.value.showModal();
			nextTick(() => titleIn.value.focus());
		});
		function onPeerInput() {
			if (peer.value && peerId.value.trim() !== peer.value.id) peer.value = null;
		}
		function close() {
			dlg.value.close();
		}
		function onClose() {
			st.dialog.deal = null;
		}
		async function submit() {
			const d = deal.value.trim().toLowerCase();
			const p = peerId.value.trim().toLowerCase();
			if (!HEX64.test(d)) {
				error.value = "Deal ID must be 64 hex characters.";
				return;
			}
			if (!HEX64.test(p)) {
				error.value = "Counterparty ID must be 64 hex characters.";
				return;
			}
			busy.value = true;
			try {
				announced((await api("POST", "/api/deal", {
					deal: d,
					role: role.value,
					peer: p,
					title: title.value
				})).pending);
				close();
				deal.value = "";
				peerId.value = "";
				title.value = "";
				await loadPending();
			} catch (e) {
				error.value = e.message;
			} finally {
				busy.value = false;
			}
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("dialog", {
				id: "nd-dialog",
				ref_key: "dlg",
				ref: dlg,
				class: "dialog",
				"aria-labelledby": "nd-title-h",
				onClose
			}, [
				createBaseVNode("div", { class: "dialog-head" }, [createBaseVNode("h2", { id: "nd-title-h" }, "New deal"), createBaseVNode("button", {
					id: "nd-close",
					type: "button",
					class: "icon-btn",
					"aria-label": "Close",
					onClick: close
				}, [createVNode(_sfc_main$68, { name: "x" })])]),
				createBaseVNode("p", { class: "sub" }, "The request goes to the ZBOND window. Nothing is added until you approve it there."),
				createBaseVNode("div", {
					id: "nd-peer-card",
					class: "peer-note",
					hidden: !peer.value
				}, [peer.value ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [
					createVNode(_sfc_main$67, { text: peer.value.nick }, null, 8, ["text"]),
					createBaseVNode("div", { class: "who" }, [
						createBaseVNode("strong", null, "Directory record @" + toDisplayString(peer.value.nick) + " — separate chat key, fingerprint", 1),
						peer.value.fp ? (openBlock(), createBlock(_sfc_main$23, {
							key: 0,
							fp: peer.value.fp
						}, null, 8, ["fp"])) : createCommentVNode("", true),
						createBaseVNode("span", { class: "mono" }, toDisplayString(peer.value.id), 1)
					]),
					peer.value.conflict ? (openBlock(), createBlock(_sfc_main$30, {
						key: 0,
						text: "Nick conflict",
						cls: "badge-alert",
						icon: "warn"
					})) : createCommentVNode("", true)
				], 64)) : createCommentVNode("", true)], 8, ["hidden"]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "nd-title" }, "Title"), withDirectives(createBaseVNode("input", {
					id: "nd-title",
					ref_key: "titleIn",
					ref: titleIn,
					"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => title.value = $event),
					autocomplete: "off",
					maxlength: "200",
					placeholder: "e.g. ThinkPad X1 Carbon, 2 units"
				}, null, 512), [[vModelText, title.value]])]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("span", {
					id: "nd-role-l",
					class: "label"
				}, "I am the"), createBaseVNode("div", {
					class: "seg",
					role: "radiogroup",
					"aria-labelledby": "nd-role-l"
				}, [createBaseVNode("label", null, [withDirectives(createBaseVNode("input", {
					"onUpdate:modelValue": _cache[1] || (_cache[1] = ($event) => role.value = $event),
					type: "radio",
					name: "nd-role",
					value: "buyer"
				}, null, 512), [[vModelRadio, role.value]]), createBaseVNode("span", null, "Buyer")]), createBaseVNode("label", null, [withDirectives(createBaseVNode("input", {
					"onUpdate:modelValue": _cache[2] || (_cache[2] = ($event) => role.value = $event),
					type: "radio",
					name: "nd-role",
					value: "seller"
				}, null, 512), [[vModelRadio, role.value]]), createBaseVNode("span", null, "Seller")])])]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "nd-deal" }, [createTextVNode("Deal ID "), createBaseVNode("span", { class: "opt" }, "32 bytes, hex")]), createBaseVNode("div", { class: "input-row" }, [withDirectives(createBaseVNode("input", {
					id: "nd-deal",
					"onUpdate:modelValue": _cache[3] || (_cache[3] = ($event) => deal.value = $event),
					class: "mono",
					autocomplete: "off",
					spellcheck: "false",
					placeholder: "64 hex characters"
				}, null, 512), [[vModelText, deal.value]]), createBaseVNode("button", {
					id: "nd-random",
					type: "button",
					class: "icon-btn",
					title: "Random deal ID (demo)",
					"aria-label": "Generate a random deal ID",
					onClick: randomDeal
				}, [createVNode(_sfc_main$68, { name: "dice" })])])]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "nd-peer" }, [createTextVNode("Counterparty ID "), createBaseVNode("span", { class: "opt" }, "64 hex · or pick from Search")]), withDirectives(createBaseVNode("input", {
					id: "nd-peer",
					"onUpdate:modelValue": _cache[4] || (_cache[4] = ($event) => peerId.value = $event),
					class: "mono",
					autocomplete: "off",
					spellcheck: "false",
					placeholder: "64 hex characters",
					onInput: onPeerInput
				}, null, 544), [[vModelText, peerId.value]])]),
				createVNode(_sfc_main$22, {
					id: "nd-error",
					msg: error.value
				}, null, 8, ["msg"]),
				createBaseVNode("div", { class: "dialog-foot" }, [createBaseVNode("button", {
					id: "nd-cancel",
					type: "button",
					class: "btn",
					onClick: close
				}, "Cancel"), createBaseVNode("button", {
					id: "nd-add",
					type: "button",
					class: "btn btn-primary",
					disabled: busy.value,
					onClick: submit
				}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, toDisplayString(unref(sendLabel)), 1)], 8, ["disabled"])])
			], 544);
		};
	}
};
// src/dialogs/TermsDialog.vue
var _sfc_main$3 = {
	__name: "TermsDialog",
	setup(__props) {
		const sendLabel = "Request in ZBOND";
		const dlg = /* @__PURE__ */ ref(null);
		const amountIn = /* @__PURE__ */ ref(null);
		const amount = /* @__PURE__ */ ref("");
		const deadline = /* @__PURE__ */ ref("");
		const desc = /* @__PURE__ */ ref("");
		const error = /* @__PURE__ */ ref("");
		const next = /* @__PURE__ */ ref(1);
		const usdBox = /* @__PURE__ */ ref(null);
		const heading = computed(() => next.value > 1 ? "Propose terms · revision " + next.value : "Propose terms");
		const escNet = computed(() => st.info && st.info.escrow && st.info.escrow.network || "");
		const mainnet = computed(() => escNet.value === "main");
		const capZat = computed(() => st.info && st.info.escrow && st.info.escrow.deal_cap_zat || 0);
		const capZec = computed(() => capZat.value ? capZat.value / 1e8 : 0);
		function zatOf(txt) {
			const m = /^(\d{1,8})(?:\.(\d{1,8}))?$/.exec(String(txt).trim());
			if (!m) return null;
			return Number(m[1]) * 1e8 + Number((m[2] || "").padEnd(8, "0"));
		}
		watch(() => st.dialog.terms, (req) => {
			if (!req) return;
			error.value = "";
			next.value = st.dstate && st.dstate.terms ? st.dstate.terms.max_rev + 1 : 1;
			const p = req.prefill;
			if (p) {
				amount.value = p.amount;
				deadline.value = (/* @__PURE__ */ new Date(p.deadline * 1e3)).toISOString().slice(0, 10);
				desc.value = p.description;
			} else if (!deadline.value) deadline.value = new Date(Date.now() + 12096e5).toISOString().slice(0, 10);
			if (!dlg.value.open) dlg.value.showModal();
			nextTick(() => amountIn.value.focus());
		});
		function close() {
			dlg.value.close();
		}
		function onClose() {
			st.dialog.terms = null;
		}
		async function submit() {
			const a = amount.value.trim();
			const dl = /^(\d{4})-(\d{2})-(\d{2})$/.exec(deadline.value);
			if (!/^\d{0,8}(\.\d{1,8})?$/.test(a) || !a || !/[1-9]/.test(a)) {
				error.value = "Amount: a positive ZEC number with at most 8 decimals, e.g. 12.5";
				return;
			}
			if (!dl) {
				error.value = "Pick a deadline date.";
				return;
			}
			const z = zatOf(a);
			if (mainnet.value && capZat.value && z > capZat.value) {
				error.value = "On the Zcash mainnet a deal holds at most " + capZec.value + " ZEC together with the seller’s guarantee. Lower the price.";
				return;
			}
			const ts = Math.floor(Date.UTC(+dl[1], +dl[2] - 1, +dl[3], 23, 59, 59) / 1e3);
			if (await request("/api/terms", {
				deal: st.current,
				amount: a,
				deadline: ts,
				description: desc.value
			})) {
				close();
				amount.value = "";
				desc.value = "";
				if (usdBox.value) usdBox.value.clear();
			}
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("dialog", {
				id: "t-dialog",
				ref_key: "dlg",
				ref: dlg,
				class: "dialog",
				"aria-labelledby": "t-title-h",
				onClose
			}, [
				createBaseVNode("div", { class: "dialog-head" }, [createBaseVNode("h2", { id: "t-title-h" }, toDisplayString(heading.value), 1), createBaseVNode("button", {
					id: "t-close",
					type: "button",
					class: "icon-btn",
					"aria-label": "Close",
					onClick: close
				}, [createVNode(_sfc_main$68, { name: "x" })])]),
				createBaseVNode("p", { class: "sub" }, "Terms travel as a signed, encrypted message in this deal's session. Proposing also records your acceptance. A new revision resets both acceptances."),
				createBaseVNode("div", { class: "field-row" }, [createBaseVNode("div", { class: "field" }, [
					createBaseVNode("label", { for: "t-amount" }, [createTextVNode("Amount "), createBaseVNode("span", { class: "opt" }, "ZEC")]),
					createBaseVNode("div", { class: "input-affix" }, [withDirectives(createBaseVNode("input", {
						id: "t-amount",
						ref_key: "amountIn",
						ref: amountIn,
						"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => amount.value = $event),
						class: "num",
						inputmode: "decimal",
						autocomplete: "off",
						placeholder: "0.00"
					}, null, 512), [[vModelText, amount.value]]), createBaseVNode("span", { class: "affix" }, "ZEC")]),
					createVNode(UsdPrice_default, {
						ref_key: "usdBox",
						ref: usdBox,
						modelValue: amount.value,
						"onUpdate:modelValue": _cache[1] || (_cache[1] = ($event) => amount.value = $event),
						idp: "t"
					}, null, 8, ["modelValue"]),
					mainnet.value && capZat.value ? (openBlock(), createElementBlock("p", {
						key: 0,
						id: "t-cap",
						class: "card-note"
					}, "Mainnet: the price plus the seller’s guarantee stays at or below " + toDisplayString(capZec.value) + " ZEC.", 1)) : createCommentVNode("", true)
				]), createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "t-deadline" }, [createTextVNode("Deadline "), createBaseVNode("span", { class: "opt" }, "UTC")]), withDirectives(createBaseVNode("input", {
					id: "t-deadline",
					"onUpdate:modelValue": _cache[2] || (_cache[2] = ($event) => deadline.value = $event),
					type: "date"
				}, null, 512), [[vModelText, deadline.value]])])]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "t-desc" }, [createTextVNode("Description "), createBaseVNode("span", { class: "opt" }, "up to 1000 bytes")]), withDirectives(createBaseVNode("textarea", {
					id: "t-desc",
					"onUpdate:modelValue": _cache[3] || (_cache[3] = ($event) => desc.value = $event),
					rows: "4",
					maxlength: "1000",
					placeholder: "What is delivered, how, and when."
				}, null, 512), [[vModelText, desc.value]])]),
				createVNode(_sfc_main$22, {
					id: "t-error",
					msg: error.value
				}, null, 8, ["msg"]),
				createBaseVNode("div", { class: "dialog-foot" }, [createBaseVNode("button", {
					id: "t-cancel",
					type: "button",
					class: "btn",
					onClick: close
				}, "Cancel"), createBaseVNode("button", {
					id: "t-send",
					type: "button",
					class: "btn btn-primary",
					onClick: submit
				}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, toDisplayString(unref(sendLabel)), 1)])])
			], 544);
		};
	}
};
// src/dialogs/PresentDialog.vue
var _sfc_main$2 = {
	__name: "PresentDialog",
	setup(__props) {
		const sendLabel = "Request in ZBOND";
		const dlg = /* @__PURE__ */ ref(null);
		const error = /* @__PURE__ */ ref("");
		const snap = /* @__PURE__ */ ref(null);
		watch(() => st.dialog.present, async (req) => {
			if (!req) return;
			error.value = "";
			try {
				await loadProfile();
			} catch (e) {
				error.value = e.message;
			}
			const h = st.prof && st.prof.history;
			const d = curDeal.value;
			snap.value = h ? {
				h: JSON.parse(JSON.stringify(h)),
				to: personName(d && d.peer_nick, d && d.peer)
			} : null;
			if (!dlg.value.open) dlg.value.showModal();
		});
		function close() {
			dlg.value.close();
		}
		function onClose() {
			st.dialog.present = null;
		}
		async function submit() {
			if (await request("/api/present", { deal: st.current })) close();
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("dialog", {
				id: "p-dialog",
				ref_key: "dlg",
				ref: dlg,
				class: "dialog",
				"aria-labelledby": "p-title-h",
				onClose
			}, [
				createBaseVNode("div", { class: "dialog-head" }, [createBaseVNode("h2", { id: "p-title-h" }, "Present verifiable deal history"), createBaseVNode("button", {
					id: "p-close",
					type: "button",
					class: "icon-btn",
					"aria-label": "Close",
					onClick: close
				}, [createVNode(_sfc_main$68, { name: "x" })])]),
				createBaseVNode("div", { class: "callout" }, [createVNode(_sfc_main$68, { name: "eye-off" }), createBaseVNode("div", null, [createBaseVNode("strong", null, "What your counterparty will see"), createBaseVNode("p", null, [
					createTextVNode("The card reveals the "),
					createBaseVNode("strong", null, "deal IDs"),
					createTextVNode(" and "),
					createBaseVNode("strong", null, "counterparty IDs"),
					createTextVNode(" of your anchored deals, the anchor numbers and message counts. It never reveals message content.")
				])])]),
				createBaseVNode("div", {
					id: "p-summary",
					class: "p-summary"
				}, [snap.value ? (openBlock(), createElementBlock(Fragment, { key: 0 }, [createBaseVNode("div", { class: "row" }, [createBaseVNode("strong", { class: "tnum" }, toDisplayString(snap.value.h.deals) + " deals · " + toDisplayString(snap.value.h.counterparties) + " distinct counterparties · since " + toDisplayString(snap.value.h.since ? unref(fmtDate)(snap.value.h.since) : "—"), 1), createBaseVNode("span", null, "to " + toDisplayString(snap.value.to), 1)]), (openBlock(true), createElementBlock(Fragment, null, renderList(snap.value.h.items, (it) => {
					return openBlock(), createElementBlock("div", {
						key: it.deal,
						class: "row"
					}, [createBaseVNode("span", { class: "mono" }, "deal " + toDisplayString(unref(short)(it.deal)), 1), createBaseVNode("span", { class: "mono" }, "counterparty " + toDisplayString(unref(personName)(it.counterparty_nick, it.counterparty)), 1)]);
				}), 128))], 64)) : createCommentVNode("", true)]),
				createBaseVNode("p", { class: "sub" }, "Proof made from deals both sides signed, not the forum’s reputation score. Their app checks both signatures on each deal."),
				createVNode(_sfc_main$22, {
					id: "p-error",
					msg: error.value
				}, null, 8, ["msg"]),
				createBaseVNode("div", { class: "dialog-foot" }, [createBaseVNode("button", {
					id: "p-cancel",
					type: "button",
					class: "btn",
					onClick: close
				}, "Cancel"), createBaseVNode("button", {
					id: "p-send",
					type: "button",
					class: "btn btn-primary",
					onClick: submit
				}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, toDisplayString(unref(sendLabel)), 1)])])
			], 544);
		};
	}
};
// src/dialogs/ArbitrateDialog.vue
var _sfc_main$1 = {
	__name: "ArbitrateDialog",
	setup(__props) {
		const sendLabel = "Request in ZBOND";
		const dlg = /* @__PURE__ */ ref(null);
		const first = /* @__PURE__ */ ref(null);
		const deal = /* @__PURE__ */ ref("");
		const buyer = /* @__PURE__ */ ref("");
		const seller = /* @__PURE__ */ ref("");
		const title = /* @__PURE__ */ ref("");
		const error = /* @__PURE__ */ ref("");
		const busy = /* @__PURE__ */ ref(false);
		watch(() => st.dialog.arbitrate, (req) => {
			if (!req) return;
			error.value = "";
			if (!dlg.value.open) dlg.value.showModal();
			nextTick(() => first.value.focus());
		});
		function close() {
			dlg.value.close();
		}
		function onClose() {
			st.dialog.arbitrate = null;
		}
		async function submit() {
			const [d, b, s] = [
				deal,
				buyer,
				seller
			].map((x) => x.value.trim().toLowerCase());
			if (![
				d,
				b,
				s
			].every((x) => HEX64.test(x))) {
				error.value = "Deal, buyer and seller IDs must be 64 hex characters each.";
				return;
			}
			busy.value = true;
			try {
				announced((await api("POST", "/api/escrow/arbitrate", {
					deal: d,
					buyer: b,
					seller: s,
					title: title.value
				})).pending);
				close();
				deal.value = "";
				buyer.value = "";
				seller.value = "";
				title.value = "";
				await loadPending();
			} catch (e) {
				error.value = e.message;
			} finally {
				busy.value = false;
			}
		}
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock("dialog", {
				id: "arb-dialog",
				ref_key: "dlg",
				ref: dlg,
				class: "dialog",
				"aria-labelledby": "arb-title-h",
				onClose
			}, [
				createBaseVNode("div", { class: "dialog-head" }, [createBaseVNode("h2", { id: "arb-title-h" }, "Arbitrate a deal"), createBaseVNode("button", {
					type: "button",
					class: "icon-btn",
					"aria-label": "Close",
					onClick: close
				}, [createVNode(_sfc_main$68, { name: "x" })])]),
				createBaseVNode("p", { class: "sub" }, "You hold the third key of the deal’s safe: money moves when two of the three keys agree. You do not see the buyer and seller’s chat; each of them can write to you separately. You confirm in the secure window."),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "arb-deal" }, [createTextVNode("Deal ID "), createBaseVNode("span", { class: "opt" }, "64 hex")]), withDirectives(createBaseVNode("input", {
					id: "arb-deal",
					ref_key: "first",
					ref: first,
					"onUpdate:modelValue": _cache[0] || (_cache[0] = ($event) => deal.value = $event),
					class: "mono",
					autocomplete: "off",
					spellcheck: "false",
					placeholder: "64 hex characters"
				}, null, 512), [[vModelText, deal.value]])]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "arb-buyer" }, [createTextVNode("Buyer ID "), createBaseVNode("span", { class: "opt" }, "64 hex")]), withDirectives(createBaseVNode("input", {
					id: "arb-buyer",
					"onUpdate:modelValue": _cache[1] || (_cache[1] = ($event) => buyer.value = $event),
					class: "mono",
					autocomplete: "off",
					spellcheck: "false",
					placeholder: "64 hex characters"
				}, null, 512), [[vModelText, buyer.value]])]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "arb-seller" }, [createTextVNode("Seller ID "), createBaseVNode("span", { class: "opt" }, "64 hex")]), withDirectives(createBaseVNode("input", {
					id: "arb-seller",
					"onUpdate:modelValue": _cache[2] || (_cache[2] = ($event) => seller.value = $event),
					class: "mono",
					autocomplete: "off",
					spellcheck: "false",
					placeholder: "64 hex characters"
				}, null, 512), [[vModelText, seller.value]])]),
				createBaseVNode("div", { class: "field" }, [createBaseVNode("label", { for: "arb-title" }, [createTextVNode("Title "), createBaseVNode("span", { class: "opt" }, "for your list")]), withDirectives(createBaseVNode("input", {
					id: "arb-title",
					"onUpdate:modelValue": _cache[3] || (_cache[3] = ($event) => title.value = $event),
					autocomplete: "off",
					maxlength: "200"
				}, null, 512), [[vModelText, title.value]])]),
				createVNode(_sfc_main$22, { msg: error.value }, null, 8, ["msg"]),
				createBaseVNode("div", { class: "dialog-foot" }, [createBaseVNode("button", {
					type: "button",
					class: "btn",
					onClick: close
				}, "Cancel"), createBaseVNode("button", {
					id: "arb-add",
					type: "button",
					class: "btn btn-primary",
					disabled: busy.value,
					onClick: submit
				}, [createVNode(_sfc_main$68, { name: "shield" }), createBaseVNode("span", null, toDisplayString(unref(sendLabel)), 1)], 8, ["disabled"])])
			], 544);
		};
	}
};
// src/main.js
createApp({
	__name: "App",
	setup(__props) {
		function onKey(e) {
			const typing = /^(INPUT|TEXTAREA)$/.test(document.activeElement && document.activeElement.tagName);
			if (e.key === "/" && !typing && st.paired && !document.querySelector("dialog[open]")) {
				e.preventDefault();
				const q = document.getElementById("gq");
				if (q) {
					q.focus();
					q.select();
				}
			}
		}
		function onClick(e) {
			for (const m of document.querySelectorAll("details.menu[open]")) if (e.target.isConnected && !m.contains(e.target)) m.open = false;
		}
		onMounted(() => {
			document.addEventListener("keydown", onKey);
			document.addEventListener("click", onClick);
		});
		onBeforeUnmount(() => {
			document.removeEventListener("keydown", onKey);
			document.removeEventListener("click", onClick);
		});
		return (_ctx, _cache) => {
			return openBlock(), createElementBlock(Fragment, null, [
				createBaseVNode("div", {
					id: "shell",
					class: normalizeClass({
						shell: true,
						unpaired: !unref(st).paired,
						"on-net": unref(st).paired && unref(view) === "net",
						"on-deals": unref(st).paired && unref(view) === "deals",
						"view-chat": unref(st).viewChat
					})
				}, [createVNode(_sfc_main$66), !unref(st).paired ? (openBlock(), createBlock(_sfc_main$60, { key: 0 })) : (openBlock(), createElementBlock("main", {
					key: 1,
					id: "app",
					class: "app"
				}, [
					createVNode(_sfc_main$62),
					unref(st).syncError ? (openBlock(), createElementBlock("div", {
						key: 0,
						id: "sync-note",
						class: "withheld",
						role: "alert"
					}, [
						createBaseVNode("strong", null, "Your chats did not sync."),
						createBaseVNode("span", null, toDisplayString(unref(st).syncError), 1),
						createBaseVNode("span", null, [createVNode(_sfc_main$61, {
							cls: "btn btn-sm btn-primary",
							label: "Retry",
							onClick: unref(retrySync)
						}, null, 8, ["onClick"])])
					])) : unref(st).syncing && (unref(st).syncSec >= 2 || !unref(st).syncDone) ? (openBlock(), createElementBlock("div", {
						key: 1,
						id: "sync-note",
						class: "alert sync-note",
						role: "status",
						"aria-live": "polite"
					}, [
						createVNode(_sfc_main$68, {
							name: "hourglass",
							cls: "spin"
						}),
						createBaseVNode("span", null, [createTextVNode("Syncing your chats — the first visit can take a few minutes."), unref(st).syncSec ? (openBlock(), createElementBlock("span", {
							key: 0,
							class: "tnum"
						}, toDisplayString(unref(st).syncSec) + " s", 1)) : createCommentVNode("", true)]),
						unref(st).syncSec >= 60 ? (openBlock(), createBlock(_sfc_main$61, {
							key: 0,
							cls: "btn btn-sm",
							label: "Retry",
							onClick: unref(retrySync)
						}, null, 8, ["onClick"])) : createCommentVNode("", true)
					])) : createCommentVNode("", true),
					unref(st).withheld.length ? (openBlock(), createElementBlock("div", {
						key: 2,
						id: "withheld",
						class: "withheld",
						role: "alert"
					}, [createBaseVNode("strong", null, "The forum chain is holding back " + toDisplayString(unref(st).withheld.length === 1 ? unref(st).withheld[0].what : unref(st).withheld.length + " of your records") + ".", 1), createBaseVNode("span", null, "A validator signed that it received " + toDisplayString(unref(st).withheld.length === 1 ? "it" : "them") + " " + toDisplayString(unref(st).withheld[0].blocks_late) + " blocks ago, and " + toDisplayString(unref(st).withheld.length === 1 ? "it is" : "they are") + " still not in a block. This is censorship or a broken node; your app keeps the signed receipt as proof anyone can check" + toDisplayString(unref(st).withheld.some((w) => w.proof_posted) ? ", and has sent that proof to the chain: it puts the record in and marks the validator" : "") + ".", 1)])) : createCommentVNode("", true),
					unref(st).repin ? (openBlock(), createElementBlock("div", {
						key: 3,
						id: "repin",
						class: "withheld",
						role: "alert"
					}, [
						createBaseVNode("strong", null, "The forum network was started anew."),
						createBaseVNode("span", null, "This device still follows the old one, so names, arbiters and stakes are not shown. Switch to the new one (your account, wallet and chats stay; safes set up on the old network cannot finish)."),
						createBaseVNode("button", {
							id: "repin-go",
							type: "button",
							class: "btn btn-sm btn-primary",
							onClick: _cache[0] || (_cache[0] = ($event) => unref(request)("/api/forum/repin", {}))
						}, "Switch to the new network")
					])) : createCommentVNode("", true),
					unref(view) === "home" ? (openBlock(), createBlock(_sfc_main$12, { key: 4 })) : createCommentVNode("", true),
					unref(view) === "net" ? (openBlock(), createBlock(_sfc_main$32, { key: 5 })) : createCommentVNode("", true),
					createVNode(_sfc_main$15, { hidden: unref(view) !== "deals" }, null, 8, ["hidden"]),
					unref(view) === "search" ? (openBlock(), createBlock(_sfc_main$11, { key: 6 })) : createCommentVNode("", true),
					unref(view) === "profile" ? (openBlock(), createBlock(_sfc_main$10, { key: 7 })) : createCommentVNode("", true),
					unref(view) === "confirms" ? (openBlock(), createBlock(_sfc_main$8, { key: 8 })) : createCommentVNode("", true)
				]))], 2),
				unref(st).paired ? (openBlock(), createBlock(_sfc_main$7, { key: 0 })) : createCommentVNode("", true),
				unref(false) ? (openBlock(), createBlock(_sfc_main$6, { key: 1 })) : createCommentVNode("", true),
				createVNode(_sfc_main$5),
				createVNode(_sfc_main$4),
				createVNode(_sfc_main$3),
				createVNode(_sfc_main$2),
				createVNode(_sfc_main$1)
			], 64);
		};
	}
}).mount("#root");
start();
