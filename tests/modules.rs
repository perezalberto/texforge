use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use texforge::{check_file, interp::Interpreter};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_project(files: &[(&str, &str)]) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("texforge_modules_{}_{}", std::process::id(), id));
    for (relative, content) in files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }
    dir
}

fn run_entry(dir: &Path, entry: &str) -> Vec<String> {
    let program = check_file(dir.join(entry)).expect("module graph should type-check");
    let mut interpreter = Interpreter::new_with_captured_logs(PathBuf::from("out"));
    interpreter
        .run_program(&program)
        .expect("module graph should run");
    interpreter.logs
}

#[test]
fn imports_named_default_namespace_and_reexports_across_modules() {
    let dir = temp_project(&[
        (
            "lib/math.tfg",
            r#"
            export const scale = 2;
            export function double(x: number): number { return x * scale; }
            function hidden(): number { return 99; }
            export { hidden as visible };
            export interface Named { label: string; }
            export class Counter implements Named {
                label: string = "counter";
                value: number;
                constructor(start: number = 0) { this.value = start; }
                inc(step: number = 1): number { this.value += step; return this.value; }
            }
            export type Pair = [number, number];
            export default function (x: number): number { return double(x) + 1; }
            "#,
        ),
        (
            "lib/extra.tfg",
            r#"
            export const extraValue = 7;
            export function triple(x: number): number { return x * 3; }
            "#,
        ),
        (
            "lib/reexport.tfg",
            r#"
            export { double as twice, scale, Counter, Named, Pair } from "./math.tfg";
            export * from "./extra.tfg";
            export * as mathNS from "./math.tfg";
            export { default as increment } from "./math.tfg";
            "#,
        ),
        ("lib/side.tfg", r#"print("side effect loaded");"#),
        (
            "main.tfg",
            r#"
            import inc, { double as dbl, scale, Counter, Named, Pair, visible } from "./lib/math.tfg";
            import { twice, triple, extraValue, mathNS, increment, Counter as C2 } from "./lib/reexport.tfg";
            import * as math from "./lib/math.tfg";
            import "./lib/side.tfg";

            let p: Pair = [1, 2];
            let res: Counter = new Counter(3);
            let named: Named = res;
            res.inc();
            print(inc(4));
            print(dbl(3));
            print(twice(5));
            print(increment(10));
            print(triple(2));
            print(extraValue);
            print(scale + p[0]);
            print(visible());
            print(named.label);
            let c2 = new C2(1);
            print(c2.inc(4));
            print(math.scale + math.double(2));
            print(mathNS.visible() + mathNS.double(1));
            "#,
        ),
    ]);
    let logs = run_entry(&dir, "main.tfg");
    assert_eq!(
        logs,
        vec![
            "side effect loaded",
            "9",
            "6",
            "10",
            "21",
            "6",
            "7",
            "3",
            "99",
            "counter",
            "5",
            "6",
            "101"
        ]
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_default_expression_anonymous_class_and_namespace_objects() {
    let dir = temp_project(&[
        (
            "a.tfg",
            r#"
            export const point = { x: 3, y: 4 };
            export default class { tag: string = "anon"; }
            "#,
        ),
        (
            "b.tfg",
            r#"
            export default 20 + 22;
            "#,
        ),
        (
            "main.tfg",
            r#"
            import Thing, { point } from "./a.tfg";
            import answer from "./b.tfg";
            import * as mod from "./a.tfg";
            print(new Thing().tag);
            print(point.x + mod.point.y);
            print(answer);
            "#,
        ),
    ]);
    let logs = run_entry(&dir, "main.tfg");
    assert_eq!(logs, vec!["anon", "7", "42"]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn reports_missing_exports_and_circular_imports() {
    let dir = temp_project(&[
        ("missing.tfg", "export const a = 1;"),
        (
            "bad_import.tfg",
            r#"import { nope } from "./missing.tfg"; print(nope);"#,
        ),
        (
            "cycle_a.tfg",
            r#"import { b } from "./cycle_b.tfg"; export const a = 1;"#,
        ),
        (
            "cycle_b.tfg",
            r#"import { a } from "./cycle_a.tfg"; export const b = 2;"#,
        ),
    ]);

    let import_err = check_file(dir.join("bad_import.tfg"))
        .expect_err("missing export should fail")
        .to_string();
    assert!(
        import_err.contains("does not export 'nope'"),
        "{}",
        import_err
    );

    let cycle_err = check_file(dir.join("cycle_a.tfg"))
        .expect_err("circular import should fail")
        .to_string();
    assert!(cycle_err.contains("Circular import"), "{}", cycle_err);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_nested_import_and_export_statements() {
    let dir = temp_project(&[
        ("lib.tfg", "export const x = 1;"),
        (
            "nested_import.tfg",
            r#"
            function f(): number {
                import { x } from "./lib.tfg";
                return x;
            }
            "#,
        ),
        (
            "nested_export.tfg",
            r#"
            function f(): number {
                export const x = 1;
                return x;
            }
            "#,
        ),
    ]);

    let err1 = check_file(dir.join("nested_import.tfg"))
        .expect_err("nested import should fail")
        .to_string();
    assert!(err1.contains("module top level"), "{}", err1);
    let err2 = check_file(dir.join("nested_export.tfg"))
        .expect_err("nested export should fail")
        .to_string();
    assert!(err2.contains("module top level"), "{}", err2);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn imported_bindings_are_live_like_es_modules() {
    let dir = temp_project(&[
        (
            "counter.tfg",
            r#"
            export let count = 0;
            export function increment(): number {
                count += 1;
                return count;
            }
            "#,
        ),
        (
            "main.tfg",
            r#"
            import { count, increment } from "./counter.tfg";
            import * as counter from "./counter.tfg";
            print(count);
            increment();
            increment();
            print(count);
            print(counter.count);
            "#,
        ),
    ]);
    let logs = run_entry(&dir, "main.tfg");
    assert_eq!(logs, vec!["0", "2", "2"]);
    let _ = fs::remove_dir_all(dir);
}
