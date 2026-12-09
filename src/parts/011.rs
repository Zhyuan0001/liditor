fn open_find(s: &mut App, tx: &mut Tx, replace: bool) {
    let mut input = TextEdit::new(String::new());
    input.set_single_line(true);
    let repl = if replace {
        let mut r = TextEdit::new(String::new());
        r.set_single_line(true);
        Some(r)
    } else {
        None
    };
    s.find = Some(Find { input, index: 0, matches: Vec::new(), replace: repl });
    tx.focus("find-input", false);
}

fn pick_file(s: &mut App, tx: &mut Tx) {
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

fn pick_folder(s: &mut App, tx: &mut Tx) {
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
    /// Point the sidebar and the buffer list at another directory without restarting the window.
    /// LSP is dropped: it was initialized for the old root, and silently feeding it paths from a
    /// different tree would be worse than running without diagnostics until the next launch.
    fn switch_root(&mut self, dir: PathBuf) {
        if !dir.is_dir() {
            self.note = format!("not a folder: {}", dir.to_string_lossy());
            return;
        }
        self.root = dir;
        self.files.clear();
        scan(&self.root, 2, &mut self.files);
        self.docs.clear();
        self.active = 0;
        self.find = None;
        self.search = None;
        self.palette = None;
        self.close_armed = None;
        self.problems_open = false;
        self.lsp = None;
        let first = self
            .files
            .iter()
            .find(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
            .or(self.files.first())
            .cloned();
        match first {
            Some(p) => self.open(p),
            None => self.new_doc(),
        }
        self.note = format!(
            "opened {} ({} text files)",
            self.root.file_name().and_then(|n| n.to_str()).unwrap_or("folder"),
            self.files.len()
        );
        self.save_session();
    }
}


