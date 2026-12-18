# texforge — Agent Programming Guide

Machine-oriented context for writing and editing `texforge` source files. Read this before creating or modifying a `.tfg` program. It complements `SPEC.md` (language contract), `NODE_COVERAGE.md` (Substance Designer parity ledger), and `examples/` (working reference programs).

## 1. Ground Rules

- Source files use the **`.tfg`** extension. The bundled standard library `src/stdlib.tfg` is available globally in every module; never import it, but treat all stdlib functions as globally available.
- Programs are type-checked before execution. Prefer explicit parameter/return types on user functions; use `: any` only for polymorphic helpers or config access.
- The CLI is `cargo run -- [--check] [--out DIR] <source.tfg>`. `--check` only parses + type-checks. Output defaults to `./out`.
- When editing the language implementation, run `cargo fmt --check`, `cargo clippy --all-targets`, and `cargo test`; add focused tests under `tests/` when changing compiler/runtime code.
- Update `SPEC.md` / `NODE_COVERAGE.md` if you add user-visible syntax, builtins, or nodes.
- Do not commit generated output (`out/`, `examples/out/`).

## 2. Language Syntax & Semantics

TypeScript-like subset:

```ts
let x = 1;                 // mutable
const Y = 2;               // immutable
let name: string = "ok";
let nums: number[] = [1, 2, 3];
let pair: [number, string] = [1, "a"];
let obj = { radius: 0.3, softness?: number }; // '?' only in type positions

function foo(a: number, b: number = 1): number { return a + b; }
const bar = (u: number, v: number) => { return u * v; };

if (x > 0) { ... } else if (...) { ... } else { ... }
while (cond) { ... }
for (let i = 0; i < 4; i += 1) { ... }
for (let item of arr) { ... }      // iterates arrays or string chars
break; continue; return value;

type Point = { x: number, y: number };
interface Shape { area(): number; }
class Thing implements Shape { ... constructor(...) {...} area(): number {...} }
new Thing(...)
```

- Classes support `public`/`private`/`protected` members and constructors, `static` fields/methods/accessors, `readonly` fields, `abstract` classes and abstract methods/accessors, and `get`/`set` accessors. Single class inheritance (`extends`) and multiple interface implementation (`implements A, B`); interfaces may `extends` multiple interfaces. Interfaces are structural and type-only at runtime.
- Generics work on classes, interfaces, and type aliases, e.g. `class Box<T> { value: T; constructor(v: T) {...} get(): T {...} }`, `interface Container<T> { get(): T; }`, `type Pair<T> = [T, T]`; `Array<T>` is equivalent to `T[]`. `new Box<number>(1)` checks arguments; `new Box(1)` infers `T` from the constructor.
- `new` works on expressions, including imported namespaces (`new ns.Box<number>(1)`). `super(...)`, `super.method(...)`, and `super.member` resolve base-class constructors, methods, and properties/accessors.

- Optional fields: `{ radius?: number }`. Optional params: `a?: number` or a default `a: number = 1`. The standard-library config convention uses `= {}` defaults.
- `match` expressions select a value by literal pattern:
  ```ts
  let label = match value {
      0 => "zero",
      1 | 2 => "small",
      -1 => "negative one",
      _ => "other"
  };
  ```
  Patterns support numbers (including negatives), strings, booleans, `null`, `|` alternatives, and `_` wildcard. Arms are evaluated in order; arm bodies are expressions (call a function for multi-statement logic). A runtime error occurs if no arm matches.
- ES-style `import` / `export` modules:
  ```ts
  // lib/patterns.tfg
  export const size = 128;
  export function rings(): Gray { ... }
  export default function preset(): string { return "ok"; }

  // main.tfg
  import preset, { size, rings as makeRings } from "./lib/patterns.tfg";
  import * as patterns from "./lib/patterns.tfg";
  import "./lib/side_effect.tfg";
  ```
  Export declarations may be `const/let`, `function`, `class`, `interface`, `type`, `export { a, b as c }`, `export default expr/function/class`, named-from re-exports, `export * from`, and `export * as ns from`. Imports support default, named aliases, namespaces, combined forms, and side-effect-only. Imports/exports are top-level only; paths resolve relative to the importing file (`.tfg` appended if omitted, `index.tfg` for directories). Modules execute once in dependency order, cycles error, imported bindings are live and read-only, and namespaces are objects. CLI `cargo run -- <entry.tfg>` uses file-relative resolution.
- Objects support property shorthand and spread (`{ ...base, key: 1 }`). Strings and arrays support `.length` and common methods:
  - Array: `push`, `pop`, `map`, `filter`, `reduce`, `join`.
  - String: `toUpperCase`, `toLowerCase`, `trim`, `includes`, `split`.
- Type mapping: `number` = f64, `string`, `boolean`, `null`/`void`, `any`, tuples `[T1, T2]`, arrays `T[]`, objects, function types `(a: T) => R`, unions `T | null`.
- Domain types: `Gray`, `RGB`, `RGBA`, `Material`. `Pixel` is a **function** (`Pixel(fn): Gray`), not a type. Constant colors created with `pixel/rgb/rgba/hex` have runtime type `Pixel` (listed as `px` in signatures below).
- Truthiness: `null`, `false`, `0`, `""`, `NaN` are falsy. Use explicit comparisons rather than relying on truthiness.

## 3. Texture Model (Critical)

`Gray`, `RGB`, `RGBA`, `Material` are **immutable lazy procedural DAGs**. Nothing is rasterized until `output(...)`; all graph operations are pure and can be shared/reused (e.g. one `height` driving `normal`, `roughness`, `ao`).

- **Pointwise primitive**: `Pixel((u: number, v: number) => number): Gray` is evaluated per pixel center with `u,v ∈ [0,1]`. The lambda must be pure, deterministic, scalar math only, no neighbor sampling, no side effects. `shaderGray(fn)` is an alias. `tileablePixel(fn)` is an edge-fading fallback — prefer mathematically periodic formulas.
- **Constant values**: `pixel(r,g,b[,a])` → `Pixel`; `rgb(r,g,b)`/`rgba(r,g,b,a)` → `Pixel`; `hex("#rrggbb")` → `Pixel`; `gray(v)` / `uniformGray(v)` → `Gray`; `uniformRGB(...)` / `uniformRGBA(...)` → `RGB`/`RGBA` (accept either channels or a single Pixel).
- **Spatial filters** (`blur`, `warp`, `directionalBlur`, `slopeBlur`, `sharpen`, `directionalWarp`, `vectorWarp`, `transform2D`, `tile`) sample neighbors with edge wrapping, preserving tileability when the input tiles.
- **Global passes** (`floodFill`, `autoLevels`, histogram scans, `distanceField`, `normalFromHeight`, `aoFromHeight`) depend on whole-image data; they are not pointwise and their results depend on output resolution.
- **Tileability rules**:
  - Use integer UV frequencies/cycles and wrap cell indices (`mod(floor(u * cells), cells)`).
  - Noise/Voronoi/brick/pattern builtins take integer-scale-friendly parameters and use periodic lattices; keep `scale * ...` integer and wrap coordinates.
  - Avoid centered non-periodic shapes (`circle`, `radialGradient`, `rings`, `polygon`, `star`, `gradientLinear`, `gradientRadial`) for tiling materials unless intentionally non-tiling.
  - `warp`/`vectorWarp`/`blur` preserve tiling via wrapped sampling; `tileablePixel` softens borders and is a fallback.

## 4. Exporting

```ts
output(target: Material | RGBA | RGB | Gray | Pixel,
       options: { name: string, size?: [number, number] | number, outDir?: string }
       | name: string,
       size?: [number, number] | number): void
```

- Default size `[512, 512]`, default outDir `./out` (or CLI `--out`).
- Texture/constant target → `<outDir>/<name>.png` (names may include subfolders like `"formats/rgb"`).
- Material target → folder `<outDir>/<name>/` with one PNG per defined layer:
  `baseColor.png`, `normal.png`, `roughness.png`, `metallic.png`, `height.png`, `ambientOcclusion.png`, `emissive.png`, `opacity.png`. Only present layers are written.
- `output` is the only operation that evaluates a graph; reuse variables to avoid recomputation.

## 5. Builtin Reference

Optional parameters are shown with `?`; defaults in §5.1. All `Gray`-returning generators are lazy graphs.

### 5.1 Math, Constants, Utility

- Constants: `PI`, `TAU`.
- 1-arg (`number -> number`): `sin, cos, tan, asin, acos, atan, sqrt, floor, ceil, round, fract, exp, log`. `abs(x)` also accepts `Gray` and returns `Gray`.
- 2-arg: `min(a,b)`, `max(a,b)`, `pow(a,b)`, `mod(a,b)` (Euclidean, handles negatives), `atan2(y,x)`, `step(edge,x)` (1 if `x >= edge`).
- `smoothstep(edge0, edge1, x)` works on numbers **or** a `Gray` (returns `Gray`).
- `clamp(val, min=0, max=1)` works on numbers **or** `Gray`.
- `lerp(a, b, t)`: numbers, Pixels, or Gray/RGB textures (t as scalar mask).
- `print(value)` logs (captured by interpreter and printed by CLI).
- `range(start, end?, step=1): number[]` (`range(n)` = `0..n-1`).

### 5.2 Color Constructors & Converters

- `pixel(r,g,b,a=1): Pixel`, `rgb(r,g,b): Pixel`, `rgba(r,g,b,a): Pixel`, `hex(code): Pixel`.
- `gray(v): Gray`, `uniformGray(v): Gray`, `uniformRGB(rOrPixel,g?,b?): RGB`, `uniformRGBA(rOrPixel,g?,b?,a?): RGBA`.
- `combineRGB(r,g,b): RGB`, `combineRGBA(r,g,b,a): RGBA` (inputs `Gray`).
- `toRGB(input): RGB`, `toRGBA(input, alpha?: Gray): RGBA`, `toGray(input): Gray`.
- Methods: `.r/.g/.b/.a` on RGB/RGBA (return `Gray`); `Pixel.toGray(): number`; `Pixel.toRGB()/toRGBA()`; `Pixel.lerp(other,t)`. `Gray.toRGB()/toRGBA()`; `RGB.toGray()/toRGBA()`; `RGBA.toGray()/toRGB()`. `Gray.invert()/blur(r)/levels(...)/clamp(...)`; `RGB.invert()/blur(r)/levels(...)`; `RGBA.invert()/blur(r)`.
- `Material.with({...})` copies a material overriding layers; `.baseColor/.normal/.roughness/.metallic/.height/.ambientOcclusion|.ao/.emissive/.opacity`.

### 5.3 Generators

- `perlin(scale=8, octaves=4, persistence=0.5, lacunarity=2, seed=1): Gray`
- `fbm(scale=4, octaves=5, persistence=0.5, lacunarity=2, seed=42): Gray` (same underlying Perlin lattice)
- `voronoi(scale=6, jitter=1, mode="f1", seed=7): Gray`; modes include `"f1"`, `"edge"`, `"cell"` (see `texture.rs` `VoronoiMode`).
- `brick(cols=4, rows=8, mortarX=0.06, mortarY=0.08, bevel=0.05, offset=0.5, seed=13): Gray`
- `checker(cols=8, rows=cols): Gray`
- `gradientLinear(angleDeg=0): Gray`, `gradientRadial(cx=0.5, cy=0.5, radius=0.5): Gray`
- `whiteNoise(seed=1): Gray`
- `Pixel(fn)`, `shaderGray(fn)`, `tileablePixel(fn)`: `(u,v)=>number` → `Gray`.
- `shaderRGB(fn)`, `shaderRGBA(fn)`: `(u,v)=>Pixel` → `RGB`/`RGBA`.
- `tileSampler(pattern: Gray, columns, rows, seed=1, sizeRandom=0.35, rotationRandom=1, positionRandom=0.2, scale=1, valueMin=0, valueMax=1): Gray`

### 5.4 Adjustments

- `invert(input)` works on `Gray`/`RGB`/`RGBA`/`number`.
- `levels(input, inMin, inMax, gamma=1, outMin=0, outMax=1)` works on `Gray`/`RGB`.
- `histogramScan(input, position, contrast): Gray` (requires 3 args, global histogram remap).
- `histogramScanNonUniform(input, positionMap, contrastMap, position=0.5, contrast=0.5, positionInfluence=0.5, contrastInfluence=1): Gray` (map values 0.5 = neutral).
- `autoLevels(input): Gray` (global min/max stretch).
- `contrast(input, factor, pivot=0.5): Gray`; `quantize(input, levels): Gray`; `threshold(input, threshold, mode="greaterOrEqual"): Gray` modes: `greater/greaterOrEqual/lower/lowerOrEqual/>/>=/</<=`.
- `histogramRange(input, range, position=0.5)`, `histogramShift(input, shift)`, `histogramSelect(input, position, range=0.25, contrast=0.5)`.
- `colorToMask(input: RGB|RGBA, target: RGB|RGBA|Pixel, threshold=0.08, fade=0.04): Gray` — Euclidean RGB distance.
- `channelMixer(input, redWeights=[1,0,0], greenWeights=[0,1,0], blueWeights=[0,0,1], monochrome=false): RGB`.
- `quantizeColor(input, redSteps=8, greenSteps=8, blueSteps=8): RGB` (min 2 steps per channel).
- `hsl(input, hueShift=0, saturation=1, lightness=0): RGB|RGBA`.

### 5.5 Spatial Filters & Normals

- `blur(input, radius)` supports Gray/RGB/RGBA.
- `directionalBlur(input, angleDeg, distance)` supports Gray/RGB/RGBA.
- `warp(input, intensityMap: Gray, strength)` supports Gray/RGB/RGBA.
- `directionalWarp(input, intensityMap, angleDeg, strength)`.
- `vectorWarp(input, vectorMap: RGB, strength)`: R/G encode signed offsets centered at 0.5; B ignored; supports Gray/RGB/RGBA.
- `slopeBlur(input, slopeMap, samples=8, intensity=0.02, mode="blur")` supports Gray/RGB.
- `transform2D(input, scaleX=1, scaleY=scaleX, offsetX=0, offsetY=0, rotationDeg=0)` supports Gray/RGB/RGBA.
- `tile(input, repeatX, repeatY=repeatX)`.
- `normalFromHeight(height: Gray, strength=2): RGB`.
- `aoFromHeight(height, radius=8, intensity=1): Gray`.
- `curvature(height, intensity=1): Gray`; `edgeDetect(input, threshold=0.1): Gray`; `sharpen(input, amount=1)` (Gray/RGB).

### 5.6 Masks, Regions & Distance

- `floodFill(mask, threshold=0.5, wrap=true): Gray` labels 4-connected foreground regions; background 0, regions normalized labels.
- `floodFillToRandomGray(labels, seed=1, min=0, max=1): Gray`
- `floodFillToRandomColor(labels, seed=1): RGB`
- `floodFillToPosition(labels, axis="x"): Gray` (`"x"|"u"` or `"y"|"v"`)
- `floodFillToBBoxSize(labels): Gray`
- `floodFillToGradient(labels, angleDeg=0, angleVariation=0, seed=1): Gray`
- `distanceField(mask, threshold=0.5, wrap=true): Gray` signed chamfer distance; 0.5 = boundary, >0.5 inside, <0.5 outside.
- `bevelSmooth(mask, distance=0.05, direction="in", threshold=0.5, smoothness=0.5, wrap=true): Gray` (`"in"|"out"|"both"`; distance relative to shorter image side).

### 5.7 Compositing & Material

- `blend(base, top, opacityOrMask=1, mode="normal")`: Gray+Gray→Gray; if either is RGBA→RGBA; otherwise RGB. Modes: `normal`, `add`, `subtract`, `linearBurn`, `multiply`, `screen`, `overlay`, `difference`, `colorBurn`, `colorDodge`, `softLight`, `hardLight`, `linearLight`, `vividLight`, `pinLight`, `hardMix`, `exclusion`, `min`, `max`, `divide` (aliases like `soft_light`, `lighten`, `darken` accepted). Masks are Gray textures; scalars are uniform masks.
- `gradientMap(input: Gray, stops: [number, Pixel][]): RGBA` — stops are sorted/positioned color stops `[0..1, pixel(...)]`.
- `material({ baseColor?, normal?, roughness?, metallic?, height?, ambientOcclusion?|ao?, emissive?, opacity?, extra? }): Material`; alias `Material(...)`. Every layer is optional; `extra` holds `{ [name]: Gray|RGB|RGBA }` custom layers.
  - Types: `baseColor` RGB|RGBA|Pixel; `normal` RGB; `roughness/metallic/height/ambientOcclusion/ao/opacity` Gray; `emissive` RGB|RGBA|Pixel.

## 6. Standard Library (`src/stdlib.tfg`)

Convention: **texture/graph inputs first as positional args, all node controls in one final optional typed `config` object**. Never add positional duplicates of controls. Unknown config fields or incompatible values are rejected by the type checker. Internal helper `configValue(config, key, fallback)` implements defaults.

- Utility math: `remap(value, inMin, inMax, outMin, outMax): number`, `hash(value, seed=0): number`, `wrap(value, min, max): number`, `pingPong(value, length): number`, `randomRange(seed, min, max): number`.
- Shape/pattern generators (all `Gray`):
  - `grid({cellsU=8, cellsV=8, thickness=0.04, softness=0.01, offsetU=0, offsetV=0})`, `dots({columns=8, rows=8, radius=0.28, softness=0.025, stagger=0})` (rows are rounded to an even count when `stagger > 0` for seam continuity), `diamondGrid({tiles=6, width=0.05, softness=0.01})`, `brickPattern({columns=6, rows=4, mortar=0.035, mortarY=mortar, bevel=0.06, offset=0.5, seed=11})`, `radialBurst({rays=12, innerRadius=0.06, outerRadius=0.5, twist=0.35, softness=0.18})`, `chevron({columns=4, rows=8, width=0.12, softness=0.01})`, `scales({columns=8, rows=8, radius=0.5, softness=0.02, stagger=1})`, `crosses({tiles=6, width=0.08, arm=0.34, softness=0.01})`, `hexTiles({columns=6, rows=8, gap=0.04, bevel=0.025})`, `waveLines({cyclesU=4, cyclesV=8, amplitude=0.06, duty=0.45, softness=0.04})` (`scales` and `hexTiles` round rows to an even count for seam continuity).
  - `circle({radius=0.25, softness=0.01})`, `radialGradient({cx=0.5, cy=0.5, radius=0.5})`, `rings({frequency=12, softness=0.02})`, `polygon({sides=6, radius=0.35, softness=0.005})`, `star({points=5, outerRadius=0.4, innerRadius=0.2, softness=0.005})` — non-tileable centered.
  - `stripes({frequency=8, duty=0.5, angleDeg=0})`, `sineWave({frequency=8, angleDeg=0})`, `periodicStripes({cyclesU=8, cyclesV=0, duty=0.5})`, `checkerPattern({tiles=8})`.
- Shape generators (centered, non-tileable): `ellipse({radiusX=0.3, radiusY=0.2, softness=0.01})`, `rectangle({width=0.5, height=0.35, softness=0.005})`, `roundedRectangle({width=0.55, height=0.4, radius=0.08, softness=0.005})`, `arc({radius=0.32, thickness=0.08, startDeg=0, sweepDeg=180, softness=0.005})`, `line({angleDeg=35, length=0.6, width=0.05, softness=0.005})`.
- Adjustments/filters: `highpass(input, {radius=4})`; `posterize(input: RGB, {steps=6}): RGB`; `replaceColor(input: RGB, {from, to, threshold=0.08, fade=0.04}): RGB`; `gammaCorrect(input, {gamma=1})` (Gray/RGB); `saturation(input: RGB, {amount=1}): RGB`; `vignette(input, {strength=0.7, radius=0.55, softness=0.35})` (any texture, blends toward black); `glow(input: Gray, {radius=8, intensity=0.75}): Gray`; `emboss(height: Gray, {angleDeg=45, distance=2, strength=1}): Gray`.
- Color helpers: `brightness(input, {amount=0})` (positive screens toward white, negative blends toward black; any texture); `contrastColor(input: RGB, {amount=1.25, pivot=0.5}): RGB`; `hueShift(input: RGB, {degrees=30}): RGB`; `colorOverlay(input, color, {opacity=0.5, mode="normal"})` (any texture); `colorize(input: Gray, {shadows, midtones, highlights, midpoint=0.5, gamma=1}): RGBA` (three-stop gradient map); `colorTemperature(input: RGB, {temperature=0, strength=0.35}): RGB`; `softFocus(input, {radius=6, amount=0.4})` (screened blur, any texture); `solarize(input, {threshold=0.5, amount=1})`; `duotone(input: Gray, {dark, light, gamma=1}): RGBA`; `sepia(input: RGB, {amount=1}): RGB`; `monochrome(input: RGB, {amount=1}): RGB`.
- FX/blend helpers: `dissolve(base, top, {seed=23, amount=0.5})` (white-noise mask); `swirl(input, {strength=2.5, radius=0.45, centerX=0.5, centerY=0.5})` (vector-warp rotation); `ripple(input, {cyclesU=4, cyclesV=4, amplitude=0.04, seed=227})` (periodic vector distortion); `radialBlur(input, {samples=8, intensity=0.08, centerX=0.5, centerY=0.5})` (slope-blur radial approximation, Gray/RGB); `pinch(input, {strength=0.35, radius=0.45, centerX=0.5, centerY=0.5})` (vector-warp pinch/bulge); `rotate(input, {degrees=45, scale=1})` and `translate(input, {offsetX=0, offsetY=0})` (transform2D wrappers, any texture).
- More generators: `truchetTiles({tiles=6, width=0.08, seed=211, softness=0.01})` (tileable), `splatter({count=8, radius=0.22, softness=0.025, sizeRandom=0.55, positionRandom=0.7, seed=223})`, `marble({scale=5, veinsU=3, veinsV=2, distortion=0.18, seed=241})`, `warpedNoise({scale=5, warpScale=scale*2, strength=0.12, octaves=5, roughness=0.55, seed=271})`, `stretchedNoise({scale=6, repeatU=4, repeatV=1, octaves=5, roughness=0.55, seed=283})`.
- Material recipes returning `Material`: `brickMaterial({columns=6, rows=4, joint=0.035, bevel=0.08, offset=0.5, roughness=0.76, normalStrength=4, seed=11})`, `concreteMaterial({scale=7, detail=0.35, roughness=0.82, normalStrength=3, seed=37})`, `metalMaterial({scale=7, cyclesU=32, cyclesV=6, roughness=0.34, metallic=0.92, normalStrength=4, seed=23})`, `marbleMaterial({scale=5, veinsU=3, veinsV=2, distortion=0.18, roughness=0.28, normalStrength=1.6, seed=241})`, `woodMaterial({boardsX=4, boardsY=12, fibers=6, roughness=0.68, normalStrength=2, seed=19})`, `fabricMaterial({columns=12, rows=12, threadWidth=0.42, softness=0.06, colorA, colorB, roughness=0.86, normalStrength=2.4, seed=67})`, `goldMaterial({scale=6, roughness=0.28, metallic=0.95, normalStrength=2, seed=311})`, `stoneMaterial({scale=11, gap=0.06, bevel=0.035, roughness=0.8, normalStrength=3.2, seed=17})`, `leatherMaterial({scale=6, roughness=0.62, normalStrength=2.4, colorA, colorB, seed=401})`, `ceramicMaterial({scale=7, roughness=0.2, normalStrength=1.2, colorA, colorB, seed=433})`, `asphaltMaterial({scale=9, roughness=0.9, normalStrength=3.6, seed=457})`, `terrazzoMaterial({scale=8, density=0.5, roughness=0.28, normalStrength=1.5, seed=479})`, `copperMaterial({scale=7, patina=0.35, roughness=0.3, metallic=0.92, normalStrength=2, seed=503})`.
- Noise/pattern compounds: `clouds({scale, octaves, persistence, seed})`, `ridgedNoise({scale=6, octaves=5, roughness=0.55, seed=181})`, `turbulence({scale=6, octaves=5, roughness=0.55, seed=193})`, `fractalSum({scale, minLevel, maxLevel, roughness, contrastAmount, opacity, seed})`, `gaussianSpots({scale, spotSize, seed})`, `grunge({scale, seed})`, `bwSpots({scale, coverage, seed})`, `dirtNoise({scale, roughness, seed})`, `cellsPattern({scale, cellSize, disorder, seed})`, `grungeSpots({scale, coverage, seed})`, `grungeScratches({scale, amount, seed, longCount, fineCount, longWidth, fineWidth, longOrientationRandom, fineOrientationRandom, longDensity, fineDensity, fractalWeight, grungeWeight})`, `cracks({scale, width, seed})`.
- Pattern/material compounds: `weave({columns, rows, threadWidth, softness})`, `woodGrain({boardsX, boardsY, fibers, seed})` (board layout), `woodGrainContinuous({...}): Gray`, `woodMaterialContinuous({...}): Material`, `fibers({count, softness, seed})`, `scratches({count, width, seed, orientationRandom, density})`, `directionalScratches({count, width, directionU, directionV, seed})` (integer direction vector for tiling), `tileRandom(pattern: Gray, {columns, rows, seed, disorder})`, `masonry({columns, rows, joint, bevel, offset, seed})`, `stoneTiles({scale, gap, bevel, seed})`, `concrete({scale, detail, seed})`, `waterRipples({cyclesU, cyclesV, distortion, seed})`, `rustMask({scale, coverage, seed})`, `rustColor({scale, seed}): RGBA`, `rustMaterial({scale, seed}): Material`.
- For exact defaults, read the `configValue(config, "...", default)` lines in `src/stdlib.tfg`. For runnable usage see `examples/compound_nodes.tfg`, `examples/designer_fx.tfg`, `examples/stdlib_utilities.tfg`, `examples/stdlib_patterns_filters.tfg`, `examples/wood_grain_continuous.tfg`, and `examples/modules_imports.tfg` (modules).

## 7. Authoring Recipes

### PBR Material (typical)

```ml
let height = clamp(mask * 0.8 + grain * 0.2, 0, 1);
let baseColor = gradientMap(height, [
    [0, rgb(0.16, 0.055, 0.025)],
    [1, rgb(0.68, 0.29, 0.12)]
]);
let normal = normalFromHeight(height, 4);
let roughness = clamp(0.76 + (grain - 0.5) * 0.24, 0, 1);
let mat = material({
    baseColor: baseColor,
    height: height,
    normal: normal,
    roughness: roughness,
    metallic: gray(0),
    ambientOcclusion: aoFromHeight(height, 5, 1.3)
});
output(mat, { name: "my_material", size: 256 });
```

### Tileable Pixel Pattern

```ml
let cells = 8;
let pattern = Pixel((u: number, v: number) => {
    let cellX = mod(floor(u * cells), cells);
    let cellY = mod(floor(v * cells), cells);
    let localX = fract(u * cells);
    let localY = fract(v * cells);
    let rnd = fract(sin(cellX * 127.1 + cellY * 311.7 + 42) * 43758.5453);
    let r = sqrt(pow(localX - 0.5, 2) + pow(localY - 0.5, 2));
    return (1 - smoothstep(0.15 + rnd * 0.15, 0.22 + rnd * 0.15, r)) * step(0.3, rnd);
});
output(pattern, { name: "tileable_spots", size: 256 });
```

### Region Flood Fill

```ml
let cells = tileSampler(circle({ radius: 0.30, softness: 0.015 }), 8, 8, 37, 0.12, 0, 0.12, 1);
let labels = floodFill(cells, 0.5, true);
let ids = floodFillToRandomColor(labels, 17);
let heights = bevelSmooth(cells, 0.06, "in", 0.5, 0.65, true);
```

## 8. Rules, Pitfalls & Performance

1. **Config objects are closed/typed.** Passing an unknown field or wrong type fails type checking. When adding a stdlib function, declare the exact config shape with optional fields and default `= {}`.
2. **`gradientMap` type-checks as `RGBA`**, even though its output is opaque; `blend`/`material` accept it. Convert with `.toRGB()` when a strictly `RGB` value is needed (e.g. `colorToMask` accepts RGB|RGBA, so usually unnecessary).
3. **`smoothstep`/`clamp`/`lerp`/`invert` overload numbers and textures**; avoid passing numbers where a `Gray` is required by graph ops — wrap with `gray(v)`.
4. **`Pixel` is pointwise.** Never try to sample neighbors inside a Pixel lambda; use `blur`/`warp`/`slopeBlur`/`tileSampler`/`floodFill` outside it. Capture only scalar constants in closures (the lambda is evaluated later during export in a detached interpreter).
5. **Integer frequencies everywhere for tiling**: `floor(scale)`, integer `cyclesU/cyclesV`, integer direction vectors, `mod(...)` wrapping. Non-integer `scale` values break periodicity at seams.
6. **`floodFill` needs separated foreground regions** with clear background gaps; otherwise regions merge. Keep masks binary-ish and use `wrap=true` for tileable patterns; derived maps must use the same labels texture.
7. **Global-image ops are resolution-dependent**: `autoLevels`, `histogramScan*`, `distanceField`, `bevelSmooth`, `normalFromHeight`, `aoFromHeight`, `floodFill*` compute over the current output resolution. Pointwise graphs are resolution-independent.
8. **`blend` result type follows inputs**: Gray+Gray→Gray, any RGBA→RGBA, else RGB. Use `gray(mask)` or numeric opacity; don't pass RGB as mask.
9. **Materials are immutable**: build once from shared channel variables; use `.with({ ... })` for variants. Layers omitted are simply not exported.
10. **Performance**: output size scales cost linearly per pixel (spatial filters multiply by radius/samples). Prefer 256 for pattern checks and 512 for final material exports; share subgraphs via variables so `output` rasterization reuses the same DAG.
11. **String/array iteration** works in `for...of`; plain `for (let i = 0; ...)` is also supported. There is no `switch`, `try/catch`, or `async` in the language surface; use `if/else`, `match` expressions, modules (`import`/`export`), and plain functions.
12. **Output paths**: `name` may include subdirectories (`"formats/foo"`); parent directories are created. Material output creates a folder named after `name`. Prefer unique names per `output`.
13. **When adding builtins**: keep signatures in sync between `typecheck.rs` (`register_builtins`) and `interp.rs` (`register_builtins`), document in `SPEC.md`/`NODE_COVERAGE.md`, and add examples. Node semantics belong in `texture.rs` (lazy graph node + eval), with global passes implemented as rasterized buffers in `EvalContext`.

## 9. Pre-Flight Checklist for Agents

- [ ] File uses `.tfg`; runnable via `cargo run -- --check <file.tfg>` and `cargo run -- <file.tfg> --out out`.
- [ ] All config objects use only documented fields and correct types.
- [ ] Material exports define at least one layer; base color/height/normal/roughness/AO share compatible coordinate fields.
- [ ] Tileable material uses integer frequencies, wrapped cell math, no centered non-periodic shapes.
- [ ] Pixel lambdas are pure scalar functions of `u,v`; spatial effects are external filters.
- [ ] Outputs named meaningfully; reasonable resolution (256 for checks, 512 final).
- [ ] For implementation changes: `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, and at least one example run produce PNGs without errors.
