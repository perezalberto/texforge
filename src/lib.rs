//! Parser, type checker, and interpreter for the texforge procedural texture language.

pub mod ast;
pub mod interp;
pub mod lexer;
pub mod module;
pub mod parser;
pub mod png;
pub mod span;
pub mod texture;
pub mod typecheck;
pub mod value;

use std::path::Path;
use std::rc::Rc;

use ast::Program;
use interp::Interpreter;
use lexer::Lexer;
use module::{LoadedProgram, load_file, load_source};
use parser::Parser;
use span::TexforgeError;
use typecheck::TypeChecker;

/// Converts source text into a syntax tree.
pub fn parse(source: &str) -> Result<Program, TexforgeError> {
    let tokens = Lexer::new(source).tokenize()?;
    Parser::new(tokens).parse_program()
}

fn stdlib_program() -> Result<Program, TexforgeError> {
    parse(include_str!("stdlib.tfg"))
}

/// Parses, resolves imports, and statically checks source text. Relative
/// imports resolve from the current working directory; use [`check_file`] to
/// resolve them relative to an entry file.
pub fn check(source: &str) -> Result<Program, TexforgeError> {
    let loaded = load_source(source, None)?;
    check_loaded(&loaded)
}

/// Parses and statically checks a `.tfg` file and all imported modules.
pub fn check_file(path: impl AsRef<Path>) -> Result<Program, TexforgeError> {
    let loaded = load_file(path.as_ref())?;
    check_loaded(&loaded)
}

fn check_loaded(loaded: &LoadedProgram) -> Result<Program, TexforgeError> {
    let stdlib = stdlib_program()?;
    let mut checker = TypeChecker::new();
    checker.check_program(&stdlib)?;
    checker.check_loaded_program(loaded)?;
    let entry = &loaded.modules[loaded.entry];
    let mut stmts = stdlib.stmts.clone();
    stmts.extend(entry.stmts.clone());
    Ok(Program {
        stmts,
        loaded: Some(Rc::new(loaded.clone())),
    })
}

/// Executes source text and returns the interpreter, including logs and exported paths.
/// Relative imports resolve from the current working directory; use [`run_file`]
/// for file-relative imports.
pub fn run(source: &str, output_dir: impl AsRef<Path>) -> Result<Interpreter, TexforgeError> {
    let program = check(source)?;
    let mut interpreter = Interpreter::new(output_dir.as_ref().to_path_buf());
    interpreter.run_program(&program)?;
    Ok(interpreter)
}

/// Type-checks and executes a `.tfg` file with file-relative module imports.
pub fn run_file(
    path: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
) -> Result<Interpreter, TexforgeError> {
    let program = check_file(path)?;
    let mut interpreter = Interpreter::new(output_dir.as_ref().to_path_buf());
    interpreter.run_program(&program)?;
    Ok(interpreter)
}
