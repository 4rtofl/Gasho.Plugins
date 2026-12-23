// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon part of OK: the prompts the person is likely to send next to a session, predicted from the end of its
// conversation (predict.ts), and the history of what the person sent after the suggestions (history.ts), which the
// settings screen counts and removes.
import { defineDaemonPlugin, PluginError } from "@gasho/plugin-sdk/daemon";
import type { HistoryInfo } from "../types.ts";
import { clearHistory, HISTORY_MAX, readHistory } from "./history.ts";
import { predict } from "./predict.ts";

export default defineDaemonPlugin({
  methods: {
    /**
     * Prediction for the last reply of the session of the call. `at`: the time of its last activity
     * (SessionInfo.lastActivityAt), so that a new reply is a new call. It goes on without a new reply too: such a call
     * gets the answer already given.
     */
    async predict(params, ctx) {
      const at = (params as { at?: unknown } | undefined)?.at;
      if (typeof at !== "number" || !Number.isFinite(at)) throw new PluginError("返答の時刻が正しくありません。");
      return predict(ctx, at);
    },
    /** How many examples the history of this working server has. */
    async history(_params, ctx): Promise<HistoryInfo> {
      return { count: (await readHistory(ctx.dataDir)).examples.length, max: HISTORY_MAX };
    },
    /** Removes the history of this working server. */
    async clearHistory(_params, ctx): Promise<HistoryInfo> {
      await clearHistory(ctx.dataDir);
      return { count: 0, max: HISTORY_MAX };
    },
  },
});
