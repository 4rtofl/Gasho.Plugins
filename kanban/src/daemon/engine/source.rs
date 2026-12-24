// SPDX-FileCopyrightText: 2026 4rtofl
//
// SPDX-License-Identifier: MPL-2.0

//! A file of a board plugin, from the TypeScript the person wrote to what the engine runs:
//!
//! - its types are taken out as Node.js does (swc's strip-only mode): spaces in their place, so that every line stays
//!   where it is
//! - its imports and exports are found, for the files it needs and for the names they do not have
//! - `__tick();` is put at the start of every function and of every turn of a loop, without a new line. The engine stops
//!   there what takes too long (js.rs): Boa itself has no way to stop a script from outside

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use swc_common::errors::{DiagnosticBuilder, DiagnosticId, Emitter, HANDLER, Handler};
use swc_common::sync::Lrc;
use swc_common::{BytePos, FileName, SourceMap, Span, Spanned};
use swc_ecma_ast::{
    ArrowExpr, BlockStmt, BlockStmtOrExpr, CallExpr, Callee, Constructor, Decl, DefaultDecl, DoWhileStmt, EsVersion,
    ForInStmt, ForOfStmt, ForStmt, Function, GetterProp, ImportSpecifier, Module, ModuleDecl, ModuleExportName,
    ModuleItem, ObjectPatProp, Pat, SetterProp, Stmt, Str, VarDeclKind, WhileStmt,
};
use swc_ecma_parser::{EsSyntax, Syntax, parse_file_as_module};
use swc_ecma_visit::{Visit, VisitWith};

/// What the file calls at every turn; the engine has it as a global.
pub const TICK: &str = "__tick";

/// Why a file's types could not be taken out.
pub struct StripError {
    pub message: String,
    pub line: Option<usize>,
    /// TypeScript that does something at run time (enum, namespace): the rest is no TypeScript at all.
    pub unsupported: bool,
}

/// The line of the byte `at` in `code`, from 1.
fn line_at(code: &str, at: usize) -> usize {
    code.as_bytes()[..at.min(code.len())]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

type Told = Arc<Mutex<Vec<(String, Option<BytePos>, bool)>>>;

struct Teller(Told);

impl Emitter for Teller {
    fn emit(&mut self, db: &mut DiagnosticBuilder<'_>) {
        let unsupported = matches!(&db.code, Some(DiagnosticId::Error(c)) if c.as_str() == "UnsupportedSyntax");
        if let Ok(mut told) = self.0.lock() {
            told.push((db.message(), db.span.primary_span().map(|s| s.lo), unsupported));
        }
    }
}

/// `source` without its types.
pub fn strip(file: &str, source: &str) -> Result<String, StripError> {
    let map: Lrc<SourceMap> = Lrc::default();
    let told: Told = Arc::default();
    let handler = Handler::with_emitter(false, false, Box::new(Teller(told.clone())));
    let options = swc_ts_fast_strip::Options {
        module: Some(true),
        filename: Some(file.into()),
        deprecated_ts_module_as_error: Some(true),
        ..Default::default()
    };
    let strips = || swc_ts_fast_strip::operate(&map, &handler, source.to_owned(), options);
    // Some of what it tells goes to the handler that is set.
    let gave = HANDLER.set(&handler, strips);
    // It gives code even with syntax that it left as it was, which it has told of.
    match (told.lock().ok().and_then(|t| t.first().cloned()), gave) {
        (Some((message, at, unsupported)), _) => Err(StripError {
            message,
            // The map has this file alone, from the position 1.
            line: at.map(|at| line_at(source, at.0.saturating_sub(1) as usize)),
            unsupported,
        }),
        (None, Ok(out)) => Ok(out.code),
        (None, Err(e)) => Err(StripError {
            message: e.message,
            line: None,
            unsupported: false,
        }),
    }
}

/// Where a file names another.
#[derive(Clone, Debug)]
pub struct Import {
    /// The bytes of the specifier, between its quotes.
    pub start: usize,
    pub end: usize,
    pub line: usize,
    /// None for `import()`.
    pub specifier: Option<String>,
    /// The names it takes of the file, with their lines.
    pub names: Vec<(String, usize)>,
    /// `export * from`: all its names are this file's, too.
    pub all: bool,
}

/// What the engine needs to know of a file.
#[derive(Clone, Debug, Default)]
pub struct Parsed {
    /// In the order of the file.
    pub imports: Vec<Import>,
    /// The names it exports, but for those of `export * from`.
    pub exports: BTreeSet<String>,
    /// A name it declares twice, which only running the file would tell.
    pub twice: Option<String>,
    /// What to put in, by the byte it goes before.
    ticks: Vec<(usize, &'static str)>,
}

/// Reads `code` (what [`strip`] gave).
pub fn parse(code: &str) -> Result<Parsed, String> {
    let map: Lrc<SourceMap> = Lrc::default();
    let file = map.new_source_file(FileName::Anon.into(), code.to_owned());
    let syntax = Syntax::Es(EsSyntax {
        decorators: true,
        import_attributes: true,
        ..EsSyntax::default()
    });
    let module = parse_file_as_module(&file, syntax, EsVersion::latest(), None, &mut Vec::new())
        .map_err(|e| e.kind().msg().into_owned())?;
    let mut reader = Reader {
        code,
        start: file.start_pos,
        found: Parsed::default(),
    };
    module.visit_with(&mut reader);
    reader.names(&module);
    let mut found = reader.found;
    found.imports.sort_by_key(|i| i.start);
    // Stable: at one place, what holds the other was found first when it opens, and last when it closes.
    found.ticks.sort_by_key(|(at, _)| *at);
    Ok(found)
}

struct Reader<'a> {
    code: &'a str,
    start: BytePos,
    found: Parsed,
}

fn name_of(name: &ModuleExportName) -> String {
    match name {
        ModuleExportName::Ident(i) => i.sym.to_string(),
        ModuleExportName::Str(s) => s.value.to_string_lossy().into_owned(),
    }
}

/// The names a pattern declares.
fn declared(pat: &Pat, out: &mut Vec<String>) {
    match pat {
        Pat::Ident(i) => out.push(i.id.sym.to_string()),
        Pat::Array(a) => a.elems.iter().flatten().for_each(|p| declared(p, out)),
        Pat::Rest(r) => declared(&r.arg, out),
        Pat::Assign(a) => declared(&a.left, out),
        Pat::Object(o) => {
            for p in &o.props {
                match p {
                    ObjectPatProp::KeyValue(kv) => declared(&kv.value, out),
                    ObjectPatProp::Assign(a) => out.push(a.key.id.sym.to_string()),
                    ObjectPatProp::Rest(r) => declared(&r.arg, out),
                }
            }
        }
        Pat::Invalid(_) | Pat::Expr(_) => {}
    }
}

/// The names of a declaration, and whether they may be declared again (`var`).
fn declared_by(decl: &Decl) -> (Vec<String>, bool) {
    let mut names = Vec::new();
    match decl {
        Decl::Class(c) => names.push(c.ident.sym.to_string()),
        Decl::Fn(f) => names.push(f.ident.sym.to_string()),
        Decl::Var(v) => {
            v.decls.iter().for_each(|d| declared(&d.name, &mut names));
            return (names, v.kind == VarDeclKind::Var);
        }
        Decl::Using(u) => u.decls.iter().for_each(|d| declared(&d.name, &mut names)),
        _ => {}
    }
    (names, false)
}

impl Reader<'_> {
    fn at(&self, pos: BytePos) -> usize {
        (pos.0 - self.start.0) as usize
    }

    fn line(&self, pos: BytePos) -> usize {
        line_at(self.code, self.at(pos))
    }

    fn import(&mut self, from: &Str, names: Vec<(String, usize)>, all: bool) {
        let start = self.at(from.span.lo) + 1;
        self.found.imports.push(Import {
            start,
            end: self.at(from.span.hi) - 1,
            line: self.line(from.span.lo),
            specifier: Some(from.value.to_string_lossy().into_owned()),
            names,
            all,
        });
    }

    /// What the file declares, imports and exports.
    fn names(&mut self, module: &Module) {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut vars: BTreeSet<String> = BTreeSet::new();
        for item in &module.body {
            let mut names = Vec::new();
            let mut again = false;
            match item {
                ModuleItem::Stmt(Stmt::Decl(d)) => (names, again) = declared_by(d),
                ModuleItem::Stmt(_) => {}
                ModuleItem::ModuleDecl(d) => match d {
                    ModuleDecl::Import(i) => {
                        let mut taken = Vec::new();
                        for s in &i.specifiers {
                            let line = self.line(s.span().lo);
                            names.push(match s {
                                ImportSpecifier::Named(n) => {
                                    let name = n.imported.as_ref().map_or_else(|| n.local.sym.to_string(), name_of);
                                    taken.push((name, line));
                                    n.local.sym.to_string()
                                }
                                ImportSpecifier::Default(d) => {
                                    taken.push(("default".into(), line));
                                    d.local.sym.to_string()
                                }
                                ImportSpecifier::Namespace(n) => n.local.sym.to_string(),
                            });
                        }
                        self.import(&i.src, taken, false);
                    }
                    ModuleDecl::ExportDecl(e) => {
                        (names, again) = declared_by(&e.decl);
                        self.found.exports.extend(names.iter().cloned());
                    }
                    ModuleDecl::ExportNamed(e) => {
                        let mut taken = Vec::new();
                        for s in &e.specifiers {
                            let line = self.line(s.span().lo);
                            let exported = match s {
                                swc_ecma_ast::ExportSpecifier::Namespace(n) => name_of(&n.name),
                                swc_ecma_ast::ExportSpecifier::Default(d) => d.exported.sym.to_string(),
                                swc_ecma_ast::ExportSpecifier::Named(n) => {
                                    taken.push((name_of(&n.orig), line));
                                    name_of(n.exported.as_ref().unwrap_or(&n.orig))
                                }
                            };
                            self.found.exports.insert(exported);
                        }
                        if let Some(from) = &e.src {
                            self.import(from, taken, false);
                        }
                    }
                    ModuleDecl::ExportAll(e) => self.import(&e.src, Vec::new(), true),
                    ModuleDecl::ExportDefaultDecl(e) => {
                        match &e.decl {
                            DefaultDecl::Class(c) => names.extend(c.ident.as_ref().map(|i| i.sym.to_string())),
                            DefaultDecl::Fn(f) => names.extend(f.ident.as_ref().map(|i| i.sym.to_string())),
                            DefaultDecl::TsInterfaceDecl(_) => {}
                        }
                        self.found.exports.insert("default".into());
                    }
                    ModuleDecl::ExportDefaultExpr(_) => {
                        self.found.exports.insert("default".into());
                    }
                    _ => {}
                },
            }
            for name in names {
                let new = if again {
                    vars.insert(name.clone());
                    !seen.contains(&name)
                } else {
                    seen.insert(name.clone()) && !vars.contains(&name)
                };
                if !new && self.found.twice.is_none() {
                    self.found.twice = Some(name);
                }
            }
        }
    }

    fn put(&mut self, at: BytePos, text: &'static str) {
        let at = self.at(at);
        self.found.ticks.push((at, text));
    }

    /// After the `{` of a block.
    fn enter(&mut self, block: Span) {
        self.put(block.lo + BytePos(1), "__tick();");
    }

    /// The body of a function.
    fn body(&mut self, body: Option<&BlockStmt>) {
        if let Some(body) = body {
            self.enter(body.span);
        }
    }

    /// The statement that a loop repeats, in a block of its own when it is none.
    fn turn(&mut self, body: &Stmt) {
        if let Stmt::Block(BlockStmt { span, .. }) = body {
            self.enter(*span);
            body.visit_with(self);
        } else {
            self.put(body.span().lo, "{__tick();");
            body.visit_with(self);
            self.put(body.span().hi, "}");
        }
    }
}

impl Visit for Reader<'_> {
    fn visit_function(&mut self, f: &Function) {
        self.body(f.body.as_ref());
        f.visit_children_with(self);
    }

    fn visit_constructor(&mut self, c: &Constructor) {
        self.body(c.body.as_ref());
        c.visit_children_with(self);
    }

    fn visit_getter_prop(&mut self, g: &GetterProp) {
        self.body(g.body.as_ref());
        g.visit_children_with(self);
    }

    fn visit_setter_prop(&mut self, s: &SetterProp) {
        self.body(s.body.as_ref());
        s.visit_children_with(self);
    }

    fn visit_arrow_expr(&mut self, arrow: &ArrowExpr) {
        arrow.params.visit_with(self);
        match &*arrow.body {
            BlockStmtOrExpr::BlockStmt(body) => {
                self.body(Some(body));
                body.visit_with(self);
            }
            BlockStmtOrExpr::Expr(e) => {
                self.put(e.span().lo, "(__tick(),");
                e.visit_with(self);
                self.put(e.span().hi, ")");
            }
        }
    }

    fn visit_while_stmt(&mut self, s: &WhileStmt) {
        s.test.visit_with(self);
        self.turn(&s.body);
    }

    fn visit_do_while_stmt(&mut self, s: &DoWhileStmt) {
        self.turn(&s.body);
        s.test.visit_with(self);
    }

    fn visit_for_stmt(&mut self, s: &ForStmt) {
        s.init.visit_with(self);
        s.test.visit_with(self);
        s.update.visit_with(self);
        self.turn(&s.body);
    }

    fn visit_for_in_stmt(&mut self, s: &ForInStmt) {
        s.left.visit_with(self);
        s.right.visit_with(self);
        self.turn(&s.body);
    }

    fn visit_for_of_stmt(&mut self, s: &ForOfStmt) {
        s.left.visit_with(self);
        s.right.visit_with(self);
        self.turn(&s.body);
    }

    fn visit_call_expr(&mut self, call: &CallExpr) {
        if matches!(call.callee, Callee::Import(_)) {
            let at = call.args.first().map_or(call.span.lo, |a| a.span().lo);
            self.found.imports.push(Import {
                start: self.at(at),
                end: self.at(at),
                line: self.line(at),
                specifier: None,
                names: Vec::new(),
                all: false,
            });
        }
        call.visit_children_with(self);
    }
}

impl Parsed {
    /// `code` as the engine runs it: with the ticks, and each import (by its number) naming its file as `named` says.
    pub fn runnable(&self, code: &str, named: impl Fn(usize) -> String) -> String {
        let links = self.imports.iter().enumerate().map(|(n, i)| (i.start, i.end, named(n)));
        let ticks = self.ticks.iter().map(|(at, text)| (*at, *at, (*text).to_owned()));
        let mut edits: Vec<(usize, usize, String)> = links.chain(ticks).collect();
        edits.sort_by_key(|(at, ..)| *at);
        let mut out = String::with_capacity(code.len() + edits.iter().map(|e| e.2.len()).sum::<usize>());
        let mut done = 0;
        for (start, end, text) in edits {
            out.push_str(&code[done..start]);
            out.push_str(&text);
            done = end;
        }
        out.push_str(&code[done..]);
        out
    }
}
