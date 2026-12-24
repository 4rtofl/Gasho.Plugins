// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the samples of test/samples/ are recorded from (npm run samples -- github-implement; test/samples.ts).
import type { Scene } from "../../test/samples.ts";
import head from "./scenes/head.ts";
import reads from "./scenes/reads.ts";
import writes from "./scenes/writes.ts";

export default [...head, ...reads, ...writes] satisfies Scene[];
