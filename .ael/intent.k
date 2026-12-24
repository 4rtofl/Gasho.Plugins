# SPDX-FileCopyrightText: 2026 4rtofl
#
# SPDX-License-Identifier: MPL-2.0

# What the plugins deliver, and the properties kept while they are released and run, with the tests that check them.
import ael
import ael.impl
import ael.ref

ael.Requirement("plugin_parts") {
    title = "画面と daemon に分かれたプラグイン"
    statement = "各プラグインは、Gasho の画面で動く部分と gasho-daemon で動く部分を、gasho-plugin.json に書いた束として Gasho に渡す。"
    description = "プラグインの仕組みと API は Gasho の docs/plugins.md にある。テーマのプラグイン（ayu-dark・vscode-dark-2026）は gasho-plugin.json だけで、コードを持たない。"
}

ael.Requirement("plugins_released_from_epic") {
    title = "Gasho.Epic から公開する"
    statement = "Gasho.Epic の main が指すコミットの各プラグインを、上がった版だけ GitHub の Release に出し、Gasho のプラグインの画面が読むカタログを作り直す。"
}

ael.Requirement("board_plugins_written_by_users") {
    title = "利用者が書くカンバン用のプラグイン"
    statement = "利用者は、working server の置き場にカンバン用のプラグインを書き、カードを置く列・理由・指示を、カンバンを更新せずに変えられる。"
}

ael.Constraint("check_before_install") {
    category = "platform"
    title = "依存を入れる前に流す検査"
    statement = "scripts/check.ts とそれが読む release.ts・manifest.ts は、npm ci の前に Node.js だけで動き、npm のパッケージを動くコードとして import しない。"
    description = "GitHub Actions の plugins の job が、npm ci の前に node scripts/check.ts を流す。manifest.ts は @gasho/plugin-sdk の型を import type で読むが、Node.js が型を外すので動きは変わらない。"
    scope = [ref.component("release_tooling")]
}

impl.Bind(ref.constraint("check_before_install")) {
    unverified = [impl.Gap {reason = "AEL v0.3.0 は型だけの import と動くコードの import を区別しないので、npm のパッケージを forbids に書けない。動くコードとして import すると、plugins の job の node scripts/check.ts が落ちることだけが守りになる。"}]
}

ael.Invariant("manifest_as_server_takes_it") {
    category = "consistency"
    title = "Gasho サーバーが受け付けるマニフェスト"
    statement = "main の各プラグインの gasho-plugin.json は、Gasho サーバーが受け付ける形で、genres.json にあるジャンルを 1 つ書いている。"
    scope = [ref.component("release_tooling")]
}

impl.Bind(ref.invariant("manifest_as_server_takes_it")) {
    verified_by = [
        impl.symbol("checkmanifest_refuses_what_a_gasho_server_refuses", "scripts/test/release.test.ts", purpose = "名前の長さ、api の形、無い権限、web・daemon・theme の無いもの、120 秒を超える timeoutSeconds などを、checkManifest が問題として返すことを確かめる。")
        impl.symbol("every_plugin_of_this_repository_names_a_genre_of_genres_json", "scripts/test/release.test.ts", purpose = "このリポジトリの全てのプラグインを checkPlugins に通し、問題が無いことを確かめる。")
    ]
    unverified = [impl.Gap {reason = "manifest.ts の規則は、Gasho サーバーの規則を手で写したもの。Gasho サーバーの規則が変わっても、ここの試験は落ちない。"}]
}

ael.Invariant("release_only_from_gitlink") {
    category = "safety"
    title = "gitlink のコミットからだけ公開する"
    statement = "公開は、Gasho.Epic の main が指すコミットからだけ行い、公開の直前に指す先が動いていれば何も出さない。"
    scope = [ref.component("release_tooling")]
}

impl.Bind(ref.invariant("release_only_from_gitlink")) {
    verified_by = [
        impl.symbol("a_run_of_a_commit_that_gasho_epic_s_main_has_moved_on_from_releases_nothing", "scripts/test/release.test.ts", purpose = "gitlink が checkout したコミットと違うとき、release が何も出さず、そう記録することを確かめる。")
        impl.symbol("a_new_version_is_released_with_the_files_of_its_dist_tagged_at_the_gitlink_and_the_catalog_has_that_file_s_sha_256_without_the_gitlink_nothing_is_released", "scripts/test/release.test.ts", purpose = "新しい版のタグが gitlink のコミットに付き、カタログにファイルの SHA-256 が入り、gitlink が無ければ何も出さないことを確かめる。")
    ]
    unverified = [impl.Gap {reason = "release.yml が workflow_dispatch のときだけ gitlink のコミットを checkout することは、試験していない。workflow の条件を変えても、試験は落ちない。"}]
}

ael.Invariant("released_version_never_changes") {
    category = "safety"
    title = "公開した版は変えない"
    statement = "一度公開した版の中身は変えず、公開のあとに変わったプラグインは、版を上げるまで公開しない。"
    scope = [ref.component("release_tooling")]
}

impl.Bind(ref.invariant("released_version_never_changes")) {
    verified_by = [
        impl.symbol("a_plugin_changed_since_its_version_was_released_is_named_and_not_released_its_readme_md_tests_and_genre_do_not_count_but_other_md_and_tests_which_a_build_can_take_in_do", "scripts/test/release.test.ts", purpose = "公開した版のあとに src が変わったプラグインを、版が上がるまで公開せず、変わったファイルを名指しすることを確かめる。")
        impl.symbol("a_version_older_than_one_released_already_stops_it_before_anything_is_released_a_dry_run_only_when_the_commit_lowers_it", "scripts/test/release.test.ts", purpose = "公開済みより古い版にしたコミットでは、何も公開する前に止まることを確かめる。")
    ]
}

ael.Invariant("board_plugin_failure_contained") {
    category = "safety"
    title = "壊れたカンバン用のプラグインを閉じ込める"
    statement = "カンバン用のプラグインが読めない・例外を投げる・知らない列を返すときは、カードを「自分の番」に置き、理由を出して、ボードの残りを描く。"
    scope = [ref.component("shared_model"), ref.component("daemon_side")]
}

impl.Bind(ref.invariant("board_plugin_failure_contained")) {
    verified_by = [
        impl.symbol("a_card_goes_in_the_column_its_repository_s_board_plugin_gives_with_its_instructions_and_in_the_first_one_when_the_plugin_fails", "kanban/test/kanban.test.ts", purpose = "例外を投げる・知らない列を返す・空の指示を返す・読めないプラグインで、カードが mine に置かれ、理由が付くことを確かめる。")
        impl.symbol("a_board_plugin_loads_with_the_files_it_imports_runs_its_fetch_here_and_its_state_from_the_same_code_and_a_broken_one_says_which_file_and_why", "kanban/test/kanban.test.ts", purpose = "壊れたプラグインが、どのファイルのどこがなぜ読めないかを返すことを確かめる。")
    ]
}

ael.Invariant("peek_leaves_nothing") {
    category = "safety"
    title = "覗いた跡を残さない"
    statement = "KAIMAMI の覗きは、親のセッションには何も送らず、写しに聞くことだけを gasho-daemon の ask-copy に頼む。待つ人がいなくなった写しと時間切れの写しは手放し、止めることと片付けることを gasho-daemon に任せる。前の daemon.js が途中で残した覗きのフォルダーは消す。"
    scope = [ref.component("daemon_side")]
}

impl.Bind(ref.invariant("peek_leaves_nothing")) {
    verified_by = [
        impl.symbol("a_peek_asks_a_copy_once_and_runs_nothing_else", "kaimami/test/peek.rs", purpose = "覗きが、写しに 1 回聞くほかに、プロセスも GitHub への問い合わせも起こさないことを確かめる。")
        impl.symbol("a_shared_copy_is_let_go_of_only_once_nobody_waits_for_it", "kaimami/test/peek.rs", purpose = "待つ人がいなくなった写しを手放し、待つ人が残る写しは手放さないことを確かめる。")
        impl.symbol("a_copy_that_fails_or_takes_too_long_gives_its_turn_back", "kaimami/test/peek.rs", purpose = "失敗した写しと時間切れの写しのあとに、番を返し、続きの仕事を残さないことを確かめる。")
        impl.symbol("what_the_daemon_js_before_left_of_its_peeks_is_removed", "kaimami/test/peek.rs", purpose = "前の daemon.js が途中で残した覗きのフォルダーを消し、動いているかもしれない新しいものは、待ってから消すことを確かめる。")
    ]
    unverified = [impl.Gap {reason = "写しが何も残さないことは、Gasho.Daemon の不変条件 copies_leave_nothing が受け持つ。このリポジトリの試験は写しを偽物にしているので、gasho-daemon が片付けなくなっても落ちない。"}]
}
