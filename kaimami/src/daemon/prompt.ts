// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// The built-in prompt sent to the fork (README.md「内蔵のプロンプト」), and the person's question after it.

/** The range of the setting maxChars (gasho-plugin.json). */
export const CHARS = { default: 600, min: 100, max: 2000 };

/** The setting maxChars, a whole number in its range, its default when it is not a number. */
export const maxCharsOf = (v: unknown): number =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(CHARS.max, Math.max(CHARS.min, Math.round(v))) : CHARS.default;

/**
 * What the fork is asked. Claude Code and Codex take a tool call without its result for one that was cut off, and say
 * so: the second rule tells them it still runs.
 */
export function promptOf(question: string, maxChars: number): string {
  const lines = [
    "いま、利用者が、この会話の作業中のあなたの様子を覗いている。この会話の続きとして、次のことを守って答える。",
    "",
    "- ツールは使わない。ファイルを変えず、コマンドも動かさない。いまの作業を続けたり、進めたりもしない。会話にあることと、あなたが知っていることだけで答える",
    "- 会話で結果がまだ返っていないツール呼び出しは、中断されたのではなく、いま実行中である。「いま」の項目に、実行中として書く",
    "- 結論から書く。次の項目のうち、あるものだけを、この順で、1 項目 1〜3 行で書く",
    "  1. いま: いま何をしているか",
    "  2. 済んだこと: ここまでにやり終えたこと",
    "  3. 次・残り: これからやること、残っていること",
    "  4. 決めたこと: 決めたことと、その理由",
    "  5. 詰まり・待ち: うまくいっていないこと、利用者の返事を待っていること",
    "  6. 変えたもの: 変えたファイル、動かしたコマンドのうち、利用者が知るべきもの",
    "- 削るのは言い回しだけにする。事実は削らない。ファイルのパス、番号（Issue・PR・行）、数値、コマンド、エラーの文言、固有名詞は、略さずそのまま書く",
    "- 同じことを 2 度書かない。前置き、あいさつ、「〜と思います」のような緩衝の言葉、作業の流れの語り直しは書かない",
    "- 確かめていないことは、「推測」と付ける。分からないことは、分からないと書く",
    `- 全体で ${maxChars} 字ほどにおさめる。字数が足りないときは、項目を減らさず、言い回しを詰める`,
    "- 利用者がこの会話で使っている言葉で書く",
  ];
  if (question) {
    lines.push("", `利用者の質問: ${question}`, "この質問の答えを先に 1〜3 行で書き、そのあとに、上の項目のうち、答えに関わるものだけを書く。");
  }
  return lines.join("\n");
}
