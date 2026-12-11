//! Key dispatch (`on_key`)

use super::*;

pub(crate) fn key_matches(e: &KeyEvent, combo: &str) -> bool {
    let mut want = combo.split('+').map(|p| p.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    let key = want.pop().unwrap_or_default();
    let ctrl = want.iter().any(|m| m == "ctrl");
    let shift = want.iter().any(|m| m == "shift");
    let alt = want.iter().any(|m| m == "alt");
    let name = match &e.key {
        // A space press arrives as the text " "; shortcuts and scripts name it "space".
        Key::Text(t) if t == " " => "space".into(),
        Key::Text(t) => t.to_ascii_lowercase(),
        Key::Escape => "esc".into(),
        Key::Enter => "enter".into(),
        Key::Tab => "tab".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        _ => return false,
    };
    let named = match name.as_str() {
        "esc" => key == "escape" || key == "esc",
        "enter" => key == "enter" || key == "return",
        _ => key == name,
    };
    named && e.mods.ctrl == ctrl && e.mods.shift == shift && e.mods.alt == alt
}

pub(crate) fn on_key(s: &mut App, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.menu.is_some() && matches!(e.key, Key::Escape) {
        s.menu = None;
        return true;
    }
    let mut custom = None;
    for (combo, action) in &s.config.keys {
        if key_matches(e, combo) { custom = Some(action.clone()); break; }
    }
    if let Some(action) = custom {
        s.run_command(&action, tx);
        return true;
    }
    if matches!(e.key, Key::Tab) && !e.mods.ctrl && !e.mods.alt && s.completion_open == false
        && s.find.is_none() && s.search.is_none() && s.palette.is_none() && s.goto.is_none()
        && s.save_as.is_none() && s.fs_prompt.is_none() && (!s.vim || s.vim_mode == VimMode::Insert) {
        let width = s.config.tab_width.max(1);
        let col = s.docs[s.active].edit.text[..s.docs[s.active].edit.focus.min(s.docs[s.active].edit.text.len())]
            .rsplit('\n').next().unwrap_or("").chars().count();
        if e.mods.shift {
            let d = &mut s.docs[s.active];
            let start = d.edit.text[..d.edit.focus].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let mut n = 0;
            while n < width && d.edit.text[start + n..].starts_with(' ') { n += 1; }
            if n > 0 { d.edit.set_selection(start, start + n); d.edit.insert(""); d.dirty = true; }
        } else {
            let spaces = width - col % width;
            let d = &mut s.docs[s.active];
            d.edit.insert(&" ".repeat(spaces));
            d.dirty = d.edit.text != d.saved;
        }
        return true;
    }
    let typed_v = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("v"));
    if (e.is_command('v') || typed_v) && e.mods.alt {
        s.vim = !s.vim;
        s.vim_mode = if s.vim { VimMode::Normal } else { VimMode::Insert };
        s.vim_count = 0;
        s.vim_pending = None;
        s.note = format!("vim mode {}", if s.vim { "on" } else { "off" });
        return true;
    }
    let typed_g = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("g"));
    if (e.is_command('g') || typed_g) && !e.mods.shift && !e.mods.alt {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        s.goto = Some(input);
        tx.focus("goto-input", false);
        return true;
    }
    if (e.mods.cmd || e.mods.ctrl || e.mods.logo) && e.mods.alt {
        let aa = e.is_command('a') || matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("a"));
        if aa {
            s.cycle_aa();
            return true;
        }
        let hit = e.is_command('f')
            || matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("f"));
        if hit {
            s.mono = (s.mono + 1) % MONO_PICKS.len();
            tx.set_font_families(SANS, MONO_PICKS[s.mono].1);
            return true;
        }
    }
    if let Key::Function(8) = e.key {
        let list = s.diag_list();
        if !list.is_empty() {
            let next = match (s.problem_at, e.mods.shift) {
                (None, false) => 0,
                (None, true) => list.len() - 1,
                (Some(cur), false) => (cur + 1) % list.len(),
                (Some(cur), true) => (cur + list.len() - 1) % list.len(),
            };
            s.goto_diag(next);
            tx.focus("editor", false);
        }
        return true;
    }
    // A letter typed into an overlay input (the `:` line, find, the palette, …) belongs to
    // that input. Run as a normal-mode command it would let `/` steal the focus, `u` undo,
    // `dd` delete a line and `p` paste while a pattern or a path is being typed.
    if s.vim && !s.typing_in_overlay() && s.vim_cmd(e, tx) {
        return true;
    }
    let typed_m = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("m"));
    if (e.is_command('m') || typed_m) && e.mods.shift {
        s.problems_open = !s.problems_open;
        s.problem_at = None;
        return true;
    }
    if e.is_command('r') && e.mods.shift {
        let i = s.active;
        if s.docs.get(i).map(|d| d.dirty).unwrap_or(false) {
            s.note = "unsaved changes; not reloading".into();
        } else {
            s.reload_from_disk(i);
        }
        return true;
    }
    if e.is_command('h') {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        let mut repl = TextEdit::new(String::new());
        repl.set_single_line(true);
        s.find = Some(Find::new(true));
        tx.focus("find-input", false);
        return true;
    }
    if e.is_command('p') {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        s.palette = Some(Palette { input, index: 0, commands: e.mods.shift });
        tx.focus("palette-input", false);
        return true;
    }
    let typed_f = matches!(&e.key, Key::Text(t) if (e.mods.cmd || e.mods.ctrl) && t.eq_ignore_ascii_case("f"));
    if (e.is_command('f') || typed_f) && !e.mods.alt {
        let mut input = TextEdit::new(String::new());
        input.set_single_line(true);
        if e.mods.shift {
            s.search = Some(Search::new());
            tx.focus("search-input", false);
        } else {
            s.find = Some(Find::new(false));
            tx.focus("find-input", false);
        }
        return true;
    }
    if e.is_command('o') {
        if e.mods.shift {
            pick_folder(s, tx);
        } else {
            pick_file(s, tx);
        }
        return true;
    }
    if let Key::Function(1) = e.key {
        s.help_open = !s.help_open;
        return true;
    }
    if s.completion_open {
        match e.key {
            Key::Enter | Key::Tab => { s.accept_completion(s.completion_idx); return true; }
            Key::Up => { s.move_completion(-1); return true; }
            Key::Down => { s.move_completion(1); return true; }
            Key::Escape => { s.completion_open = false; s.completions.clear(); return true; }
            _ => {}
        }
    }
    if let Key::Escape = e.key {
        if s.hover.is_some() { s.hover = None; return true; }
    }
    if e.is_command('s') && e.mods.shift {
        open_save_as(s, tx);
        return true;
    }
    if let Key::Function(12) = e.key {
        s.request_definition();
        return true;
    }
    if e.is_command('k') && !e.mods.shift {
        s.request_hover();
        return true;
    }
    if e.is_command(' ') {
        s.request_completion();
        return true;
    }
    if e.is_command('v') && e.mods.shift && !e.mods.alt {
        tx.read_clipboard(|s: &mut App, content, _tx| {
            let text = content.text().to_string();
            if !text.is_empty() {
                let d = &mut s.docs[s.active];
                let (a, b) = d.edit.range();
                d.edit.set_selection(a.min(b), a.max(b));
                d.edit.insert(&text);
                d.dirty = d.edit.text != d.saved;
                s.note = "pasted from clipboard".into();
            }
        });
        return true;
    }
    if e.mods.alt && !e.mods.shift {
        if let Key::Left = e.key { s.nav_back(); return true; }
        if let Key::Right = e.key { s.nav_forward(); return true; }
        if let Key::Up = e.key { s.move_current_line(-1); return true; }
        if let Key::Down = e.key { s.move_current_line(1); return true; }
    }
    if e.mods.alt && e.mods.shift {
        if let Key::Down = e.key { s.duplicate_current_line(); return true; }
    }
    if e.is_command('d') && !e.mods.shift {
        s.select_next_occurrence();
        return true;
    }
    if e.is_command('\\') {
        s.toggle_split();
        return true;
    }
    if e.is_command('s') {
        s.save();
        return true;
    }
    if e.is_command('e') {
        s.preview = !s.preview;
        return true;
    }
    if e.is_command('t') {
        s.look = s.look.next();
        return true;
    }
    if e.is_command('=') || e.is_command('+') {
        s.zoom = (s.zoom + 0.1).clamp(0.7, 2.0);
        return true;
    }
    if e.is_command('-') {
        s.zoom = (s.zoom - 0.1).clamp(0.7, 2.0);
        return true;
    }
    if e.is_command('0') {
        s.zoom = 1.0;
        return true;
    }
    if e.mods.alt {
        if let Key::Text(t) = &e.key {
            if t.eq_ignore_ascii_case("z") {
                s.wrap = !s.wrap;
                return true;
            }
        }
    }
    if e.is_command('w') {
        let i = s.active;
        s.close(i);
        return true;
    }
    if e.is_command('n') {
        s.new_doc();
        return true;
    }
    false
}
