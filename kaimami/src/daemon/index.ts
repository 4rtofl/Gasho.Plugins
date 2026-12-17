// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part of KAIMAMI: a peek at a session, by its agent's fork asked once (peek.ts). When it starts, it cleans
// up the peeks a daemon part that ended in the middle of them left.
import { defineDaemonPlugin } from "@gasho/plugin-sdk/daemon";
import { cancel, peek, sweep } from "./peek.ts";

export default defineDaemonPlugin({
  async start(ctx) {
    await sweep(ctx);
  },
  methods: {
    /** What the session of the call is doing now (PeekParams), from a fork that leaves nothing behind. */
    peek: (params, ctx) => peek(params, ctx),
    /** Stops waiting for a peek (CancelParams): its fork stops once nobody waits for it. */
    cancel: (params) => {
      cancel(params);
      return null;
    },
  },
});
