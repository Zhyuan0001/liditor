use std::{env, fs, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let parts = manifest.join("src/parts");
    let mut names: Vec<_> = fs::read_dir(&parts)
        .expect("src/parts")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "rs").unwrap_or(false))
        .collect();
    names.sort();
    let mut merged = String::new();
    for p in &names {
        let text = fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        merged.push_str(&text);
        if !merged.ends_with('\n') {
            merged.push('\n');
        }
        println!("cargo:rerun-if-changed={}", p.display());
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("main.rs");
    fs::write(out, merged).expect("write merged main.rs");
}
