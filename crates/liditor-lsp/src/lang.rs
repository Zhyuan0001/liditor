//! The language table: which extensions a language owns, its LSP `languageId`, and which
//! servers to try. Adding a language is one row.

use std::path::{Path, PathBuf};

/// A language Liditor can hand to a language server.
#[derive(Clone, Copy, Debug)]
pub struct Lang {
    /// Our name for the language; also the key in `[lsp]` config.
    pub name: &'static str,
    /// The `languageId` sent in `didOpen` and `initialize` requests.
    pub id: &'static str,
    pub exts: &'static [&'static str],
    /// Candidate servers in preference order: `(program, args)`.
    pub servers: &'static [(&'static str, &'static [&'static str])],
}

pub const LANGS: &[Lang] = &[
    Lang {
        name: "python",
        id: "python",
        exts: &["py", "pyi"],
        servers: &[("pyright-langserver", &["--stdio"]), ("basedpyright-langserver", &["--stdio"]), ("pylsp", &[])],
    },
    Lang { name: "c", id: "c", exts: &["c", "h"], servers: &[("clangd", &[])] },
    Lang {
        name: "cpp",
        id: "cpp",
        exts: &["cpp", "cc", "cxx", "hpp", "hxx", "hh"],
        servers: &[("clangd", &[])],
    },
    Lang { name: "rust", id: "rust", exts: &["rs"], servers: &[("rust-analyzer", &[])] },
    Lang {
        name: "javascript",
        id: "javascript",
        exts: &["js", "mjs", "cjs", "jsx"],
        servers: &[("typescript-language-server", &["--stdio"])],
    },
    Lang {
        name: "typescript",
        id: "typescript",
        exts: &["ts", "tsx"],
        servers: &[("typescript-language-server", &["--stdio"])],
    },
    Lang { name: "go", id: "go", exts: &["go"], servers: &[("gopls", &[])] },
    Lang { name: "lua", id: "lua", exts: &["lua"], servers: &[("lua-language-server", &[])] },
    Lang {
        name: "shellscript",
        id: "shellscript",
        exts: &["sh", "bash", "zsh"],
        servers: &[("bash-language-server", &["start"])],
    },
    Lang { name: "ruby", id: "ruby", exts: &["rb"], servers: &[("solargraph", &["stdio"])] },
    Lang { name: "matlab", id: "matlab", exts: &["m"], servers: &[("matlab-language-server", &["--stdio"])] },
    Lang { name: "json", id: "json", exts: &["json", "jsonc"], servers: &[("vscode-json-language-server", &["--stdio"])] },
    Lang { name: "yaml", id: "yaml", exts: &["yaml", "yml"], servers: &[("yaml-language-server", &["--stdio"])] },
    Lang { name: "toml", id: "toml", exts: &["toml"], servers: &[("taplo", &["lsp", "stdio"])] },
];

fn find(lang: &str) -> Option<&'static Lang> {
    LANGS.iter().find(|l| l.name.eq_ignore_ascii_case(lang))
}

/// The language a path belongs to, by extension.
pub fn lang_of_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    LANGS.iter().find(|l| l.exts.iter().any(|e| e.eq_ignore_ascii_case(ext))).map(|l| l.name)
}

/// The `languageId` a server wants in `didOpen`.
pub fn lang_id_of(lang: &str) -> &'static str {
    find(lang).map(|l| l.id).unwrap_or("plaintext")
}

/// The extensions a language owns, so a config key may be the name or one of them.
pub fn exts_of(lang: &str) -> &'static [&'static str] {
    find(lang).map(|l| l.exts).unwrap_or(&[])
}

/// The servers to try for a language, in order.
pub fn default_servers(lang: &str) -> Vec<(String, Vec<String>)> {
    find(lang)
        .map(|l| l.servers.iter().map(|(p, a)| (p.to_string(), a.iter().map(|s| s.to_string()).collect())).collect())
        .unwrap_or_default()
}

/// Find a program on `PATH`, in `~/lsp/node_modules/.bin`, in `~/.local/bin`, or at an explicit
/// path. npm installs servers as shims (`pyright-langserver.cmd` on Windows), so `.exe`, `.cmd`
/// and `.bat` are looked for too.
pub fn resolve(prog: &str) -> Option<PathBuf> {
    let p = Path::new(prog);
    if p.components().count() > 1 {
        return p.is_file().then(|| p.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = std::env::var("PATH")
        .unwrap_or_default()
        .split(if cfg!(windows) { ';' } else { ':' })
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    let home = liditor_core::config::home_dir();
    if !home.is_empty() {
        dirs.push(Path::new(&home).join("lsp/node_modules/.bin"));
        dirs.push(Path::new(&home).join(".local/bin"));
        dirs.push(Path::new(&home).join(".cargo/bin"));
        dirs.push(Path::new(&home).join("AppData/Roaming/npm"));
        dirs.push(Path::new(&home).join("AppData/Local/Programs"));
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&local).join("Programs"));
        }
        // Python Scripts dirs under LocalAppData/Programs/Python/Python3xx/Scripts
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(local).join("Programs").join("Python");
            if let Ok(rd) = std::fs::read_dir(base) {
                for entry in rd.flatten() {
                    dirs.push(entry.path().join("Scripts"));
                }
            }
        }
    }
    for dir in dirs {
        for name in [prog.to_string(), format!("{prog}.exe"), format!("{prog}.cmd"), format!("{prog}.bat")] {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_lookups() {
        assert_eq!(lang_of_path(Path::new("/p/a.py")), Some("python"));
        assert_eq!(lang_of_path(Path::new("/p/a.m")), Some("matlab"));
        assert_eq!(lang_of_path(Path::new("/p/README.md")), None);
        assert_eq!(lang_id_of("typescript"), "typescript");
        assert_eq!(lang_id_of("nope"), "plaintext");
        assert_eq!(exts_of("rust"), &["rs"]);
        let py = default_servers("python");
        assert_eq!(py[0].0, "pyright-langserver");
        assert_eq!(py[0].1, vec!["--stdio".to_string()]);
        assert!(default_servers("unknown").is_empty());
    }

    #[test]
    fn json_yaml_toml_have_default_servers() {
        assert_eq!(lang_of_path(Path::new("/p/Cargo.toml")), Some("toml"));
        assert_eq!(lang_of_path(Path::new("/p/package.json")), Some("json"));
        assert_eq!(lang_of_path(Path::new("/p/config.yaml")), Some("yaml"));
        assert_eq!(lang_id_of("json"), "json");
        assert_eq!(lang_id_of("toml"), "toml");
        assert_eq!(default_servers("json")[0].0, "vscode-json-language-server");
        assert_eq!(default_servers("toml")[0].0, "taplo");
        assert_eq!(default_servers("toml")[0].1, vec!["lsp".to_string(), "stdio".to_string()]);
        assert_eq!(default_servers("yaml")[0].0, "yaml-language-server");
    }
}
