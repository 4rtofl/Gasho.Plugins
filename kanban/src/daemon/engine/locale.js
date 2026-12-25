// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// toLocaleString of dates and numbers for the board plugins, in Japanese and English as Node.js writes them: the engine
// has no Intl (its data is larger than the rest of the component). What this does not write throws, rather than giving
// another text than Node.js. The hours are those of Date's own getters, which js.rs gives the working server's time zone.
// And the times that Node.js reads beside the ISO forms: those that git, ps and people write. test/locale.test.ts compares
// all of it with Node.js.
(function () {
  "use strict";
  const LONG = {
    ja: { weekday: ["日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日"] },
    en: {
      weekday: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
      month: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    },
  };
  const DATE = ["weekday", "year", "month", "day"];
  const TIME = ["hour", "minute", "second"];
  const VALUES = {
    weekday: ["short", "long"],
    year: ["numeric", "2-digit"],
    month: ["numeric", "2-digit", "short", "long"],
    day: ["numeric", "2-digit"],
    hour: ["numeric", "2-digit"],
    minute: ["numeric", "2-digit"],
    second: ["numeric", "2-digit"],
    dateStyle: ["full", "long", "medium", "short"],
    timeStyle: ["medium", "short"],
    hour12: [true, false],
    hourCycle: ["h12", "h23"],
    // Without summer time: the engine knows the working server's zone only.
    timeZone: ["UTC", "Asia/Tokyo"],
  };
  const STYLES = {
    ja: {
      full: { year: "numeric", month: "long", day: "numeric", weekday: "long" },
      long: { year: "numeric", month: "long", day: "numeric" },
      medium: { year: "numeric", month: "2-digit", day: "2-digit" },
      short: { year: "numeric", month: "2-digit", day: "2-digit" },
    },
    en: {
      full: { year: "numeric", month: "long", day: "numeric", weekday: "long" },
      long: { year: "numeric", month: "long", day: "numeric" },
      medium: { year: "numeric", month: "short", day: "numeric" },
      short: { year: "2-digit", month: "numeric", day: "numeric" },
    },
  };

  const cannot = (what) => new RangeError(`カンバン用のプラグインの日時と数の書式では、${what} は使えません。使えるものは、置き場の AGENTS.md にあります。`);

  function localeOf(locales) {
    const locale = Array.isArray(locales) ? locales[0] : locales;
    if (locale === undefined || locale === "en" || locale === "en-US") return "en";
    if (locale === "ja" || locale === "ja-JP") return "ja";
    throw cannot(`言語 ${String(locale)}`);
  }

  /** The fields to write, of the options `given`; `need` and `add` are the ones a call without any has. */
  function fieldsOf(locale, given, need, add) {
    const o = {};
    for (const [k, v] of Object.entries(given ?? {})) {
      if (v === undefined) continue;
      if (!Object.hasOwn(VALUES, k) || !VALUES[k].includes(v)) throw cannot(`${k}: ${String(v)}`);
      o[k] = v;
    }
    if (o.dateStyle !== undefined || o.timeStyle !== undefined) {
      if ([...DATE, ...TIME].some((k) => o[k] !== undefined)) throw cannot("dateStyle・timeStyle と、ほかの指定をいっしょに使う書き方");
      if ((o.dateStyle !== undefined && !need.includes("day")) || (o.timeStyle !== undefined && !need.includes("hour"))) throw cannot("このメソッドでの dateStyle・timeStyle");
      if (o.dateStyle !== undefined) Object.assign(o, STYLES[locale][o.dateStyle]);
      if (o.timeStyle !== undefined) Object.assign(o, { hour: "numeric", minute: "2-digit" }, o.timeStyle === "medium" ? { second: "2-digit" } : {});
    } else if (!need.some((k) => o[k] !== undefined)) {
      for (const k of add) o[k] = "numeric";
    }
    return o;
  }

  const two = (n) => String(n).padStart(2, "0");
  const digits = (n, form) => (form === "2-digit" ? two(n % 100) : String(n));

  /** The parts of `date` in the zone asked for. */
  function partsOf(date, zone) {
    if (zone === undefined) return { year: date.getFullYear(), month: date.getMonth(), day: date.getDate(), weekday: date.getDay(), hour: date.getHours(), minute: date.getMinutes(), second: date.getSeconds() };
    const d = new Date(date.getTime() + (zone === "UTC" ? 0 : 9 * 3_600_000));
    return { year: d.getUTCFullYear(), month: d.getUTCMonth(), day: d.getUTCDate(), weekday: d.getUTCDay(), hour: d.getUTCHours(), minute: d.getUTCMinutes(), second: d.getUTCSeconds() };
  }

  function dayText(locale, o, p) {
    const has = DATE.filter((k) => k !== "weekday" && o[k] !== undefined).join(" ");
    const named = o.month === "long" || o.month === "short";
    const weekday = o.weekday === undefined ? undefined : LONG[locale].weekday[p.weekday];
    const [year, day] = [digits(p.year, o.year), digits(p.day, o.day)];
    if (p.year < 1) throw cannot("紀元前の年");
    if (locale === "ja") {
      const short = weekday?.slice(0, 1);
      if (has === "") return o.weekday === "long" ? weekday : short;
      let text;
      const month = named ? `${p.month + 1}月` : digits(p.month + 1, o.month);
      if (has === "year month day") text = named ? `${year}年${month}${day}日` : `${year}/${month}/${day}`;
      else if (has === "month day") text = named ? `${month}${day}日` : `${month}/${day}`;
      else if (has === "year month") text = named ? `${year}年${month}` : `${year}/${month}`;
      else if (has === "year") text = `${year}年`;
      else if (has === "month") text = `${p.month + 1}月`;
      else if (has === "day") text = `${day}日`;
      if (text === undefined || (weekday !== undefined && !has.endsWith("month day")) || (o.month === "2-digit" && has === "month")) throw cannot("この組み合わせ");
      if (weekday === undefined) return text;
      if (o.weekday === "long") return `${text}${weekday}`;
      return `${text}(${short})`;
    }
    const short = weekday?.slice(0, 3);
    const before = weekday === undefined ? "" : `${o.weekday === "long" ? weekday : short}, `;
    if (has === "") return o.weekday === "long" ? weekday : short;
    const name = LONG.en.month[p.month];
    const month = named ? (o.month === "long" ? name : name.slice(0, 3)) : digits(p.month + 1, o.month);
    if (has === "year month day") return before + (named ? `${month} ${day}, ${year}` : `${month}/${day}/${year}`);
    if (has === "month day") return before + (named ? `${month} ${day}` : `${month}/${day}`);
    if (weekday === undefined) {
      if (has === "year month") return named ? `${month} ${year}` : `${month}/${year}`;
      if (has === "year") return year;
      if (has === "month") return month;
      if (has === "day") return day;
    }
    throw cannot("この組み合わせ");
  }

  function clockText(locale, o, p) {
    const has = TIME.filter((k) => o[k] !== undefined).join(" ");
    const half = o.hour12 ?? (o.hourCycle === undefined ? locale === "en" : o.hourCycle === "h12");
    if (has === "minute second") return `${two(p.minute)}:${two(p.second)}`;
    if (!["hour", "hour minute", "hour minute second"].includes(has)) throw cannot("この組み合わせ");
    // Japanese has 午後0時 for noon, unless the hours asked for are h12.
    const noon = locale === "ja" && o.hourCycle !== "h12" ? 0 : 12;
    const hour = half ? p.hour % 12 || noon : p.hour;
    // English writes the 24 hours in two digits.
    const shown = o.hour === "2-digit" || (locale === "en" && !half) ? two(hour) : String(hour);
    const text = [shown, ...(has.includes("minute") ? [two(p.minute)] : []), ...(has.includes("second") ? [two(p.second)] : [])].join(":");
    if (locale === "ja") return `${half ? (p.hour < 12 ? "午前" : "午後") : ""}${text}${has === "hour" ? "時" : ""}`;
    return half ? `${text} ${p.hour < 12 ? "AM" : "PM"}` : text;
  }

  function date(d, locales, options, need, add) {
    const locale = localeOf(locales);
    const o = fieldsOf(locale, options, need, add);
    if (Number.isNaN(d.getTime())) return "Invalid Date";
    const p = partsOf(d, o.timeZone);
    const day = DATE.some((k) => o[k] !== undefined) ? dayText(locale, o, p) : undefined;
    const clock = TIME.some((k) => o[k] !== undefined) ? clockText(locale, o, p) : undefined;
    if (day === undefined || clock === undefined) return day ?? clock;
    if (!DATE.some((k) => k !== "weekday" && o[k] !== undefined)) throw cannot("曜日と時刻だけの組み合わせ");
    if (locale === "ja") return `${day} ${clock}`;
    return `${day}${o.month === "long" ? " at" : ","} ${clock}`;
  }

  // ---- a time that is read ----

  const DAY = "(?:(?:Sun|Mon|Tue|Wed|Thu|Fri|Sat)[a-z]*,?\\s+)?";
  const MONTH = `(?<name>${LONG.en.month.map((m) => m.slice(0, 3)).join("|")})[a-z]*`;
  const CLOCK = "(?<hour>\\d{1,2}):(?<minute>\\d{2})(?::(?<second>\\d{2})(?:\\.(?<ms>\\d{1,3})\\d*)?)?";
  const ZONE = "(?:\\s*(?:Z|UTC|GMT|(?<sign>[+-])(?<east>\\d{2}):?(?<and>\\d{2})))";
  const YEAR = "(?<year>\\d{4})";
  const DATE_ONLY = "(?<day>\\d{1,2})";
  const FORMS = [
    // git log --format=%ci, and 2026/12/24
    `${YEAR}[-/](?<month>\\d{1,2})[-/]${DATE_ONLY}(?:[T\\s]\\s*${CLOCK}(?<zone>${ZONE})?)?`,
    // ps -o lstart=, git log --format=%cd
    `${DAY}${MONTH}\\s+${DATE_ONLY}\\s+${CLOCK}\\s+${YEAR}(?<zone>${ZONE})?`,
    `${DAY}${MONTH}\\s+${DATE_ONLY},?\\s+${YEAR}(?:\\s+${CLOCK}(?<zone>${ZONE})?)?`,
    `${DAY}${DATE_ONLY}\\s+${MONTH}\\s+${YEAR}(?:\\s+${CLOCK}(?<zone>${ZONE})?)?`,
  ].map((form) => new RegExp(`^\\s*${form}\\s*$`, "i"));

  /** The time `text` tells, in milliseconds: in the working server's time zone when it names none; NaN when it is no time. */
  function when(text) {
    const found = FORMS.map((form) => form.exec(text)?.groups).find((g) => g !== undefined);
    if (found === undefined) return Number.NaN;
    const [year, day, hour, minute, second] = [found.year, found.day, found.hour ?? 0, found.minute ?? 0, found.second ?? 0].map(Number);
    const month = found.name === undefined ? Number(found.month) - 1 : LONG.en.month.findIndex((m) => m.slice(0, 3).toLowerCase() === found.name.toLowerCase());
    if (month < 0 || month > 11 || day < 1 || day > 31 || hour > 23 || minute > 59 || second > 59) return Number.NaN;
    const fields = [year, month, day, hour, minute, second, Number((found.ms ?? "0").padEnd(3, "0"))];
    if (found.zone === undefined) return new Date(...fields).getTime();
    const east = found.sign === undefined ? 0 : (Number(found.east) * 60 + Number(found.and)) * (found.sign === "-" ? -1 : 1);
    return Date.UTC(...fields) - east * 60_000;
  }

  const ALL = ["year", "month", "day", ...TIME];

  return {
    dateTime: (d, locales, options) => date(d, locales, options, [...DATE, ...TIME], ALL),
    day: (d, locales, options) => date(d, locales, options, DATE, ["year", "month", "day"]),
    clock: (d, locales, options) => date(d, locales, options, TIME, TIME),
    when,
    /** Grouped by thousands, with up to 3 digits after the point: the same in both languages. */
    number(n, locales, options) {
      localeOf(locales);
      const { minimumFractionDigits: min = 0, maximumFractionDigits: max = Math.max(min, 3), useGrouping = true, ...rest } = options ?? {};
      for (const [k, v] of Object.entries(rest)) if (v !== undefined) throw cannot(`${k}: ${String(v)}`);
      if (typeof useGrouping !== "boolean" || !(min >= 0 && min <= max && max <= 20)) throw cannot("この桁の指定");
      if (Number.isNaN(n)) return "NaN";
      if (Math.abs(n) === Infinity) return n > 0 ? "∞" : "-∞";
      if (Math.abs(n) >= 1e21) throw cannot("1e21 以上の数");
      const [whole, fraction = ""] = Math.abs(n).toFixed(max).split(".");
      let end = fraction.length;
      while (end > min && fraction[end - 1] === "0") end--;
      const grouped = useGrouping ? whole.replace(/\B(?=(\d{3})+$)/g, ",") : whole;
      return `${n < 0 || Object.is(n, -0) ? "-" : ""}${grouped}${end > 0 ? `.${fraction.slice(0, end)}` : ""}`;
    },
  };
})();
