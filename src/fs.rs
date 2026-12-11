//! The project file tree, file pickers and the new/rename/delete prompts

use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum FsKind { NewFile, NewDir, Rename, Delete }

pub(crate) struct FsPrompt {
    pub(crate) kind: FsKind,
    pub(crate) input: TextEdit,
    pub(crate) target: PathBuf,
}

/// 侧栏收哪些文件：凡 Highlighter 认识的语言都收，另加几个纯文本扩展名；
/// `.m` 要先读个头几 KB 判断是 MATLAB 还是 Objective-C。
pub(crate) fn is_text_file(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("m") {
        // MATLAB 与 Objective-C 都会用 .m：能按 UTF-8 读出来就收进侧栏，语言再按内容认。
        let small = std::fs::metadata(p).map(|m| m.len() < 2 << 20).unwrap_or(false);
        return small && std::fs::read_to_string(p).is_ok();
    }
    if ext.eq_ignore_ascii_case("mat") {
        return false; // MAT 是二进制数据文件，不是源码
    }
    if matches!(ext, "txt" | "lock" | "mermaid" | "csv" | "log" | "env") {
        return true;
    }
    rune_kit::syntax::lang_for_path(&p.to_string_lossy()).is_some()
}

pub(crate) fn scan(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth == 0 || out.len() >= 600 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if out.len() >= 600 {
            return;
        }
        if p.is_dir() {
            let hidden = p
                .file_name()
                .map(|n| n.to_string_lossy().starts_with('.') || n == "target" || n == "node_modules" || n == ".git")
                .unwrap_or(true);
            if !hidden {
                scan(&p, depth - 1, out);
            }
        } else if is_text_file(&p) {
            out.push(p);
        }
    }
}

pub(crate) fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

pub(crate) fn pretty(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .to_string()
}

pub(crate) fn pick_file(s: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Open file".into(),
        directory: Some(s.root.clone()),
        ..Default::default()
    };
    tx.open_file(options, |s: &mut App, result, _| match result {
        Ok(Some(path)) => {
            s.open(path);
            s.note = "opened file".into();
        }
        Ok(None) => {}
        Err(e) => s.note = format!("open failed: {e}"),
    });
}

pub(crate) fn pick_folder(s: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Open folder".into(),
        directory: Some(s.root.clone()),
        ..Default::default()
    };
    tx.open_folder(options, |s: &mut App, result, _| match result {
        Ok(Some(dir)) => s.switch_root(dir),
        Ok(None) => {}
        Err(e) => s.note = format!("open folder failed: {e}"),
    });
}

impl App {
    pub(crate) fn refresh_files(&mut self) {
        let old = std::mem::take(&mut self.files);
        let mut fresh = Vec::new();
        scan(&self.root, 4, &mut fresh);
        if fresh != old {
            self.files = fresh;
        } else {
            self.files = old;
        }
    }
}

impl App {
    pub(crate) fn open_fs_prompt(&mut self, kind: FsKind, target: PathBuf, default: &str, tx: &mut Tx) {
        let mut input = TextEdit::new(default.to_string());
        input.set_single_line(true);
        input.set_caret(default.len());
        self.fs_prompt = Some(FsPrompt { kind, input, target });
        tx.focus("fs-input", false);
    }
}

impl App {
    pub(crate) fn close_fs_prompt(&mut self, tx: &mut Tx) {
        self.fs_prompt = None;
        tx.focus("editor", false);
    }
}

impl App {
    pub(crate) fn apply_fs_prompt(&mut self, tx: &mut Tx) {
        let Some(p) = self.fs_prompt.take() else { return };
        let name = p.input.text.trim().to_string();
        if name.is_empty() { return; }
        match p.kind {
            FsKind::NewFile | FsKind::NewDir => {
                let path = p.target.join(&name);
                let ok = if p.kind == FsKind::NewFile {
                    if path.exists() { false } else { std::fs::write(&path, "").is_ok() }
                } else {
                    std::fs::create_dir_all(&path).is_ok()
                };
                if ok {
                    self.tree_expanded.insert(p.target.clone());
                    self.refresh_files();
                    if p.kind == FsKind::NewFile { self.open(path.clone()); self.tree_sel = Some(path); }
                    self.note = format!("created {name}");
                    self.save_session();
                } else {
                    self.note = format!("cannot create {name} (exists?)");
                }
            }
            FsKind::Rename => {
                if let Some(parent) = p.target.parent() {
                    let path = parent.join(&name);
                    match std::fs::rename(&p.target, &path) {
                        Ok(()) => {
                            for d in &mut self.docs {
                                if d.path.as_deref() == Some(p.target.as_path()) {
                                    d.path = Some(path.clone());
                                    d.name = name.clone();
                                }
                            }
                            self.tree_sel = Some(path);
                            self.refresh_files();
                            self.save_session();
                            self.note = format!("renamed to {name}");
                        }
                        Err(e) => self.note = format!("rename failed: {e}"),
                    }
                }
            }
            FsKind::Delete => {
                let res = if p.target.is_dir() { std::fs::remove_dir_all(&p.target) } else { std::fs::remove_file(&p.target) };
                match res {
                    Ok(()) => {
                        self.docs.retain(|d| d.path.as_deref() != Some(p.target.as_path()));
                        if self.docs.is_empty() { self.new_doc(); }
                        self.active = self.active.min(self.docs.len() - 1);
                        self.tree_sel = None;
                        self.refresh_files();
                        self.save_session();
                        self.note = "deleted".into();
                    }
                    Err(e) => self.note = format!("delete failed: {e}"),
                }
            }
        }
        tx.focus("editor", false);
    }
}

pub(crate) fn tree_button<F>(key: &str, label: &str, t: &tok::Theme, f: F) -> El
where
    F: Fn(&mut App, &mut Tx) + 'static,
{
    el()
        .key(key)
        .role("button")
        .label(label)
        .h(20.0)
        .padding(5.0)
        .radius(4.0)
        .center()
        .fill(t.control_off)
        .hover_fill(t.card)
        .child(text(label).font(type_::SECTION).color(t.text_secondary))
        .on_press_tx(f)
}

pub(crate) fn tree_dir(s: &App, dir: &Path, t: &tok::Theme, depth: usize) -> El {
    let mut list = col().w_full().gap(1.0);
    if depth > 12 { return list; }
    let Ok(rd) = std::fs::read_dir(dir) else { return list };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort_by(|a, b| {
        let ad = a.is_dir();
        let bd = b.is_dir();
        bd.cmp(&ad).then_with(|| a.file_name().cmp(&b.file_name()))
    });
    let mut shown = 0usize;
    for p in entries {
        if shown >= 300 { break; }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') || name == "target" || name == "node_modules" { continue; }
        let selected = s.tree_sel.as_deref() == Some(p.as_path());
        if p.is_dir() {
            let expanded = s.tree_expanded.contains(&p);
            let mark = if expanded { "▾" } else { "▸" };
            let path = p.clone();
            let mut row = row()
                .key(format!("tree-dir-{}", p.to_string_lossy()))
                .w_full()
                .h(24.0)
                .items_center()
                .gap(4.0)
                .padding(if depth == 0 { 4.0 } else { 4.0 + depth as f32 * 10.0 })
                .radius(4.0)
                .fill(if selected { t.control_off } else { t.bg })
                .child(text(mark).font(type_::SECTION).color(t.text_secondary))
                .child(text(&name).font(type_::LABEL).color(if selected { t.text } else { t.text_secondary }))
                .on_press(move |s: &mut App| {
                    s.tree_sel = Some(path.clone());
                    if s.tree_expanded.contains(&path) {
                        s.tree_expanded.remove(&path);
                    } else {
                        s.tree_expanded.insert(path.clone());
                    }
                });
            list = list.child(row);
            if expanded {
                list = list.child(tree_dir(s, &p, t, depth + 1));
            }
            shown += 1;
        } else if is_text_file(&p) {
            let path = p.clone();
            let open = s.docs.iter().any(|d| d.path.as_deref() == Some(path.as_path()));
            list = list.child(
                row()
                    .key(format!("tree-file-{}", p.to_string_lossy()))
                    .w_full()
                    .h(24.0)
                    .items_center()
                    .gap(4.0)
                    .padding(if depth == 0 { 4.0 } else { 4.0 + depth as f32 * 10.0 })
                    .radius(4.0)
                    .fill(if selected || open { t.control_off } else { t.bg })
                    .child(text("·").font(type_::SECTION).color(t.text_secondary))
                    .child(text(&name).font(type_::LABEL).color(if open { t.text } else { t.text_secondary }))
                    .on_press(move |s: &mut App| s.open(path.clone())),
            );
            shown += 1;
        }
    }
    list
}

pub(crate) fn save_as_view(s: &App, t: &tok::Theme) -> El {
    let input = s.save_as.as_ref().unwrap();
    col()
        .grow(1.0)
        .h_full()
        .fill(t.bg)
        .padding(60.0)
        .items_center()
        .child(
            col()
                .w(620.0)
                .gap(8.0)
                .padding(14.0)
                .radius(10.0)
                .fill(t.card)
                .child(text("SAVE AS").font(type_::SECTION).color(t.text_secondary))
                .child(
                    text_input(input, type_::MONO_CAPTION)
                        .key("save-as-input")
                        .single_line()
                        .grow(1.0)
                        .h(28.0)
                        .color(t.text)
                        .placeholder("path relative to the project, or an absolute path", t.text_secondary)
                        .on_edit(|s: &mut App| s.save_as.as_mut().unwrap())
                        .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                            Key::Enter => {
                                let path = s.save_as.as_ref().map(|i| i.text.trim().to_string()).unwrap_or_default();
                                let path = if Path::new(&path).is_absolute() { PathBuf::from(&path) } else { s.root.join(&path) };
                                s.save_path(path);
                                tx.focus("editor", false);
                                true
                            }
                            Key::Escape => { s.save_as = None; tx.focus("editor", false); true }
                            _ => false,
                        }),
                )
                .child(text("enter saves · esc cancels").font(type_::SECTION).color(t.text_secondary)),
        )
}

pub(crate) fn fs_prompt_view(s: &App, t: &tok::Theme) -> El {
    let Some(p) = s.fs_prompt.as_ref() else { return el() };
    let (title, hint) = match p.kind {
        FsKind::NewFile => ("NEW FILE", "name in the selected folder"),
        FsKind::NewDir => ("NEW FOLDER", "name in the selected folder"),
        FsKind::Rename => ("RENAME", "new name"),
        FsKind::Delete => ("DELETE", "this cannot be undone"),
    };
    let target = p.target.to_string_lossy().to_string();
    let body = col()
        .w(520.0)
        .gap(8.0)
        .padding(14.0)
        .radius(10.0)
        .fill(t.card)
        .child(text(title).font(type_::SECTION).color(t.text_secondary))
        .child(text(if p.kind == FsKind::Delete { format!("delete {target}?") } else { format!("{}: {target}", title.to_lowercase()) }).font(type_::LABEL).color(t.text))
        .child(text(hint).font(type_::SECTION).color(t.text_secondary));
    let body = if p.kind == FsKind::Delete {
        body.child(
            row().gap(8.0).justify_end()
                .child(el().key("fs-confirm").h(26.0).padding(9.0).radius(5.0).center().fill(t.control_off).child(text("delete").font(type_::SECTION).color(t.text)).on_press_tx(|s: &mut App, tx: &mut Tx| s.apply_fs_prompt(tx)))
                .child(el().key("fs-cancel").h(26.0).padding(9.0).radius(5.0).center().fill(t.control_off).child(text("cancel").font(type_::SECTION).color(t.text_secondary)).on_press_tx(|s: &mut App, tx: &mut Tx| s.close_fs_prompt(tx))),
        )
    } else {
        body.child(
            text_input(&p.input, type_::MONO_CAPTION)
                .key("fs-input")
                .single_line()
                .grow(1.0)
                .h(28.0)
                .color(t.text)
                .placeholder("name", t.text_secondary)
                .on_edit(|s: &mut App| &mut s.fs_prompt.as_mut().unwrap().input)
                .on_input_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
                    Key::Enter => { s.apply_fs_prompt(tx); true }
                    Key::Escape => { s.close_fs_prompt(tx); true }
                    _ => false,
                }),
        )
    };
    col().grow(1.0).h_full().fill(t.bg).padding(60.0).items_center().child(body)
}

pub(crate) fn open_save_as(s: &mut App, tx: &mut Tx) {
    let default = s.docs.get(s.active).and_then(|d| d.path.as_ref()).map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| s.root.join("untitled.md").to_string_lossy().to_string());
    let mut input = TextEdit::new(default);
    input.set_single_line(true);
    input.set_caret(input.text.len());
    s.save_as = Some(input);
    tx.focus("save-as-input", false);
}
