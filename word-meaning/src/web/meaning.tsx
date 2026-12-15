// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// What shows in Gasho's popup by a word selected in one of Claude's answers: a button, and once it is pressed the
// meaning of the word in the text around it, from the daemon part (`meaning`).
import { useRef, useState, type ReactNode } from "react";
import { BookOpen, RefreshCw } from "lucide-react";
import { useRequest, type AnswerSelection, type AnswerSelectionProps } from "@gasho/plugin-sdk";
import { CONTEXT, type Meaning, type MeaningParams } from "../word.ts";

/** What `meaning` gets for a selection: the word, and as much of the answer around it as the setting can ask for. */
export const paramsOf = ({ text, answer, start, end }: AnswerSelection): MeaningParams => ({
  word: text,
  before: answer.slice(Math.max(0, start - CONTEXT.max), start),
  after: answer.slice(end, end + CONTEXT.max),
});

const BUTTON =
  "inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-sm outline-none transition-colors hover:bg-accent " +
  "hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring";

export function WordMeaning(props: AnswerSelectionProps) {
  const [asked, setAsked] = useState(false);
  // Without staleSeconds, a meaning read is kept while the page is open (selecting the word again shows it at once),
  // and a failure is asked again once the button is pressed again.
  const { data, error, loading, reload } = useRequest<Meaning>(
    asked ? { machine: props.machine.id, method: "meaning", params: paramsOf(props) } : undefined,
  );
  // The buttons go away once pressed: the focus moves to what stays around them, which is read out as it changes.
  const box = useRef<HTMLDivElement>(null);
  const press = (then: () => void) => () => {
    box.current?.focus();
    then();
  };

  let shown: ReactNode;
  if (!asked) {
    shown = (
      <button type="button" className={BUTTON} onClick={press(() => setAsked(true))}>
        <BookOpen className="size-3.5 text-muted-foreground" aria-hidden />
        意味を調べる
      </button>
    );
  } else if (data) {
    shown = (
      <div className="flex flex-col gap-0.5 px-2 py-1">
        <span className="text-xs font-medium text-muted-foreground">{props.text}</span>
        <p className="leading-relaxed">{data.meaning}</p>
      </div>
    );
  } else if (error && !loading) {
    shown = (
      <div className="flex flex-col items-start gap-0.5">
        <p className="px-2 pt-1 text-red-600 dark:text-red-400">{error}</p>
        <button type="button" className={BUTTON} onClick={press(reload)}>
          <RefreshCw className="size-3.5 text-muted-foreground" aria-hidden />
          もう一度調べる
        </button>
      </div>
    );
  } else {
    shown = (
      <div className="flex items-center gap-1.5 px-2 py-1 text-muted-foreground">
        <BookOpen className="size-3.5 animate-pulse" aria-hidden />
        意味を調べています…
      </div>
    );
  }

  return (
    <div ref={box} tabIndex={-1} aria-live="polite" className="outline-none">
      {shown}
    </div>
  );
}
