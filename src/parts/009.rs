fn main() {
    rune::run(AppSpec::<App> {
        scenes: &[],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("editor-lite", (1180.0, 900.0), init, view)
    });
}

