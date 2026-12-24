// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! GitHub Packages of a repository, and one package's versions. GraphQL's repository.packages leaves out npm packages,
//! so the owner's packages are read with REST, one kind at a time (/orgs/{org}/packages, /user/packages for gh's own
//! login, /users/{user}/packages for another user), and those whose repository is the session's are kept. gh's login
//! needs read:packages; without it, the answer says how to add it.
//! The owner is first read as the repository's, by the name its clone's origin says: after an owner was renamed, that
//! name still finds the repository, but /users/{old login} and /orgs/{old login} find no one.
//! A package's updated_at stays when a version is published: the list reads each package's newest version for that.

use gasho_plugin::ExecError;
use gasho_plugin::daemon::github::ReadOptions;
use gasho_plugin::futures::future::{join_all, try_join};
use gasho_plugin::gh::{all_text, filled as text, github_url, json_num, list, num};
use gasho_plugin::time::now;
use serde_json::{Map, Value};

use crate::args;
use crate::gh::{filled, map, missing, nonzero, odd, or_empty, read, read_json};

pub const PACKAGE_TYPES: [&str; 6] = ["npm", "container", "maven", "rubygems", "nuget", "docker"];
const VERSIONS_MAX: usize = 100;
/// What reading one package may take in all, within the package read's 30 seconds (gasho-plugin.json).
const PACKAGE_MS: u64 = 28_000;
/// Packages of the list whose newest version is read (one gh each).
const PUBLISHED_MAX: usize = 30;
/// An owner's packages of a kind: read this many a page, and this many pages at most.
const PER_PAGE: usize = 100;
const PACKAGE_PAGES: usize = 10;

const OWNER_QUERY: &str = "query($owner: String!, $name: String!) { \
     repository(owner: $owner, name: $name) { nameWithOwner owner { __typename login } } viewer { login } }";

/// Whose the repository is, as GitHub names it now.
struct Owner {
    login: String,
    /// The repository's name now (owner/name).
    repo: String,
    /// The REST path of its owner's packages: an organization's, gh's own login's, or another user's.
    packages: String,
}

pub fn type_arg(v: &Value) -> Option<&'static str> {
    PACKAGE_TYPES.into_iter().find(|t| v == *t)
}

/// A package's name as GitHub allows it: no "..", nothing gh would take as a flag.
pub fn name_arg(v: &Value) -> Option<&str> {
    let name = v.as_str()?;
    let first = |c: char| c.is_ascii_alphanumeric() || "_.@".contains(c);
    let allowed = name.starts_with(first) && name.chars().all(|c| first(c) || "/-".contains(c));
    (allowed && name.len() <= 200 && !name.contains("..")).then_some(name)
}

/// `encodeURIComponent(text)`.
fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b.into());
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A package of `/…/packages` output, if it is the repository's (`repo`: owner/name, any case).
fn parse_package(p: &Value, repo: &str) -> Option<Map<String, Value>> {
    let kind = type_arg(&p["package_type"])?;
    let (name, url) = (filled(&p["name"])?, github_url(&p["html_url"])?);
    if text(&p["repository"]["full_name"])?.to_lowercase() != repo.to_lowercase() {
        return None;
    }
    Some(map([
        ("type", Some(kind.into())),
        ("name", Some(name)),
        ("visibility", or_empty(&p["visibility"])),
        ("versions", num(&p["version_count"]).map(json_num)),
        ("createdAt", filled(&p["created_at"])),
        ("url", Some(url.into())),
    ]))
}

/// `/…/packages/{type}/{name}/versions` output, newest first.
fn parse_versions(json: &str) -> Vec<Value> {
    let mut versions: Vec<Value> = list(&read_json(json))
        .iter()
        .filter_map(|v| {
            let container = &v["metadata"]["container"];
            let tags = container.get("tags").map(|tags| {
                let tags = list(tags).iter().filter_map(filled);
                tags.collect::<Vec<_>>().into()
            });
            let version = map([
                ("id", Some(nonzero(&v["id"])?)),
                ("name", Some(filled(&v["name"])?)),
                ("tags", tags),
                ("createdAt", filled(&v["created_at"])),
                ("url", github_url(&v["html_url"]).map(Into::into)),
            ]);
            Some(version.into())
        })
        .collect();
    // Times in UTC, all of one form: the order of their text.
    versions.sort_by(|a, b| b["createdAt"].as_str().cmp(&a["createdAt"].as_str()));
    versions
}

/// Whether `tag` signs or attests an image rather than names it: "sha256-<its digest>", maybe with ".sig", ".att", ….
fn is_signature(tag: &str) -> bool {
    let Some((digest, rest)) = tag.strip_prefix("sha256-").and_then(|t| t.split_at_checked(64)) else {
        return false;
    };
    let word = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && (rest.is_empty() || rest.strip_prefix('.').is_some_and(word))
}

/// The tags of a version that name an image.
fn image_tags(version: &Value) -> Vec<&str> {
    let tags = list(&version["tags"]).iter().filter_map(Value::as_str);
    tags.filter(|t| !is_signature(t)).collect()
}

/// How to install the newest of `versions` (newest first) of the package `name` (of `owner`); none when the name does
/// not tell. A container's is its newest version tagged as an image ("latest" among its tags if it has it), else its
/// newest one without tags, by its digest.
fn install_command(kind: &str, name: &str, owner: &Owner, versions: &[Value]) -> Option<String> {
    let o = owner.login.to_lowercase();
    // The newest version after `mark`, or nothing.
    let newest = |mark: &str| {
        let version = versions.first().and_then(|v| v["name"].as_str());
        version.map(|v| format!("{mark}{v}")).unwrap_or_default()
    };
    Some(match kind {
        "npm" => format!(
            "npm install @{o}/{name}{} --registry=https://npm.pkg.github.com",
            newest("@")
        ),
        "container" => {
            let tags = versions.iter().map(image_tags).find(|tags| !tags.is_empty());
            let untagged = || {
                versions
                    .iter()
                    .filter(|v| list(&v["tags"]).is_empty())
                    .filter_map(|v| v["name"].as_str())
                    .find(|name| name.starts_with("sha256:"))
            };
            let image = match tags {
                Some(tags) if tags.contains(&"latest") => ":latest".into(),
                Some(tags) => format!(":{}", tags[0]),
                None => untagged().map(|digest| format!("@{digest}")).unwrap_or_default(),
            };
            format!("docker pull ghcr.io/{o}/{}{image}", name.to_lowercase())
        }
        "rubygems" => {
            let version = newest(" --version ");
            format!("gem install {name}{version} --source https://rubygems.pkg.github.com/{o}")
        }
        "nuget" => {
            let version = newest(" --version ");
            format!("dotnet add package {name}{version} --source https://nuget.pkg.github.com/{o}/index.json")
        }
        "docker" => {
            let repo = owner.repo.split('/').nth(1).unwrap_or_default().to_lowercase();
            format!("docker pull docker.pkg.github.com/{o}/{repo}/{name}{}", newest(":"))
        }
        // Maven names a package by group and artifact, which its name does not split into.
        _ => return None,
    })
}

/// The answer of OWNER_QUERY; none when it holds no repository.
fn parse_owner(json: &str) -> Option<Owner> {
    let answer = read_json(json);
    let (repository, viewer) = (&answer["data"]["repository"], &answer["data"]["viewer"]);
    let login = text(&repository["owner"]["login"])?;
    let is_me = || text(&viewer["login"]).is_some_and(|me| me.to_lowercase() == login.to_lowercase());
    Some(Owner {
        login: login.into(),
        repo: text(&repository["nameWithOwner"])?.into(),
        packages: if repository["owner"]["__typename"] == "Organization" {
            format!("orgs/{login}/packages")
        } else if is_me() {
            "user/packages".into()
        } else {
            format!("users/{login}/packages")
        },
    })
}

/// The options of the reads about `repo`, as it is named in the clone.
fn options(repo: &str, max_age: u32) -> ReadOptions {
    ReadOptions {
        max_age_seconds: Some(max_age),
        timeout_ms: Some(25_000),
        max_output: None,
        repo: Some(repo.into()),
    }
}

/// The owner of `repo` (owner/name, as its origin says). It changes rarely: kept 10 minutes unless read afresh.
async fn owner_of(repo: &str, max_age: u32) -> Result<Owner, ExecError> {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    let args = args![
        "api",
        "graphql",
        "-f",
        format!("query={OWNER_QUERY}"),
        "-f",
        format!("owner={owner}"),
        "-f",
        format!("name={name}"),
    ];
    let options = ReadOptions {
        timeout_ms: Some(20_000),
        ..options(repo, if max_age == 0 { 0 } else { 600 })
    };
    parse_owner(&read(args, options).await?).ok_or_else(|| odd(format!("repository {repo} not found")))
}

/// The packages of a kind that are the repository's, page by page.
async fn packages_of_kind(
    owner: &Owner,
    kind: &str,
    options: &ReadOptions,
) -> Result<Vec<Map<String, Value>>, ExecError> {
    let mut found = Vec::new();
    for page in 1..=PACKAGE_PAGES {
        let path = format!("{}?package_type={kind}&per_page={PER_PAGE}&page={page}", owner.packages);
        let answer = read_json(&read(args!["api", path], options.clone()).await?);
        found.extend(list(&answer).iter().filter_map(|p| parse_package(p, &owner.repo)));
        if list(&answer).len() < PER_PAGE {
            break;
        }
    }
    Ok(found)
}

/// Puts in when the newest version of `package` was published, if that can be read.
async fn add_published(owner: &Owner, package: &mut Map<String, Value>, options: ReadOptions) {
    let word = |key: &str| package[key].as_str().unwrap_or_default();
    let path = format!(
        "{}/{}/{}/versions?per_page=1",
        owner.packages,
        word("type"),
        encoded(word("name"))
    );
    if let Ok(versions) = read(args!["api", path], options).await
        && let Some(at) = parse_versions(&versions).first().and_then(|v| v.get("createdAt"))
    {
        package.insert("publishedAt".into(), at.clone());
    }
}

/// The packages of `repo` (owner/name), the newest version published first.
pub async fn list_packages(repo: &str, max_age: u32) -> Result<Map<String, Value>, ExecError> {
    let owner = owner_of(repo, max_age).await?;
    let options = options(repo, max_age);
    let lists = join_all(PACKAGE_TYPES.map(|kind| packages_of_kind(&owner, kind, &options))).await;
    let mut packages = Vec::new();
    let mut lacks = None;
    let mut errors: Vec<Value> = Vec::new();
    for (kind, found) in PACKAGE_TYPES.into_iter().zip(lists) {
        match found {
            Ok(found) => packages.extend(found),
            Err(e) => match missing(&all_text(&e)) {
                Some(scope) => lacks = Some(scope),
                None => errors.push(kind.into()),
            },
        }
    }
    let newest = packages.iter_mut().take(PUBLISHED_MAX);
    join_all(newest.map(|p| add_published(&owner, p, options.clone()))).await;
    let published = |p: &Map<String, Value>| p.get("publishedAt").and_then(Value::as_str).map(str::to_owned);
    packages.sort_by_cached_key(|p| std::cmp::Reverse(published(p)));
    let undated = packages.iter().filter(|p| !p.contains_key("publishedAt")).count();
    Ok(map([
        ("packages", Some(packages.into())),
        ("missing", lacks),
        ("errors", (!errors.is_empty()).then(|| errors.into())),
        ("undated", (undated > 0).then(|| undated.into())),
    ]))
}

/// Package `kind`/`name` of `repo`'s owner with its versions; none when it is not there or not the repository's.
pub async fn read_package(
    repo: &str,
    kind: &str,
    name: &str,
    max_age: u32,
) -> Result<Option<Map<String, Value>>, ExecError> {
    let began = now();
    let owner = owner_of(repo, max_age).await?;
    let path = format!("{}/{kind}/{}", owner.packages, encoded(name));
    let options = options(repo, max_age);
    let of_versions = ReadOptions {
        max_output: Some(16 * 1024 * 1024),
        ..options.clone()
    };
    let (info, versions) = try_join(
        read(args!["api", path], options.clone()),
        read(
            args!["api", format!("{path}/versions?per_page={VERSIONS_MAX}")],
            of_versions,
        ),
    )
    .await?;
    let Some(package) = parse_package(&read_json(&info), &owner.repo) else {
        return Ok(None);
    };
    let versions = parse_versions(&versions);
    let truncated = versions.len() >= VERSIONS_MAX && {
        let left = PACKAGE_MS.saturating_sub(now().saturating_sub(began));
        more_versions(&path, options, left).await
    };
    let install = install_command(
        kind_of(&package),
        text(&package["name"]).unwrap_or_default(),
        &owner,
        &versions,
    );
    Ok(Some(map([
        ("install", install.map(Into::into)),
        ("package", Some(package.into())),
        ("versions", Some(versions.into())),
        ("truncated", Some(truncated.into())),
    ])))
}

fn kind_of(package: &Map<String, Value>) -> &str {
    package["type"].as_str().unwrap_or_default()
}

/// Whether the package at `path` has versions after its first full page, which may be all there is. When that cannot
/// be read in the `left` ms, it may have: the versions read are shown all the same.
async fn more_versions(path: &str, options: ReadOptions, left: u64) -> bool {
    if left < 1_000 {
        return true;
    }
    let options = ReadOptions {
        timeout_ms: Some(left as u32),
        ..options
    };
    let path = format!("{path}/versions?per_page=1&page={}", VERSIONS_MAX + 1);
    match read(args!["api", path], options).await {
        Ok(versions) => !list(&read_json(&versions)).is_empty(),
        Err(_) => true,
    }
}
