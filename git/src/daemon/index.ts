// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The daemon.js for a gasho-daemon or a Gasho server older than 1.114.0, which runs no daemon.wasm: it only tells the
// person to update them. The daemon part itself is in Rust (lib.rs).
import manifest from "../../gasho-plugin.json" with { type: "json" };
import { updateNeeded } from "../../../old-daemon/src/daemon/index.ts";

export default updateNeeded(manifest);
