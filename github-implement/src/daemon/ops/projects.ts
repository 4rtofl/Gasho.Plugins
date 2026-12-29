// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What the operation "projects" (projects.rs) answers.

/** The kinds of fields the screen shows; the others (title, assignees, labels, …) are the item's own. */
export type ProjectFieldType = "single_select" | "date" | "number" | "text" | "iteration";

/** A value as GitHub's mutations take it (ProjectV2FieldValue): one key. A date is YYYY-MM-DD. */
export type ProjectValue = { text: string } | { number: number } | { date: string } | { singleSelectOptionId: string } | { iterationId: string };

export interface ProjectOption {
  id: string;
  name: string;
  /** GitHub's name of its color: GRAY, BLUE, GREEN, YELLOW, ORANGE, RED, PINK or PURPLE. */
  color?: string;
}

export interface ProjectField {
  id: string;
  name: string;
  type: ProjectFieldType;
  /** Single select. */
  options?: ProjectOption[];
  value?: ProjectValue;
  /** How a single select's or an iteration's value shows: the option's name, the iteration's title. */
  valueName?: string;
}

export interface ProjectRef {
  id: string;
  number: number;
  title: string;
  url: string;
  /** gh's login may change its items. */
  canUpdate: boolean;
}

/** The item of a project that holds the issue or pull request. */
export interface ProjectItem {
  id: string;
  project: ProjectRef;
  fields: ProjectField[];
}

export interface ItemProjects {
  /** The node id of the issue or pull request, which a project is given to put it in. */
  contentId: string;
  items: ProjectItem[];
  /** Open projects gh's login may change, that do not hold it yet. */
  choices: ProjectRef[];
}

export type ProjectsRead = ItemProjects | { noScope: true };
