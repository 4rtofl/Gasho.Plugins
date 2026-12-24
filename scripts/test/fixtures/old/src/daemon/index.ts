// A daemon.js for a gasho-daemon that runs no component, as a plugin moved to Rust has it (scripts/test/old-daemon.test.ts).
import manifest from "../../gasho-plugin.json" with { type: "json" };
import { updateNeeded } from "../../../../../../old-daemon/src/daemon/index.ts";

export default updateNeeded(manifest);
