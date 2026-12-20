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
 * so: the second rule tells them it still runs, also when the copy gives it a result such as "session ended". The fork
 * runs in the peek's own folder, which Claude Code tells it of: the third rule keeps that out of the answer.
 */
export function promptOf(question: string, maxChars: number): string {
  const lines = [
    "いま、利用者が、この会話の作業中のあなたの様子を覗いている。この会話の続きとして、次のことを守って答える。",
    "",
    "- ツールは使わない。ファイルを変えず、コマンドも動かさない。いまの作業を続けたり、進めたりもしない。会話にあることと、あなたが知っていることだけで答える",
    "- 会話で結果がまだ返っていないツール呼び出しは、例外なく、いま実行中である（記録に結果がまだ出ていないだけ）。「中断された」「結果が不明」「推測」とは書かず、「いま」の項目に、その呼び出し（コマンド）を実行中と書く。結果が「session ended」「中断」などと返っていても、それは覗くための写しの都合で、実際には実行中である。そのことは書かない",
    "- 会話の中の作業ディレクトリと、いまの作業ディレクトリが違って見えても、それは覗くための一時のフォルダーである。そのことは書かない",
    "- 結論から書く。次の項目のうち、あてはまるものだけを、この順で、1 項目 1〜3 行で書く。あてはまることが無い項目は、項目ごと書かない（「特にありません」「なし」とも書かない）",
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
