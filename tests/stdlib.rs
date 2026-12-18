use std::path::PathBuf;

use texforge::{check, interp::Interpreter};

fn run_source(source: &str) -> Vec<String> {
    let program = check(source).expect("source should type-check");
    let mut interpreter = Interpreter::new_with_captured_logs(PathBuf::from("out"));
    interpreter
        .run_program(&program)
        .expect("source should run");
    interpreter.logs
}

#[test]
fn stdlib_exposes_new_utilities_patterns_color_and_material_helpers() {
    let logs = run_source(
        r##"
        print(remap(0.25, 0, 1, 10, 20));
        print(remap(-5, 0, 10, 0, 1));
        print(remap(5, 2, 2, 7, 9));
        print(hash(1, 2));

        let g: Gray = grid({ cellsU: 6, cellsV: 4 });
        let dotsMap: Gray = dots({ columns: 8, rows: 8, stagger: 1 });
        let diamonds: Gray = diamondGrid({ tiles: 5 });
        let bricks: Gray = brickPattern({ columns: 5, rows: 3 });
        let burst: Gray = radialBurst({ rays: 14 });
        let warped: Gray = warpedNoise({ scale: 5 });
        let stretched: Gray = stretchedNoise({ scale: 6, repeatU: 1, repeatV: 8 });

        let base: RGB = uniformRGB(0.4, 0.5, 0.6);
        let bright: RGB = brightness(base, { amount: 0.15 });
        let con: RGB = contrastColor(base, { amount: 1.4 });
        let hue: RGB = hueShift(base, { degrees: 90 });
        let overlay: RGB = colorOverlay(base, rgb(0.9, 0.2, 0.1), { opacity: 0.35, mode: "softLight" });
        let tinted: RGBA = colorize(g, { gamma: 1.2 });
        let warm: RGB = colorTemperature(base, { temperature: 0.8 });
        let focus: RGB = softFocus(base, { radius: 4, amount: 0.35 });

        let wood: Material = woodMaterial({ boardsX: 3, boardsY: 8 });
        let fabric: Material = fabricMaterial({ columns: 10, rows: 10 });
        let gold: Material = goldMaterial({ scale: 6 });
        let stone: Material = stoneMaterial({ scale: 9 });
        print("ok");
        "##,
    );
    assert_eq!(logs.len(), 5);
    assert_eq!(logs[0], "12.5");
    assert_eq!(logs[1], "0");
    assert_eq!(logs[2], "7");
    assert!(logs[3].parse::<f64>().is_ok(), "{}", logs[3]);
    assert_eq!(logs[4], "ok");
}

#[test]
fn stdlib_exposes_lattice_patterns_grading_filters_and_more_materials() {
    let logs = run_source(
        r##"
        print(wrap(7, 0, 5));
        print(pingPong(7, 4));
        print(randomRange(3, 10, 20));

        let chevrons: Gray = chevron({ columns: 4, rows: 8 });
        let fishScales: Gray = scales({ columns: 8, rows: 8 });
        let crossField: Gray = crosses({ tiles: 6 });
        let honeycomb: Gray = hexTiles({ columns: 6, rows: 8 });
        let waves: Gray = waveLines({ cyclesU: 4, cyclesV: 8 });

        let base: RGB = uniformRGB(0.4, 0.5, 0.6);
        let sol: RGB = solarize(base, { threshold: 0.5 });
        let duo: RGBA = duotone(waves, { gamma: 1.2 });
        let sep: RGB = sepia(base, { amount: 0.8 });
        let mono: RGB = monochrome(base, { amount: 0.7 });
        let pinched: RGB = pinch(base, { strength: 0.3 });
        let rotated: RGB = rotate(base, { degrees: 30 });
        let shifted: RGB = translate(base, { offsetX: 0.1, offsetY: 0.2 });

        let leather: Material = leatherMaterial();
        let ceramic: Material = ceramicMaterial();
        let asphalt: Material = asphaltMaterial();
        let terrazzo: Material = terrazzoMaterial();
        let copper: Material = copperMaterial();
        print("ok");
        "##,
    );
    assert_eq!(logs.len(), 4);
    assert_eq!(logs[0], "2");
    assert_eq!(logs[1], "1");
    assert!(logs[2].parse::<f64>().is_ok(), "{}", logs[2]);
    assert_eq!(logs[3], "ok");
}
