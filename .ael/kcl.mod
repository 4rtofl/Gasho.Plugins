# SPDX-FileCopyrightText: 2026 4rtofl
#
# SPDX-License-Identifier: MPL-2.0

# The AEL spec of Gasho.Plugins (https://ael.sh/docs/). `ael` fills .gen/ with the schemas of its version.
[package]
name = "gasho_plugins"
edition = "v0.13.3"
version = "0.1.0"

[dependencies]
ael = { path = ".gen/ael" }
packs = { path = ".gen/packs" }

[ael]
# Repository-relative globs excluded from source indexing: the tests' fixtures, kept as they are read.
ignore = ["**/test/fixtures/**"]
