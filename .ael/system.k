# SPDX-FileCopyrightText: 2026 4rtofl
#
# SPDX-License-Identifier: MPL-2.0

# The components of Gasho.Plugins, the files each owns, and the dependencies each is kept from.
import ael
import ael.impl
import ael.ref

ael.Component("daemon_side") {
    title = "プラグインの daemon の部分"
    statement = "各プラグインの src/daemon で、gasho-daemon の Node.js の中で動き、gh・git・Claude Code などを動かして、画面の部分のメソッドに答える。"
    description = "プラグインごとに daemon.js に束ねられ、gasho-plugin.json の daemon と methods で gasho-daemon に読み込まれる。kanban の daemon の部分は、カンバン用のプラグインの置き場を読み、その型（kanban/plugins/types.ts）を使う。プラグインの API 2.0 の daemon の部分は、src 直下の Rust（word-meaning/src/*.rs）を plugin_sdk で daemon.wasm の WebAssembly の component にしたもので、gasho-plugin.json の wasm で gasho-daemon に読み込まれる。"
    runtime = "gasho-daemon の Node.js の中"
    satisfies = [ref.requirement("plugin_parts")]
    preserves = [ref.invariant("peek_leaves_nothing")]
    uses = [
        ael.Use(ref.component("shared_model")) {purpose = "画面の部分と同じ形でメソッドの値を返すための型と、純粋な処理を使う。"}
        ael.Use(ref.component("board_plugins")) {purpose = "kanban が、カンバン用のプラグインの fetch とその型を読む。"}
        ael.Use(ref.component("node_builtins")) {purpose = "ファイル、子のプロセス、パスなどを扱う。"}
        ael.Use(ref.component("sdk_daemon")) {purpose = "プラグインの daemon の部分の API（ctx、メソッドの定義）を使う。"}
        ael.Use(ref.component("plugin_sdk_crate")) {purpose = "API 2.0 の daemon の部分を、Rust の SDK（gasho_plugin の DaemonPlugin・view・tree）で書く。"}
    ]
    forbids = [
        ael.Forbid(ref.component("screen")) {per = [ref.decision("split_daemon_and_screen")]}
        ael.Forbid(ref.component("react_ui")) {per = [ref.decision("split_daemon_and_screen")]}
    ]
}

impl.Bind(ref.component("daemon_side")) {
    # The Rust of each plugin of API 2.0 is named one by one: a */src/*.rs would match sdk/src/*.rs, which plugin_sdk
    # owns. A new plugin's Rust is unowned until it is named here.
    owns = [
        impl.glob("*/src/daemon/**", purpose = "各プラグインの daemon.js になるファイル。")
        impl.glob("word-meaning/src/*.rs", purpose = "word-meaning の daemon.wasm になる Rust のファイル。")
    ]
}

ael.Component("hub_side") {
    title = "プラグインの hub の部分"
    statement = "プラグインの API 2.0 の hub の部分で、gasho-hub の gasho-plugin-host の中で動き、全部の working server のセッションと worktree から、画面に出す木を返す。"
    description = "src 直下の Rust（session-list-rewind/src/*.rs）か、daemon の部分もあるプラグインの src/hub の Rust を plugin_sdk で hub.wasm（world gasho:plugin/hub-plugin@2.0）の WebAssembly の component にしたもので、gasho-plugin.json の wasm.hub で gasho-hub に読み込まれる。"
    runtime = "gasho-hub の gasho-plugin-host の中"
    satisfies = [ref.requirement("plugin_parts")]
    uses = [
        ael.Use(ref.component("plugin_sdk_crate")) {purpose = "hub の部分を、Rust の SDK（gasho_plugin の HubPlugin・daemons・tree）で書く。"}
    ]
}

impl.Bind(ref.component("hub_side")) {
    # Named one by one, as daemon_side's Rust is: a */src/*.rs would match sdk/src/*.rs, which plugin_sdk owns.
    owns = [
        impl.glob("session-list-rewind/src/*.rs", purpose = "session-list-rewind の hub.wasm になる Rust のファイル。")
        impl.glob("*/src/hub/**", purpose = "各プラグインの hub.wasm になる Rust のファイル。")
    ]
}

ael.Component("app_side") {
    title = "プラグインの app の部分"
    statement = "プラグインの API 2.0 の app の部分で、利用者のマシンの Gasho.GPUI（今は Gasho Canary）の中で動き、場所に出す木を返して、コマンドを動かす仕事は daemons.call で working server の daemon の部分に頼む。"
    description = "src 直下の Rust（word-meaning/src/*.rs）を plugin_sdk で app.wasm（world gasho:plugin/app-plugin@2.0）の WebAssembly の component にしたもので、gasho-plugin.json の wasm.app で Gasho.GPUI に読み込まれる。word-meaning の Rust は daemon_side と同じファイルで、crate の feature（daemon・app）で part を選ぶ。"
    runtime = "Gasho.GPUI（Gasho Canary）の中"
    satisfies = [ref.requirement("plugin_parts")]
    uses = [
        ael.Use(ref.component("plugin_sdk_crate")) {purpose = "app の部分を、Rust の SDK（gasho_plugin の AppPlugin・daemons・view・tree）で書く。"}
    ]
}

impl.Bind(ref.component("app_side")) {
    # Named one by one, as daemon_side's Rust is: a */src/*.rs would match sdk/src/*.rs, which plugin_sdk owns.
    # word-meaning's Rust is daemon_side's too: the crate builds one part a feature.
    owns = [
        impl.glob("word-meaning/src/*.rs", purpose = "word-meaning の app.wasm になる Rust のファイル（daemon.wasm と分け合う）。")
    ]
}

ael.Component("screen") {
    title = "プラグインの画面の部分"
    statement = "各プラグインの src/web で、Gasho の画面（ブラウザー）の中で動き、パネルやページを描いて、daemon の部分のメソッドを呼ぶ。"
    description = "プラグインごとに web.js と web.css に束ねられる。daemon の部分とは、SDK のメソッドの呼び出し（read・write）だけでつながる。子の web_side と github_implement_web に分かれる。"
    runtime = "Gasho の画面（ブラウザー）"
    satisfies = [ref.requirement("plugin_parts")]
    forbids = [
        ael.Forbid(ref.component("node_builtins")) {per = [ref.decision("split_daemon_and_screen")]}
        ael.Forbid(ref.component("sdk_daemon")) {per = [ref.decision("split_daemon_and_screen")]}
    ]
}

ael.Component("web_side") {
    title = "画面の部分（github-implement のほかの 11）"
    statement = "github-implement のほかのプラグインの src/web で、daemon の部分のファイルを、型も含めて import しない。"
    parent = ref.component("screen")
    uses = [
        ael.Use(ref.component("shared_model")) {purpose = "daemon の部分と分け合う型と、純粋な処理を使う。"}
        ael.Use(ref.component("react_ui")) {purpose = "パネルとページを React で描く。"}
    ]
    forbids = [
        ael.Forbid(ref.component("daemon_side")) {per = [ref.decision("split_daemon_and_screen")]}
    ]
}

impl.Bind(ref.component("web_side")) {
    # One glob per plugin: AEL applies the forbids of every component whose glob matches a file, so a */src/web/**
    # here would forbid github_implement_web's files too. A new plugin's src/web is unowned until it is named here.
    owns = [
        impl.glob("conversession/src/web/**")
        impl.glob("git/src/web/**")
        impl.glob("github/src/web/**")
        impl.glob("github-review/src/web/**")
        impl.glob("just-chat/src/web/**")
        impl.glob("kaimami/src/web/**")
        impl.glob("kanban/src/web/**")
        impl.glob("ok/src/web/**")
        impl.glob("remote-control-shell/src/web/**")
        impl.glob("session-list-rewind/src/web/**")
        impl.glob("word-meaning/src/web/**")
    ]
}

ael.Component("github_implement_web") {
    title = "github-implement の画面の部分"
    statement = "github-implement の src/web で、daemon の部分の操作が返す値の型を import type で読み、動くコードは読まない。"
    parent = ref.component("screen")
    uses = [
        ael.Use(ref.component("daemon_side")) {purpose = "daemon の部分の操作（src/daemon/ops など）が返す値の型だけを import type で読む。"}
        ael.Use(ref.component("shared_model")) {purpose = "daemon の部分と分け合う型と、純粋な処理を使う。"}
        ael.Use(ref.component("react_ui")) {purpose = "タブと 1 件の画面を React で描く。"}
    ]
}

impl.Bind(ref.component("github_implement_web")) {
    owns = [impl.glob("github-implement/src/web/**", purpose = "github-implement の web.js になるファイル。")]
}

ael.Component("shared_model") {
    title = "両方の部分が使う型と処理"
    statement = "各プラグインの src 直下のファイルで、daemon の部分と画面の部分が分け合う型と、どちらでも動く純粋な処理を置く。"
    description = "kanban の src/cards.ts は、カンバン用のプラグインの state を呼んでカードの列を決める（kanban/plugins/place.ts）。"
    satisfies = [ref.requirement("plugin_parts")]
    preserves = [ref.invariant("board_plugin_failure_contained")]
    uses = [
        ael.Use(ref.component("board_plugins")) {purpose = "kanban が、カンバン用のプラグインの型と、カードを置く処理（place.ts）を使う。"}
    ]
    forbids = [
        ael.Forbid(ref.component("daemon_side")) {per = [ref.decision("shared_model_runs_on_both")]}
        ael.Forbid(ref.component("screen")) {per = [ref.decision("shared_model_runs_on_both")]}
        ael.Forbid(ref.component("node_builtins")) {per = [ref.decision("shared_model_runs_on_both")]}
        ael.Forbid(ref.component("react_ui")) {per = [ref.decision("shared_model_runs_on_both")]}
        ael.Forbid(ref.component("sdk_daemon")) {per = [ref.decision("shared_model_runs_on_both")]}
    ]
}

impl.Bind(ref.component("shared_model")) {
    owns = [impl.glob("*/src/*.ts", purpose = "daemon の部分と画面の部分の両方が import するファイル。")]
}

ael.Component("shared_rust") {
    title = "両方の部分が使う Rust"
    statement = "daemon の部分と hub の部分を持つプラグインの src 直下の Rust で、crate の根（lib.rs）と、両方の部分が使う問い合わせ・判断・文を置く。"
    description = "lib.rs は `mod daemon;` と `mod hub;` を feature で分けて持つので、daemon_side と hub_side を読むことを禁じない。違う部分のコードはビルドに入らないので、部分どうしの分けはコンパイラーが守る。shared_model（TypeScript の src/*.ts）とは、この点で違う。"
    satisfies = [ref.requirement("plugin_parts")]
    uses = [
        ael.Use(ref.component("plugin_sdk_crate")) {purpose = "Rust の SDK（gasho_plugin）の型と、GitHub・git の読み方を使う。"}
    ]
}

impl.Bind(ref.component("shared_rust")) {
    # Named one by one: a */src/*.rs would match sdk/src/*.rs, which plugin_sdk_crate owns.
    owns = [
        impl.glob("conversession/src/*.rs", purpose = "conversession の crate の根と、両方の部分が使う Rust のファイル。")
    ]
}

ael.Component("board_plugins") {
    title = "カンバン用のプラグインの置き場"
    statement = "kanban/plugins で、カンバンが working server の置き場に置き直す型・カードを置く処理・見本を持ち、利用者が書くプラグインの土台になる。"
    description = "置き場には types.ts・place.ts・AGENTS.md などと見本の example/ だけが写される。利用者のプラグインは、その置き場の中のファイルしか import できない（kanban/plugins/AGENTS.md）。"
    satisfies = [ref.requirement("board_plugins_written_by_users")]
    forbids = [
        ael.Forbid(ref.component("daemon_side")) {per = [ref.decision("board_plugins_stand_alone")]}
        ael.Forbid(ref.component("screen")) {per = [ref.decision("board_plugins_stand_alone")]}
        ael.Forbid(ref.component("shared_model")) {per = [ref.decision("board_plugins_stand_alone")]}
    ]
}

impl.Bind(ref.component("board_plugins")) {
    owns = [impl.glob("kanban/plugins/**", purpose = "置き場に写す型・処理と見本。")]
}

ael.Component("release_tooling") {
    title = "検査と公開の scripts"
    statement = "scripts で、各プラグインの gasho-plugin.json を Gasho サーバーの規則で確かめ、Gasho.Epic の main が指すコミットから版を公開する。"
    description = "check.ts は npm ci の前に流す（.github/workflows/release.yml）。release.ts は、各プラグインのフォルダーと dist/ をファイルとして読み、プラグインのコードは import しない。"
    runtime = "GitHub Actions と手元の Node.js（型を外して直に動かす）"
    satisfies = [ref.requirement("plugins_released_from_epic")]
    preserves = [
        ref.invariant("manifest_as_server_takes_it")
        ref.invariant("release_only_from_gitlink")
        ref.invariant("released_version_never_changes")
    ]
    uses = [
        ael.Use(ref.component("node_builtins")) {purpose = "ファイル、git・gh・tar の子のプロセス、SHA-256 を扱う。"}
    ]
    forbids = [
        ael.Forbid(ref.component("daemon_side")) {per = [ref.decision("release_reads_plugins_as_files")]}
        ael.Forbid(ref.component("screen")) {per = [ref.decision("release_reads_plugins_as_files")]}
        ael.Forbid(ref.component("shared_model")) {per = [ref.decision("release_reads_plugins_as_files")]}
        ael.Forbid(ref.component("board_plugins")) {per = [ref.decision("release_reads_plugins_as_files")]}
        ael.Forbid(ref.component("react_ui")) {per = [ref.decision("release_reads_plugins_as_files")]}
    ]
}

impl.Bind(ref.component("release_tooling")) {
    owns = [impl.glob("scripts/*.ts", purpose = "check.ts・release.ts・manifest.ts・coverage.ts。")]
}

ael.Component("plugin_sdk") {
    title = "プラグインの API 2.0 の Rust の SDK"
    statement = "sdk で、プラグインの部分を WebAssembly の component（wasm32-wasip3）にする crate gasho-plugin を持ち、wit/ の WIT の bindings、daemon の部分の API、画面の木の組み立て、試験用の偽の host を渡す。"
    description = "Cargo の package は gasho-plugin（crate の名前は gasho_plugin）。プラグインの crate は、自分の world の feature（daemon・hub・app）を付けてこの crate に依る。"
    satisfies = [ref.requirement("plugin_parts")]
    forbids = [
        ael.Forbid(ref.component("daemon_side")) {per = [ref.decision("plugin_sdk_independent_of_plugins")]}
        ael.Forbid(ref.component("screen")) {per = [ref.decision("plugin_sdk_independent_of_plugins")]}
        ael.Forbid(ref.component("shared_model")) {per = [ref.decision("plugin_sdk_independent_of_plugins")]}
        ael.Forbid(ref.component("board_plugins")) {per = [ref.decision("plugin_sdk_independent_of_plugins")]}
        ael.Forbid(ref.component("parts_gallery")) {per = [ref.decision("plugin_sdk_independent_of_plugins")]}
    ]
}

impl.Bind(ref.component("plugin_sdk")) {
    owns = [impl.glob("sdk/src/**", purpose = "crate gasho-plugin のファイル。")]
}

ael.Component("plugin_sdk_crate") {
    title = "Rust の SDK の crate の名前"
    statement = "プラグインの crate が SDK を `gasho_plugin::…` で名指しする import を、plugin_sdk に結ぶための外の component。"
    parent = ref.component("plugin_sdk")
    external = True
}

impl.Bind(ref.component("plugin_sdk_crate")) {
    packages = ["gasho_plugin"]
}

ael.Component("parts_gallery") {
    title = "画面の部品の見本のプラグイン"
    statement = "sdk/gallery で、プラグインの API 2.2 の画面の部品をすべて並べ、届いた操作の中身を画面に出す。リリースとカタログには入れない。"
    description = "同じ Rust のファイルから、crate の feature（daemon・hub）で daemon.wasm と hub.wasm を作る。src/daemon/index.ts は、古い gasho-daemon に更新を促す文を返すだけのもの。"
    satisfies = [ref.requirement("plugin_parts")]
    uses = [
        ael.Use(ref.component("plugin_sdk_crate")) {purpose = "daemon と hub の部分を、Rust の SDK（gasho_plugin の view・tree）で書く。"}
        ael.Use(ref.component("daemon_side")) {purpose = "古い gasho-daemon に答える daemon.js を、old-daemon の updateNeeded で作る。"}
    ]
}

impl.Bind(ref.component("parts_gallery")) {
    owns = [impl.glob("sdk/gallery/src/**", purpose = "見本のプラグインの Rust と daemon.js になるファイル。")]
}

ael.Component("test_harness") {
    title = "画面の試験の設定"
    statement = "vitest.config.ts で、プラグインの画面の試験を happy-dom で動かし、SDK を試験用の写し（test/sdk.tsx）に差し替える。"
    uses = [
        ael.Use(ref.component("node_builtins")) {purpose = "試験用の SDK の場所を求める。"}
    ]
}

impl.Bind(ref.component("test_harness")) {
    owns = [impl.glob("vitest.config.ts", purpose = "vitest の設定。")]
}

ael.Component("node_builtins") {
    title = "Node.js の組み込み"
    statement = "Node.js の組み込みのモジュールで、ファイル・子のプロセス・ネットワークなど、ブラウザーに無いものを扱う。"
    external = True
}

impl.Bind(ref.component("node_builtins")) {
    packages = [
        "node:assert"
        "node:child_process"
        "node:crypto"
        "node:events"
        "node:fs"
        "node:http"
        "node:module"
        "node:net"
        "node:os"
        "node:path"
        "node:process"
        "node:readline"
        "node:stream"
        "node:test"
        "node:timers"
        "node:url"
        "node:util"
        "node:worker_threads"
        "node:zlib"
    ]
}

ael.Component("react_ui") {
    title = "画面の部品のライブラリー"
    statement = "React と、画面の部分が使う部品・アイコン・動きのライブラリーで、ブラウザーの DOM の上で描く。"
    external = True
}

impl.Bind(ref.component("react_ui")) {
    packages = ["react", "react-dom", "lucide-react", "framer-motion", "radix-ui"]
}

ael.Component("sdk_daemon") {
    title = "SDK の daemon の部分の API"
    statement = "@gasho/plugin-sdk/daemon で、gasho-daemon の中で動く部分に、ctx とメソッドの定義を渡す。"
    external = True
}

impl.Bind(ref.component("sdk_daemon")) {
    packages = ["@gasho/plugin-sdk/daemon"]
}
