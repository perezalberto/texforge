# texforge — Procedural Material & Texture Language Specification

`texforge` is a statically-and-gradually-typed, TypeScript-inspired programming language for procedural material and texture synthesis, designed as a code-first replacement for node-based tools like Substance Designer.

## 1. Core Philosophy
- **Functions instead of nodes**: Generators, filters, and custom material graphs are regular functions and methods.
- **Variables, parameters, and types instead of graph wires**: Data flows through lexical variables, function arguments, return values, objects, tuples, arrays, classes, and interfaces.
- **Resolution-independent lazy texture graphs**: `Gray`, `RGB`, and `RGBA` values represent immutable procedural DAGs that are compiled/rasterized on demand when exported via `output()`, supporting both analytical per-pixel operations (including custom lambda shaders) and spatial neighborhood filters (`blur`, `normalFromHeight`, `warp`, `slopeBlur`, `aoFromHeight`, etc.).

## 2. Types
### Primitive & Compound Types
- `number` — 64-bit floating-point scalar
- `string` — UTF-8 text
- `boolean` — `true` / `false`
- `null` / `void` — absence of value / no return value
- Tuples: `[T1, T2, ...]` (e.g. `[number, number]`, `[number, Pixel]`)
- Arrays: `T[]` (e.g. `number[]`, `Gray[]`)
- Objects: `{ key: Type, optionalKey?: Type }`
- Functions & Lambdas: `(a: T1, b: T2) => R`
- Unions / Optional: `T | null`

### OOP: Interfaces & Classes
- Interfaces are structural and type-only at runtime: `interface Name<T> [extends Parent, ...] { field: Type; optional?: Type; method(arg: Type): ReturnType; }`. Interfaces support multiple `extends` and generic type parameters.
- Classes: `[abstract] class Name<T> [extends Base] [implements I1, I2] { ... }`. Single class inheritance, multiple interface implementation.
- Class members support `public` (default), `private`, and `protected` visibility, `static` fields/methods/accessors, `readonly` fields (assignable only in the declaring constructor), `abstract` classes and abstract methods/accessors, and `get`/`set` accessors. Constructor parameters/visibility follow the same rules; abstract classes and classes with unimplemented abstract members cannot be instantiated.
- Generic classes/interfaces/type aliases (`class Box<T> { ... }`, `type Pair<T> = [T, T]`) check type arguments; `new Box<number>(1)` may also infer type arguments from constructor arguments. `Array<T>` is accepted as an alias for `T[]`.
- `new` accepts a class expression, including namespace member access such as `new ns.Box<number>(1)`. `super(...)`, `super.method(...)`, and `super.member` access base members.

### Domain Types
- `Gray`: Resolution-independent 1-channel procedural texture (`0.0..1.0`).
- `RGB`: Resolution-independent 3-channel procedural texture.
- `RGBA`: Resolution-independent 4-channel procedural texture.
- `Material`: PBR material container where **all layers are optional**:
- `baseColor?: RGB | RGBA` (or a constant color created with `pixel(...)`)
  - `normal?: RGB`
  - `roughness?: Gray`
  - `metallic?: Gray`
  - `height?: Gray`
  - `ambientOcclusion?: Gray` (alias `ao?: Gray`)
  - `emissive?: RGB`
  - `opacity?: Gray`
  - Plus optional `extra?: { [name: string]: Gray | RGB | RGBA }`

## 3. Exporting with `output()`
```ts
output(target: Material | RGBA | RGB | Gray, options: {
  name: string,
  size?: [number, number] | number, // defaults to [512, 512]
  outDir?: string                    // defaults to "./out"
}): void
```
Also accepts positional shorthand: `output(target, name, size?)`.
- For textures and constant colors: writes `<outDir>/<name>.png`.
- For `Material`: creates folder `<outDir>/<name>/` and writes `<layerName>.png` for every defined layer.

## 4. Primitive Pixel Function

`Pixel` is a primitive function, not a language type. It takes a mathematical function of normalized texture coordinates and lazily produces a `Gray` texture:

```ts
Pixel((u: number, v: number) => clamp(1 - sqrt((u - 0.5) * (u - 0.5) + (v - 0.5) * (v - 0.5)) * 2))
```

The function is evaluated at each output pixel's center, where `u` and `v` range from 0 to 1. It returns one scalar grayscale value. Like Substance Designer's Pixel Processor, this primitive is pointwise: it cannot read neighboring pixels. Spatial effects such as blur and slope blur must be separate texture operations. `shaderGray(fn)` remains an alias. Lowercase `pixel(r, g, b[, a])` constructs a constant color value and is distinct from the `Pixel` texture primitive.

For truly periodic procedural textures, make the function repeat mathematically: use integer UV frequencies, wrap cell indices, and use periodic noise/pattern generators. Image filters sample outside the image with wrapping so neighborhood filters preserve tileability when their input tiles. `periodicStripes({ cyclesU, cyclesV, duty })` is a helper for stripe patterns with integer cycles on both axes.

`tileablePixel(fn)` is an edge-fading convenience for arbitrary functions. It blends shifted copies at the borders, which can soften or alter details there; use it as a fallback rather than as the default way to author a procedural material. For an existing non-tileable bitmap or complete material, use a dedicated patch/blending operation similar to Substance's Make It Tile tools.

The bundled standard library builds `circle`, `radialGradient`, `stripes`, `rings`, and `checkerPattern` from `Pixel` and scalar math. Centered shapes and gradients are intentionally not tileable by default. `stripes` and `sineWave` use the edge-fading helper; use `periodicStripes` or an integer-frequency `Pixel` function when exact periodic construction is needed. These functions return lazy `Gray` graphs and are available without imports.

Current grayscale adjustment operations include `levels`, `histogramScan`, `histogramScanNonUniform`, `histogramRange`, `histogramShift`, `histogramSelect`, `autoLevels`, `contrast`, `quantize`, and `threshold`.

`histogramScanNonUniform(input, positionMap, contrastMap, position = 0.5, contrast = 0.5, positionInfluence = 0.5, contrastInfluence = 1)` applies scan position and contrast maps per pixel. Map values are centered around 0.5; that value leaves the corresponding base control unchanged. The scan remaps the input around the locally adjusted position and contrast.

`colorToMask(input, target, threshold = 0.08, fade = 0.04)` returns a grayscale mask based on RGB distance from the target color. `target` may be a constant `pixel(r,g,b)` or an RGB/RGBA texture. Fade softens the mask beyond the threshold. The current implementation uses Euclidean RGB distance, which is a practical approximation and does not expose Designer's color-space choices.

`channelMixer(input, redWeights = [1,0,0], greenWeights = [0,1,0], blueWeights = [0,0,1], monochrome = false)` forms each output channel as a weighted sum of input R, G, and B. Each weight argument is a three-number array. With `monochrome = true`, the red row is applied to all output channels to produce grayscale RGB. See `NODE_COVERAGE.md` for compatibility notes and work remaining against Substance Designer's larger catalog.

`quantizeColor(input, redSteps = 8, greenSteps = 8, blueSteps = 8)` rounds each RGB channel to the requested number of evenly spaced values (minimum 2), producing a posterized RGB texture. The standard-library `posterize(input, { steps })` applies one step count to all three channels. This corresponds to Substance Designer's simple channel quantization; it does not extract a palette or ID map.

The standard-library helper `replaceColor(input, { from, to, threshold, fade })` builds a color replacement from `colorToMask` and masked `blend`. It accepts constant `pixel(...)` colors and returns RGB. Like the mask primitive, its selection uses Euclidean RGB distance rather than Designer's full color-space and range options.

The standard library also provides extended Substance-inspired helpers with typed config objects: shapes `ellipse`, `rectangle`, `roundedRectangle`, `arc`, and `line`; noise variants `ridgedNoise` and `turbulence`; blending `dissolve(base, top, { seed, amount })` using white-noise masking; distortion `swirl` (vector-warped rotation); and color/filter effects `glow`, `emboss`, `gammaCorrect`, `saturation`, and `vignette`. `blend()` supports the additional modes `softLight`, `hardLight`, `linearLight`, `vividLight`, `pinLight`, `hardMix`, and `exclusion`. `abs(x)` also accepts a `Gray` texture, returning a lazy `Gray` graph. Additional extended stdlib helpers include `truchetTiles`, `splatter`, `marble`, `ripple` (periodic vector distortion), `radialBlur` (slope-blur radial approximation), and ready-to-export PBR material recipes `brickMaterial`, `concreteMaterial`, `metalMaterial`, and `marbleMaterial`. See `examples/designer_fx.tfg`.

## 4.1 Match Expressions

`match` is a value-producing expression with literal patterns. Arms are checked in order; the first matching arm supplies the result. Multiple patterns can share an arm with `|`, and `_` is the wildcard. Supported pattern literals are numbers (including negative numbers), strings, booleans, and `null`. Arm bodies are expressions. If no arm matches at runtime, evaluation raises an error.

```ts
let label = match value {
    0 => "zero",
    1 | 2 => "small",
    -1 => "negative one",
    _ => "other"
};
```

`match` can be used anywhere an expression is allowed, including inside `Pixel` lambdas and variable initializers. See `examples/match_expressions.tfg`.

## 4.2 Modules: import and export

Each `.tfg` file is a module with its own top-level scope. The bundled standard library is still available globally without imports; user modules are resolved relative to the importing file (`.tfg` is appended when no extension is given, and `index.tfg` is used for directories).

```ts
// lib/patterns.tfg
export const size = 128;
export function rings(config: { cycles?: number } = {}): Gray { ... }
export interface Named { label: string; }
export class Pattern implements Named {
    label: string = "rings";
    describe(): string { return this.label; }
}
export type Pair = [number, number];
export default function preset(): string { return "default"; }

// main.tfg
import preset, { size, rings, Pattern, Named, Pair } from "./lib/patterns.tfg";
import * as patterns from "./lib/patterns.tfg";
import "./lib/setup.tfg"; // side-effect module
```

Supported export forms mirror JavaScript:
- `export const/let`, `export function`, `export class`, `export interface`, `export type`.
- `export { a, b as c }`, including re-exporting imported bindings.
- `export default expression`, `export default function name(...) {...}`, anonymous `export default function (...) {...}`, and `export default class {...}` / named classes.
- `export { a, b as c } from "./other.tfg"` and `export * from "./other.tfg"` (`default` is not re-exported by `*`).
- `export * as ns from "./other.tfg"` for a namespace re-export.

Supported imports mirror JavaScript: default (`import name from "..."`), named (`import { a, b as c } from "..."`), namespace (`import * as ns from "..."`), combined default+named/namespace, and side-effect-only (`import "..."`). Imported bindings are read-only in the importer and are live references to the exporter's binding.

Modules are parsed, type-checked, and executed once in dependency order before their importers. Cycles are rejected with a `ModuleError`; imports and exports are only valid at module top level. Namespace imports evaluate to objects containing the module's runtime exports (including `default`), and exported classes can be instantiated with `new` in importers, including dynamic namespace construction such as `new patterns.Box<number>(1)`. Generic classes, interfaces, and type aliases can be exported and imported with their type parameters intact. `check_file(path)` / `run_file(path, outDir)` resolve imports relative to the entry file; the CLI uses these APIs. See `examples/modules_imports.tfg` and `examples/modules/`. Class/interface language features are demonstrated in `examples/classes_and_interfaces.tfg`.

## 5. Region, Vector, and Distance Operations

`floodFill(mask, threshold = 0.5, wrap = true)` labels 4-connected foreground regions in a grayscale mask. Background is 0 and each region receives a normalized label. Feed that label map to `floodFillToRandomGray`, `floodFillToRandomColor`, `floodFillToPosition(labels, "x"|"y")`, `floodFillToBBoxSize`, or `floodFillToGradient` to derive maps aligned to the same regions. Use binary masks with clear background gaps; the component pass is global, not a pointwise Pixel operation.

`vectorWarp(input, vectorMap, strength)` accepts Gray, RGB, or RGBA input and returns the same kind of texture. The RGB vector map uses R/G as signed U/V offsets centered at 0.5; B is ignored. Sampling wraps at texture edges.

`distanceField(mask, threshold = 0.5, wrap = true)` returns a signed chamfer-distance approximation: 0.5 is the boundary, values above it are inside, and values below it are outside. `bevelSmooth(mask, distance = 0.05, direction = "in", threshold = 0.5, smoothness = 0.5, wrap = true)` converts that distance into an inward, outward, or two-sided bevel profile. `distance` is measured relative to the shorter image dimension. These are 2D grayscale tools; use `normalFromHeight(bevelSmooth(...))` when a normal map is needed.

## 6. Node Library Design

Build higher-level nodes from a small set of reusable operations rather than reproducing a node editor internally. The current substrate includes coordinate functions (`Pixel`), scalar math, noise and pattern generators, channel conversion, blending, transforms, and spatial filters. Keep generators, adjustments, compositing, and neighborhood filters as separate families; test their semantics against the relevant operation definitions before adding convenience nodes.

The standard library includes reusable material recipes such as `directionalScratches(config)`, `rustMask(config)`, `rustColor(config)`, and `rustMaterial(config)`. The scratch direction components are integers so the procedural lattice repeats at both UV seams. Rust recipes combine periodic grunge and Voronoi patterns with mapped histogram adjustment, gradient color, and derived PBR channels. They are inspired by Designer's Scratches Generator and Grunge Rust Fine, but use texforge-specific algorithms and are not pixel-identical. See `examples/compound_nodes.tfg`.

`woodGrain(config)` retains a board-oriented height pattern. For continuous wood with no plank layout, `woodGrainContinuous(config)` generates periodic longitudinal fibers, broad growth bands, warped detail, and a tile-wrapped knot. `woodMaterialContinuous(config)` uses that one grain field for base color, height, normal, and roughness so the visible veins stay aligned across channels. Integer frequencies and wrapped noise keep the result tileable. See `examples/wood_grain_continuous.tfg` for the full PBR export. Its shared-vein workflow follows Substance Designer's [Wood sample](https://experienceleague.adobe.com/en/docs/substance-3d-designer/using/learning-tutorials/essentials/all-samples#wood), though the algorithm and controls are texforge-specific.

Additional pattern, utility, color, and material helpers extend the same config-object convention: `remap`, `hash`, `wrap`, `pingPong`, and `randomRange` for scalar math; tileable `grid`, `dots`, `diamondGrid`, `brickPattern`, `radialBurst`, `chevron`, `scales`, `crosses`, `hexTiles`, and `waveLines` generators; `warpedNoise` and `stretchedNoise` for warped and anisotropic noise; `brightness`, `contrastColor`, `hueShift`, `colorOverlay`, `colorize`, `colorTemperature`, `softFocus`, `solarize`, `duotone`, `sepia`, and `monochrome` for color grading and optical effects; `pinch`, `rotate`, and `translate` for distortion and placement; and the PBR recipes `woodMaterial`, `fabricMaterial`, `goldMaterial`, `stoneMaterial`, `leatherMaterial`, `ceramicMaterial`, `asphaltMaterial`, `terrazzoMaterial`, and `copperMaterial`, which derive aligned base color, height, normal, roughness, metallic, and ambient occlusion channels into `Material` values. `scales` and `hexTiles` use even row counts so the offset cells wrap across the V seam. See `examples/stdlib_utilities.tfg` and `examples/stdlib_patterns_filters.tfg` for full exports of these helpers.

Additional tileable procedural recipes include `bwSpots(scale, coverage, seed)`, `dirtNoise(scale, roughness, seed)`, and `cellsPattern(scale, cellSize, disorder, seed)`. They are inspired by the BnW Spots, Dirt, and Cells generator families. Their scale parameters are rounded down to integer cell frequencies; they remain compact texforge compositions rather than full reproductions of Designer's disorder controls. The `examples/compound_nodes.tfg` script renders each pattern.

Procedural standard-library functions put texture connections first and node controls in one final optional, function-specific `config` object. Control values appear only in `config`; they are not repeated as positional arguments. For example, `posterize(color, { steps: 5 })` keeps the RGB texture as the connection and puts the quantization slider in config. Pattern generators without texture inputs take only config, as in `scratches({ count: 10, width: 0.07, orientationRandom: 0.85, density: 0.78 })`. `tileRandom(mask, { columns: 9, rows: 7 })` shows a grayscale input followed by controls. Config fields are optional and typed per function, so unknown fields or incompatible values are rejected. `grungeScratches` additionally exposes `longCount`, `fineCount`, `longWidth`, `fineWidth`, `longOrientationRandom`, `fineOrientationRandom`, `longDensity`, `fineDensity`, `fractalWeight`, and `grungeWeight` for its internal layers.

`fractalSum(config)` selects an inclusive octave range from an `fbm` field and applies contrast and opacity. `gaussianSpots(config)` creates soft, Voronoi-spaced spots with a bell-shaped rational falloff and per-cell radius variation. `scratches(config)` makes randomized strokes with tapered ends; `orientationRandom` and `density` control the proportion rotated by 90 degrees and the number of visible marks. `grungeScratches(config)` layers longer and finer strokes over a mixed fractal/grunge base. Their scale parameters use integer frequencies for repeatability. These approximate the Fractal Sum, Gaussian Spots, and Grunge Scratches families without reproducing all of Substance Designer's controls.

Substance Designer's library contains over 200 graph instances, grouped into generators (including noises and patterns) and filters (adjustments, blending, blur, channels, effects, normals, tiling, and transforms). This project implements a subset, not full parity. Prioritize commonly reused operations and compose those into named recipes; specialized 3D, mesh, and graph-editor nodes need separate data models and are not implied by 2D grayscale primitives. References: [Adobe Pixel Processor](https://experienceleague.adobe.com/en/docs/substance-3d-designer/using/substance-graphs/nodes-reference-for-substance-graphs/atomic-nodes/pixel-processor), [node library](https://experienceleague.adobe.com/en/docs/substance-3d-designer/using/substance-graphs/nodes-reference-for-substance-graphs/node-library/node-library), and [filter categories](https://experienceleague.adobe.com/en/docs/substance-3d-designer/using/substance-graphs/nodes-reference-for-substance-graphs/node-library/filters/filters).
