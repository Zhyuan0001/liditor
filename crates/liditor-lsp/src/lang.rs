//! The language table: which extensions a language owns, its LSP `languageId`, and which
//! servers to try. Adding a language is one row.
//!
//! 中文模块导读（语言与 LSP 服务器映射表）：
//! - `LANGS` 静态表声明 Liditor 内置支持的 15 种语言：内部名称、LSP 协议用的 `languageId`、文件扩展名列表，以及按优先级排列的候选语言服务器命令（例如 Python 依次尝试 `pyright-langserver` → `basedpyright-langserver` → `pylsp`）。
//! - `resolve` 负责在 PATH 与常见安装目录里找到语言服务器的可执行文件实际路径。

use std::path::{Path, PathBuf};

/// A language Liditor can hand to a language server.
#[derive(Clone, Copy, Debug)]
/// 一种语言的静态描述：`name`（界面/内部语言名）、`id`（发给 LSP 的 languageId）、`exts`（关联扩展名）、`servers`（候选 LSP 二进制与默认启动参数，排在前的优先）。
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
/// 根据文件扩展名反查语言名（不区分大小写，例如 `.h` 映射到 `c` 而非 `cpp` 因为表里 `c` 在前）。
pub fn lang_of_path(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    LANGS.iter().find(|l| l.exts.iter().any(|e| e.eq_ignore_ascii_case(ext))).map(|l| l.name)
}

/// The `languageId` a server wants in `didOpen`.
/// 把内部语言名映射为 LSP `languageId`（多数相同，如 `shellscript` 对应 sh）；未知语言回退 `"plaintext"`。
pub fn lang_id_of(lang: &str) -> &'static str {
    find(lang).map(|l| l.id).unwrap_or("plaintext")
}

/// The extensions a language owns, so a config key may be the name or one of them.
pub fn exts_of(lang: &str) -> &'static [&'static str] {
    find(lang).map(|l| l.exts).unwrap_or(&[])
}

/// The servers to try for a language, in order.
/// 返回某语言的内置候选服务器列表 `(程序名, 参数列表)`；配合 `[lsp]` 用户配置和 `LIDITOR_LSP` 环境变量做三级覆盖。
pub fn default_servers(lang: &str) -> Vec<(String, Vec<String>)> {
    find(lang)
        .map(|l| l.servers.iter().map(|(p, a)| (p.to_string(), a.iter().map(|s| s.to_string()).collect())).collect())
        .unwrap_or_default()
}

/// Find a program on `PATH`, in `~/lsp/node_modules/.bin`, in `~/.local/bin`, or at an explicit
/// path. npm installs servers as shims (`pyright-langserver.cmd` on Windows), so `.exe`, `.cmd`
/// and `.bat` are looked for too.
/// 把服务器程序名解析成真实可执行文件路径。若参数本身包含路径分隔符（用户给了具体路径）直接检查存在性；否则在 PATH 各目录以及常见开发工具目录中查找。
/// 跨平台细节：按平台选 PATH 分隔符（Windows `;`、Linux/macOS `:`）；额外搜索 `~/lsp/node_modules/.bin`（本项目的 node LSP 安装位置）、`~/.cargo/bin`（rust-analyzer）、Windows 的 npm 全局目录 `AppData/Roaming/npm` 与 Python `Scripts` 目录；Windows 下候选文件名依次尝试无后缀、`.exe`、`.cmd`、`.bat`。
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
        // Windows 的 npm 包安装的全局命令通常是 `.cmd` 批处理包装脚本，只搜 `.exe` 会漏掉 pyright/typescript-language-server，所以后缀四种都要试。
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
