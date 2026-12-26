<!--
SPDX-FileCopyrightText: 2026 4rtofl

SPDX-License-Identifier: MPL-2.0
-->

# 公開と自動マージ

プラグインの版を公開する仕組みと、sub PR の自動マージをまとめる。ビルドの手順は [development.md](development.md) にある。

## 公開する

プラグインを直したら、`gasho-plugin.json` の `version` を上げて main にマージする。main にマージしただけでは公開しない。そのマージを取り込んだ Gasho.Epic の PR がマージされ、Gasho.Epic の main の submodule `Gasho.Plugins` が指すコミット（gitlink）が進むと、公開する。

GitHub Actions（`.github/workflows/release.yml`）は、main で起動されたとき（`workflow_dispatch`。Gasho.Epic の `infra/release-trigger` の Worker が 15 分ごとに起動する）に、gitlink を読み、そのコミットを checkout して、`gasho-plugin.json` の確認（ジャンルなど）、型チェック、テスト、ビルドをしてから、版の上がったプラグインを公開する。リリースのタグは gitlink のコミットに付け、main には何も push しない。gitlink が読めなければ、失敗にして何も公開しない。

- gitlink は `node scripts/release.ts gitlink` で読む。読み先は環境変数 `GASHO_GITLINK_URL` で変えられる。既定は `https://api.github.com/repos/4rtofl/Gasho.Epic/contents/Gasho.Plugins`（返る JSON の `.sha`）。`file:` の URL なら、中身が 40 桁の sha か、`{"sha": "..."}` の JSON のファイルを読む。http(s) では、`GH_TOKEN` か `GITHUB_TOKEN` があれば、それを Authorization に付ける
- 公開は、main の `scripts/release.ts` を、checkout した gitlink のコミットに対して `--root` で走らせる

- `dist/` の中身（プラグインのフォルダーに `LICENSE` があれば、それも）を `<ID>-<版>.tgz` にまとめて、リリース `<ID>-v<版>` に置く。前の版のリリースは残す。tgz には、ビルドの証明（`actions/attest-build-provenance`）を付ける。`gh attestation verify <ID>-<版>.tgz -R 4rtofl/Gasho.Plugins` で確かめられる
- リリース `catalog` の `catalog.json`（プラグインごとの最新の版とジャンル、ファイルの SHA-256、ジャンルの一覧）を作り直す。新しい `catalog.json` を上げ終えてから、古いものを消す

公開済みの版のカタログの項目（api・権限など）は、その版の tgz の中の `gasho-plugin.json` から作る。ジャンルだけは、今の `gasho-plugin.json` から取る。

版を上げずにマージしたものは公開しない。ただし、ジャンル（`genre` や `genres.json`）を変えたときは、`catalog.json` だけを作り直す。公開した版のあとにプラグインのフォルダーのファイル（フォルダー直下の `README.md`・`test/` と、`src/` の `*.test.ts` を除く）が変わっていると、GitHub Actions がそのプラグインの `gasho-plugin.json` に警告を出し、ジョブの Summary に表を出す。公開するときは版を上げる。

公開済みのいちばん新しい版より低い版にすると（revert など）、失敗にして何も公開しない。カタログの版は下がらない。公開の直前にもう一度 gitlink を読み、checkout したコミットから進んでいれば（待っていた run や Re-run など）、何も公開せずに成功で終わる。次の起動が、進んだ先から公開する。

プラグインのいちばん新しい版のタグが、gitlink のコミットの祖先でないコミットに付いているとき（gitlink より新しい main のコミットから公開した版。この決まりに移る前のものなど）は、そのプラグインを gitlink から公開せず、カタログにはその版を残す。

Pull request と main への push（と main 以外での起動）では、`gasho-plugin.json` の確認、型チェック、テスト、ビルドのあと、`node scripts/release.ts --dry-run` で何が公開されるかを出す（何も変えない）。手元でも、ビルドしてから同じコマンドで確かめられる。公開した版と比べるのに、リリースのタグ（`git fetch --tags`）を使う。

GitHub Actions は、GitHub Packages の SDK を、このリポジトリの `GITHUB_TOKEN` で入れる。そのため、SDK のパッケージ（`@4rtofl/gasho-plugin-sdk`）の設定の「Manage Actions access」に、このリポジトリを Read で足しておく。

## sub PR の自動マージ

[4rtofl/Gasho.Epic](https://github.com/4rtofl/Gasho.Epic) の親につながった sub-issue を閉じる PR（sub PR）は、`bump:*` に関係なく、必須のチェックが通ると人が見ずにマージされます（[4rtofl/Gasho.Epic#175](https://github.com/4rtofl/Gasho.Epic/issues/175)）。レビューは、この PR ではなく、Gasho.Epic の submodule の更新の PR でまとめてします。

- 対象は、このリポジトリのブランチから main への、Draft でない PR で、閉じる Issue がすべてこのリポジトリの Issue で、Gasho.Epic の親につながった sub-issue のものです。ほかの PR は、人が見てマージします
- 対象なら、bot（Gasho Triage）が自動マージを有効にし、必須のチェック（`plugins` と `UI/UX review`）が通るとマージされます。チェックが落ちればマージされません
- 本文の書き換えなどで対象でなくなると、bot は自分が有効にした自動マージを外します。人が有効にした自動マージには触りません
- 止めたいときは、Draft にするか、自動マージを外します（push や本文の書き換え、Ready for review で、bot がまた有効にします）
- 見直させたいときは、Actions の「Sub PR auto-merge」を、PR の番号を入れて手で動かします

中身は Gasho.Epic の `.github/workflows/sub-pr-auto-merge.yml` と `scripts/sub-pr/` にあり、このリポジトリの `.github/workflows/sub-pr-auto-merge.yml` が呼びます。secret の `TRIAGE_APP_PRIVATE_KEY` と、リポジトリの設定の「Allow auto-merge」が要ります。
