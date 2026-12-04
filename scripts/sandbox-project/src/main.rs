use grove::{import, report};
use std::fs::File;
use std::io::{self, BufReader};

fn main() -> io::Result<()> {
    let path = std::env::args().nth(1).expect("usage: grove PATH [--html]");
    let result = import::read(BufReader::new(File::open(path)?))?;

    if std::env::args().any(|arg| arg == "--html") {
        print!("{}", report::html(&result));
    } else {
        for (key, value) in result.records {
            println!("{key}={value}");
        }
        for diagnostic in result.diagnostics {
            eprintln!("{}", diagnostic.label());
        }
    }
    Ok(())
}
