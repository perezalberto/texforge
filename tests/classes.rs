use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use texforge::{check, check_file, interp::Interpreter};

fn run_source(source: &str) -> Vec<String> {
    let program = check(source).expect("source should type-check");
    let mut interpreter = Interpreter::new_with_captured_logs(PathBuf::from("out"));
    interpreter
        .run_program(&program)
        .expect("source should run");
    interpreter.logs
}

fn check_error(source: &str) -> String {
    check(source)
        .expect_err("source should fail type-checking")
        .to_string()
}

#[test]
fn classes_support_static_accessors_readonly_visibility_and_inheritance() {
    let logs = run_source(
        r##"
        interface Identifiable { id: number; label(): string; }
        interface Named extends Identifiable { name: string; }
        interface Aged { age: number; }

        class Base {
            static count: number = 0;
            readonly id: number;
            constructor(id: number) { this.id = id; Base.count += 1; }
            label(): string { return "base"; }
            static reset(): void { Base.count = 0; }
        }
        class Person extends Base implements Named, Aged {
            name: string;
            age: number;
            private secret: string = "hidden";
            protected tag: string = "person";
            static prefix: string = "P";
            constructor(id: number, name: string, age: number) {
                super(id);
                this.name = name;
                this.age = age;
            }
            label(): string { return "person:" + this.name; }
            get description(): string { return "#" + this.id + " " + this.name; }
            set rename(value: string) { this.name = value; }
            get rename(): string { return this.name; }
            reveal(): string { return this.secret + "/" + this.tag; }
            static get banner(): string { return this.prefix + "-" + Base.count; }
        }

        let p = new Person(1, "Ada", 30);
        print(p.label());
        print(p.description);
        p.rename = "Grace";
        print(p.rename);
        print(p.reveal());
        Person.prefix = "Q";
        print(Person.banner);
        print(Base.count);
        Base.reset();
        print(Base.count);
        Person.reset();
        print(Base.count);
        let named: Named = p;
        print(named.label());
        "##,
    );
    assert_eq!(
        logs,
        vec![
            "person:Ada",
            "#1 Ada",
            "Grace",
            "hidden/person",
            "Q-1",
            "1",
            "0",
            "0",
            "person:Grace"
        ]
    );
}

#[test]
fn abstract_classes_interfaces_and_super_members_work() {
    let logs = run_source(
        r##"
        interface Named { name: string; label(): string; }
        interface Numbered extends Named { id: number; }
        interface Pair<A, B> { first: A; second: B; }

        let obj: Named = { name: "obj", label: () => "lambda:" + "obj" };
        print(obj.label());

        abstract class Base {
            abstract get value(): number;
            abstract set value(v: number);
            abstract compute(): number;
            get doubled(): number { return this.value * 2; }
            greet(): string { return "base"; }
        }
        class Impl extends Base implements Numbered {
            id: number = 1;
            name: string = "impl";
            hidden: number = 3;
            label(): string { return this.name + this.id; }
            get value(): number { return this.hidden; }
            set value(v: number) { this.hidden = v; }
            compute(): number { return this.hidden + 1; }
            greet(): string { return super.greet() + "-impl"; }
            get baseDouble(): number { return super.doubled; }
        }
        let x: Base = new Impl();
        print(x.value + x.compute());
        x.value = 10;
        print(x.doubled);
        let impl = new Impl();
        print(impl.greet());
        print(impl.baseDouble);
        let pi: Pair<string, number> = { first: "x", second: 2 };
        print(pi.first + pi.second);
        "##,
    );
    assert_eq!(logs, vec!["lambda:obj", "7", "20", "base-impl", "6", "x2"]);
}

#[test]
fn generics_are_checked_and_inferred() {
    let logs = run_source(
        r##"
        class Box<T> {
            value: T;
            constructor(v: T) { this.value = v; }
            get(): T { return this.value; }
        }
        class NumberBox extends Box<number> {
            constructor(v: number) { super(v); }
        }
        type Pair<T> = [T, T];
        let b = new Box(123);
        let n: number = b.get();
        print(n + 1);
        let nb: Box<number> = new NumberBox(4);
        print(nb.get());
        let pair: Pair<string> = ["a", "b"];
        let arr: Array<number> = [1, 2, 3];
        print(pair[0] + pair[1] + arr.length);
        "##,
    );
    assert_eq!(logs, vec!["124", "4", "ab3"]);

    let err = check_error(
        r##"
        class Box<T> { value: T; constructor(v: T) { this.value = v; } }
        let b: Box<number> = new Box<string>("x");
        "##,
    );
    assert!(err.contains("Cannot assign"), "{}", err);
}

#[test]
fn rejects_bad_visibility_readonly_and_abstract_usage() {
    let cases = [
        (
            "class A { private x: number = 1; } let a = new A(); print(a.x);",
            "private",
        ),
        (
            "class A { protected x: number = 1; } let a = new A(); print(a.x);",
            "protected",
        ),
        (
            "class A { readonly x: number = 1; } let a = new A(); a.x = 2;",
            "readonly",
        ),
        (
            "class A { static x: number = 1; } let a = new A(); print(a.x);",
            "Static member",
        ),
        (
            "abstract class A { abstract f(): number; } let a = new A();",
            "abstract",
        ),
        (
            "abstract class A { abstract f(): number; } class B extends A { }",
            "abstract method",
        ),
        (
            "abstract class A { abstract get x(): number; } class B extends A { }",
            "abstract getter",
        ),
    ];
    for (source, needle) in cases {
        let err = check_error(source);
        assert!(err.contains(needle), "expected '{}' in: {}", needle, err);
    }
}

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

#[test]
fn dynamic_new_works_through_import_namespaces() {
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("texforge_classes_{}_{}", std::process::id(), id));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("lib.tfg"),
        r##"
        export interface Boxed<T> { get(): T; }
        export class Box<T> implements Boxed<T> {
            value: T;
            static made: number = 0;
            constructor(v: T) { this.value = v; Box.made += 1; }
            get(): T { return this.value; }
            static get madeLabel(): string { return "boxes=" + Box.made; }
        }
        export default class Widget {
            name: string = "widget";
            static create(): Widget { return new Widget(); }
        }
        "##,
    )
    .unwrap();
    fs::write(
        dir.join("main.tfg"),
        r##"
        import * as classes from "./lib.tfg";
        import Widget, { Boxed } from "./lib.tfg";
        let b: Boxed<number> = new classes.Box<number>(7);
        print(b.get());
        print(classes.Box.madeLabel);
        print(new classes.default().name);
        print(Widget.create().name);
        "##,
    )
    .unwrap();
    let program = check_file(dir.join("main.tfg")).expect("modules should type-check");
    let mut interpreter = Interpreter::new_with_captured_logs(PathBuf::from("out"));
    interpreter
        .run_program(&program)
        .expect("modules should run");
    assert_eq!(interpreter.logs, vec!["7", "boxes=1", "widget", "widget"]);
    let _ = fs::remove_dir_all(dir);
}
