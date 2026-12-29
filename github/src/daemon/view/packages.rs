// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! Packages: those whose repository is the session's (kind, visibility, versions, when the newest version was
//! published), and one of them with its versions (a container's tags) and the command that installs the newest.

use gasho_plugin::reads::Reads;
use gasho_plugin::text::js_len;
use gasho_plugin::tree::{Icon, NodeRef, Tone, Tree};
use gasho_plugin::view::ViewContext;

use super::{Ask, Params, Place, Shown, Shows, ago, command, empty, missing, small, typed, updated};
use crate::data::{Package, PackageDetail, PackageVersion, Packages};
use crate::packages::PACKAGE_TYPES;

gasho_plugin::part_static! {
    static PACKAGES: Reads<Ask, Packages> = Reads::new(|ask: Ask, fresh| async move {
        typed(crate::packages(&ask.repo, &ask.params(fresh)).await)
    })
    .shows_time();
    static PACKAGE: Reads<Ask, PackageDetail> = Reads::new(|ask: Ask, fresh| async move {
        typed(crate::package(&ask.repo, &ask.params(fresh)).await)
    })
    .shows_time();
}

/// A kind of package, for the person.
fn named(kind: &str) -> &str {
    match kind {
        "container" => "コンテナー",
        "maven" => "Maven",
        "rubygems" => "RubyGems",
        "nuget" => "NuGet",
        "docker" => "Docker",
        other => other,
    }
}

/// A package's kind, who sees it, and how many versions it has.
fn about<'t>(t: &'t Tree, package: &Package) -> Vec<NodeRef<'t>> {
    let mut about = vec![small(t, named(&package.kind))];
    about.extend(match package.visibility.as_str() {
        "" => None,
        "public" => Some(small(t, "公開")),
        "private" => Some(small(t, "非公開")),
        "internal" => Some(small(t, "組織内")),
        other => Some(small(t, other)),
    });
    about.extend(package.versions.map(|n| small(t, format!("{n} 版"))));
    about
}

impl Shows for Packages {
    const ONE: bool = false;

    fn reads() -> Reads<Ask, Self> {
        PACKAGES.with(Reads::clone)
    }

    fn params(_context: &ViewContext, _place: &Place) -> Option<Params> {
        Some(Vec::new())
    }

    fn draw<'t>(t: &'t Tree, shown: &Shown<'_, Self>) -> NodeRef<'t> {
        let on_github = shown.place.repo.as_ref().ok();
        shown.head(t, "Packages", on_github.map(|r| format!("{}/packages", r.url())), None);
        let mut under = shown.status(t, "");
        if let Some(read) = &shown.read.value {
            if let Some(lacks) = &read.missing {
                under.push(missing(t, lacks, "Packages"));
            } else if !read.packages.is_empty() {
                let row = |p: &Package| {
                    let image = matches!(p.kind.as_str(), "container" | "docker");
                    let icon = Icon::new(if image { "container" } else { "box" }).tone(Tone::Accent);
                    t.item(&p.name)
                        .wrap()
                        .icon(icon)
                        .meta(about(t, p).into_iter().chain(updated(t, p.published_at.as_ref())))
                        .press(shown.target("packages", &[("type", &p.kind), ("name", &p.name)]))
                        .key(format!("{}/{}", p.kind, p.name))
                };
                under.push(t.rows(read.packages.iter().map(row)));
            } else if read.errors.is_empty() {
                // Otherwise, those of a kind that could not be read (below) may be there.
                under.push(empty(t, "このリポジトリのパッケージはありません。"));
            }
            if read.undated > 0 {
                let (dated, undated) = (read.packages.len().saturating_sub(read.undated), read.undated);
                let some = format!(
                    "更新の時刻を読めたのは {dated} 件です。ほかの {undated} 件は時刻を出さず、後ろに並べています。"
                );
                under.push(small(t, some));
            }
            if !read.errors.is_empty() {
                let kinds: Vec<&str> = read.errors.iter().map(|kind| named(kind)).collect();
                let unread = format!("{} のパッケージは読めませんでした。", kinds.join("、"));
                under.push(small(t, unread));
            }
        }
        under.extend(shown.read.loaded_at(t));
        shown.tabbed(t, t.column(under)).key("packages")
    }
}

fn asked(context: &ViewContext) -> Option<(String, String)> {
    let kind = context.param("type").filter(|k| PACKAGE_TYPES.contains(&k.as_str()))?;
    Some((kind, name(context)?))
}

fn name(context: &ViewContext) -> Option<String> {
    let name = context.param("name")?;
    (1..=200).contains(&js_len(&name)).then_some(name)
}

impl Shows for PackageDetail {
    const ONE: bool = true;

    fn reads() -> Reads<Ask, Self> {
        PACKAGE.with(Reads::clone)
    }

    fn params(context: &ViewContext, _place: &Place) -> Option<Params> {
        let (kind, name) = asked(context)?;
        Some(vec![("type", kind), ("name", name)])
    }

    fn draw<'t>(t: &'t Tree, shown: &Shown<'_, Self>) -> NodeRef<'t> {
        let title = name(&shown.context).unwrap_or_else(|| "パッケージ".into());
        let url = shown.read.value.as_ref().map(|r| r.package.url.clone());
        shown.head(t, &title, url, Some(shown.target("packages", &[])));
        let mut under = shown.status(t, "パッケージの指定が正しくありません。");
        match shown.read.value.as_deref() {
            Some(Self {
                missing: Some(lacks), ..
            }) => under.push(missing(t, lacks, "Packages")),
            Some(read) => {
                under.push(t.row(about(t, &read.package)));
                under.extend(read.install.as_ref().map(|install| {
                    let mut how = vec![command(t, install)];
                    if read.package.kind == "npm" {
                        let token = "GitHub Packages から入れるには、read:packages の権限のあるトークンを ~/.npmrc に\
                                     書いておきます。";
                        how.push(small(t, token));
                    }
                    t.section("新しい版を入れる", how)
                }));
                under.push(versions(t, read));
            }
            None => {}
        }
        under.extend(shown.read.loaded_at(t));
        t.column(under).key(format!("package {title}"))
    }
}

fn versions<'t>(t: &'t Tree, read: &PackageDetail) -> NodeRef<'t> {
    let mut list = Vec::new();
    if read.versions.is_empty() {
        list.push(empty(t, "版はありません。"));
    } else {
        list.push(t.rows(read.versions.iter().map(|v| version(t, v))));
    }
    if read.truncated {
        let first = read.versions.len();
        let first = format!("新しいものから {first} 版を表示しています。すべては GitHub で見られます。");
        list.push(small(t, first));
    }
    let container = read.package.kind == "container";
    t.section(if container { "版（タグ）" } else { "版" }, list)
}

/// A version by its name, or an image by its tags, with the start of its digest.
fn version<'t>(t: &'t Tree, version: &PackageVersion) -> NodeRef<'t> {
    let row = match &version.tags {
        None => t.item(&version.name),
        Some(tags) if tags.is_empty() => t.item("タグなし").subtitle(digest(&version.name)),
        Some(tags) => t.item(tags.join("、")).subtitle(digest(&version.name)),
    };
    row.wrap()
        .tooltip(&version.name)
        .trailing(ago(t, version.created_at.as_ref()))
        .key(version.id.to_string())
}

/// "sha256:0123456789ab…".
fn digest(name: &str) -> String {
    let hash = name.strip_prefix("sha256:").and_then(|h| h.split_at_checked(12));
    hash.map_or_else(|| name.into(), |(start, _)| format!("sha256:{start}…"))
}
