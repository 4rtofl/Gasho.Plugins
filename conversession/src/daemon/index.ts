// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part of Conversession: persists meetings in dataDir/meetings/<id>.json,
// runs the AI discussion loop on the working server, and emits progress events via ctx.emit.
import { defineDaemonPlugin, type DaemonContext } from "@gasho/plugin-sdk/daemon";
import type { DaemonModelsResponse } from "../types.ts";
import { readAgyModels } from "./agy.ts";
import { readCodexModels } from "./codex-models.ts";
import { MeetingEngine } from "./engine.ts";
import { allEnded } from "./proc.ts";

// One engine per dataDir so tests with separate temp directories stay isolated.
const engines = new Map<string, MeetingEngine>();

export function engineFor(ctx: Pick<DaemonContext, "dataDir">): MeetingEngine {
  let e = engines.get(ctx.dataDir);
  if (!e) {
    e = new MeetingEngine(ctx.dataDir);
    engines.set(ctx.dataDir, e);
  }
  return e;
}

/** Drop cached engine instance for a dataDir (used by restart-recovery tests). */
export function resetEngineForTest(dataDir: string): void {
  const e = engines.get(dataDir);
  if (e) {
    e.stop();
    engines.delete(dataDir);
  }
}

export default defineDaemonPlugin({
  async start(ctx) {
    await engineFor(ctx).ensureReady(ctx);
  },
  async stop() {
    for (const e of engines.values()) e.stop();
    engines.clear();
    // This process ends after this: what ignores SIGTERM would go on.
    await allEnded();
  },
  methods: {
    list: (_params, ctx) => engineFor(ctx).list(ctx),
    models: async (params, ctx): Promise<DaemonModelsResponse> => {
      const workDir = engineFor(ctx).store.workDir;
      const req = typeof params === "object" && params !== null ? (params as { wantCodex?: unknown; wantAntigravity?: unknown }) : {};
      const wantCodex = req.wantCodex !== false;
      const wantAntigravity = req.wantAntigravity === true;
      const [codex, antigravity] = await Promise.all([
        wantCodex ? readCodexModels({ cwd: workDir, signal: ctx.signal }) : Promise.resolve([]),
        wantAntigravity ? readAgyModels({ cwd: workDir, signal: ctx.signal }) : Promise.resolve(undefined),
      ]);
      return antigravity !== undefined ? { codex, antigravity } : { codex };
    },
    get: (params, ctx) => engineFor(ctx).get(params, ctx),
    start: (params, ctx) => engineFor(ctx).startMeeting(params, ctx),
    send: (params, ctx) => engineFor(ctx).sendMessage(params, ctx),
    handRaise: (params, ctx) => engineFor(ctx).handRaise(params, ctx),
    pause: (params, ctx) => engineFor(ctx).pause(params, ctx),
    resume: (params, ctx) => engineFor(ctx).resume(params, ctx),
    wrapUp: (params, ctx) => engineFor(ctx).wrapUp(params, ctx),
    rejoin: (params, ctx) => engineFor(ctx).rejoin(params, ctx),
    retryMinutes: (params, ctx) => engineFor(ctx).retryMinutes(params, ctx),
    remove: (params, ctx) => engineFor(ctx).remove(params, ctx),
  },
});
