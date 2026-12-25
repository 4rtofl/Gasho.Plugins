// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The board plugins of a working server's folder as the web part gets them: their names, versions and problems, without
// their code, which the daemon part alone reads and runs (src/daemon/folder.rs, src/daemon/engine/).

/** A board plugin as the web part gets it. */
export interface PluginRef {
  /** Its folder's name. */
  name: string;
  /** Of its files: the same for the same code. */
  hash: string;
}

/** Why a board plugin cannot be used, or the folder cannot be read. */
export interface PluginProblem {
  /** The plugin; none for the folder itself. */
  plugin?: string;
  /** The file, by its path in the folder, and the line in it. */
  file?: string;
  line?: number;
  error: string;
}

/** The board plugins in a working server's folder, as the web part gets them (the methods `plugins` and `createPlugin`). */
export interface PluginSet {
  /** The folder. */
  dir: string;
  /** Changes whenever the plugins or their problems change. */
  version: string;
  /** Every folder with an index.ts, those that cannot be used too. */
  names: string[];
  /** The ones that can be used. */
  plugins: PluginRef[];
  problems: PluginProblem[];
  /** The daemon part runs their `state` and `headings` (its method `place`). One from before that leaves it out. */
  places?: true;
}
