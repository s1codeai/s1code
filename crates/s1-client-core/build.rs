use std::fmt::Write;
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=fixtures");
    let mut paths: Vec<_> = fs::read_dir("fixtures")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    paths.sort_unstable_by(|a, b| a.file_stem().cmp(&b.file_stem()));
    let mut registry = String::from("&[\n");
    for path in paths {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let path = path.canonicalize().unwrap();
        writeln!(registry, "    ({name:?}, include_str!({path:?})),").unwrap();
    }
    registry.push(']');
    let output = env::var_os("OUT_DIR").unwrap();
    fs::write(Path::new(&output).join("fixtures.rs"), registry).unwrap();
}
