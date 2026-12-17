use super::*;
use ghostty_vt::{Config, SelectionType, Term};

#[test]
fn wide_selection_cursor_and_copy_use_the_same_geometry() {
    let mut term = Term::new(4, 3, Config::default());
    term.advance("abc界\u{301}x".as_bytes());
    let rows = term.viewport_rows();
    let wide = Point::new(Line(1), Column(0));
    let tail = Point::new(Line(1), Column(1));
    assert_eq!(cursor_span(&rows[1], wide.column), (wide.column, 2));
    assert_eq!(cursor_span(&rows[1], tail.column), (wide.column, 2));
    assert_eq!(cursor_span(&rows[1], Column(2)), (Column(2), 1));
    for selected in [wide, tail, Point::new(Line(0), Column(3))] {
        term.start_selection(SelectionType::Simple, selected, Side::Left);
        term.update_selection(selected, Side::Right);
        let selection = term.selection_range().unwrap();
        assert!(is_selected(&selection, wide, true, &rows, 1));
        assert!(!is_selected(&selection, Point::new(Line(1), Column(2)), false, &rows, 1));
        assert_eq!(term.selection_to_string().as_deref(), Some("界\u{301}"));
    }
}

#[test]
fn shaping_keeps_the_terminal_columns_and_breaks_invalid_joins() {
    let mut term = Term::new(60, 2, Config::default());
    let sample = "❯∅❄е\u{301}界🚀X=>=  >";
    term.advance(sample.as_bytes());
    let rows = term.viewport_rows();
    let mut line = RowText::default();
    let color = rgba(255, 255, 255);
    for (column, cell) in rows[0].iter().enumerate() {
        if cell.c != ' ' && !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            line.push(cell, column, color);
        }
    }
    assert_eq!(line.text, sample.replace("  ", " "));
    assert_eq!(line.next_column, term.cursor().point.column.0);
    let col = |c| line.cells.iter().find(|cell| line.text[cell.start..].starts_with(c)).unwrap().column;
    assert_eq!(col('界'), col('е') + 1);
    assert_eq!(col('🚀'), col('界') + 2);
    assert_eq!(col('X'), col('🚀') + 2);
    line.push(&Cell { c: '=', ..Cell::default() }, line.next_column, rgba(0, 0, 0));
    assert!(line.text.ends_with("> ="));
    assert_eq!(term.bounds_to_string(Point::new(Line(0), Column(0)), Point::new(Line(0), Column(59))), sample);
}

#[test]
fn terminal_ligatures_respect_the_switch_and_explicit_features() {
    let dlig = FontFeatureTag::expect_valid(*b"dlig");
    let family = "JDE Halo Mono";
    let off = font_features(family, false, "'dlig' on");
    assert!(off.tag_value_list().contains(&(dlig, 0)));
    assert_eq!(off.is_calt_enabled(), Some(false));
    let on = font_features(family, true, "\"calt\" on");
    assert!(on.tag_value_list().contains(&(dlig, 1)));
    assert_eq!(on.is_calt_enabled(), Some(true));
    let custom = font_features("Other Mono", true, "'dlig', bad, 'calt' on, \"dlig\" off, 'ss01' 2");
    assert!(custom.tag_value_list().contains(&(dlig, 0)));
    assert_eq!(custom.tag_value_list().len(), 3);
    assert_eq!(custom.is_calt_enabled(), Some(true));
}

#[cfg(feature = "jde-preview")]
#[test]
#[ignore = "requires JDE_TEST_APP_ROOT pointing at a packaged Preview's Resources/app"]
fn halo_packaged_terminal_grid() {
    use crate::terminal::ShellLaunchConfig;
    let root = std::path::PathBuf::from(std::env::var_os("JDE_TEST_APP_ROOT").expect("JDE_TEST_APP_ROOT"));
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("extensions/jde-design/package.json")).unwrap()).unwrap();
    let defaults = &manifest["contributes"]["configurationDefaults"];
    let font_size = defaults["terminal.integrated.fontSize"].as_f64().unwrap() as f32;
    let line_height = defaults["terminal.integrated.lineHeight"].as_f64().unwrap() as f32;
    assert_eq!(font_size, 13.);
    let mut context = gpui::TestAppContext::build_with_text_system(gpui::TestDispatcher::new(0), None, gpui_platform::current_text_system());
    context.update(|cx| crate::preview::register_fonts(crate::preview::load_fonts(&root).unwrap(), cx));
    context.add_empty_window().update(|window, _| {
        let family = "JDE Halo Mono";
        let sample = format!("{}Z", "❯∅❄е\u{301}界🚀X=>!=!==".repeat(5));
        let panes = [1, 2].map(|id| {
            let launch = ShellLaunchConfig {
                extension_pty: true,
                ..Default::default()
            };
            let (mut pane, receiver) = TerminalInstance::new(id, launch, 160, 4, Config::default());
            assert!(receiver.is_none());
            pane.grid_top = 8.;
            pane.term.advance(sample.as_bytes());
            pane
        });
        for scale in [1., 2.] {
            window.set_scale_factor(scale);
            let metrics = CellMetrics::measure(window, family.into(), font_size, line_height, 0., FontWeight::NORMAL, FontWeight::BOLD);
            assert_eq!(metrics.cell_height, 20.);
            assert_eq!(metrics.grid_size(160. * metrics.cell_width, 80.), (160, 4));
            let mut glyphs = [Vec::new(), Vec::new()];
            for (index, pane) in panes.iter().enumerate() {
                let viewport = pane.term.viewport_rows();
                let mut line = RowText::default();
                for (column, cell) in viewport[0].iter().enumerate() {
                    if cell.c != ' ' && !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                        line.push(cell, column, rgba(255, 255, 255));
                    }
                }
                assert_eq!(line.text, sample);
                let features = font_features(family, index == 1, "\"calt\" on");
                let bounds = Bounds::new(point(px(0.5 + index as f32 * 1280.), px(4.)), size(px(1280.), px(100.)));
                let origin = grid_origin(bounds, pane);
                let mut marker = None;
                layout_row(line, origin, &metrics, &features, window, |_, pos, _, glyph, _| {
                    assert_ne!(glyph.id.0, 0, "missing glyph at byte {} on {scale}x", glyph.index);
                    glyphs[index].push(glyph.id);
                    if glyph.index == sample.len() - 1 {
                        marker = Some(pos.x);
                    }
                });
                let marker = marker.expect("last glyph of the mixed row");
                let column = pane.term.cursor().point.column.0 - 1;
                assert_eq!(marker, origin.x + px(column as f32 * metrics.cell_width));
                for (fraction, side) in [(0.25, Side::Left), (0.75, Side::Right)] {
                    let hit = point(marker + px(metrics.cell_width * fraction), origin.y + px(10.));
                    assert_eq!(cell_at(bounds, hit, pane, &metrics), (0, column, side));
                }
            }
            assert_ne!(glyphs[0], glyphs[1], "the Halo ligature switch did not change the shaped operators");
        }
    });
    context.quit();
}
