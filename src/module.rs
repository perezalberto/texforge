use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::*;
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::span::{Span, TexforgeError};

/// A parsed module graph. The entry module is identified by `entry`; `order`
/// lists modules in dependency-first order so imports are initialized before
/// importers.
#[derive(Debug, Clone)]
pub struct LoadedProgram {
    pub entry: usize,
    pub modules: Vec<LoadedModule>,
    pub order: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct LoadedModule {
    pub id: usize,
    pub path: Option<PathBuf>,
    /// Top-level statements with import/export wrappers stripped.
    pub stmts: Vec<Stmt>,
    pub imports: Vec<ResolvedImport>,
    pub exports: Vec<ResolvedExport>,
    pub reexport_all: Vec<usize>,
    pub default_expr: Option<Expr>,
}

#[derive(Debug, Clone)]
pub struct ResolvedImport {
    pub module: usize,
    pub default: Option<String>,
    pub namespace: Option<String>,
    pub named: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct ResolvedExport {
    pub exported: String,
    pub source: ExportSource,
}

#[derive(Debug, Clone)]
pub enum ExportSource {
    Local(String),
    Reexport { module: usize, imported: String },
    Namespace { module: usize },
    DefaultExpr,
}

struct Loader {
    modules: Vec<LoadedModule>,
    cache: HashMap<PathBuf, usize>,
    stack: Vec<PathBuf>,
    order: Vec<usize>,
}

/// Loads a source string. Relative imports resolve against `base_dir`, or the
/// current working directory when `base_dir` is omitted.
pub fn load_source(source: &str, base_dir: Option<&Path>) -> Result<LoadedProgram, TexforgeError> {
    let base = match base_dir {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };
    let mut loader = Loader {
        modules: Vec::new(),
        cache: HashMap::new(),
        stack: Vec::new(),
        order: Vec::new(),
    };
    let entry = loader.load_inline(source, base)?;
    Ok(LoadedProgram {
        entry,
        modules: loader.modules,
        order: loader.order,
    })
}

/// Loads a `.tfg` file and all of its imports.
pub fn load_file(path: &Path) -> Result<LoadedProgram, TexforgeError> {
    let canonical = fs::canonicalize(path).map_err(|err| {
        TexforgeError::new(
            "IOError",
            format!("Could not read '{}': {}", path.display(), err),
            None,
        )
    })?;
    let source = fs::read_to_string(&canonical).map_err(|err| {
        TexforgeError::new(
            "IOError",
            format!("Could not read '{}': {}", canonical.display(), err),
            None,
        )
    })?;
    let base = canonical
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut loader = Loader {
        modules: Vec::new(),
        cache: HashMap::new(),
        stack: Vec::new(),
        order: Vec::new(),
    };
    let id = loader.load_file_module(canonical, source, base)?;
    Ok(LoadedProgram {
        entry: id,
        modules: loader.modules,
        order: loader.order,
    })
}

impl Loader {
    fn load_inline(&mut self, source: &str, base: PathBuf) -> Result<usize, TexforgeError> {
        let program = parse_source(source)?;
        let id = self.modules.len();
        self.modules.push(empty_module(id, None));
        let mut normalized = self.normalize_module(source, &program, &base)?;
        normalized.id = id;
        self.modules[id] = normalized;
        self.order.push(id);
        Ok(id)
    }

    fn load_file_module(
        &mut self,
        canonical: PathBuf,
        source: String,
        base: PathBuf,
    ) -> Result<usize, TexforgeError> {
        if let Some(existing) = self.cache.get(&canonical) {
            return Ok(*existing);
        }
        if self.stack.contains(&canonical) {
            let chain = self
                .stack
                .iter()
                .chain(std::iter::once(&canonical))
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(TexforgeError::new(
                "ModuleError",
                format!("Circular import detected: {}", chain),
                None,
            ));
        }
        let program = parse_source(&source)
            .map_err(|err| TexforgeError::with_module_path(err, &canonical))?;
        let id = self.modules.len();
        self.modules.push(empty_module(id, Some(canonical.clone())));
        self.cache.insert(canonical.clone(), id);
        self.stack.push(canonical.clone());
        let normalized = self
            .normalize_module(&source, &program, &base)
            .map_err(|err| TexforgeError::with_module_path(err, &canonical));
        self.stack.pop();
        let mut normalized = normalized?;
        normalized.id = id;
        normalized.path = Some(canonical);
        self.modules[id] = normalized;
        self.order.push(id);
        Ok(id)
    }

    fn normalize_module(
        &mut self,
        source: &str,
        program: &Program,
        base: &Path,
    ) -> Result<LoadedModule, TexforgeError> {
        let mut stmts = Vec::new();
        let mut imports = Vec::new();
        let mut exports = Vec::new();
        let mut reexport_all = Vec::new();
        let mut default_expr: Option<Expr> = None;

        for stmt in &program.stmts {
            match &stmt.kind {
                StmtKind::Import {
                    default,
                    namespace,
                    named,
                    source: spec,
                } => {
                    let module = self.resolve_import(spec, base, stmt.span)?;
                    imports.push(ResolvedImport {
                        module,
                        default: default.clone(),
                        namespace: namespace.clone(),
                        named: named.clone(),
                    });
                }
                StmtKind::Export(inner) => {
                    let name = exported_decl_name(inner, stmt.span)?;
                    stmts.push((**inner).clone());
                    exports.push(ResolvedExport {
                        exported: name.clone(),
                        source: ExportSource::Local(name),
                    });
                }
                StmtKind::ExportDefaultDecl(inner) => {
                    let name = exported_decl_name(inner, stmt.span)?;
                    stmts.push((**inner).clone());
                    exports.push(ResolvedExport {
                        exported: "default".to_string(),
                        source: ExportSource::Local(name),
                    });
                }
                StmtKind::ExportDefault(expr) => {
                    if default_expr.is_some()
                        || exports
                            .iter()
                            .any(|e: &ResolvedExport| e.exported == "default")
                    {
                        return Err(TexforgeError::parse("Duplicate default export", stmt.span));
                    }
                    default_expr = Some(expr.clone());
                    exports.push(ResolvedExport {
                        exported: "default".to_string(),
                        source: ExportSource::DefaultExpr,
                    });
                }
                StmtKind::ExportNamed(items) => {
                    for (local, exported) in items {
                        exports.push(ResolvedExport {
                            exported: exported.clone(),
                            source: ExportSource::Local(local.clone()),
                        });
                    }
                }
                StmtKind::ExportNamedFrom {
                    items,
                    source: spec,
                } => {
                    let module = self.resolve_import(spec, base, stmt.span)?;
                    for (imported, exported) in items {
                        exports.push(ResolvedExport {
                            exported: exported.clone(),
                            source: ExportSource::Reexport {
                                module,
                                imported: imported.clone(),
                            },
                        });
                    }
                }
                StmtKind::ExportAll {
                    alias,
                    source: spec,
                } => {
                    let module = self.resolve_import(spec, base, stmt.span)?;
                    if let Some(alias) = alias {
                        exports.push(ResolvedExport {
                            exported: alias.clone(),
                            source: ExportSource::Namespace { module },
                        });
                    } else {
                        reexport_all.push(module);
                    }
                }
                _ => stmts.push(stmt.clone()),
            }
        }

        // Keep source text alive only for diagnostics in callers; this field is
        // not retained by the normalized module.
        let _ = source;

        Ok(LoadedModule {
            id: 0,
            path: None,
            stmts,
            imports,
            exports,
            reexport_all,
            default_expr,
        })
    }

    fn resolve_import(
        &mut self,
        spec: &str,
        base: &Path,
        span: Span,
    ) -> Result<usize, TexforgeError> {
        let raw = Path::new(spec);
        let mut candidate = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            base.join(raw)
        };
        if !candidate.exists() && candidate.extension().is_none() {
            let with_ext = candidate.with_extension("tfg");
            if with_ext.exists() {
                candidate = with_ext;
            }
        }
        if candidate.is_dir() {
            let index = candidate.join("index.tfg");
            if index.exists() {
                candidate = index;
            }
        }
        let canonical = fs::canonicalize(&candidate).map_err(|_| {
            TexforgeError::new(
                "ModuleError",
                format!(
                    "Cannot find module '{}' (resolved to '{}')",
                    spec,
                    candidate.display()
                ),
                Some(span),
            )
        })?;
        if self.stack.contains(&canonical) {
            let chain = self
                .stack
                .iter()
                .chain(std::iter::once(&canonical))
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(" -> ");
            return Err(TexforgeError::new(
                "ModuleError",
                format!("Circular import detected: {}", chain),
                Some(span),
            ));
        }
        if let Some(id) = self.cache.get(&canonical) {
            return Ok(*id);
        }
        let source = fs::read_to_string(&canonical).map_err(|err| {
            TexforgeError::new(
                "IOError",
                format!("Could not read '{}': {}", canonical.display(), err),
                Some(span),
            )
        })?;
        let base_dir = canonical
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let id = self.load_file_module(canonical, source, base_dir)?;
        Ok(id)
    }
}

fn empty_module(id: usize, path: Option<PathBuf>) -> LoadedModule {
    LoadedModule {
        id,
        path,
        stmts: Vec::new(),
        imports: Vec::new(),
        exports: Vec::new(),
        reexport_all: Vec::new(),
        default_expr: None,
    }
}

fn parse_source(source: &str) -> Result<Program, TexforgeError> {
    let tokens = Lexer::new(source).tokenize()?;
    Parser::new(tokens).parse_program()
}

fn exported_decl_name(stmt: &Stmt, span: Span) -> Result<String, TexforgeError> {
    match &stmt.kind {
        StmtKind::VarDecl { name, .. }
        | StmtKind::FnDecl { name, .. }
        | StmtKind::ClassDecl { name, .. }
        | StmtKind::InterfaceDecl { name, .. }
        | StmtKind::TypeAlias { name, .. } => Ok(name.clone()),
        _ => Err(TexforgeError::parse(
            "Only declarations can be exported directly",
            span,
        )),
    }
}
