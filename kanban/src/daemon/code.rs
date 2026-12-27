// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! The code of a board plugin, from its folder: its index.ts and the files it imports, without their types
//! (engine/source.rs), or why it cannot be used, with the file and the line.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;

use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::daemon::engine::Problem;
use crate::daemon::engine::source::{self, Parsed};
use crate::daemon::engine::text::locale_compare;

/// Why a board plugin cannot be used, or the folder cannot be read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PluginProblem {
    /// The plugin; none for the folder itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// The file, by its path in the folder, and the line in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    pub error: String,
}

/// A file of a board plugin.
pub struct ModuleCode {
    /// Without its types.
    pub code: String,
    parsed: Parsed,
    /// The file each import names, by its path in the folder.
    targets: Vec<String>,
}

impl ModuleCode {
    /// The code as the engine runs it, each import naming its file as `named` says.
    pub fn runnable(&self, named: impl Fn(&str) -> String) -> String {
        self.parsed
            .runnable(&self.code, |n| named(self.targets.get(n).map_or("", String::as_str)))
    }

    /// As 1.3 had it, for the hash: with the line that Node.js wrote after the code.
    fn hashed(&self, file: &str) -> Value {
        let utf16 = |at: usize| self.code[..at].encode_utf16().count();
        let imports = self.parsed.imports.iter().zip(&self.targets);
        let imports = imports.map(|(i, path)| json!({ "start": utf16(i.start), "end": utf16(i.end), "path": path }));
        json!({ "code": format!("{}\n\n//# sourceURL={file}", self.code), "imports": imports.collect::<Vec<_>>() })
    }
}

pub struct PluginCode {
    /// Its folder's name.
    pub name: String,
    /// Of its files: the same for the same code.
    pub hash: String,
    /// By their path in the folder ("example/index.ts"): its index.ts first.
    pub modules: Vec<(String, ModuleCode)>,
}

/// The first 16 digits of the SHA-256 of `text`.
pub fn hash_of(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// `path` without "." and ".."; those that go out of the folder stay at the start.
fn normal(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.join("/")
}

struct Reader<'a> {
    dir: &'a Path,
    modules: Vec<(String, ModuleCode)>,
}

/// What a link leads to outside of the data-dir is not there for a component.
const LINKED: &str = "リンクの先を読めません。カンバンのデータのフォルダーの外へのシンボリックリンクは使えないので、ファイルを置き場に写してください。";

const DEEP: &str = "入れ子が深すぎるので読み込めません。かっこや関数の中の一部を、変数や別の関数に分けてください。";

fn problem(file: &str, line: Option<usize>, error: String) -> Problem {
    Problem {
        error,
        file: Some(file.into()),
        line,
    }
}

impl Reader<'_> {
    fn at(&self, file: &str) -> Option<usize> {
        self.modules.iter().position(|(f, _)| f == file)
    }

    /// Whether `file` is reached through a link, of its own or of a folder.
    fn linked(&self, file: &str) -> bool {
        let paths = Path::new(file).ancestors().filter(|p| !p.as_os_str().is_empty());
        paths.into_iter().any(|p| self.dir.join(p).is_symlink())
    }

    /// Reads `file` and then the files it imports, in their order.
    fn visit(&mut self, file: &str) -> Result<(), Problem> {
        if self.at(file).is_some() {
            return Ok(());
        }
        let bytes = std::fs::read(self.dir.join(file)).map_err(|e| {
            let error = match e.kind() {
                _ if self.linked(file) => LINKED.into(),
                ErrorKind::NotFound => "ファイルがありません。".into(),
                _ => format!("TypeScript として読めません：{e}"),
            };
            problem(file, None, error)
        })?;
        let source = String::from_utf8_lossy(&bytes);
        if let Some(line) = source::too_open(&source) {
            return Err(problem(file, Some(line), DEEP.into()));
        }
        let code = source::strip(file, &source).map_err(|e| {
            let what = if e.unsupported {
                "型を取り除くだけでは動かない書き方です（enum、namespace などは使えません）"
            } else {
                "TypeScript として読めません"
            };
            problem(file, e.line, format!("{what}：{}", e.message))
        })?;
        let parsed = source::parse(&code).map_err(|e| problem(file, None, format!("読み込めません：{e}")))?;
        if parsed.deep.is_some() {
            return Err(problem(file, parsed.deep, DEEP.into()));
        }
        let imports = parsed.imports.clone();
        let at = self.modules.len();
        self.modules.push((
            file.into(),
            ModuleCode {
                code,
                parsed,
                targets: Vec::new(),
            },
        ));
        for i in imports {
            let odd = |error: String| Err(problem(file, Some(i.line), error));
            let Some(spec) = i.specifier else {
                return odd("import() は使えません。ファイルの先頭の import 文で読み込みます。".into());
            };
            if !spec.starts_with("./") && !spec.starts_with("../") {
                return odd(format!(
                    "{spec} は import できません。import できるのは、この置き場の .ts のファイルだけです。"
                ));
            }
            let target = normal(&format!("{}/{spec}", file.rsplit_once('/').map_or("", |(dir, _)| dir)));
            if target.starts_with("../") {
                return odd(format!("{spec} は置き場の外です。"));
            }
            if !target.ends_with(".ts") {
                return odd(format!("{spec}：拡張子 .ts を付けて import します。"));
            }
            if !self.dir.join(&target).exists() && !self.linked(&target) {
                return odd(format!("{spec} がありません。"));
            }
            self.modules[at].1.targets.push(target.clone());
            self.visit(&target)?;
        }
        Ok(())
    }

    /// A loop of imports from the file `at`, `through` the ones before it.
    fn looped(&self, at: usize, through: &mut Vec<usize>, done: &mut BTreeSet<usize>) -> Result<(), String> {
        if done.contains(&at) {
            return Ok(());
        }
        if through.contains(&at) {
            let files = through.iter().chain([&at]).map(|n| self.modules[*n].0.as_str());
            return Err(format!(
                "import が輪になっています：{}",
                files.collect::<Vec<_>>().join(" → ")
            ));
        }
        through.push(at);
        // From the last import, as 1.3 linked them.
        for target in self.modules[at].1.targets.iter().rev() {
            if let Some(next) = self.at(target) {
                self.looped(next, through, done)?;
            }
        }
        through.pop();
        done.insert(at);
        Ok(())
    }

    fn exports(&self, at: usize, name: &str) -> bool {
        let module = &self.modules[at].1;
        module.parsed.exports.contains(name)
            || (name != "default"
                && module
                    .parsed
                    .imports
                    .iter()
                    .zip(&module.targets)
                    .any(|(i, target)| i.all && self.at(target).is_some_and(|next| self.exports(next, name))))
    }

    /// What only running the files would tell, in the words of Node.js: a name declared twice, and one taken of a file
    /// that does not have it.
    fn unlinked(&self) -> Result<(), Problem> {
        let entry = &self.modules[0].0;
        if let Some(name) = self.modules.iter().find_map(|(_, m)| m.parsed.twice.as_ref()) {
            let error = format!("読み込めません：Identifier '{name}' has already been declared");
            return Err(problem(entry, None, error));
        }
        // The files a file imports are linked before it.
        for (file, module) in self.modules.iter().rev() {
            for (i, target) in module.parsed.imports.iter().zip(&module.targets) {
                let Some(at) = self.at(target) else { continue };
                if let Some((name, line)) = i.names.iter().find(|(name, _)| !self.exports(at, name)) {
                    let error = format!(
                        "読み込めません：The requested module '{target}' does not provide an export named '{name}'"
                    );
                    return Err(problem(file, Some(*line), error));
                }
            }
        }
        Ok(())
    }
}

/// The code of the plugin `name` of the folder `dir`; or why it cannot be used.
pub fn read(dir: &Path, name: &str) -> Result<PluginCode, Problem> {
    let mut reader = Reader {
        dir,
        modules: Vec::new(),
    };
    let entry = format!("{name}/index.ts");
    reader.visit(&entry)?;
    reader
        .looped(0, &mut Vec::new(), &mut BTreeSet::new())
        .map_err(|e| problem(&entry, None, e))?;
    reader.unlinked()?;
    let mut hashed: Vec<(&String, Value)> = reader.modules.iter().map(|(f, m)| (f, m.hashed(f))).collect();
    hashed.sort_by(|(a, _), (b, _)| locale_compare(a, b));
    Ok(PluginCode {
        name: name.into(),
        hash: hash_of(&json!(hashed).to_string()),
        modules: reader.modules,
    })
}
