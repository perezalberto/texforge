use std::path::PathBuf;

use texforge::{check, interp::Interpreter};

fn run_logs(source: &str) -> Vec<String> {
    let program = check(source).expect("program should type-check");
    let mut interpreter = Interpreter::new_with_captured_logs(PathBuf::from("out"));
    interpreter
        .run_program(&program)
        .expect("program should run");
    interpreter.logs
}

#[test]
fn evaluates_match_expression_with_literal_and_or_patterns() {
    let logs = run_logs(
        r#"
        let label = match 2 {
            0 => "zero",
            1 | 2 => "small",
            _ => "other"
        };
        print(label);
        "#,
    );
    assert_eq!(logs, vec!["small"]);
}

#[test]
fn matches_strings_bools_null_and_negative_numbers() {
    let logs = run_logs(
        r#"
        print(match "brick" { "wood" => 1, "brick" => 2, _ => 0 });
        print(match false { true => "yes", false => "no" });
        print(match null { null => 42, _ => 0 });
        print(match -1 { -1 => "neg", _ => "other" });
        "#,
    );
    assert_eq!(logs, vec!["2", "no", "42", "neg"]);
}
