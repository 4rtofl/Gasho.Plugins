// The daemon part of Conversession: persists meetings in dataDir/meetings/<id>.json,
// runs the AI discussion loop on the working server, and emits progress events via ctx.emit.
import { defineDaemonPlugin, type DaemonContext } from "@gasho/plugin-sdk/daemon";
import type { DaemonModelsResponse } from "../types.ts";
import { readCodexModels } from "./codex-models.ts";
import { MeetingEngine } from "./engine.ts";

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
  stop() {
    for (const e of engines.values()) e.stop();
    engines.clear();
  },
  methods: {
    list: (_params, ctx) => engineFor(ctx).list(ctx),
    models: async (_params, ctx): Promise<DaemonModelsResponse> => ({
      codex: await readCodexModels({ cwd: engineFor(ctx).store.workDir }),
    }),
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
