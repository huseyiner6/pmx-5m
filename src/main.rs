use std::env;
use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let stdout = io::stdout();
    let mut handle = stdout.lock();

    match pmx5m::cli::run(env::args().skip(1), &mut handle) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{}", error.to_json());
            ExitCode::from(2)
        }
    }
}
