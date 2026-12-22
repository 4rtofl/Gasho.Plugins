// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The checks and statuses of a pull request's latest commit (CI).
import { PluginError } from "@gasho/plugin-sdk/daemon";
import type { GitHubCheck } from "../../types.ts";
import { httpsUrl, str, type DetailPart } from "../gh.ts";

declare module "../../types.ts" {
  interface GitHubCheck {
    /** A job of GitHub Actions: its workflow run and the job, whose log the screen reads and whose run it runs again. */
    run?: number;
    job?: number;
  }
}

/** The run and the job of a check of GitHub Actions, from its link (…/actions/runs/<run>/job/<job>); other checks have none. */
export function actionsJob(url: string | undefined): { run: number; job: number } | undefined {
  const m = /^https:\/\/github\.com\/[^/]+\/[^/]+\/actions\/runs\/(\d{1,15})\/job\/(\d{1,15})(?:[/?#]|$)/.exec(url ?? "");
  return m ? { run: Number(m[1]), job: Number(m[2]) } : undefined;
}

/** The id of a run or a job from the browser: they are past 10^9, which numberArg does not take. */
export function actionsIdArg(v: unknown): number {
  if (typeof v !== "number" || !Number.isSafeInteger(v) || v < 1) throw new PluginError("GitHub Actions の実行の指定が正しくありません。");
  return v;
}

/** A check run's or commit status's result, in a few words. */
export function checkState(c: { status?: unknown; conclusion?: unknown; state?: unknown }): GitHubCheck["state"] {
  const state = str(c.state)?.toUpperCase();
  if (state) {
    if (state === "SUCCESS") return "success";
    if (state === "FAILURE" || state === "ERROR") return "failure";
    return "pending";
  }
  if (str(c.status)?.toUpperCase() !== "COMPLETED") return "pending";
  switch (str(c.conclusion)?.toUpperCase()) {
    case "SUCCESS":
      return "success";
    case "SKIPPED":
      return "skipped";
    case "CANCELLED":
      return "cancelled";
    case "NEUTRAL":
    case "STALE":
      return "neutral";
    default:
      return "failure";
  }
}

/**
 * The last run of each check of a statusCheckRollup, in the order given, as `gh pr checks` counts them: GitHub gives the
 * runs before it too, such as one cancelled and run again. `keyOf` is what tells one check from another.
 */
export function lastRuns(rollup: unknown[], keyOf: (c: Record<string, unknown>) => unknown[]): Record<string, unknown>[] {
  const runs = rollup.map((raw) => {
    const c = (raw ?? {}) as Record<string, unknown>;
    const at = Date.parse(str(c.startedAt) ?? "");
    // Without a time (gh gives "0001-01-01T00:00:00Z"), it has not started yet: it is the last, unless it has ended.
    return { c, key: JSON.stringify(keyOf(c)), at: at > 0 ? at : str(c.status)?.toUpperCase() === "COMPLETED" ? 0 : Infinity };
  });
  const last = new Map<string, number>();
  for (const { key, at } of runs) last.set(key, Math.max(last.get(key) ?? 0, at));
  return runs.flatMap(({ c, key, at }) => (at === last.get(key) ? [c] : []));
}

export default {
  fields: { pulls: ["statusCheckRollup"] },
  read(raw, item) {
    // gh does not say here which event a run is of.
    item.checks = lastRuns(Array.isArray(raw.statusCheckRollup) ? raw.statusCheckRollup : [], (c) => [c.name, c.context, c.workflowName]).flatMap((c): GitHubCheck[] => {
      const name = str(c.name) ?? str(c.context);
      if (!name) return [];
      const workflow = str(c.workflowName);
      const link = httpsUrl(c.detailsUrl) ?? httpsUrl(c.targetUrl);
      return [{ name: workflow && workflow !== name ? `${workflow} / ${name}` : name, state: checkState(c), ...(link ? { url: link } : {}), ...actionsJob(link) }];
    });
  },
} satisfies DetailPart;
