<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

# カンバン（kanban）

サイドバーの「カンバン」で、選んだ repo の worktree と自分の Pull request を、6つの列（自分の番、エージェント作業中、GitHub 待ち、レビュー待ち、Blocked、完了）のボードに並べる。旧モノレポ 4rtofl/Gasho.Legacy の PR #8（元は [4rtofl/Dashboard](https://github.com/4rtofl/Dashboard)）をプラグインに移したもの。カードをどの列に置くかと、カードのメニューから Claude に送る指示は、人によって進め方が違うので、repo ごとに選んだカンバン用のプラグイン（書き方は [plugins/AGENTS.md](plugins/AGENTS.md)）が決める。カンバン用のプラグインは、カンバンのビルドに入れず、working server の置き場のフォルダーから読み込む（下の「カンバン用のプラグインの置き場」）。プラグインを選んでいない repo のカードは、「自分の番」に並べる。「Blocked」の列には、カンバン用のプラグインではなく、利用者がカードのメニューから手で置く（下の「Blocked」）。

- 表示するリポジトリは、「表示するリポジトリ」から working server ごとに選ぶ（1台に30まで）。左の欄で探して「追加」を押すと右の欄に入り、右の欄で外せる。選べるのは、Gasho がセッションを起動できるフォルダー（Claude Code が信頼しているフォルダー）にある GitHub の repo で、worktree がいくつあっても、repo ごとに primary checkout の1つ（submodule なら、それを取り出したフォルダー）にまとめる。右の欄では、選んだ repo ごとに、カードを置く列を決めるカンバン用のプラグインも選べる。前に選んで、今は見つからない・GitHub に無い repo も右の欄に出るので、外せる。選んだ repo とプラグインは、working server のこのプラグイン専用のフォルダー（`~/.local/share/gasho/plugin-data/kanban/watched.json`）に覚える（壊れていれば、何も見ていないところから始める）。選び直すと、ホームの「最近の操作」に残る。選べる repo の一覧は、フォルダーごとに git に聞いて作る
- daemon の部分が、repo ごとに `git worktree list` と、working server の gh で自分の Pull request（開いているものと閉じたもの）を読む。gh は、gasho-daemon に実行してもらう（SDK の `github::read`）。repo は GitHub の今の名前で読む（origin が Org の改名前の名前のままでも、Pull request が出る。名前は 1 時間に 1 回、GraphQL で引く）。読むのは、どこかのブラウザーでカンバンを開いているあいだだけで、1分に1回まで（画面が1分おきに呼び、前に読み始めてから50秒たっていれば読み直す）。「今すぐ見直す」で、gasho-daemon が覚えている gh の結果を使わずに、すぐに読み直す（10秒以内に読み始めたばかりなら読まない）。読めなかった repo は、前に読めたカードを出したまま、理由を上に出す
- repo に選んだカンバン用のプラグインに `fetch` があれば、読み直す2回に1回（「今すぐ見直す」と、プラグインを選んだときはすぐ）、daemon の部分がそれを呼び、返した値をプラグインの `state` と `headings` に渡す。`fetch` は gh のほかに working server のコマンド（`git`・`gasho-daemon`・`ps`・`lsof`。`gasho-plugin.json` の `wasm.commands`）も動かせ、次に呼ぶときまで残す値を、このプラグイン専用のフォルダーの `stores/` に書ける。GitHub の GraphQL の残りが1時間に1000点を切ったら（`gh api rate_limit` で読む。これは点を使わない）、残りが戻る時刻まで `fetch` を呼ばず、前に返した値を使い、そうボードの上に出す。`fetch` が失敗した repo は、前に返した値を使い、理由を上に出す
- worktree 1つを1枚のカードにする。HEAD が detached の worktree もカードにし、「detached」と出す。rebase がコンフリクトで止まっている worktree は「rebase 中」と出し、rebase しているブランチの Pull request と結び付ける。worktree のない、開いた Pull request も1枚のカードにする。primary checkout は、開いた Pull request があるか、会話が作業しているか答えを待っているときだけ出す。フォルダーが消えた worktree（`git worktree list` の `prunable`）は出さない
- worktree には、そのブランチの自分の Pull request を付ける。fork の同じ名前のブランチから出したものは付けず、worktree のないカードにする。閉じたものとマージ済みのものは、worktree の HEAD がその Pull request の最後の commit のときだけ付ける（前にマージした Pull request と同じ名前のブランチで作り直した worktree には付けない）。github-review が作った review の worktree（primary checkout の隣の `review-<repo の名前>-<番号>`、その名前がふさがっていたときの `review-<owner>-<repo の名前>-<番号>`、前の名前の `review-<番号>`）には、誰が出したものでも、その番号の Pull request を付ける
- カードには、Pull request の状態（まだない、開いている、Draft、マージ済み、クローズ済み）をアイコンで出し、カンバン用のプラグインがその列に置いた理由を一言出す。プラグインが付けた印（デプロイした Stack など）も出す。プラグインが見出しを返せば、ボードの上に並べる（見本は、Stack ごとに最後にデプロイした worktree）。プラグインが列を決められなかったカードは「自分の番」に置き、そう出す。Claude Code の会話は、Gasho が起動したものに限らず、その working server で動いているものをすべて見て、会話の作業フォルダーを含む、いちばん深い worktree のカードに付ける
- カードを押すとメニューが開き、カンバン用のプラグインが決めた指示を、その worktree で最後に使った Gasho のセッションに送れる（なければ、その worktree で起動して送る）。起動が終わる前に同じ worktree でもう一度選んでも、起動するのは 1 つで、続けて選んだ指示は、そのセッションに選んだ順に送る。送ったあともボードのままで、下に出る知らせからセッションを開ける。自由に書いた指示は、メニューからは送れない（セッションの画面で送る）。メニューからは、その worktree の Gasho のセッションも開ける（なければ、その worktree で起動して開く）。Pull request があれば、GitHub で開ける。PR の題やタグを押しても GitHub には移らない。Claude Code がフォルダーを信頼するかを聞いたときは、起動する前に確かめる。いくつかのカードで続けて起動したときは、1件ずつ、聞かれた順に確かめ、ほかのカードがセッションを起動しているあいだは、起動したセッションに移らず、下の知らせから開ける。確かめる前にボードを離れたときは、ボードに戻ったときに確かめる
- 同じ列の中では、Pull request が長く動いていないものを上に出す
- ほかの人の返答や判断を待っているカードは、メニューの「Blocked にする」で、「Blocked」の列（レビュー待ちと完了のあいだ）に置ける（下の「Blocked」）
- PC では、カンバンをページの高さに収め、カードがページの下端を超える列は、その列の中でスクロールする（スクロールバーは出さない）。列の上で横にスクロールすると、ボードが横に動く。スマホでは列を1つずつタブで出し、ページごとスクロールする
- 列ごとに、並び（既定の順か、Issue 番号・PR 番号・最終更新の昇順・降順）、表示（詳細か、1行の簡潔）、幅を変えられる。番号や更新の時刻がないカードは、どちらの向きでも下に並べる。最初はレビュー待ちと完了を簡潔にする。幅は、列の右端のつまみをドラッグするか、つまみを選んで左右キー（Shift で4倍）で変え、ダブルクリックで元に戻す。どれも、ブラウザーごとに覚える
- 使えるのは、gasho-daemon と Gasho サーバーが `wasm.api` のプラグインの API に対応した working server（daemon の部分は、プラグインの API 2 の wasm の `daemon.wasm`。古い gasho-daemon では、更新を促す文だけを出す）。オフラインの working server の repo のカードは出さない
- ボードの上の「プラグインを作る」で、ボードの右に欄を開き、カンバン用のプラグインを Claude と話しながら作り、直せる（下の「プラグインを作る」）。Gasho の画面がプラグインの API 1.24（SDK の `Transcript`・`MessageInput`・`useResumeSession`）に対応しているときだけ出す。`gasho-plugin.json` の `api` は、1.21 のままにする（gasho-hub は、`api` が gasho-daemon の版より新しいと、daemon の部分を使わせない）

## Blocked

ほかの人の返答や判断を待っているカードを、今すぐ手を付けられるカードと分けて置く列。列は次に動く人の順に並べていて、Blocked のカードはレビュー待ちと同じく、ほかの人が動くのを待つので、レビュー待ちと完了のあいだに置く。

- カードのメニューの「Blocked にする」で、誰の何を待っているかを一言（200 文字まで。空でもよい）書いて置く。書いているあいだにカードの列が変わっても、working server の接続が切れても、書いた文は残る。カードがボードから無くなったら閉じる。Pull request がマージ・クローズされたカードには出さない
- Blocked のカードには、書いた一言と、置いてからの時間を出す。1 行の簡潔なカードは、置いてからの時間だけを出し、一言はポインターを重ねたときに出す
- Blocked のカードのメニューにも、カンバン用のプラグインが決めた指示と理由・印を出す。「Blocked を外す」で、プラグインの `state` が決める列に戻す
- 置いた記録（repo の primary checkout、カードの worktree か Pull request の番号、一言、置いた時刻）は、daemon の部分が working server のこのプラグイン専用のフォルダー（`~/.local/share/gasho/plugin-data/kanban/blocked.json`）に書く。画面はボードと一緒に受け取るので、どのブラウザーで開いても同じカードが Blocked に並ぶ。ほかのブラウザーには、次にボードを読んだとき（1分以内）に出る
- worktree のカードは worktree のパスで、worktree の無い Pull request のカードは Pull request の番号で覚える。番号で覚えた Pull request に、あとから worktree ができたときは、その worktree のカードを Blocked に置く
- repo を読んだとき、Pull request がマージ・クローズされたカード（worktree の HEAD がその Pull request の最後の commit のもの）と、worktree が消えたカードの記録を消す。そのカードは、プラグインの `state` が決める列（見本では完了）に戻る
- 見るのをやめた repo の記録は残し、また見たときに使う

## プラグインを作る

ボードの上の「プラグインを作る」で、ボードの右に欄を開く（スマホの幅では、ボードの代わりに画面いっぱいに出し、上の「ボード」でボードに戻る）。欄では、カンバン用のプラグインの置き場を作業フォルダーにした Gasho のセッションと話す。置き場には書き方（`AGENTS.md`）があるので、Claude Code はそれを読んで `<名前>/` を書く。

- 欄の上で、話す相手のプラグインを選ぶ。そのプラグインを使っている repo も出す。working server が 2 台以上なら、プラグインの名前の前に working server の名前を出す
- 「新しく作る」では、名前（英数字と `-`・`_`）、使う repo（表示しているリポジトリから選ぶ。今のプラグインも出す）、見本（`example/`）を写して始めるかを決め、頼む例（「CI が落ちている PR のカードを『自分の番』に置く」など）を押すと入力欄に入る。最初の頼みごとを送ると、`<名前>/` を作り（見本を写すときは置き場の `example/`、無ければカンバンが置く見本）、選んだ repo でそのプラグインを使うようにし、置き場でセッションを起動して、どこに何を作るかを添えて頼みごとを送る。`<名前>/` を作ったあとで起動か送信に失敗したら、書いた文を、作ったプラグインの会話の下の入力欄に残すので、そこから送り直せる
- 既にあるプラグインでは、最初の頼みごとに、どのプラグインの話かを添えて送る。その後は、会話の下の入力欄（SDK の `MessageInput`）で送る。会話はセッションの画面と同じ形（SDK の `Transcript`）で出す
- 書きかけは、Gasho のページを開いているあいだ、「新しく作る」では working server ごとに、既にあるプラグインではプラグインごとに残す（`usePluginState`）。working server の接続が一度切れても消えない。送れたら、送った文だけを消し、送っている間に書き足した文は残す（送った文を書き換えていたら、今の文をそのまま残す）。`MessageInput` には欄から文を入れられないので、送れていない文があるあいだは、会話の下に欄の入力欄を出す
- セッションは、置き場を作業フォルダーにして、ファイルを書けるふつうのセッションとして起動する（`profile: "chat"` は使わない）。Claude Code が置き場を信頼していなければ、カードから起動するときと同じように、起動の前に確かめる
- gasho-daemon は、プラグインのデータの置き場の中で動く Claude Code を、ふだんはセッションの一覧に出さず、hooks も受け取らない。欄の会話と作業の状態が出るのは、gasho-daemon 1.57.0 からで、Beta 機能「カンバン用のプラグインを Claude と話しながら作る」（`kanban-plugin-chat`）が On のときだけ。Off のときは、欄が起動したセッションは Gasho に出ず、欄に会話が出ない。欄は、起動したか開き直したセッションが 30 秒たっても一覧に出なければ、開き直さずにその理由を出す
- プラグインごとに最後に使った会話を、daemon の部分が覚え（このプラグイン専用のフォルダーの `chats.json`）、欄を開くとその続きを出す。Gasho がもうそのセッションを出していなければ（Claude Code が終わったなど）、開いたときに 1 回、続きとして開き直す（`useResumeSession`）。起動したばかりのセッションは、Gasho の一覧に出るまで 30 秒待つ。欄の上の「新しい会話」で、空の会話から始め直す
- Claude の作業中（頼みごとを送ってから、そのセッションの作業が終わるまで。`useSessionActivity` とセッションの状態で見る）は、その working server のボードが、プラグインのコード、repo ごとに選んだプラグインと、その repo の読めなかった理由を、作業を始めたときのまま使う（`fetch` の値は、そのコードの `fetch` が最後に返したもの）。置き場に書きかけのファイルが保存されても、「読み込めない」は出ず、カードも列を移らない。欄の会話の下に「作業が終わったら、ボードを描き直します」と出す
- 作業が終わると、プラグインを 1 回だけ読み込み直し、読み込めたところでボードを描き直す（10 秒で読み込めなければ、そこで描き直す）。プラグインが変わっていれば、ボードの上に「<名前> を読み込み直しました。N 枚のカードの列が変わりました。」と出し、列が変わったカードに枠と元の列（「自分の番から」など）を出す。知らせを閉じるか、次に読み込み直すまで出す。スマホの幅では、会話の下にも列が変わったカードと「ボードで見る」を出す
- 欄を閉じても、Claude の作業が終わるまでボードは待ち、終わったら同じように描き直す
- ボードの上の「読み込めないカンバン用のプラグインがあります」に「Claude に直してもらう」を出す（読み込めないプラグインが 2 つ以上なら、プラグインごとに出す）。押すと、欄でそのプラグインの会話を開き（無ければ起動し、終わっていれば続きとして開き直す）、ファイル・行・理由を付けて、読み込めるように直すよう送る

## カンバン用のプラグインの置き場

working server ごとに、カンバンのフォルダーの下の `~/.local/share/gasho/plugin-data/kanban/plugins/` に置く。カンバンを更新しても、カタログから入れ直しても残る。

- カンバンが動き始めるたびに、型（`types.ts`）、書き方の説明（`AGENTS.md` と、それを読み込む `CLAUDE.md`）、`place.ts`、`package.json`、`tsconfig.json` を置き直し、前の版が置いた `check.ts` を消す。見本（`example/`）は、フォルダーが無いときだけ置く。各自のプラグインは書き換えない。置くものは、この repo の [plugins/](plugins/) にあるものと同じ
- daemon の部分が、置き場の `<名前>/index.ts` と、それが import するファイルを、型を取り除いて読み込み（Node.js 24 の `stripTypeScriptTypes` と同じ swc）、`daemon.wasm` に入れた JavaScript のエンジン（Boa）で `fetch`・`state`・`headings` を動かす。待たずに続ける処理が 1 回に 3 秒を超えたとき、メモリーを 128MB より多く使ったときは、そのプラグインだけを止めて、理由を出す。入れ子が深すぎるファイル（かっこや関数で 50 段ほど）は、エンジンがスタックを使い切って daemon の部分ごと止まるので、読み込む前に断る（`src/daemon/engine/source.rs`。スタックの大きさは `src/daemon/build.rs`）。画面の部分は、カードの一覧を送って、列・印・操作・見出しを JSON で受け取る。プラグインのコードは、画面の部分に送らない
- 画面の部分は、受け取った答えのうち、形の合うものだけを使う。知らない列のカードは「自分の番」に置き、文字列でない文と、長すぎる文（カードや見出しに出す文は 2,000 文字、説明と操作の文は 20,000 文字まで）の印・操作・見出しは出さない
- `state` と `headings` を動かせない古い daemon の部分（1.3.4 まで）につながったときは、カンバン用のプラグインを使わず、カードを「自分の番」に置き、カンバンを更新するようボードの上に出す
- ボードを開いているあいだ、画面の部分が 5 秒ごとに `plugins` を呼び、daemon の部分は、呼ばれたときに置き場のファイルの時刻と大きさを見る。保存したファイルがあれば読み込み直し、Gasho を起動し直さずにボードを描き直す。ボードを閉じているあいだと、隠れたタブでは呼ばない。`fetch` を書き換えたときは、そのプラグインを選んだ repo の `fetch` をすぐに呼び直す
- 読み込めないプラグインは、ファイルと行と理由をボードの上に出す
- wasm の daemon の部分が開けるのは、カンバンのフォルダー（`plugin-data/kanban/`）の中だけ。`plugins/` そのものや、プラグインの中のファイル（`index.ts` と import 先）を、その外へのシンボリックリンクにすると読めない（1.3 までは読めた）。ファイルがリンクなら、その理由をボードの上に出す。プラグインのフォルダーをリンクにしたものは、1.3 までと同じく一覧に出ない
- 型の確認（`npx tsc`）とテスト（`node --test`）は、置き場で流せる（[plugins/AGENTS.md](plugins/AGENTS.md) の「確かめる」）

### 今のプラグインを移す

前は、checkout の `kanban/plugins/<名前>/` に置いたプラグインをカンバンのビルドに入れていた。今のカンバンはそれを読まないので、置き場に移す。

1. カンバンを新しい版にする（カタログから更新するか、checkout を新しくしてビルドし直す）。新しい版の daemon の部分が working server で動き始めると、置き場に型と見本が置かれる
2. checkout の `kanban/plugins/<名前>/` を、フォルダーごと置き場に移す（`mv kanban/plugins/<名前> ~/.local/share/gasho/plugin-data/kanban/plugins/`）。`example/` は移さない
3. 移したプラグインが `import type { … } from "../types.ts"` で型を読んでいれば、そのまま使える。値を読む import に拡張子 `.ts` が無いものは足す。ボードの上に読み込めない理由が出たら、それに従って直す
4. 「表示するリポジトリ」で選んでいたプラグインの名前はそのまま残るので、選び直さなくてよい
5. 手元でビルドするために `kanban/dist` を `plugin add --link` で入れていたなら、カタログから入れ直してよい

## daemon の部分のメソッド

| メソッド | 種類 | すること |
|---|---|---|
| `options` | read | 表示するリポジトリに選べるもの（`RepoOption[]`）。Gasho がセッションを起動できるフォルダーから作り、30秒は同じものを返す |
| `board` | read | 表示するリポジトリの worktree と自分の Pull request、カンバン用のプラグインの `fetch` が返した値、Blocked に置いたカード（`Board`）。読み直す時期なら、読み始めてから返す（`checking: true`） |
| `refresh` | read | gasho-daemon が覚えている gh の結果を使わずにすぐに読み直し（`fetch` も呼ぶ）、`board` と同じものを返す |
| `block` | write | カードを Blocked に置く。`{ primary, path, note }`（worktree のカード）か `{ primary, pr, note }`（worktree の無い Pull request のカード）。`primary` は repo の primary checkout（ボードの `repos[].primary.path`）。ボードにあり、Pull request がマージ・クローズされていないカードだけを置ける。`board` と同じものを返す |
| `unblock` | write | カードを Blocked から外す。`{ primary, path }` か `{ primary, pr }`。Blocked でなければ何もしない。`board` と同じものを返す |
| `watch` | write | 表示するリポジトリを `{ paths }` に、repo ごとのカンバン用のプラグインを `{ plugins }`（primary checkout からプラグインの名前）に変える。新しく足せるのは `options` にある GitHub の repo だけ。`plugins` が無ければ、前に選んだものを残す。`fetch` のあるプラグインを選んだ repo があれば、読み直す |
| `plugins` | read | 置き場のカンバン用のプラグイン（`PluginSet`：置き場のパス、版、名前、読み込めないものの理由。コードは入れない）。保存されたファイルがあれば、読み込み直してから返す |
| `place` | read | カードの一覧 `{ version, repos: [{ path, plugin, cards }] }`（`PlaceAsk`。`path` は repo の primary checkout、`version` は `plugins` の版）を受け、プラグインの `state` と `headings` を動かして、カードごとの列・理由・印・操作と、repo ごとの見出しを返す（`PlaceAnswer`）。見ていない repo は答えに入れない。カードが多いときは、画面の部分が何回かに分けて呼ぶ |
| `createPlugin` | write | `{ name, sample }` の新しいカンバン用のプラグインのフォルダーを置き場に作る（`sample: true` なら見本を写す）。名前は英数字と `-`・`_`（64 文字まで）で、置き場に無いもの（空のフォルダーはよい）。読み込み直した `PluginSet` を返す |
| `chats` | read | 「プラグインを作る」の欄で、プラグインごとに最後に使った会話（`{ プラグインの名前: sessionId }`、`chats.json`） |
| `rememberChat` | write | `{ plugin, sessionId }` を、そのプラグインの会話として覚える。`sessionId` が無ければ忘れる。`chats` と同じものを返す |

会話をカードに振り分けるのは画面の部分（`src/cards.ts`）で、できたカードを `place` で daemon の部分に送る（`src/web/board-plugins.ts`、`src/places.ts`）。送り直すのは、ボードを読んだとき、会話の作業フォルダーか状態が変わったとき、プラグインが変わったとき。daemon の部分は、置き場のプラグインを読み込み（`src/daemon/folder.rs`。動かすのは `src/daemon/engine/`）、選んだプラグインの名前を覚えてその `fetch` を呼び（`src/daemon/reader.rs`）、`state` でカードの列を決める（`src/daemon/place.rs`）。GitHub の API は、repo 1つを1回読むと2点使う（GraphQL の上限は1時間に5000点）ので、カンバンを開いているあいだ、repo 1つで1時間に120点になる。review の worktree があれば、その Pull request を GraphQL の1回で読むので、1点ずつ足される。`fetch` は2分に1回なので、見本（1回2点ほど）なら60点が足される。

## テスト

- daemon の部分（Rust）は、`test/samples.rs` が、TypeScript だった 1.3.8 の答え・誤りの文・動かしたコマンド・保存したファイルを録った見本（`test/samples/*.json`）と突き合わせる（リポジトリの [docs/development.md](../docs/development.md#daemon-の部分を-rust-に移す) の「daemon の部分を Rust に移す」）。見本の `<plugins/…>` は、[plugins/](plugins/) の今のファイルの中身に置き換えて比べる。`plugins/example/` を変えると、見本のプラグインの版（`hash`・`version`）も変わる
- `test/board_plugins.rs` は、終わらないプラグイン・動かせないコマンド・保存したファイルの読み込み直し・夏時間、`test/git.rs` は、本物の git の rebase・submodule を確かめる
- `test/locale.test.ts` は、エンジンに足した日時と数の書式（`src/daemon/engine/locale.js`）を、Node.js の書式と比べる
- 画面の部分は、`test/*.test.ts` と `test/*.test.tsx` で確かめる
