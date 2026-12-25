// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The dates and numbers of the board plugins (src/daemon/engine/locale.js), which the component writes without Intl:
// every text it gives is the one Node.js gives; what it cannot write, it throws.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import vm from "node:vm";

type Options = Record<string, unknown>;
type Write = (v: unknown, locale?: string, options?: Options) => string;
const locale = vm.runInThisContext(fs.readFileSync(path.join(import.meta.dirname, "../src/daemon/engine/locale.js"), "utf8")) as Record<"dateTime" | "day" | "clock" | "number", Write> & { when: (text: string) => number };

const DATES = [Date.UTC(2026, 11, 24, 3, 4, 5), Date.UTC(2026, 0, 1, 15, 0, 0), Date.UTC(2026, 6, 5, 4, 30, 9), Date.UTC(2024, 1, 28, 21, 5), 0].map((t) => new Date(t));
const LOCALES = ["ja-JP", "en-US"];

/** Every choice of a value, or none, for each of `fields`. */
const choices = (fields: Record<string, unknown[]>): Options[] =>
  Object.entries(fields).reduce<Options[]>((all, [k, values]) => all.flatMap((o) => [o, ...values.map((v) => ({ ...o, [k]: v }))]), [{}]);

const written = (write: () => string): string | undefined => {
  try {
    return write();
  } catch (e) {
    assert.match((e as Error).message, /使えません/);
    return undefined;
  }
};

function same(options: Options[]): { written: number; thrown: Set<string> } {
  let count = 0;
  const thrown = new Set<string>();
  for (const o of options) {
    for (const l of LOCALES) {
      for (const d of DATES) {
        const node = [d.toLocaleString(l, o), written(() => locale.dateTime(d, l, o))] as const;
        if (node[1] === undefined) thrown.add(`${l} ${JSON.stringify(o)}`);
        else assert.equal(node[1], node[0], `${l} ${JSON.stringify(o)}`);
        count++;
      }
    }
  }
  return { written: count - thrown.size * DATES.length, thrown };
}

test("a date with the fields asked for is as Node.js writes it", () => {
  const day = choices({ year: ["numeric", "2-digit"], month: ["numeric", "2-digit", "short", "long"], day: ["numeric", "2-digit"], weekday: ["short", "long"] });
  const clock = choices({ hour: ["numeric", "2-digit"], minute: ["numeric", "2-digit"], second: ["2-digit"], hour12: [true, false], timeZone: ["UTC"] });
  same(day);
  same(clock);
  same(choices({ year: ["numeric"], month: ["numeric", "2-digit", "short", "long"], day: ["numeric", "2-digit"], hour: ["numeric", "2-digit"], minute: ["2-digit"], second: ["2-digit"], weekday: ["short"], hourCycle: ["h23"] }));
});

test("the usual forms are written, not thrown", () => {
  const usual: Options[] = [
    {},
    { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" },
    { year: "numeric", month: "2-digit", day: "2-digit" },
    { year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" },
    { year: "numeric", month: "long", day: "numeric" },
    { year: "numeric", month: "long", day: "numeric", weekday: "short" },
    { month: "short", day: "numeric" },
    { month: "numeric", day: "numeric", weekday: "short" },
    { weekday: "long" },
    { hour: "numeric", minute: "2-digit" },
    { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false },
    { timeZone: "Asia/Tokyo" },
    { timeZone: "UTC" },
    ...choices({ dateStyle: ["full", "long", "medium", "short"], timeStyle: ["medium", "short"] }),
  ];
  assert.deepEqual([...same(usual).thrown], []);
});

test("toLocaleDateString and toLocaleTimeString add the day and the time", () => {
  for (const l of LOCALES) {
    for (const d of DATES) {
      for (const o of [undefined, {}, { month: "numeric", day: "numeric" }, { hour: "2-digit" }] as Options[]) {
        assert.equal(locale.day(d, l, o), d.toLocaleDateString(l, o));
      }
      for (const o of [undefined, {}, { hour: "2-digit", minute: "2-digit" }, { day: "numeric", month: "numeric" }] as Options[]) {
        assert.equal(locale.clock(d, l, o), d.toLocaleTimeString(l, o));
      }
    }
  }
  assert.equal(locale.day(new Date(Number.NaN)), "Invalid Date");
  assert.throws(() => locale.dateTime(new Date(0), "de-DE"), /言語 de-DE/);
  assert.throws(() => locale.dateTime(new Date(0), "ja-JP", { era: "long" }), /era/);
});

test("a number is as Node.js writes it", () => {
  for (const n of [0, -0, 1, 999, 1000, 1234567.891, -1234.5, 0.0005, 0.125, 1e20, Number.NaN, Infinity, -Infinity]) {
    for (const o of [undefined, { maximumFractionDigits: 0 }, { minimumFractionDigits: 2, maximumFractionDigits: 2 }, { minimumFractionDigits: 1 }, { useGrouping: false }] as Options[]) {
      for (const l of LOCALES) assert.equal(locale.number(n, l, o), n.toLocaleString(l, o), `${n} ${l} ${JSON.stringify(o)}`);
    }
  }
  assert.throws(() => locale.number(1, "ja-JP", { style: "currency" }), /style/);
});

test("a time in the forms of git, ps and people is read as Node.js reads it, and another text as none", () => {
  const texts = [
    "2026-12-24 12:00:00 +0900",
    "2026-12-24 12:00:00 -0330",
    "2026-12-24 12:00:05",
    "2026-12-24 12:00",
    "2026-12-24 12:00:05.250",
    "2026-1-5 1:02:03",
    "2026/12/24",
    "2026/1/5 23:59",
    "2026/12/24 12:00:00 +09:00",
    "Thu Dec 24 12:00:00 2026",
    "Thu Dec  3 12:00:00 2026",
    "Thu Dec 24 12:00:00 2026 +0900",
    "Dec 24 2026",
    "Dec 24, 2026",
    "December 24, 2026 12:00",
    "24 Dec 2026",
    "Thu, 24 Dec 2026 12:00:00 GMT",
    "Thu, 24 Dec 2026 12:00:00 +0900",
    "2026-13-24 12:00",
    "2026-12-32 12:00",
    "2026-12-24 25:00",
    "2026-12-24 12:60",
    "Foo 24 2026",
    "yesterday",
    "",
  ];
  for (const text of texts) assert.equal(locale.when(text), Date.parse(text), text);
});
