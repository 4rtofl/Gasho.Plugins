// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What runs beside a board plugin in the engine: the few globals of Node.js that a plugin may use, and the calls of its
// `fetch`, `state` and `headings`. What each gets and gives crosses to js.rs as JSON. `host` is js.rs's (its functions
// ask, done, fits, log, parse and compare); `locale` is locale.js's.
(function (host, locale) {
  "use strict";
  const { stringify, parse: revive } = JSON;
  const { parse } = host;
  const later = Promise.prototype.then;
  const why = (e) => {
    try {
      return e instanceof Error ? String(e.message) : String(e);
    } catch {
      return "原因が分かりません";
    }
  };

  // ---- the globals ----

  const define = (at, name, value) => Object.defineProperty(at, name, { value, writable: true, configurable: true, enumerable: false });

  const shown = (v) => {
    if (typeof v === "string") return v;
    if (v instanceof Error) return why(v);
    try {
      return stringify(v) ?? String(v);
    } catch {
      return String(v);
    }
  };
  const print = (...args) => host.log(args.map(shown).join(" "));
  define(globalThis, "console", { log: print, info: print, warn: print, error: print, debug: print });

  // The engine's own reads the text as a script, and keeps every name and text of it for as long as the engine is there.
  define(JSON, "parse", function parse(text, reviver) {
    return typeof reviver === "function" ? revive(text, reviver) : host.parse(text);
  });

  // The engine's own reads little but the ISO forms, and gives an invalid date for the others without a word.
  const EngineDate = Date;
  const { parse: timeOf } = EngineDate;
  const when = (text) => {
    const time = timeOf(text);
    return Number.isNaN(time) ? locale.when(text) : time;
  };
  define(EngineDate, "parse", function parse(text) {
    return when(String(text));
  });
  define(
    globalThis,
    "Date",
    new Proxy(EngineDate, {
      construct: (target, args, made) => Reflect.construct(target, args.length === 1 && typeof args[0] === "string" ? [when(args[0])] : args, made),
    }),
  );
  define(EngineDate.prototype, "constructor", Date);

  /** What waits for the host, by the number it gave: the functions that settle it. */
  const waiting = new Map();
  let timers = 0;
  const live = new Map();
  define(globalThis, "setTimeout", (f, ms, ...args) => {
    if (typeof f !== "function") throw new TypeError("setTimeout には関数を渡します。");
    const timer = ++timers;
    live.set(timer, () => f(...args));
    const fire = () => {
      const call = live.get(timer);
      live.delete(timer);
      call?.();
    };
    waiting.set(host.ask("sleep", stringify(Math.min(Math.max(Number(ms) || 0, 1), 2 ** 31 - 1))), { resolve: fire });
    return timer;
  });
  define(globalThis, "clearTimeout", (timer) => void live.delete(timer));
  define(globalThis, "queueMicrotask", (f) => void later.call(Promise.resolve(), () => f()));

  define(globalThis, "structuredClone", (value) => {
    const seen = new Map();
    const copy = (v) => {
      if (typeof v === "function" || typeof v === "symbol") throw new Error(`${String(v)} は写せません。`);
      if (typeof v !== "object" || v === null) return v;
      if (seen.has(v)) return seen.get(v);
      const into = (to) => (seen.set(v, to), to);
      if (v instanceof Date) return into(new Date(v.getTime()));
      if (v instanceof RegExp) return into(new RegExp(v.source, v.flags));
      if (v instanceof Map) {
        const to = into(new Map());
        for (const [k, x] of v) to.set(copy(k), copy(x));
        return to;
      }
      if (v instanceof Set) {
        const to = into(new Set());
        for (const x of v) to.add(copy(x));
        return to;
      }
      if (v instanceof Error) return into(Object.assign(new v.constructor(v.message), { stack: v.stack }));
      const to = into(Array.isArray(v) ? new Array(v.length) : {});
      for (const k of Object.keys(v)) to[k] = copy(v[k]);
      return to;
    };
    return copy(value);
  });

  define(Date.prototype, "toLocaleString", function toLocaleString(locales, options) {
    return locale.dateTime(this, locales, options);
  });
  define(Date.prototype, "toLocaleDateString", function toLocaleDateString(locales, options) {
    return locale.day(this, locales, options);
  });
  define(Date.prototype, "toLocaleTimeString", function toLocaleTimeString(locales, options) {
    return locale.clock(this, locales, options);
  });
  define(Number.prototype, "toLocaleString", function toLocaleString(locales, options) {
    return locale.number(Number(this), locales, options);
  });
  define(String.prototype, "localeCompare", function localeCompare(that, _locales, options) {
    const alike = options?.sensitivity === "base" || options?.sensitivity === "accent";
    return host.compare(String(this), String(that), options?.numeric === true, alike);
  });

  // ---- what `fetch` gets ----

  /** The errors that gh ("gh") and the commands (their name) gave, as they came. */
  const failedIn = new WeakMap();
  const COMMANDS = ["git", "gasho-daemon", "ps", "lsof"];

  const ask = (kind, what, given) =>
    new Promise((resolve, reject) => {
      waiting.set(host.ask(kind, stringify(given)), {
        resolve,
        reject: (e) => {
          const error = new Error(e.message);
          if (!e.told) {
            Object.assign(error, { code: e.code, killed: e.killed, stdout: e.stdout, stderr: e.stderr });
            failedIn.set(error, { what, forPerson: e.forPerson });
          }
          reject(error);
        },
      });
    });

  const words = (args, what) => {
    if (!Array.isArray(args) || !args.every((a) => typeof a === "string")) throw new TypeError(`${what} の引数は、文字列の配列で渡します。`);
    return args;
  };

  const contextOf = (fresh, kept, keep) => {
    let value = kept === undefined ? undefined : parse(kept);
    return {
      github: { read: async (args, options) => ask("read", "gh", { args: words(args, "github.read"), ...(fresh ? { maxAgeSeconds: 0 } : {}), ...options }) },
      exec: async (command, args, options) => {
        if (command === "gh") throw new Error("gh は exec では動かせません。github.read を使ってください。");
        if (!COMMANDS.includes(command)) throw new Error(`${String(command)} は動かせません。カンバン用のプラグインの exec で動かせるのは、${COMMANDS.join("・")} だけです。`);
        return ask("exec", command, { ...options, command, args: words(args ?? [], "exec") });
      },
      store: {
        get: () => (value === undefined ? undefined : structuredClone(value)),
        set: async (next) => {
          const json = stringify(next);
          const failed = keep(json);
          if (failed !== undefined) throw new Error(failed);
          value = json === undefined ? undefined : parse(json);
        },
      },
    };
  };

  // ---- the calls ----

  let plugin;
  let helpers;
  /**
   * What the cards and then the headings of one repository get, by the number of the asking: what a plugin changes in it,
   * its next card sees too.
   */
  const given = new Map();

  return {
    /** The modules once they ran: what is odd in what the plugin exports, or nothing. */
    use(exported, place) {
      plugin = exported;
      helpers = place;
      if (typeof plugin.state !== "function") return "state を export していません。カードの列を決める state(card, fetched) が要ります。";
      for (const k of ["fetch", "headings"]) if (plugin[k] !== undefined && typeof plugin[k] !== "function") return `export した ${k} が関数ではありません。`;
      return undefined;
    },
    fetches: () => typeof plugin.fetch === "function",
    /** An error as JSON: its message, and its stack for the file and the line. */
    told: (e) => stringify({ message: why(e), stack: e instanceof Error && typeof e.stack === "string" ? e.stack : "" }),

    /** `keep` puts a value of the store in its file, for as long as the plugin has the store. */
    fetch(call, repo, fresh, kept, keep) {
      const { fetch } = plugin;
      const ran = new Promise((resolve) => resolve(fetch(parse(repo), contextOf(fresh, kept, keep))));
      const done = later.call(ran, (value) => {
        const json = stringify(value);
        if (json !== undefined && !host.fits(json)) throw new Error("返した値が大きすぎます（JSON で 256KB まで）。");
        host.done(call, true, json);
      });
      later.call(done, undefined, (e) => {
        const from = typeof e === "object" && e !== null ? failedIn.get(e) : undefined;
        const { code, killed, stderr } = from === undefined ? {} : e;
        host.done(call, false, stringify({ message: why(e), from: from?.what, forPerson: from?.forPerson === true, code, killed: killed === true, stderr: typeof stderr === "string" ? stderr : undefined }));
      });
    },

    /** Settles what the plugin asked the host for as `id`. */
    settle(id, ok, json) {
      const waits = waiting.get(id);
      waiting.delete(id);
      try {
        if (ok) waits?.resolve(json === undefined ? undefined : parse(json));
        else waits?.reject?.(parse(json));
      } catch (e) {
        // Of a timer's function.
        print(why(e));
      }
    },

    open: (n, repo, fetched) => void given.set(n, { repo: parse(repo), fetched: fetched === undefined ? undefined : parse(fetched) }),
    cards: (n, cards) =>
      stringify(
        parse(cards).map((card) => {
          const { id } = card;
          const { reason, ...placed } = helpers.placeWith(plugin.state, card, given.get(n).fetched);
          return { id, ...placed, ...(reason ? { reason: { text: reason } } : {}) };
        }),
      ),
    /** undefined without `headings`. What was opened as `n` is not asked for after this. */
    headings(n) {
      const { repo, fetched } = given.get(n);
      given.delete(n);
      if (typeof plugin.headings !== "function") return undefined;
      const shown = helpers.headingsWith(plugin.headings, repo, fetched);
      return stringify("error" in shown ? { headings: [], error: shown.error } : { headings: shown });
    },
  };
});
