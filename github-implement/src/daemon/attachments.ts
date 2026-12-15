// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Copies of the images pasted on GitHub (../attachments.ts) that GitHub shows only to people signed in, as data: URLs
// for the screen's Markdown. An image anyone can read is GitHub's redirect to it without a token: the screen loads it
// itself, as before. The others are read with gh's token, which goes to github.com only; the image is then where
// GitHub's redirect points, at an address signed for a few minutes. An address always shows the same image, so copies
// are kept for the next asks.
import { PluginError, type DaemonContext } from "@gasho/plugin-sdk/daemon";
import { ATTACHMENT } from "../attachments.ts";

/** At most this much of copies in one answer: the Gasho server passes a message of 16 MB at most. */
const ANSWER_CHARS = 12 * 1024 * 1024;
/** An image larger than this (before base64) is not copied: GitHub takes images of 10 MB at most. */
const IMAGE_BYTES = 8 * 1024 * 1024;
const KEEP_CHARS = 32 * 1024 * 1024;
const KEEP_COUNT = 2000;
/** How long an image anyone can read, or one that could not be read, is not read again. */
const OPEN_FOR_MS = 60 * 60_000;
const FAILED_FOR_MS = 60_000;
const ASKED_MAX = 50;
const AT_ONCE = 4;
const TIMEOUT_MS = 20_000;

export type CopyContext = Pick<DaemonContext, "github" | "log" | "signal"> & {
  /** For the tests. */
  fetch?: typeof fetch;
};

/** A copy, or until when the address is not read again. Map order: the least used first. */
type Kept = { copy: string } | { copy?: undefined; until: number };

const kept = new Map<string, Kept>();
let keptChars = 0;
const reading = new Map<string, Promise<string | undefined>>();

/** Forgets every copy (for the tests). */
export function forgetCopies(): void {
  kept.clear();
  keptChars = 0;
}

/**
 * { url → data: URL } for the addresses `urls` of images pasted on GitHub that GitHub shows only to people signed in.
 * Those that anyone can read, that could not be read, that are no images or too large, and those past the answer's
 * size are left out: the screen loads them from their addresses (a link when that fails).
 */
export async function imageCopies(urls: unknown, ctx: CopyContext): Promise<Record<string, string>> {
  if (!Array.isArray(urls)) throw new PluginError("画像の指定が正しくありません。");
  const asked = [...new Set(urls.filter((u): u is string => typeof u === "string" && ATTACHMENT.test(u)))].slice(0, ASKED_MAX);
  const copies: (string | undefined)[] = [];
  for (let i = 0; i < asked.length; i += AT_ONCE) copies.push(...(await Promise.all(asked.slice(i, i + AT_ONCE).map((u) => copyOf(u, ctx)))));
  const answer: Record<string, string> = {};
  let chars = 0;
  asked.forEach((u, i) => {
    const copy = copies[i];
    if (copy === undefined || chars + copy.length > ANSWER_CHARS) return;
    answer[u] = copy;
    chars += copy.length;
  });
  return answer;
}

function copyOf(url: string, ctx: CopyContext): Promise<string | undefined> {
  const was = kept.get(url);
  if (was?.copy !== undefined) {
    kept.delete(url);
    kept.set(url, was);
    return Promise.resolve(was.copy);
  }
  if (was && was.until > Date.now()) return Promise.resolve(undefined);
  const now = reading.get(url);
  if (now) return now;
  const read = readCopy(url, ctx)
    .then(
      (copy) => {
        keep(url, copy === undefined ? { until: Date.now() + OPEN_FOR_MS } : { copy });
        return copy;
      },
      (e: unknown) => {
        ctx.log(`could not copy the image ${url}`, e);
        if (!ctx.signal.aborted) keep(url, { until: Date.now() + FAILED_FOR_MS });
        return undefined;
      },
    )
    .finally(() => reading.delete(url));
  reading.set(url, read);
  return read;
}

function keep(url: string, k: Kept): void {
  forget(url);
  kept.set(url, k);
  if (k.copy !== undefined) keptChars += k.copy.length;
  for (const old of kept.keys()) {
    if (keptChars <= KEEP_CHARS && kept.size <= KEEP_COUNT) break;
    if (old !== url) forget(old);
  }
}

function forget(url: string): void {
  const k = kept.get(url);
  if (k?.copy !== undefined) keptChars -= k.copy.length;
  kept.delete(url);
}

/** The image at `url` as a data: URL; undefined when anyone can read it. */
async function readCopy(url: string, ctx: CopyContext): Promise<string | undefined> {
  const get = ctx.fetch ?? fetch;
  const signal = AbortSignal.any([ctx.signal, AbortSignal.timeout(TIMEOUT_MS)]);
  const open = await get(url, { redirect: "manual", signal });
  await open.body?.cancel();
  if (isRedirect(open.status)) return undefined;
  if (open.status !== 404) throw new Error(`GitHub answered ${open.status}`);
  const { stdout } = await ctx.github.read(["auth", "token", "--hostname", "github.com"], { maxAgeSeconds: 600 });
  const token = stdout.trim();
  if (!token) throw new Error("gh has no token for github.com");
  const signed = await get(url, { redirect: "manual", signal, headers: { Authorization: `token ${token}` } });
  await signed.body?.cancel();
  const location = signed.headers.get("location");
  if (!isRedirect(signed.status) || !location) throw new Error(`GitHub answered ${signed.status} with gh's token`);
  const to = new URL(location, url);
  if (to.protocol !== "https:") throw new Error(`GitHub sent the image to ${to.protocol}`);
  const image = await get(to, { signal });
  const type = (image.headers.get("content-type") ?? "").split(";")[0]?.trim().toLowerCase() ?? "";
  const length = Number(image.headers.get("content-length") ?? 0);
  if (!image.ok || !/^image\/[\w.+-]+$/.test(type) || length > IMAGE_BYTES) {
    await image.body?.cancel();
    throw new Error(`the image is ${image.status} ${type || "of no type"}, ${length} bytes`);
  }
  const bytes = Buffer.from(await image.arrayBuffer());
  if (bytes.length > IMAGE_BYTES) throw new Error(`the image is ${bytes.length} bytes`);
  return `data:${type};base64,${bytes.toString("base64")}`;
}

const isRedirect = (status: number): boolean => status >= 300 && status < 400;
