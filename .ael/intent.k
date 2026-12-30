# SPDX-FileCopyrightText: 2026 4rtofl
#
# SPDX-License-Identifier: MPL-2.0

# What the plugins deliver, and the constraint behind a boundary of .ael/system.k.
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
