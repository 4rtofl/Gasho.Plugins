# SPDX-FileCopyrightText: 2026 4rtofl
#
# SPDX-License-Identifier: MPL-2.0

# Why the boundaries of .ael/system.k are where they are, with the issues that decided them.
import ael
import ael.ref

ael.Decision("split_daemon_and_screen") {
    title = "daemon の部分と画面の部分を分ける"
    statement = "各プラグインは、daemon の部分（src/daemon）と画面の部分（src/web）を別の束にし、互いの動くコードを import しない。"
    rationale = "gasho-plugin.json の web と daemon は、別の場所（Gasho の画面と gasho-daemon）で読み込まれる。画面の束に Node.js の組み込みや daemon の部分のコードが入るとブラウザーで動かず、daemon の束に React が入ると gasho-daemon に要らない重さが載る。"
    description = "出どころは Gasho の docs/plugins.md（プラグインの API の web・daemon・methods）。この分け方を決めた Gasho.Epic の Issue は見つからない（Gasho.Epic ができる前から、この形）。"
    motivated_by = [ref.requirement("plugin_parts")]
    governs = [ref.component("daemon_side"), ref.component("screen")]
    rejected_alternatives = {
        one_bundle = "画面と daemon で 1 つの束にすると、gasho-daemon とブラウザーの片方に無いものを読んで、どちらかで動かなくなる。"
    }
}

ael.Assumption("ael_counts_type_imports") {
    title = "AEL は型だけの import も数える"
    statement = "AEL v0.3.0 の forbids の検査は、import type・export type の import も、動くコードの import と同じく禁じた依存として数える。"
    description = "crates/ael-engine/src/drift/workspace.rs の file_forbidden_imports は、import が型だけかを見ない。"
    if_broken = "AEL が型だけの import を外せるようになれば、github_implement_web の例外は要らない。github_implement_web にも daemon_side への forbids を戻す。"
}

ael.Decision("github_implement_web_reads_daemon_types") {
    title = "github-implement の画面は daemon の型を読む"
    statement = "github-implement の画面の部分だけは、daemon の部分の操作が返す値の型を import type で読むことを許し、daemon_side への forbids を外す。"
    rationale = "この境界で守るのは、画面の束に daemon の動くコードが入らないこと。github-implement の src/web の 16 のファイルは、daemon の部分（src/daemon/ops など）から型だけを import type・export type で読む。verbatimModuleSyntax なのでビルドで消え、束には入らない。AEL v0.3.0 が型だけの import を区別できないための例外として扱う。"
    description = "Node.js の組み込みと @gasho/plugin-sdk/daemon への forbids は、親の screen から受け継ぐ。共有の型を github-implement の src/*.ts（shared_model）に移せば、この例外は要らなくなる（この初稿では移さない。4rtofl/Gasho.Epic#1200）。"
    governs = [ref.component("github_implement_web")]
    assumes = [ref.assumption("ael_counts_type_imports")]
    rejected_alternatives = {
        waive_with_change = "画面の部分全体で daemon_side を禁じ、.ael/changes/ の Change の Waiver で許す。Change は移行のあいだだけ置くもので、移す予定が無いので合わない。"
        allow_types_everywhere = "画面の部分全体で daemon_side を禁じない。破っていないほかの 10 のプラグインの守りまで外れる。"
    }
}

ael.Decision("shared_model_runs_on_both") {
    title = "共有の型と処理はどちらでも動かす"
    statement = "各プラグインの src 直下のファイルは、daemon の部分と画面の部分の両方から import されるので、片方にしか無いものを import しない。"
    rationale = "src 直下のファイルは web.js と daemon.js の両方に束ねられる。Node.js の組み込み・React・@gasho/plugin-sdk/daemon を読むと、片方の束で動かなくなり、daemon・web の部分を読むと、もう片方の束にそのコードが入る。"
    governs = [ref.component("shared_model")]
    rejected_alternatives = {
        types_in_daemon = "型を daemon の部分に置き、画面の部分から読む。画面の部分が daemon の部分のファイルに依り、動くコードを読んでも気づけない。"
    }
}

ael.Decision("board_plugins_stand_alone") {
    title = "カンバン用のプラグインは置き場だけで動く"
    statement = "kanban/plugins のファイルは、working server の置き場に写されて単独で読み込まれるので、kanban の src のファイルを import しない。"
    rationale = "カンバンは、置き場に types.ts・place.ts・見本だけを写し、利用者のプラグインをそこから読み込む。src のファイルを import すると、置き場ではそのファイルが無く、読み込めない（kanban/plugins/AGENTS.md）。"
    description = "カンバン用のプラグインを置き場から読み込むようにしたのは、Gasho.Plugins のコミット 7ce0168。決めた Gasho.Epic の Issue は見つからない。"
    motivated_by = [ref.requirement("board_plugins_written_by_users")]
    governs = [ref.component("board_plugins")]
    rejected_alternatives = {
        bundle_into_kanban = "カンバンのビルドに組み込む。カンバンを更新するたびに利用者のプラグインが消える（以前はこの形だった）。"
    }
}

ael.Decision("release_reads_plugins_as_files") {
    title = "公開の scripts はプラグインをファイルとして読む"
    statement = "scripts は、各プラグインの gasho-plugin.json・package.json・dist/ をファイルとして読み、プラグインのコードは import しない。"
    rationale = "check.ts は npm ci の前に流すので、プラグインのコードを import すると、それが読む SDK や React が無くて動かない。公開は、ビルドした dist/ の中身を束ねるだけでよい。"
    description = "npm ci の前に check.ts を流すのは Gasho.Plugins#76。Gasho.Epic の main の gitlink から公開するのは Gasho.Plugins#274。"
    motivated_by = [ref.constraint("check_before_install"), ref.requirement("plugins_released_from_epic")]
    governs = [ref.component("release_tooling")]
    rejected_alternatives = {
        import_plugin_code = "プラグインのコードを import して中身を確かめる。npm ci の前に動かせず、検査が依存の入れ方に左右される。"
    }
}

ael.Decision("plugin_sdk_independent_of_plugins") {
    title = "Rust の SDK はプラグインに依らない"
    statement = "sdk の crate gasho-plugin は、どのプラグインのコードも読まず、プラグインの crate だけが SDK に依る。"
    rationale = "SDK は、すべてのプラグインの部分が同じ WIT の world に合うための土台で、プラグインごとの都合を持ち込むと、ほかのプラグインの component にもそれが入る。依る向きを 1 つにしておけば、SDK を直したときに確かめる範囲が SDK の試験とプラグインの試験に分かれる。"
    description = "SDK と wit/ を足し、word-meaning の daemon の部分を wasm にしたのは Gasho.Plugins#394（4rtofl/Gasho.Epic#1175）。"
    motivated_by = [ref.requirement("plugin_parts")]
    governs = [ref.component("plugin_sdk")]
    rejected_alternatives = {
        sdk_per_plugin = "プラグインごとに WIT の bindings を作る。world が変わるたびに、すべてのプラグインを同じように直すことになる。"
    }
}

ael.Decision("crate_names_by_package") {
    title = "crate の名前の回り道"
    statement = "package 名がディレクトリ名と違う crate には、package 名を packages に持つ外の子の component を置き、forbids は親を指す。"
    description = "AEL v0.3.0 は、ワークスペースの crate の名前を Cargo.toml の package 名でなくディレクトリ名から引く。gasho_plugin（sdk）への use は外の crate の import になり、plugin_sdk に結ばれない。0xff-ai/ael#138。4rtofl/Gasho.Epic#1200 で Rust のリポジトリに揃えた。"
    rationale = "子の外の component への依存も、親の子孫への依存として arch/forbidden-dep で落ちる。forbids を親に向けたままにしておけば、AEL が直ったときに子を消すだけで済む。"
    governs = [ref.component("plugin_sdk_crate")]
    assumes = [ref.assumption("ael_reads_directory_names")]
}

ael.Assumption("ael_reads_directory_names") {
    title = "AEL がディレクトリ名を引く"
    statement = "AEL v0.3.0 は、Rust のワークスペースの crate の名前を Cargo.toml でなくディレクトリ名から引く。"
    description = "AEL が Cargo の package 名を読むようになったら（0xff-ai/ael#138。main では #149 で直り、まだリリースに入っていない）、plugin_sdk_crate を外し、daemon_side の uses を plugin_sdk に向ける。"
    if_broken = "AEL が package 名を読むようになると、外の子の component と中の component の両方に同じ import が結ばれ、回り道が要らなくなる。"
}
