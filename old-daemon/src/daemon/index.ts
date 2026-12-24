// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon.js of a plugin whose daemon part is in Rust (daemon.wasm). A gasho-daemon of 1.114.0 or later runs the
// component in its place; an older one, and one behind an older Gasho server, runs this, which only tells the person to
// update them. A plugin's src/daemon/index.ts is then:
//
//   import manifest from "../../gasho-plugin.json" with { type: "json" };
//   import { updateNeeded } from "../../../old-daemon/src/daemon/index.ts";
//
//   export default updateNeeded(manifest);
//
// It is no plugin: it is in src/daemon/ because it becomes part of those plugins' daemon.js (.ael/system.k, daemon_side).
import { defineDaemonPlugin, PluginError, type DaemonPluginDefinition } from "@gasho/plugin-sdk/daemon";

export const UPDATE_NEEDED = "このプラグインは、gasho-daemon と Gasho サーバーの 1.114.0 以上で動きます。Gasho の設定から更新してください。";

/** A daemon part that answers every method of `manifest` (gasho-plugin.json) with UPDATE_NEEDED. */
export function updateNeeded(manifest: { methods: Record<string, unknown> }): DaemonPluginDefinition {
  const refuse = () => {
    throw new PluginError(UPDATE_NEEDED);
  };
  return defineDaemonPlugin({ methods: Object.fromEntries(Object.keys(manifest.methods).map((name) => [name, refuse])) });
}
