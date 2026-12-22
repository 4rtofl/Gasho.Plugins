// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Writing the files this plugin keeps in its own folder on the working server (ctx.dataDir).
import fs from "node:fs/promises";
import path from "node:path";

/** Runs what it is given one at a time, in the order given. One that fails fails its own caller only: the next still runs. */
export function inTurn(): <T>(task: () => Promise<T>) => Promise<T> {
  let last: Promise<unknown> = Promise.resolve();
  return (task) => {
    const next = last.then(task);
    last = next.catch(() => undefined);
    return next;
  };
}

/** Writes the file whole (to a new file, then renamed over it). Two at a time would share that new file: see inTurn. */
export async function writeKept(file: string, value: unknown): Promise<void> {
  await fs.mkdir(path.dirname(file), { recursive: true });
  const tmp = `${file}.${process.pid}.tmp`;
  await fs.writeFile(tmp, `${JSON.stringify(value, null, 2)}\n`);
  await fs.rename(tmp, file);
}
