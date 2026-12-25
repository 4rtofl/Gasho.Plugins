// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

import assert from "node:assert/strict";
import { test } from "node:test";
import { fileTree, folderPaths } from "../src/web/item/file-tree.ts";
import type { GitHubFile } from "../src/types.ts";

test("folders that hold only one folder are one row, and each folder adds up what is in it", () => {
  const file = (path: string, additions: number): GitHubFile => ({ path, status: "modified", additions, deletions: 1, anchor: "" });
  const tree = fileTree([file("src/web/item/tabs/files.tsx", 5), file("src/web/item/file-tree.ts", 2), file("src/daemon/ops/files.ts", 3), file("README.md", 1)]);
  assert.deepEqual(
    tree.folders.map((d) => d.name),
    ["src"],
  );
  const src = tree.folders[0];
  assert.deepEqual(
    src?.folders.map((d) => [d.name, d.count, d.additions, d.deletions]),
    [
      ["daemon/ops", 1, 3, 1],
      ["web/item", 2, 7, 2],
    ],
  );
  assert.deepEqual(
    tree.files.map((f) => f.path),
    ["README.md"],
  );
  assert.deepEqual([tree.count, tree.additions, tree.deletions], [4, 11, 4]);
  assert.deepEqual(folderPaths(tree), ["src", "src/daemon/ops", "src/web/item", "src/web/item/tabs"]);
});
