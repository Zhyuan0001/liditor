# Rune patches (pinned rev `f118ed6f0aa1920ee2f3f773f9ad4f600658bff9`)

Language: English (current) | [简体中文](./README.md)

Liditor consumes a sibling `../rune` checkout as a path dependency. Our minimal changes to Rune live
in this directory as `git apply`-able patch files, applied to `../rune` by
`scripts/apply-rune-patches.sh` (identically in local dev and CI) — never by hand-editing the
checkout. When upgrading Rune's pinned revision, if patch context no longer matches, the script fails
loudly instead of silently skipping.

| Patch | Purpose |
|---|---|
| `0001-code-editor-original-line-numbers.patch` | Maps visible display lines back to original model line numbers in `rune-kit::CodeEditor`'s gutter via `TextEdit::model_index` when display transforms (folds/replacements) exist, so line numbers stay consistent with the document after folding; gutter width is sized by the largest line number. |
| `0002-editor-gutter-folds-and-pointer-multicursor.patch` | Adds `FoldMarker` / `folds()` / `on_fold_toggle()` to `rune-kit::CodeEditor` (clickable gutter fold arrows ▾/▸ on foldable header lines while preserving original line number mapping), and adds `Alt+Click` extra caret/selection and `Shift+Alt+Drag` column (box) selection to `rune`'s text input (`click.rs`: `column_carets`). |
| `0003-code-editor-gutter-change-marks.patch` | Adds `ChangeMark` / `change_marks()` to `rune-kit::CodeEditor` to paint 3pt colored change bars along the left edge of the gutter for specified model lines (Git added/modified/deleted markers), respecting folded model-line mapping. |
| `0004-x11-self-drawn-titlebar.patch` | Makes windows with `App::titlebar` use Rune's self-drawn window frame on X11 by default: removes window-manager decorations, lets Rune draw caption buttons and edge-resize bands, with `.window_drag()` drag and double-click maximize working; set `RUNE_LINUX_FRAME=0` to keep the native frame. Wayland logic unchanged. |
| `0005-code-editor-seamless-gutter.patch` | Removes the separate `layer_01` background and right vertical divider from `rune-kit::CodeEditor`'s gutter so line numbers share the editor's background color seamlessly (VS Code/Winc style); active-line highlight still spans both gutter and editor. |
| `0006-code-editor-scroll-offset-callback.patch` | Adds `on_vertical_scroll(\|offset, max, viewport\|)` to `rune-kit::CodeEditor` so the internal scroll position is reported via `on_scroll_offset` to the app (drives the code minimap's viewport indicator without rebuilding the view). |
| `0007-syntax-token-kind-mapping.patch` | Fixes `rune-kit::syntax`'s token → `Syntax` mapping: `boolean` / `label` / `variable.special` map to `Keyword`, `namespace` / `variant` map to `Type`, `string.escape` / `string.special` stay in `String`, and `constant` maps to `Attribute` (the theme's `constant` role) instead of treating all of them as `Number`; Liditor's `SyntaxTheme` mapping uses these roles. |
| `0008-math-warmup-and-transient-retry.patch` | Fixes occasional cold-start math failures getting cached as `Failed` forever: the `rune-math` worker warms the guest instance and font raster caches before receiving its first job (cold instantiation + font load measured 160–970 ms vs ~4 ms warm); each formula gets a 500 ms wall budget on the warm instance, deterministic errors (syntax, fuel trap, bad wire) fail fast into `Failed` without retries, while transient wall-budget breaches or instance-allocation failures drop the `Store` and retry with backoff up to 3 attempts; `clear_bitmaps` once all windows rest now also clears `Failed` (keeping `Pending` jobs) so reopening a preview retries cleanly; adds public `rune_kit::math::pending_count()` for headless `--settle` readiness predicates. |

Applying and verifying:

```sh
bash scripts/setup-rune.sh        # check out the pinned rev and apply this directory's patches
bash scripts/apply-rune-patches.sh ../rune
```
