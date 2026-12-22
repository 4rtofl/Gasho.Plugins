// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part of KAIMAMI: a peek at a session, by its agent's fork asked once (peek.ts), and the session's peeks that
// answered (history.ts). When it starts, it begins to clean up the peeks a daemon part that ended in the middle of them
// left, without waiting for it, and forgets the sessions not peeked at for long.
import { defineDaemonPlugin } from "@gasho/plugin-sdk/daemon";
import { forgetStaleSessions } from "./history.ts";
import { cancel, history, peek, sweep } from "./peek.ts";

export default defineDaemonPlugin({
  async start(ctx) {
    await sweep(ctx);
    await forgetStaleSessions(ctx.dataDir, ctx.log);
  },
  methods: {
    /** What the session of the call is doing now (PeekParams), from a fork that leaves nothing behind. */
    peek: (params, ctx) => peek(params, ctx),
    /** The session's peeks that answered, with those of its earlier ids (HistoryParams), the newest first (History). */
    history: (params, ctx) => history(params, ctx),
    /** Stops waiting for a peek (CancelParams): its fork stops once nobody waits for it. */
    cancel: (params) => {
      cancel(params);
      return null;
    },
  },
});
