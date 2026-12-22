// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

// Prompt builders for opening round, discussion turns, router selection, web research, and minutes.
import {
  MAX_RESEARCH_PER_MEETING,
  phaseOf,
  remainingMs,
  type DiscussionPhase,
  type Meeting,
  type Participant,
  type PendingResearch,
} from "../types.ts";

/** Default 5 opening questions from Spec 3.2 (taken from the top by participant count). */
export const DEFAULT_OPENING_PROMPTS = [
  "やるとしたら、いちばん強い理由は何か",
  "やめるとしたら、いちばん強い理由は何か",
  "この議題が当然だと思っている前提で、怪しいものは何か",
  "まだ誰も挙げなさそうな別案は何か",
  "実際にやると、最初につまずくのはどこか",
] as const;

export const PHASE_INFO: Record<DiscussionPhase, { label: string; guidance: string }> = {
  early: { label: "序盤", guidance: "論点と案を広げる" },
  mid: { label: "中盤", guidance: "対立点を掘り下げる" },
  late: { label: "終盤", guidance: "合意できる点と残る論点を絞る" },
};

export function formatRemaining(ms: number): string {
  const totalSec = Math.max(0, Math.ceil(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

/** Render the full meeting log (both speech and monologue of every AI, plus human and system entries). */
export function formatMeetingLog(meeting: Meeting): string {
  if (meeting.entries.length === 0) return "（まだ発言はありません）";
  const byId = new Map(meeting.participants.map((p) => [p.id, p]));
  const lines: string[] = [];
  for (const e of meeting.entries) {
    if (e.kind === "human") {
      lines.push(`[人間（あなた）] ${e.text}`);
    } else if (e.kind === "system") {
      lines.push(`[進行] ${e.text}`);
    } else {
      const name = byId.get(e.participantId)?.name ?? e.participantId;
      if (e.speech) {
        const src = e.sources?.length ? ` (出典: ${e.sources.join(", ")})` : "";
        lines.push(`[${name}] ${e.speech}${src}`);
      }
      if (e.monologue) {
        lines.push(`[${name} の独り言] ${e.monologue}`);
      }
    }
  }
  return lines.join("\n");
}

const SPEAKING_RULES = [
  "話し方のルール：",
  "- 1〜2 文の自然な口語で話す。相槌・疑問・一言のツッコミ・独り言だけでもよい",
  "- 箇条書き・見出し・プレゼン調は使わない",
  "- 「ちょっと発言いいですか？」「少し整理しますね」などと前置きしたときだけ、3〜5 文まで話せる",
  "- 安易に賛同したり褒め合ったりせず、違和感・反論・別案・前提への疑問を先に出す",
].join("\n");

/** Ask the router whether to rewrite the opening prompts for a non-pro/con topic (Spec 3.2). */
export function buildOpeningRewritePrompt(topic: string, count: number): string {
  const defaults = DEFAULT_OPENING_PROMPTS.slice(0, count)
    .map((q, i) => `${i + 1}. ${q}`)
    .join("\n");
  return [
    "あなたは複数 AI の会議のルーターです。",
    "次の議題に対して、最初の一巡で各 AI に配る問い（互いの意見を見せずに答えるための別々の観点）を確認してください。",
    "",
    "<議題>",
    topic,
    "</議題>",
    "",
    "既定の問い（賛否を問う議題向け）：",
    defaults,
    "",
    "判断基準：",
    "- 議題が「〜すべきか」「やるかやめるか」など賛否・可否を問う形なら、既定の問いをそのまま使う（rewrite: false）",
    `- 議題が賛否の形でない場合（「新機能の名前を考える」「構成案を出す」など）は、議題に合わせて互いに切り口が被らない問いをちょうど ${count} 個作る（rewrite: true）`,
    "",
    '次の JSON のみを返してください（余計な文章は書かない）：',
    '{"rewrite": false, "prompts": []}',
    `または {"rewrite": true, "prompts": ["問い1", "問い2", ...（ちょうど ${count} 個）]}`,
  ].join("\n");
}

/** Opening round prompt for one participant (no other AI's opinions shown; Spec 3.2). */
export function buildOpeningTurnPrompt(meeting: Meeting, participant: Participant, question: string): string {
  return [
    `あなたは会議の参加者「${participant.name}」です。`,
    "今は「最初の一巡」です。ほかの参加 AI の意見はまだ見ていません。あなたの第一声を出してください。",
    "",
    "<議題>",
    meeting.topic,
    "</議題>",
    "",
    `あなたへの最初の問い（この第一声だけに使う観点）：${question}`,
    "",
    SPEAKING_RULES,
    "- この場ではファイルの読み取りやコマンド実行はできません",
    "- 公開 Web で調べる必要がある事実確認があれば、「ちょっと調べてみます」と発言しつつ research に検索したいことを書けます（社内の事情など人間にしか分からないことは人間に質問する）",
    "",
    "次の JSON オブジェクトのみを返してください（Markdown の説明や前置きは不要）：",
    '{"speech": "発言（または null）", "monologue": "独り言（または null）", "research": "検索したいこと（不要なら null）"}',
    "※ speech と monologue の少なくとも一方は必ず空でない文字列にしてください。",
  ].join("\n");
}

export interface DiscussionPromptOptions {
  routerPrompt?: string | null;
  pendingResearch?: PendingResearch | null;
  isClosing?: boolean;
  canResearch: boolean;
}

/** Discussion or closing round prompt for one participant (Spec 3.3, 3.4, 5, 6). */
export function buildDiscussionTurnPrompt(
  meeting: Meeting,
  participant: Participant,
  now: number,
  opts: DiscussionPromptOptions,
): string {
  const phase = phaseOf(meeting, now);
  const rem = remainingMs(meeting, now);
  const remTurns = Math.max(0, meeting.maxTurns - meeting.aiTurnCount);
  const members = meeting.participants
    .map((p) => `${p.name}${p.id === participant.id ? "（あなた）" : ""}${p.status === "departed" ? "［退席］" : p.researching ? "［検索中］" : ""}`)
    .join("、");

  const sections: string[] = [
    `あなたは会議の参加者「${participant.name}」です。`,
    `参加者：${members}`,
    "",
    "<議題>",
    meeting.topic,
    "</議題>",
    "",
    opts.isClosing
      ? "現在の段階：ラスト1周（まとめの発言）。制限時間または発言上限に達しました。あなたの立場から最後にまとめを 1 回発言してください。"
      : `現在のフェーズ：${PHASE_INFO[phase].label}（目指すこと：${PHASE_INFO[phase].guidance}）／ 残り時間：${formatRemaining(rem)} ／ 残り発言枠：${remTurns}`,
    "",
    "<これまでの会話ログ（発言と独り言）>",
    formatMeetingLog(meeting),
    "</これまでの会話ログ>",
    "",
    SPEAKING_RULES,
  ];

  if (opts.pendingResearch) {
    const r = opts.pendingResearch;
    sections.push(
      "",
      "<あなたが先ほど行った Web 検索の結果>",
      `検索内容：${r.query}`,
      r.failure !== undefined
        ? `結果：検索できませんでした（${r.failure}）。情報があるかどうかは、まだ分かっていません。`
        : r.found
          ? `分かったこと：${r.summary}`
          : "結果：該当する確かな情報は見つかりませんでした。",
      r.sources.length > 0 ? `出典 URL：${r.sources.join(" , ")}` : "出典 URL：なし",
      "</あなたが先ほど行った Web 検索の結果>",
      r.failure !== undefined
        ? "指示：検索できなかったことを 1〜2 文で伝えてください。情報が無いと分かったかのようには話さないでください。"
        : "指示：上記の検索結果を踏まえ、分かったこと（見つからなかった場合はその旨）を 1〜2 文で共有してください。出典 URL がある場合は JSON の sources 配列に最大 3 つまで入れてください。",
    );
  }

  if (opts.routerPrompt) {
    sections.push("", `今回のヒント（ほかの参加者には見えていない）：${opts.routerPrompt}`);
  }

  if (opts.canResearch && !opts.isClosing) {
    const left = Math.max(0, MAX_RESEARCH_PER_MEETING - meeting.researchCount);
    sections.push(
      `- 公開 Web で調べられる客観的な事実を確認したい場合のみ、「ちょっと調べてみます」と発言して research に検索クエリを書いてください（残り検索枠：${left} 回）。社内事情など人間にしか分からないことは人間に質問してください`,
    );
  } else {
    sections.push("- 現在は新しく Web 検索はできません。research は必ず null にしてください");
  }

  sections.push(
    "",
    "次の JSON オブジェクトのみを返してください（余計な文章は書かない）：",
    opts.pendingResearch
      ? '{"speech": "発言（または null）", "monologue": "独り言（または null）", "research": null, "sources": ["https://..."]}'
      : '{"speech": "発言（または null）", "monologue": "独り言（または null）", "research": "検索したいこと（不要なら null）"}',
    "※ speech と monologue の少なくとも一方は必ず空でない文字列にしてください。",
  );

  return sections.join("\n");
}

/** Router prompt to select the next speaker and optional hidden 1-sentence question (Spec 4). */
export function buildRouterPrompt(meeting: Meeting, eligible: readonly Participant[], now: number): string {
  const phase = phaseOf(meeting, now);
  const rem = remainingMs(meeting, now);
  const candidates = eligible.map((p) => `- id: "${p.id}", 名前: "${p.name}", これまでの発言数: ${p.turnCount}`).join("\n");

  return [
    "あなたは複数 AI の会議のルーター（司会進行役）です。議論には加わらず、次に発言する AI を 1 体選びます。",
    "",
    "<議題>",
    meeting.topic,
    "</議題>",
    "",
    `現在のフェーズ：${PHASE_INFO[phase].label}（${PHASE_INFO[phase].guidance}）／ 残り時間：${formatRemaining(rem)} ／ 発言数：${meeting.aiTurnCount}/${meeting.maxTurns}`,
    "",
    "今回選べる候補 AI（この中から必ず 1 つ選ぶ）：",
    candidates,
    "",
    "<これまでの会話ログ>",
    formatMeetingLog(meeting),
    "</これまでの会話ログ>",
    "",
    "選び方：",
    "- 文脈・発言回数の偏り・残り時間を見て、議論を最も前進させる AI の id を選ぶ",
    "- 必要なら、次の AI にだけこっそり渡す一言の問い（prompt）を添える（例：「まだ誰も疑っていない前提を突いて」「反対側の視点から反論して」）",
    "- 直近で賛成・同意が続いているときは、必ず違和感や別視点・反論を促す一言の問い（prompt）を添える",
    "",
    "次の JSON オブジェクトのみを返してください（余計な文章は書かない）：",
    '{"next": "候補の id", "prompt": "一言の問い（不要なら null）"}',
  ].join("\n");
}

/** Background Web search prompt for an AI that declared `research` (Spec 6). */
export function buildResearchPrompt(topic: string, participantName: string, query: string): string {
  return [
    `あなたは会議の参加者「${participantName}」として、公開 Web を調べています。`,
    `会議の議題：${topic.slice(0, 500)}`,
    `調べたいこと：${query}`,
    "",
    "公開 Web を検索し、分かった事実を簡潔にまとめてください。ファイルやコマンドは使わないでください。",
    "見つからなかった場合は found を false にしてください。",
    "次の JSON オブジェクトのみを返してください：",
    '{"found": true, "summary": "分かったことの要約（2〜3文以内）", "sources": ["https://...", "https://...（最大3件）"]}',
  ].join("\n");
}

/** Minutes generation prompt for the minutes writer (Spec 3.4). */
export function buildMinutesPrompt(meeting: Meeting): string {
  const participants = meeting.participants
    .map((p) => `${p.name}（${p.modelLabel} / ${p.effort || "default"}${p.status === "departed" ? "・途中退席" : ""}）`)
    .join("、");

  return [
    "あなたは会議の議事録担当です。次の会議のログを読み、分かりやすい日本語の Markdown で議事録を作成してください。",
    "",
    "<議題>",
    meeting.topic,
    "</議題>",
    "",
    `参加 AI：${participants}`,
    "",
    "<会議ログ>",
    formatMeetingLog(meeting),
    "</会議ログ>",
    "",
    "必ず次の 4 つの見出し構成で出力してください（Markdown 本文のみを返し、前置きやコードブロックでの囲みは不要）：",
    "",
    "## 合意点",
    "## 対立点・懸念点",
    "## 未解決の論点",
    "## ネクストアクション",
  ].join("\n");
}
