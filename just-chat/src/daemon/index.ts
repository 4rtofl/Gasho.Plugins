// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// daemon.js, for a gasho-daemon that does not run the daemon part (lib.rs, daemon.wasm): it tells the person to update.
import manifest from "../../gasho-plugin.json" with { type: "json" };
import { updateNeeded } from "../../../old-daemon/src/daemon/index.ts";

export default updateNeeded(manifest);
