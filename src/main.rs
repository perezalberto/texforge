use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use texforge::interp::Interpreter;

fn main() -> ExitCode {
    match run_cli() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{}", message);
            ExitCode::FAILURE
        }
    }
}

fn run_cli() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mut source_path = None;
    let mut output_dir = PathBuf::from("out");
    let mut check_only = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check" => check_only = true,
            "--out" => {
                output_dir = args
                    .next()
                    .map(PathBuf::from)
                    .ok_or_else(|| "--out requires a directory".to_string())?;
            }
            "-h" | "--help" => {
                println!("Usage: texforge [--check] [--out DIR] <source.tfg>");
                return Ok(());
            }
            _ if arg.starts_with('-') => return Err(format!("Unknown option: {}", arg)),
            _ if source_path.is_none() => source_path = Some(PathBuf::from(arg)),
            _ => return Err("Only one source file may be specified".into()),
        }
    }

    let source_path = source_path.ok_or_else(|| {
        "Usage: texforge [--check] [--out DIR] <source.tfg> (try --help)".to_string()
    })?;
    let program = texforge::check_file(&source_path).map_err(|err| err.to_string())?;

    if check_only {
        return Ok(());
    }

    let mut interpreter = Interpreter::new_with_captured_logs(output_dir);
    interpreter
        .run_program(&program)
        .map_err(|err| err.to_string())?;
    for line in interpreter.logs {
        println!("{}", line);
    }
    for path in interpreter.exported_files {
        println!("Wrote {}", path.display());
    }
    Ok(())
}
