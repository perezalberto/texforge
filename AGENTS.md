# Repository Guidelines

## Project Structure & Module Organization

`texforge` is a Rust implementation of a TypeScript-inspired language for procedural texture and material generation. The project is currently a small crate: `Cargo.toml` defines the package, `SPEC.md` describes language behavior, and `src/` contains the implementation. Core modules include `lexer.rs`, `parser.rs`, `ast.rs`, and `typecheck.rs`; runtime values and evaluation live in `value.rs` and `interp.rs`; texture and PNG support are in `texture.rs` and `png.rs`. The bundled language-level patterns are in `src/stdlib.tfg`; Substance Designer parity is tracked in `NODE_COVERAGE.md`. There are no separate test or asset directories yet.

## Build, Test, and Development Commands

- `cargo check` checks compilation quickly without producing a release build.
- `cargo build` builds the crate.
- `cargo run -- program.tfg` type-checks and runs a source file, writing textures to `out/` by default.
- `cargo run -- --check program.tfg` parses and type-checks without running it.
- `cargo run -- --out DIR program.tfg` selects a different default export directory.
- `cargo test` runs the crate's unit and integration tests.
- `cargo fmt --check` checks Rust formatting; run `cargo fmt` to apply it.
- `cargo clippy --all-targets` runs Rust's lints across targets.

Run these from the repository root. Add tests alongside implementation as unit tests or under a future `tests/` directory.

## Coding Style & Naming Conventions

Use Rust 2024 conventions and let `rustfmt` set formatting (4-space indentation). Name modules and functions with `snake_case`, types and enums with `UpperCamelCase`, and constants with `SCREAMING_SNAKE_CASE`. Keep parser, type-checker, interpreter, and texture responsibilities in their corresponding modules. Document public APIs and explain non-obvious language semantics near the relevant code. Update `SPEC.md` when changing user-visible syntax or behavior.

## Testing Guidelines

No test framework beyond Cargo's built-in test harness is configured. Prefer focused unit tests in the module being changed, using descriptive names such as `parses_optional_object_field`. Add integration tests under `tests/` for behavior that spans the language pipeline. Run `cargo test` and `cargo fmt --check` before submitting changes; there is no stated coverage threshold.

## Commit & Pull Request Guidelines

Git history is unavailable in this checkout, so no established commit format can be inferred. Use concise, imperative commit subjects (for example, `Add tuple type checking`). Pull requests should explain the behavior change, summarize implementation choices, link related issues when applicable, and include representative input/output or screenshots for visible texture-generation changes. Mention the validation commands run.

## Security & Configuration

Avoid committing generated texture output, local build artifacts (`target/`), or machine-specific configuration. Keep output paths and file handling aligned with the behavior documented in `SPEC.md`.
