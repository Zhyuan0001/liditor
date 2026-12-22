//! Workspace file enumeration and include/exclude glob filters.
//!
//! Traversal uses the `ignore` walker so nested `.gitignore` files, hidden entries and the usual
//! build-output directories are honored the way command-line tools honor them.
//!
//! 中文模块导读（工作区文件遍历与 glob 过滤）：
//! - 基于 `ignore` crate（ripgrep 同款目录遍历器）扫描工作区文件，自动尊重嵌套 `.gitignore`、跳过隐藏文件和 `target`/`node_modules`/`.git`，因此 `Ctrl+P` 快速打开不会列出构建产物。
//! - `GlobFilter` 封装项目搜索框里的 include / exclude 规则（兼容 VS Code 语法），支持逗号分隔和 `!` 排除前缀。

use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;

/// Walk `root` and return regular files, sorted, skipping hidden entries, `.gitignore`-matched
/// paths and the `target` / `node_modules` / `.git` directories. `max_depth` is passed to the
/// walker (0 = the root itself). At most `max_files` paths are returned.
/// 遍历 `root` 下符合 Git 忽略规则的普通文件并排序返回。
/// 参数：`max_files` 是数量上限（防超大目录卡死 UI）；`max_depth` 限制递归深度（0 表示只看根目录本身）。
pub fn walk_files(root: &Path, max_files: usize, max_depth: Option<usize>) -> Vec<PathBuf> {
    if max_files == 0 || !root.is_dir() {
        return Vec::new();
    }
    // 配置 `ignore` 遍历器：`hidden(true)` 表示跳过隐藏文件；`require_git(false)` 让非 Git 仓库目录也照样应用 `.gitignore`；`follow_links(false)` 不跟随符号链接防止目录环路死循环。
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(true)
        .parents(false)
        .require_git(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .ignore(false)
        .follow_links(false);
    if let Some(d) = max_depth {
        builder.max_depth(Some(d));
    }
    builder.filter_entry(|entry| {
        if entry.depth() == 0 {
            return true;
        }
        let Some(name) = entry.file_name().to_str() else { return true };
        !matches!(name, "target" | "node_modules" | ".git")
    });
    let mut out = Vec::new();
    for entry in builder.build().flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        out.push(entry.into_path());
        if out.len() >= max_files {
            break;
        }
    }
    out.sort();
    out
}

/// An include/exclude glob filter parsed from the two search boxes of the project search panel.
/// Comma-separated entries; an entry starting with `!` in the include box is treated as an
/// exclusion, matching VS Code's include/exclude fields. Patterns without a `/` match at any
/// depth; a trailing `/` means "everything under this directory".
#[derive(Clone, Debug)]
pub struct GlobFilter {
    include: Option<GlobSet>,
    exclude: GlobSet,
    include_raw: String,
    exclude_raw: String,
}

impl Default for GlobFilter {
    fn default() -> Self {
        GlobFilter { include: None, exclude: GlobSet::empty(), include_raw: String::new(), exclude_raw: String::new() }
    }
}

impl GlobFilter {
    /// 把逗号分隔的两个字符串解析成编译好的 `GlobSet`：include 框里以 `!` 开头的规则会自动挪到排除集合（与 VS Code 行为一致）。
    pub fn new(include: &str, exclude: &str) -> GlobFilter {
        let mut inc = Vec::new();
        let mut exc = Vec::new();
        for raw in include.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(rest) = raw.strip_prefix('!') {
                if !rest.trim().is_empty() {
                    exc.push(rest.trim().to_string());
                }
            } else {
                inc.push(raw.to_string());
            }
        }
        for raw in exclude.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            exc.push(raw.to_string());
        }
        let include = build_set(&inc);
        let exclude = build_set(&exc).unwrap_or_else(GlobSet::empty);
        GlobFilter {
            include_raw: inc.join(", "),
            exclude_raw: exc.join(", "),
            include,
            exclude,
        }
    }

    /// A filter that accepts every path.
    pub fn all() -> GlobFilter {
        GlobFilter::default()
    }

    pub fn is_empty(&self) -> bool {
        self.include.is_none() && self.exclude_raw.is_empty()
    }

    pub fn include_patterns(&self) -> &str {
        &self.include_raw
    }

    pub fn exclude_patterns(&self) -> &str {
        &self.exclude_raw
    }

    /// Whether `rel_path` (relative to the workspace root, `/` separators) passes the filter.
    /// 判断一个相对路径是否通过过滤：先查排除集（命中即拒），再查包含集（未设置包含集则默认全收）。路径分隔符统一转成 `/` 以兼容 Windows。
    pub fn matches(&self, rel_path: &str) -> bool {
        let rel = rel_path.replace('\\', "/");
        if self.exclude.is_match(&rel) || self.exclude.is_match(basename(&rel)) {
            return false;
        }
        match &self.include {
            Some(set) => set.is_match(&rel) || set.is_match(basename(&rel)),
            None => true,
        }
    }
}

fn basename(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// 把用户输入的简化 glob 转成标准 glob 语义：`foo/`（目录结尾）补 `**` 表示其下所有文件；不含 `/` 的模式（如 `*.rs`）自动加前缀 `**/` 使其匹配任意深度。
fn normalize_pattern(p: &str) -> String {
    let mut pat = p.trim().replace('\\', "/");
    if let Some(rest) = pat.strip_prefix("./") {
        pat = rest.to_string();
    }
    if pat.ends_with('/') {
        pat.push_str("**");
    }
    if !pat.contains('/') {
        pat = format!("**/{pat}");
    }
    pat
}

fn build_set(patterns: &[String]) -> Option<GlobSet> {
    if patterns.is_empty() {
        return None;
    }
    let mut builder = GlobSetBuilder::new();
    let mut any = false;
    for raw in patterns {
        let pat = normalize_pattern(raw);
        if let Ok(glob) = GlobBuilder::new(&pat).literal_separator(false).backslash_escape(false).build() {
            builder.add(glob);
            any = true;
        }
    }
    if !any {
        return None;
    }
    builder.build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn include_and_exclude_globs() {
        let f = GlobFilter::new("*.rs, src/**/*.ts", "target/, **/generated/**");
        assert!(f.matches("src/app.rs"));
        assert!(f.matches("deep/dir/lib.rs"));
        assert!(f.matches("src/ui/panel.ts"));
        assert!(!f.matches("README.md"));
        assert!(!f.matches("target/debug/foo.rs"));
        assert!(!f.matches("src/generated/x.ts"));

        let none = GlobFilter::all();
        assert!(none.is_empty());
        assert!(none.matches("anything/at/all.txt"));

        let only_exclude = GlobFilter::new("!dist/", "*.lock");
        assert!(only_exclude.matches("src/main.rs"));
        assert!(!only_exclude.matches("dist/app.js"));
        assert!(!only_exclude.matches("Cargo.lock"));
    }

    #[test]
    fn walks_and_honors_gitignore() {
        let root = std::env::temp_dir().join(format!("liditor-glob-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src/nested")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
        std::fs::write(root.join("src/a.rs"), "a").unwrap();
        std::fs::write(root.join("src/nested/b.rs"), "b").unwrap();
        std::fs::write(root.join("ignored.txt"), "x").unwrap();
        std::fs::write(root.join(".hidden/h.rs"), "h").unwrap();
        std::fs::write(root.join("target/t.rs"), "t").unwrap();

        let files = walk_files(&root, 100, None);
        let names: Vec<String> = files
            .iter()
            .map(|p| p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(names, vec!["src/a.rs".to_string(), "src/nested/b.rs".to_string()]);
        let limited = walk_files(&root, 1, None);
        assert_eq!(limited.len(), 1);
        let shallow = walk_files(&root, 100, Some(2));
        assert_eq!(shallow.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}
