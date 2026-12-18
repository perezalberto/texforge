# Material Examples

These `.tfg` examples recreate the workflows described in Adobe Substance 3D Designer's official [sample catalog](https://experienceleague.adobe.com/en/docs/substance-3d-designer/using/learning-tutorials/essentials/all-samples). They are authored independently in texforge and are not pixel-matched copies of Adobe's project graphs.

Run from the repository root:

```sh
cargo run -- examples/brick_wall.tfg --out out
cargo run -- examples/metal_sheet.tfg --out out
cargo run -- examples/wood_planks.tfg --out out
cargo run -- examples/wood_grain_continuous.tfg --out out
cargo run -- examples/image_formats.tfg --out out
cargo run -- examples/dry_leaves.tfg --out out
cargo run -- examples/realistic_grass.tfg --out out
cargo run -- examples/gravel.tfg --out out
cargo run -- examples/compound_nodes.tfg --out out
cargo run -- examples/advanced_primitives.tfg --out out
cargo run -- examples/advanced_adjustments.tfg --out out
cargo run -- examples/designer_fx.tfg --out out
cargo run -- examples/stdlib_utilities.tfg --out out
cargo run -- examples/stdlib_patterns_filters.tfg --out out
cargo run -- examples/match_expressions.tfg --out out
cargo run -- examples/modules_imports.tfg --out out
cargo run -- examples/classes_and_interfaces.tfg --out out
```

The material examples each export `baseColor.png`, `height.png`, `normal.png`, `roughness.png`, `metallic.png`, and `ambientOcclusion.png`. The image format example writes grayscale, RGB, RGBA, and Pixel-generated grayscale PNGs. Output directories can be overridden with `--out DIR`.

`dry_leaves`, `realistic_grass`, and `gravel` are procedural studies built from Pixel masks, noise, and Voronoi patterns. They export the same PBR channel set for inspecting shape, color, surface relief, and material response independently.

`wood_grain_continuous.tfg` creates continuous growth-ring grain without board boundaries and exports both its grayscale grain map and a PBR material. Adjust the shared config object to keep the grain aligned across color, height, normal, and roughness.

The leaf, grass, wood, brick, gravel, and metal studies use periodic coordinates or generators for repetition in both UV directions. Centered shapes such as the `image_formats` radial gradient are intentionally non-tileable.

`src/stdlib.tfg` also provides reusable compound patterns: `posterize`, `replaceColor`, `ellipse`, `rectangle`, `roundedRectangle`, `arc`, `line`, `ridgedNoise`, `turbulence`, `dissolve`, `swirl`, `glow`, `emboss`, `gammaCorrect`, `saturation`, `vignette`, `truchetTiles`, `splatter`, `marble`, `ripple`, `radialBlur`, `brickMaterial`, `concreteMaterial`, `metalMaterial`, `marbleMaterial`, `clouds`, `fractalSum`, `gaussianSpots`, `bwSpots`, `dirtNoise`, `cellsPattern`, `grunge`, `grungeSpots`, `grungeScratches`, `weave`, `woodGrain`, `woodGrainContinuous`, `woodMaterialContinuous`, `fibers`, `scratches`, `directionalScratches`, `cracks`, `tileRandom`, `masonry`, `stoneTiles`, `concrete`, `waterRipples`, `rustMask`, `rustColor`, and `rustMaterial`, plus `remap`, `hash`, `grid`, `dots`, `diamondGrid`, `brickPattern`, `radialBurst`, `warpedNoise`, `stretchedNoise`, `brightness`, `contrastColor`, `hueShift`, `colorOverlay`, `colorize`, `colorTemperature`, `softFocus`, `woodMaterial`, `fabricMaterial`, `goldMaterial`, `stoneMaterial`, `leatherMaterial`, `ceramicMaterial`, `asphaltMaterial`, `terrazzoMaterial`, and `copperMaterial`. `directionalScratches` uses an integer UV direction vector to keep its marks tileable. The rust functions compose grunge, Voronoi, mapped histogram scanning, gradients, and PBR channels; they are procedural material recipes, not pixel-matched Adobe graphs.

`stdlib_utilities.tfg` demonstrates the newer standard-library helpers: `remap`, `hash`, tileable `grid`/`dots`/`diamondGrid`/`brickPattern`/`radialBurst`, warped and stretched noise, brightness/contrast/hue/overlay/colorize/temperature grading, soft focus, and the `woodMaterial`, `fabricMaterial`, `goldMaterial`, and `stoneMaterial` PBR recipes.

`stdlib_patterns_filters.tfg` demonstrates `wrap`/`pingPong`/`randomRange`, lattice patterns `chevron`/`scales`/`crosses`/`hexTiles`/`waveLines`, grading and placement filters `solarize`/`duotone`/`sepia`/`monochrome`/`pinch`/`rotate`/`translate`, and the `leatherMaterial`, `ceramicMaterial`, `asphaltMaterial`, `terrazzoMaterial`, and `copperMaterial` PBR recipes.

`advanced_primitives.tfg` demonstrates connected-component Flood Fill and its per-region outputs, signed distance and bevel profiles, plus vector-map warping. Flood Fill expects separated mask regions; vector maps use red/green offsets centered at 0.5.

`advanced_adjustments.tfg` demonstrates non-uniform histogram scanning, color-to-mask conversion, and RGB channel mixing.

`match_expressions.tfg` demonstrates literal/alternative pattern matching with `match` expressions, including use inside a `Pixel` lambda.

`classes_and_interfaces.tfg` demonstrates classes and interfaces with abstract base classes, `implements`, multiple interface extension, `public`/`private`/`protected`, `static`, `readonly`, `get`/`set` accessors, generic classes, `super`, and `output` of a class-generated `Gray` pattern.

`modules_imports.tfg` demonstrates ES-style modules with `examples/modules/patterns.tfg` and `examples/modules/palettes.tfg`: named/default/namespace imports, aliases, classes/interfaces/types, re-exports (`export { ... } from`, `export * from`, `export * as ns from`), and live imported bindings.

`designer_fx.tfg` demonstrates the extended stdlib shapes, ridged/turbulence noise variants, dissolve, swirl vector warp, glow, emboss, gamma/saturation adjustments, vignette, and new blend modes (`softLight`, `exclusion`). It also renders the extra generators and PBR material recipes (`truchetTiles`, `splatter`, `marble`, `ripple`, `radialBlur`, `brickMaterial`, `concreteMaterial`, `metalMaterial`, `marbleMaterial`).

Standard-library functions keep texture connections positional and group node controls in a final optional object. For example, `posterize(baseColor, { steps: 5 })` connects an RGB texture and sets its node slider in `config`, while `grungeScratches({ longWidth: 0.075, longDensity: 0.62 })` configures a generator with no texture input.
