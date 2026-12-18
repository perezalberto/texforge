# texforge

Code-first procedural material and texture synthesis language, implemented in Rust.

`texforge` describes textures as small programs: pixels, shaders, noise, patterns, color operations, and PBR material graphs compose through a TypeScript-inspired syntax. Programs type-check before they run and export PNG maps for use in a renderer or material pipeline.

## Quick start

```sh
cargo run -- examples/brick_wall.tfg --out out
```

This writes the material channels (`baseColor`, `height`, `normal`, `roughness`, `metallic`, `ambientOcclusion`) to `out/`.

Type-check without rendering:

```sh
cargo run -- --check examples/stdlib_patterns_filters.tfg
```

## Examples

- `examples/` contains runnable material studies, from brick and metal to grass and gravel.
- `examples/stdlib_patterns_filters.tfg` shows the pattern, grading, distortion, and PBR helpers in the bundled standard library.
- `examples/classes_and_interfaces.tfg`, `examples/match_expressions.tfg`, and `examples/modules_imports.tfg` cover the language features.

See `examples/README.md` for the full catalog.

## Documentation

- `SPEC.md` — language and standard-library contract.
- `TEXFORGE_AI_GUIDE.md` — agent-facing API and defaults reference.
- `NODE_COVERAGE.md` — Substance Designer parity ledger.

## Development

```sh
cargo check
cargo test
cargo fmt --check
cargo clippy --all-targets
```
