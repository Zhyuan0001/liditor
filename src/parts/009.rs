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

fn main() {
    rune::run(AppSpec::<App> {
        scenes: &[],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("editor-lite", (1180.0, 900.0), init, view)
    });
}
