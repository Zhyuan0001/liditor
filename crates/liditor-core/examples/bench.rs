//! Micro-benchmarks for the pure text/folding/search layer (no Rune dependency).
//!
//! ```sh
//! cargo run --release -p liditor-core --example bench
//! ```
//!
//! Prints wall-clock timings for a 100k-line source file and a 10k-file workspace.

use std::path::PathBuf;
use std::time::Instant;

use liditor_core::fold::{compute_folds, indent_folds, FoldState};
use liditor_core::glob::{walk_files, GlobFilter};
use liditor_core::search::{find_all_limited, search_text, FindOptions};
use liditor_core::text::{line_starts, text_diff};

fn big_source(lines: usize) -> String {
    let mut s = String::with_capacity(lines * 40);
    for i in 0..lines {
        match i % 6 {
            0 => s.push_str(&format!("fn item_{i}() {{\n")),
            1 => s.push_str(&format!("    let needle = {i};\n")),
            2 => s.push_str("    if needle > 0 {\n"),
            3 => s.push_str("        println!(\"needle {}\", needle);\n"),
            4 => s.push_str("    }\n"),
            _ => s.push_str("}\n"),
        }
    }
    s
}

fn main() {
    let lines = 100_000;
    let text = big_source(lines);
    let mb = text.len() as f64 / (1024.0 * 1024.0);
    println!("== 100k-line file: {:.2} MB ==", mb);

    let t = Instant::now();
    let starts = line_starts(&text);
    println!("line_starts           {:>8.2} ms  ({} lines)", t.elapsed().as_secs_f64() * 1e3, starts.len());

    let t = Instant::now();
    let folds = indent_folds(&text, 4);
    println!("indent_folds          {:>8.2} ms  ({} folds)", t.elapsed().as_secs_f64() * 1e3, folds.len());

    let mut state = FoldState::new();
    state.toggle(folds.first().map(|f| f.start_line).unwrap_or(0));
    let t = Instant::now();
    let merged = compute_folds(&text, false, &folds, 4);
    println!("compute_folds         {:>8.2} ms  ({} merged)", t.elapsed().as_secs_f64() * 1e3, merged.len());

    let t = Instant::now();
    let hits = find_all_limited(&text, "needle", FindOptions::default(), usize::MAX);
    println!("find literal (all)    {:>8.2} ms  ({} hits)", t.elapsed().as_secs_f64() * 1e3, hits.len());

    let opt = FindOptions { regex: true, ..FindOptions::default() };
    let t = Instant::now();
    let hits = find_all_limited(&text, r"needle\s*=\s*\d+", opt, usize::MAX);
    println!("find regex            {:>8.2} ms  ({} hits)", t.elapsed().as_secs_f64() * 1e3, hits.len());

    let t = Instant::now();
    let hits = search_text(&text, "needle", FindOptions::default(), 300);
    println!("search_text cap 300   {:>8.2} ms  ({} line hits)", t.elapsed().as_secs_f64() * 1e3, hits.len());

    let mut edited = text.clone();
    edited.push_str("// tail\n");
    edited = edited.replacen("item_50000", "item_edited", 1);
    let t = Instant::now();
    let diff = text_diff(&text, &edited);
    println!("text_diff (2 edits)   {:>8.2} ms  (prefix {}, suffix {}, patch {} bytes)", t.elapsed().as_secs_f64() * 1e3, diff.0, diff.1, diff.2.len());

    // 10k-file workspace: 100 dirs x 100 files of ~1 KB.
    let root: PathBuf = std::env::temp_dir().join(format!("liditor-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let n_dirs = 100;
    let per_dir = 100;
    let t = Instant::now();
    for d in 0..n_dirs {
        let dir = root.join(format!("pkg{d:03}"));
        std::fs::create_dir_all(&dir).unwrap();
        for f in 0..per_dir {
            let mut body = String::new();
            for l in 0..30 {
                body.push_str(&format!("// module {d} file {f} line {l} needle\n"));
            }
            std::fs::write(dir.join(format!("f{f:03}.rs")), &body).unwrap();
        }
    }
    println!("\n== 10k-file workspace: {} dirs x {} files ==", n_dirs, per_dir);
    println!("fixture creation      {:>8.2} ms", t.elapsed().as_secs_f64() * 1e3);

    let t = Instant::now();
    let files = walk_files(&root, 20_000, Some(12));
    println!("walk_files            {:>8.2} ms  ({} files)", t.elapsed().as_secs_f64() * 1e3, files.len());

    let filter = GlobFilter::all();
    let t = Instant::now();
    let mut total_hits = 0usize;
    let mut scanned = 0usize;
    for p in &files {
        let rel = p.strip_prefix(&root).unwrap_or(p).to_string_lossy().to_string();
        if !filter.matches(&rel) {
            continue;
        }
        let Ok(bytes) = std::fs::read(p) else { continue };
        let Ok(s) = String::from_utf8(bytes) else { continue };
        scanned += 1;
        total_hits += search_text(&s, "needle", FindOptions::default(), 300 - total_hits.min(300)).len();
        if total_hits >= 300 {
            break;
        }
    }
    println!("read+search 10k files {:>8.2} ms  ({} files scanned, {} hits, cap 300)", t.elapsed().as_secs_f64() * 1e3, scanned, total_hits);

    let t = Instant::now();
    let mut scanned_full = 0usize;
    let mut bytes_total = 0usize;
    for p in &files {
        let Ok(bytes) = std::fs::read(p) else { continue };
        bytes_total += bytes.len();
        let Ok(s) = String::from_utf8(bytes) else { continue };
        scanned_full += 1;
        std::hint::black_box(search_text(&s, "absent_symbol", FindOptions::default(), 300));
    }
    println!("full scan 10k files   {:>8.2} ms  ({} files, {:.1} MB)", t.elapsed().as_secs_f64() * 1e3, scanned_full, bytes_total as f64 / (1024.0 * 1024.0));

    let _ = std::fs::remove_dir_all(&root);
}
