# GitHub Implement（github-implement）

worktree の Issue（ブランチ名の番号）と Pull request（そのブランチのもの、手で足したもの）を、セッションと並んだタブで読み、GitHub を開かずに操作する。gh は gasho-daemon の `ctx.github` で動かす。プラグインの API 1.10 に対応した Gasho が要る。マージ済みの worktree を消すため、権限 `worktree.remove` を使う。

- タブの行に、Issue と Pull request が 1 件ずつと、一覧と足す欄のある「GitHub」が並ぶ。Issue と Pull request のタブのアイコンは、GitHub と同じ形と色で状態（Open・Draft・マージ済み・閉じた・対応しないで閉じた・重複で閉じた）を出す
- 1 件の画面は、題と、状態の行（右端に閉じる・開き直す・Draft の切り替え・会話のロックなどのボタン）、見出しをそろえた行（担当、ラベル、Pull request のブランチなど）と、タブに分かれる。タブは「会話」「コミット」「チェック」「ファイル」で、Issue は「会話」だけ
- 画面の幅が 64rem（文字の大きさが既定なら 1024px）以上あると、GitHub と同じく 2 列にする。右の列（18rem）に、レビュアー・担当・ラベル・Project・マイルストーン・閉じる Issue（Issue では閉じる Pull request）を、見出しを上にして並べる。左の列には、題・状態の行・Pull request の親と子とブランチ・Issue の親と sub-issue・マージの枠・タブが残る。左の列を下へスクロールしても、右の列は画面の上に残る。右の列が画面より長いときは、右の列の中だけでスクロールして一番下の欄まで見られる。右の列でも、足す・外す・変えるは 1 列のときと同じに使える。幅はブラウザーの窓ではなく、この画面が使える幅で決め、それより狭いと今までの 1 列に戻る
- 1 件の画面は、ほかのリポジトリの Issue・Pull request も開く。「親」「sub-issue」「閉じる Pull request」「閉じる Issue」「親と子」の行と、本文・コメント・レビューの番号を押すと、リポジトリが違っても worktree の中のこの画面で開き（⌘・Ctrl・Shift を押しながらだと、ブラウザーの新しいタブで開く）、読み取りと操作はそのリポジトリに対して行う。右上の「GitHub」は、そのリポジトリの番号の GitHub のページを開く。ほかのリポジトリの番号は worktree のタブに足さず、worktree のタブの新着の数と「マージ済み」の枠は、worktree のリポジトリの番号のものだけを扱う
- 画面の URL の params は、worktree のリポジトリの番号なら worktree のタブと同じ `kind`・`number`、ほかのリポジトリの番号なら `kind` と `ref`（`owner/name#番号`）。Gasho は、URL がタブの params を全部含むとそのタブを選んだ表示にするので、ほかのリポジトリの番号に `number` を使うと、同じ番号の worktree のタブが選ばれて見える。本文の番号のように種類が分からないときは `kind` を付けず、画面は読んだ種類で出す
- 「そのブランチのもの」は、このリポジトリのブランチから出た Pull request で、fork の同じ名前のブランチから出たものは入れない。マージ済みのものは、worktree の HEAD がその head の commit と同じときだけ入れる（同じブランチ名で前にマージされたものを、作り直した worktree のものとしない）。HEAD は、Claude Code が信頼したフォルダー（`ctx.folders()`）にその worktree か本体の checkout があるときに、そこで `git worktree list --porcelain` を流して読む。読めないときは、マージ済みのものを入れない
- origin の URL のリポジトリ名が変わっても（Org や名前の変更、大文字小文字の違い）、GitHub が同じリポジトリと答えるなら、手で足した番号は残る
- マージ済みの Pull request を、その head のブランチの worktree（main の worktree ではないもの）で開き、その Pull request が上の「そのブランチのもの」に入っていると、「マージ済み」の枠に「worktree とセッションを削除」のボタンを出す。確かめのダイアログに、worktree のフォルダー・ブランチと、一緒に終わるセッションの名前を出し、「ローカルのブランチも消す」は既定で入れておく。Pull request の head の commit を push 済みとして渡すので、squash でマージして GitHub のブランチを消したあとでも、手元の commit が head までならそのまま消せる。未コミットの変更や push していない commit があるときは件数を出し、「変更を捨てて削除」をもう一度押したときだけ消す。消えると Gasho がホームへ移る。working server がオフラインのときや、gasho-daemon が古いときは、ボタンを押せなくして理由を出す
- 設定 `removeMergedMinutes`（分。既定の 0 は止める。ここ 24 時間に開いた worktree だけを見るので、720 分まで）を 1 以上にすると、上の削除を、確かめずに行う。消すのは、ここ 24 時間に開いた worktree のうち「マージ済み」の枠が出るもので、最後に使ってから設定の分がたったもの。最後に使ったときは、中のセッションが最後に動いたときと、Gasho でその worktree の画面を最後に開いていたときの新しいほう。github-review のレビュー用の worktree（`review-…`）は、github-review が片付けるので消さない。セッションが作業中・確認待ちのとき（送る前の入力やバックグラウンドの作業があるときも）は消さない。変更を捨てずに消すので、未コミットの変更か push していない commit があると消さず、理由を「マージ済み」の枠に出し、その worktree がもう一度使われるまで試さない。Gasho のセッションか worktree の画面を開いているブラウザーが 1 分おきに見て、ブラウザーがいくつあっても、1 つの worktree を消すのは 1 つのブラウザーだけにする。動いているあいだは、`refreshSeconds` を 0 や 600 秒より長くしていても、ここ 24 時間に開いた worktree を 10 分おきに gh で読む（worktree 1 つにつき 1 点）
- 「Project」の行に、入っている Project（GitHub Projects）と項目の値を出す。Project に足したり外したり、単一選択・日付・数・文字の値を変えたりできる（イテレーションは出すだけ）。gh に `project` の権限が要り、無いときは `gh auth refresh -s project` で足すよう画面に出る
- 会話は、本文をいちばん上に、その下にコメント欄を置き、コメント・レビューと、ラベル・担当を付けた・外した、閉じた・開き直した・マージしたを、新しい順に並べる（GitHub の新しい Pull request の画面と同じ）。コメントは新しい 200 件までにし、1 件の答えが 8MB を超えるときは古いコメントとレビューから省く。省いた件数は、いちばん下に出す
- 題・本文・コメント・レビューと、Issue・Pull request を作る欄の書きかけは、ページを開いているあいだ残る（中のタブやセッションのタブへ移って戻っても残る）。書きかけは番号ごとに残り、別の番号を開いても、前の番号の書きかけは移った先に出ず、前の番号に戻ると出る。送っているあいだに打った文字は、送り終えても欄に残す（Pull request を作る欄は、作っているあいだ書けなくする）
- 読み込み中は Skeleton、読めなかったときは Alert、操作の結果は Toast で出す。担当やラベルを外す・閉じるなど、元に戻せる操作は、Toast の「元に戻す」で取り消せる。Toast のボタンへは F8 で移れる（Esc で閉じて元の場所に戻る）
- 本文と、自分が編集できるコメントのタスクリスト（`- [ ]`）のチェックボックスを押すと、その項目の `[ ]`・`[x]` だけを書き換えて GitHub に保存する。保存の前に GitHub の今の本文を読み、画面に出している本文と違っていれば保存せずに Toast でそう出し、読み直した本文を出す。Toast の「元に戻す」で押す前の本文に戻す（そのあいだに GitHub で変わっていれば戻さない）。保存しているあいだと、ほかの操作をしているあいだは押せない。他人・bot のコメントとレビューの本文のチェックボックスは押せない。プラグインの API 1.28 より前の Gasho の画面では、どれも押せない（`api` は上げない。daemon の部分は gasho-daemon が言う版までしか動かず、今の gasho-daemon は 1.21 のため）
- 本文・コメント・レビューに、GitHub と同じ 8 種類のリアクションを付け外しできる。絵文字にポインターを置くと、付けた人を 10 人まで名前で出す
- 担当とレビュアーの欄と、会話の本文・コメント・レビューを書いた人の名前の左に、GitHub のアイコンを出す（レビュアーのチームも）。アイコンの URL は、リアクションなどを読む会話の GraphQL（操作 `comments`）で一緒に読み、GitHub の点数は増えない。GitHub はアイコンをログインなしで返すので、非公開リポジトリの人のアイコンも画面が GitHub から直接読む。URL が無いときと読み込めなかったときは、アイコンを出さずに名前だけを出す。担当とレビュアーの欄もこの読み取りを使うので、会話のほかのタブを開いているあいだも読む（1 件の読み取りと同じく、版が変わったときと前に読んでから 10 分たったときだけ gh で読み直す）
- ここ 24 時間に開いた worktree を、設定 `refreshSeconds`（既定 60 秒、0 で止める）の間隔で裏でも読み直す。設定画面に、間隔ごとに GitHub の上限の半分に収まる worktree の数と、working server ごとのいまの点数を半円のゲージで出す
- 間隔ごとに gh で読むのは、worktree のタブの読み取り（1 点）だけにする。そこで分かる各 Issue・Pull request の版（更新日時。開いている Pull request は、head と base のコミット、マージの可否、チェックの状態ごとの数も）が同じあいだは、1 件の本文・コメント・ファイルなどを、gasho-daemon が覚えた答えから返す。版が変わったときと、前に読んでから 10 分たったときだけ gh で読み直す。更新日時を変えないリアクションや Project の値は、10 分以内に出る。再読み込みのボタン（⌘K の「再読み込み」も）を押すと、そのリポジトリのタブ・1 件・会話などの部品を、押した後に gh で読んだ答えで出す
- ラベルが 200 件以上、担当にできる人が 100 人以上いるリポジトリでは、選ぶ一覧に入れた語を GitHub でも探す（GitHub は語の先頭が合うものを返す）。ラベルの「新しく作る」は、GitHub で見つからなかった名前にだけ出す。新しい Pull request の base の候補は、commit の新しいブランチから 100 件（ブランチは名前の順に 1000 件まで読む）
- 裏の読み直しで増えたコメント・レビュー・終わったチェックの数を、ブランチ名の番号の Issue と、このブランチの開いている Pull request のタブに出す（タブを開くと消える。手で足したものと閉じたものは裏で読み直さないので出さない）。⌘K（Mac 以外は Ctrl+K）で、いまの画面の操作と worktree の Issue・Pull request を探して実行できる。開いた直後は、GitHub に書き込まない操作を選んでおく。本文とコメントの #番号・ほかのリポジトリの owner/name#番号・commit の hash はリンクの色で出す。#番号 と owner/name#番号 は押すと下の 1 件の画面で開き（#番号 は開いている画面のリポジトリのもの）、commit の hash は GitHub で開く。#番号 にポインターを置くと、GitHub と同じカード（リポジトリと作られた日、題と番号、状態、本文の書き出し、ラベル、自分が担当・作成・コメントしたか）が出る
- 部品は easyui（easyui.site）のものを `src/web/ui/` に写し、Gasho の色に直した（framer-motion を同梱する）

## 足すときの置き場

足すものは、どれも 1 つ 1 ファイルで置く。画面と daemon の部分は、フォルダーの中のファイルを全部読み込む（Vite の `import.meta.glob`）ので、ほかのファイルに登録を書き足さない。並行の Pull request が同じ行を変えてぶつからないようにするため。

| 足すもの | 置き場 | 書き出すもの |
|---|---|---|
| daemon の部分の操作 | `src/daemon/ops/<操作>.ts` | `{ kind: "read" \| "write", run(params, ctx) }`。ファイル名が操作の名前になる |
| 1 件の読み取り（`gh issue view` / `gh pr view --json`）に足す項目 | `src/daemon/detail/<名前>.ts` | `{ fields: { issues?, pulls? }, read(raw, item) }`。足す型は同じファイルで `declare module "../../types.ts"` に書く（`detail/commits.ts` が見本） |
| 1 件の画面のタブ | `src/web/item/tabs/<名前>.tsx` | `ItemTab`（`src/web/item/parts.ts`） |
| 題とタブのあいだの行 | `src/web/item/sections/<名前>.tsx` | `ItemSection`。`place` が `"actions"` なら状態の行の右端のボタン、`"row"` なら見出しをそろえた行（`Row`、`src/web/item/row.tsx`）、無ければその下の枠。`side`（右の列での順番）があると、2 列の幅では右の列に置く。右の列では `Row` が見出しを上にして描き、`Row` を使わない枠は `useInSide()` で見分ける |
| 会話の項目、本文の下に出すもの | `src/web/item/conversation/<名前>.tsx` | `ConversationPart`。`useEntries` は項目を返すフックで、`UnderBody` は本文の下（項目の上）に出す部品。項目の `pin` で、時刻によらずいちばん上か下に置ける |
| 1 件の画面の ⌘K の操作 | `src/web/item/commands/<名前>.tsx` | `ItemCommands`（`src/web/item/palette.tsx`）。`useCommands` は、いま走らせられる操作を返すフック |
| テスト | `test/<操作>.test.ts` | |

- 部品の中では、`useItem()`（`src/web/item/context.tsx`）で、いまの Issue・PR と、変える操作を走らせる `run` を使う。`run` に `undo` を渡すと、Toast に「元に戻す」が出る。操作のあとは、1 件とタブを読み直す。部品が自分で読むものは `useAfterChange` で読み直す
- 画面から daemon の部分を呼ぶときは、`readOp(machine, "<操作>", params)`（`useRequest` に渡す）と `useWriteOp()`（`src/web/daemon.ts`）を使う
- `gasho-plugin.json` の `version` は、機能を足す Pull request では上げない。公開するときに 1 回上げる

## daemon の部分のメソッド

`gasho-plugin.json` の `methods` は `read`（30 秒）と `write`（60 秒）の 2 つだけで、どちらも `{ op: "<操作>", ... }` を受け取り、`src/daemon/ops/` の操作を走らせる。`write` の操作を `read` で呼ぶと断る（`write` の呼び出しだけが Gasho の操作のログに残るため）。

操作の名前・引数・結果は、`src/daemon/ops/<操作>.ts` の先頭のコメントに書く。ここには表にしない（操作を足す Pull request が、同じ表に行を足してぶつかるため）。
