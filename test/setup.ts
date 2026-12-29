// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";
import { reset } from "./sdk.tsx";

afterEach(() => {
  cleanup();
  reset();
});
