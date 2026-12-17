//! The xterm.js WebGL renderer's output for one terminal: the cell grid with its backgrounds, selection, text,
//! decorations and cursor, and the overlay scrollbar of xterm's viewport.

use std::collections::HashMap;
use std::sync::LazyLock;
use ghostty_vt::{Cell, Color, ColorOverrides, Column, CursorShape, Flags, Line, Point, Row, SelectionRange, Side};
use gpui::{FontFeatureTag, FontFeatures};
use gpui::{BoxShadow, Corners, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, Rgba, SharedString, StrikethroughStyle, TextRun, UnderlineStyle, Window, fill, font, outline, point, px, size};

use crate::editor::Scrollbar;
use crate::terminal::TerminalInstance;
use crate::terminal::sticky_scroll::StickyScroll;
use crate::terminal::colors::{TerminalColors, ensure_contrast_ratio};

mod glyphs;
#[cfg(test)]
mod tests;

/// xtermTerminal.ts `TerminalScrollbarWidth` under `workbench.experimental.modernUI`, else the classic width.
pub const SCROLLBAR_WIDTH_MODERN: f32 = 10.;
pub const SCROLLBAR_WIDTH: f32 = 14.;
/// terminal.css `.xterm` padding-left: the gutter left of the grid.
pub const GUTTER: f32 = 20.;
/// modernUI padding.css `.part.panel .integrated-terminal .xterm { top: 0; padding-block }`: above and below the grid.
pub const PADDING_BLOCK: f32 = 8.;

/// The font as `TerminalConfigurationService.getFont` resolves it and the cell `WebglRenderer._updateDimensions`
/// derives from xterm's `TextMetricsMeasureStrategy` ('W' advance, font bounding box height).
#[derive(Clone, Debug, PartialEq)]
pub struct CellMetrics {
    pub family: SharedString,
    pub font_size: f32,
    pub bold_weight: FontWeight,
    pub normal_weight: FontWeight,
    pub line_height: f32,
    pub letter_spacing: f32,
    /// The rendered cell in px: whole device pixels.
    pub cell_width: f32,
    /// DomRenderer's cell width (`enableGpu: false`): the unrounded advance plus the letter spacing.
    pub dom_cell_width: f32,
    pub cell_height: f32,
    /// Distance from baseline to the cell's bottom, including half the extra line spacing.
    pub descent: f32,
    pub scale: f32,
}

impl CellMetrics {
    pub fn measure(window: &Window, family: SharedString, font_size: f32, line_height: f32, letter_spacing: f32, normal_weight: FontWeight, bold_weight: FontWeight) -> Self {
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&Font { weight: normal_weight, ..font(family.clone()) });
        let char_width = f32::from(text_system.advance(font_id, px(font_size), 'W').map(|advance| advance.width).unwrap_or(px(font_size * 0.6)));
        let ascent = f32::from(text_system.ascent(font_id, px(font_size)));
        let descent = f32::from(text_system.descent(font_id, px(font_size))).abs();
        let char_height = ascent + descent;
        let scale = window.scale_factor();
        let device_char_width = (char_width * scale).floor();
        let device_char_height = (char_height * scale).ceil();
        let device_cell_height = (device_char_height * line_height).floor().max(1.);
        let device_cell_width = (device_char_width + letter_spacing.round()).max(1.);
        CellMetrics {
            family,
            font_size,
            bold_weight,
            normal_weight,
            line_height,
            letter_spacing,
            cell_width: device_cell_width / scale,
            dom_cell_width: (char_width + letter_spacing).max(1. / scale),
            cell_height: device_cell_height / scale,
            descent: descent + ((device_cell_height - device_char_height) / (2. * scale)).max(0.),
            scale,
        }
    }

    /// `getXtermScaledDimensions`: the columns and rows that fit `width` by `height` px, on the font `getFont` takes
    /// from the rendered cell (`dimensions.css.cell`), not the unrounded advance: Menlo 12 at 2x is 7px, not 7.2.
    pub fn grid_size(&self, width: f32, height: f32) -> (u16, u16) {
        // Use the very same rounded dimensions for PTY resize, paint and hit testing.
        // Re-applying fractional letter spacing here can lose a column at the right edge.
        let cols = (width / self.cell_width).floor().max(1.);
        let rows = (height / self.cell_height).floor().max(1.);
        (cols.min(u16::MAX as f32) as u16, rows.min(u16::MAX as f32) as u16)
    }

    fn font(&self, bold: bool, italic: bool, features: &FontFeatures) -> Font {
        Font {
            features: features.clone(),
            weight: if bold { self.bold_weight } else { self.normal_weight },
            style: if italic { FontStyle::Italic } else { FontStyle::Normal },
            ..font(self.family.clone())
        }
    }
}

/// xterm's fontLigatures.featureSettings uses CSS OpenType tags. Halo's
/// optional programming ligatures are in dlig, while xterm defaults to calt.
pub(super) fn font_features(family: &str, enabled: bool, settings: &str) -> FontFeatures {
    const DLIG: FontFeatureTag = FontFeatureTag::expect_valid(*b"dlig");
    const LIGA: FontFeatureTag = FontFeatureTag::expect_valid(*b"liga");
    static OFF: LazyLock<FontFeatures> = LazyLock::new(|| FontFeatures::new([(FontFeatureTag::CALT, 0), (LIGA, 0), (DLIG, 0)]));
    static HALO: LazyLock<FontFeatures> = LazyLock::new(|| FontFeatures::new([(FontFeatureTag::CALT, 1), (DLIG, 1)]));
    if !enabled {
        return OFF.clone();
    }
    if family == "JDE Halo Mono" && matches!(settings.trim(), "" | "\"calt\" on" | "'calt' on") {
        return HALO.clone();
    }
    let mut features = Vec::new();
    for spec in settings.split(',').rev() {
        let mut words = spec.split_whitespace();
        let Some(tag) = words.next().and_then(|tag| tag.trim_matches(['\'', '"']).parse::<FontFeatureTag>().ok()) else { continue };
        let value = match words.next() {
            None | Some("on") => 1,
            Some("off") => 0,
            Some(number) => match number.parse::<u32>() {
                Ok(value) => value,
                Err(_) => continue,
            },
        };
        if words.next().is_none() && !features.iter().any(|&(existing, _)| existing == tag) {
            features.push((tag, value));
        }
    }
    FontFeatures::new(features)
}

/// What paints besides the cells: the settings and state xterm's renderer reads.
pub struct Look<'a> {
    pub colors: &'a TerminalColors,
    pub metrics: &'a CellMetrics,
    pub custom_glyphs: bool,
    pub font_features: FontFeatures,
    pub focused: bool,
    /// xterm `isCursorInitialized`: the cursor draws only once set.
    pub cursor_initialized: bool,
    /// The blinking cursor's hidden phase.
    pub cursor_blink_off: bool,
    /// `terminal.integrated.cursorStyle` and `cursorStyleInactive`.
    pub cursor_inactive_style: &'a str,
    pub cursor_width: f32,
    pub minimum_contrast_ratio: f64,
    pub draw_bold_text_in_bright_colors: bool,
    pub scrollbar_width: f32,
    /// A fixed width xterm's horizontal scrollbar shows while the pointer is over the terminal.
    pub hovered: bool,
    pub scrollbar_slider: Rgba,
    /// `shellIntegration.decorationsEnabled` with the overview ruler: its border color and the command marks.
    pub overview_ruler: Option<OverviewRuler>,
    /// The hovered link's cells (grid line, column) while the link modifier is down: xterm's link underline.
    pub link_underline: &'a [(i32, usize)],
    /// The find widget's matches, the selected one, and their `terminal.findMatch*Background` colors.
    pub find_matches: &'a [crate::terminal::search::Match],
    pub find_current: Option<usize>,
    pub find_match: Rgba,
    pub find_highlight: Rgba,
}

pub struct OverviewRuler {
    pub border: Rgba,
    /// Each decorated command's buffer line, its color and whether it sits right (failed) or left.
    pub marks: Vec<(i64, Rgba, bool)>,
    /// The navigation highlight's first line, a mark across the whole ruler (`registerTemporaryDecoration`).
    pub navigation: Option<(i64, Rgba)>,
}

/// The grid's top left: `grid_top` below the pane's top, right of the gutter.
pub fn grid_origin(bounds: Bounds<Pixels>, instance: &TerminalInstance) -> gpui::Point<Pixels> {
    point(bounds.origin.x + px(GUTTER), bounds.origin.y + px(instance.grid_top))
}

/// A DECSCUSR cursor can land on the second half of a wide cell. Its block,
/// outline and underline should all use the same bounds as the text.
fn cursor_span(row: &Row, column: Column) -> (Column, usize) {
    let mut column = Column(column.0.min(row.len() - 1));
    if column.0 > 0 && row[column].flags.contains(Flags::WIDE_CHAR_SPACER) {
        column -= 1;
    }
    let width = if row[column].flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
    (column, width)
}

fn is_selected(selection: &SelectionRange, point: Point, wide: bool, viewport: &[Row], row: usize) -> bool {
    if selection.contains(point) {
        return true;
    }
    if !wide {
        return false;
    }
    if selection.contains(Point::new(point.line, point.column + 1)) {
        return true;
    }
    // Match ghostty_vt::Term::line_to_string when the selection ends just
    // before a wide glyph that was wrapped to the following row.
    point.column.0 == 0
        && row > 0
        && selection.end.line + 1 == point.line
        && selection.end.column.0 + 1 == viewport[row - 1].len()
        && viewport[row - 1][selection.end.column].flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
}

pub fn paint(bounds: Bounds<Pixels>, instance: &TerminalInstance, look: &Look, window: &mut Window) {
    let metrics = look.metrics;
    let term = &instance.term;
    let (cols, rows) = (term.columns(), term.screen_lines());
    let origin = grid_origin(bounds, instance);
    let display_offset = term.display_offset();
    let offset = display_offset as i32;
    let colors = look.colors;
    let overrides = term.color_overrides();
    let resolve = |color: Color, bold: bool| resolve_color(color, bold, &overrides, look);
    let mut cursor_point = term.cursor().point;
    let cursor_shape = term.cursor_style().shape;
    let selection = term.selection_range();
    let cursor_row = cursor_point.line.0 + offset;
    let cursor_shown = look.cursor_initialized && cursor_shape != CursorShape::Hidden && !(look.focused && look.cursor_blink_off);
    let block_cursor = look.focused && cursor_shown && cursor_shape == CursorShape::Block;
    let mut contrast_cache: HashMap<([u32; 4], [u32; 4]), Option<Rgba>> = HashMap::new();
    let mut rows_text: Vec<RowText> = (0..rows).map(|_| RowText::default()).collect();
    let cell = |column: usize, row: usize| Bounds::new(origin + point(px(column as f32 * metrics.cell_width), px(row as f32 * metrics.cell_height)), size(px(metrics.cell_width), px(metrics.cell_height)));

    let (top, bottom) = (-offset, rows as i32 - 1 - offset);
    let visible_matches: Vec<(usize, &crate::terminal::search::Match)> = look.find_matches.iter().enumerate().filter(|(_, found)| found.end().line.0 >= top && found.start().line.0 <= bottom).collect();
    let viewport = term.viewport_rows();
    let mut cursor_width = 1;
    if let Some(row) = viewport.get(cursor_row as usize) {
        (cursor_point.column, cursor_width) = cursor_span(row, cursor_point.column);
    }
    for (row, column) in (0..rows).flat_map(|row| (0..cols).map(move |column| (row, column))) {
        let point = Point::new(Line(row as i32 - offset), Column(column));
        let content = &viewport[row][Column(column)];
        let flags = content.flags;
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let bold = flags.contains(Flags::BOLD);
        let mut fg = resolve(content.fg, bold);
        let mut bg = match content.bg {
            Color::Background => None,
            color => Some(resolve(color, false)),
        };
        if flags.contains(Flags::INVERSE) {
            let background = bg.unwrap_or(colors.background);
            bg = Some(fg);
            fg = background;
        }
        if flags.contains(Flags::DIM) {
            fg.a *= 0.5;
        }
        let width = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
        let is_cursor = point == cursor_point && cursor_shape != CursorShape::Hidden;
        let selected = selection.as_ref().is_some_and(|selection| is_selected(selection, point, width == 2, &viewport, row));
        if selected && let Some(selection_foreground) = colors.selection_foreground {
            fg = selection_foreground;
        }
        if is_cursor && block_cursor {
            bg = Some(colors.cursor);
            fg = colors.cursor_accent;
        } else if look.minimum_contrast_ratio > 1. {
            let background = bg.unwrap_or(colors.background);
            let key = (key(background), key(fg));
            let adjusted = *contrast_cache.entry(key).or_insert_with(|| ensure_contrast_ratio(background, Rgba { a: 1., ..fg }, look.minimum_contrast_ratio));
            if let Some(adjusted) = adjusted {
                fg = Rgba { a: fg.a, ..adjusted };
            }
        }
        let cell_bounds = Bounds::new(cell(column, row).origin, size(px(metrics.cell_width * width as f32), px(metrics.cell_height)));
        if let Some(bg) = bg {
            window.paint_quad(fill(cell_bounds, bg));
        }
        if let Some((index, _)) = visible_matches.iter().find(|(_, found)| found.contains(&point)) {
            window.paint_quad(fill(cell_bounds, if look.find_current == Some(*index) { look.find_match } else { look.find_highlight }));
        }
        if selected && !(is_cursor && block_cursor) {
            let selection = if look.focused { colors.selection } else { colors.inactive_selection };
            window.paint_quad(fill(cell_bounds, selection));
        }
        push_cell_text(content, column, fg, cell_bounds, &mut rows_text[row], &resolve, look, window);
    }

    let baseline = |row: usize| {
        let y = f32::from(origin.y) + row as f32 * metrics.cell_height + metrics.cell_height - metrics.descent;
        px((y * metrics.scale).round() / metrics.scale)
    };
    for (row, line) in rows_text.into_iter().enumerate() {
        paint_row_text(line, origin.x, baseline(row), look, window);
    }

    for &(line, column) in look.link_underline {
        let row = line + offset;
        if (0..rows as i32).contains(&row) && column < cols {
            let bounds = cell(column, row as usize);
            let style = UnderlineStyle { thickness: px(1.), color: Some(Hsla::from(colors.foreground)), wavy: false };
            window.paint_underline(point(bounds.origin.x, bounds.bottom() - px(metrics.descent.max(2.)) + px(1.)), bounds.size.width, &style);
        }
    }

    if cursor_shown && (0..rows as i32).contains(&cursor_row) {
        let mut bounds = cell(cursor_point.column.0, cursor_row as usize);
        bounds.size.width *= cursor_width as f32;
        let thickness = px(look.cursor_width.max(1.));
        let shape = if look.focused { Some(cursor_shape) } else { inactive_shape(look.cursor_inactive_style) };
        match shape {
            Some(CursorShape::Beam) => window.paint_quad(fill(Bounds::new(bounds.origin, size(thickness, bounds.size.height)), colors.cursor)),
            Some(CursorShape::Underline) => window.paint_quad(fill(Bounds::new(point(bounds.origin.x, bounds.bottom() - thickness), size(bounds.size.width, thickness)), colors.cursor)),
            Some(CursorShape::HollowBlock) => window.paint_quad(outline(bounds, colors.cursor, gpui::BorderStyle::Solid)),
            Some(CursorShape::Block) if !look.focused => window.paint_quad(fill(bounds, colors.cursor)),
            _ => {}
        }
    }

    let history = term.history_size();
    if let Some(ruler) = look.overview_ruler.as_ref().filter(|_| !term.mode().contains(ghostty_vt::TermMode::ALT_SCREEN)) {
        let canvas = Bounds::new(point(bounds.right() - px(look.scrollbar_width), origin.y), size(px(look.scrollbar_width), px(rows as f32 * metrics.cell_height)));
        paint_overview_ruler(canvas, history + rows, ruler, window);
    }
}

/// terminalStickyScroll.css `.terminal-sticky-scroll`: its colors, the hover one while the pointer is over it.
pub struct StickyLook {
    pub background: Rgba,
    pub hover: Option<Rgba>,
    pub border: Option<Rgba>,
    pub shadow: Option<Rgba>,
}

/// The overlay: left of the gutter to the scrollbar, its top `shift` rows above the grid's.
pub fn sticky_scroll_bounds(bounds: Bounds<Pixels>, instance: &TerminalInstance, sticky: &StickyScroll, metrics: &CellMetrics, scrollbar_width: f32) -> Bounds<Pixels> {
    let top = grid_origin(bounds, instance).y - px(sticky.shift as f32 * metrics.cell_height);
    Bounds::new(point(bounds.origin.x, top), size(bounds.size.width - px(scrollbar_width), px(sticky.count as f32 * metrics.cell_height)))
}

/// The sticky overlay's own xterm: the buffer lines `sticky` names, without cursor or selection, ` …` after the
/// last when truncated, a `0 3px 2px -2px` shadow and a bottom border.
pub fn paint_sticky_scroll(bounds: Bounds<Pixels>, instance: &TerminalInstance, sticky: &StickyScroll, sticky_look: &StickyLook, look: &Look, window: &mut Window) {
    let metrics = look.metrics;
    let term = &instance.term;
    let overlay = sticky_scroll_bounds(bounds, instance, sticky, metrics, look.scrollbar_width);
    if let Some(shadow) = sticky_look.shadow {
        let shadow = BoxShadow { color: Hsla::from(shadow), offset: point(px(0.), px(3.)), blur_radius: px(2.), spread_radius: px(-2.), inset: false };
        window.paint_drop_shadows(overlay, Corners::default(), &[shadow]);
    }
    let background = sticky_look.hover.unwrap_or(sticky_look.background);
    window.paint_quad(fill(overlay, background));
    if let Some(border) = sticky_look.border {
        window.paint_quad(fill(Bounds::new(point(overlay.origin.x, overlay.bottom()), size(overlay.size.width, px(1.))), border));
    }

    let origin = point(overlay.origin.x + px(GUTTER), overlay.origin.y);
    let overrides = term.color_overrides();
    let resolve = |color: Color, bold: bool| resolve_color(color, bold, &overrides, look);
    let mut contrast_cache: HashMap<([u32; 4], [u32; 4]), Option<Rgba>> = HashMap::new();
    for row in 0..sticky.count {
        let line = sticky.start + row as i64;
        let y = origin.y + px(row as f32 * metrics.cell_height);
        let mut text = RowText::default();
        let mut last_column = None;
        let line_cells = term.row(Line((line - term.history_size() as i64) as i32));
        for column in 0..term.columns() {
            let cell = &line_cells[Column(column)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let bold = cell.flags.contains(Flags::BOLD);
            let mut fg = resolve(cell.fg, bold);
            let mut bg = match cell.bg {
                Color::Background => None,
                color => Some(resolve(color, false)),
            };
            if cell.flags.contains(Flags::INVERSE) {
                let cell_background = bg.unwrap_or(background);
                bg = Some(fg);
                fg = cell_background;
            }
            if cell.flags.contains(Flags::DIM) {
                fg.a *= 0.5;
            }
            if look.minimum_contrast_ratio > 1. {
                let cell_background = bg.unwrap_or(background);
                let adjusted = *contrast_cache.entry((key(cell_background), key(fg))).or_insert_with(|| ensure_contrast_ratio(cell_background, Rgba { a: 1., ..fg }, look.minimum_contrast_ratio));
                if let Some(adjusted) = adjusted {
                    fg = Rgba { a: fg.a, ..adjusted };
                }
            }
            let width = if cell.flags.contains(Flags::WIDE_CHAR) { 2. } else { 1. };
            let cell_bounds = Bounds::new(point(origin.x + px(column as f32 * metrics.cell_width), y), size(px(metrics.cell_width * width), px(metrics.cell_height)));
            if let Some(bg) = bg {
                window.paint_quad(fill(cell_bounds, bg));
            }
            if cell.c != ' ' && cell.c != '\0' {
                last_column = Some(column + width as usize - 1);
            }
            push_cell_text(cell, column, fg, cell_bounds, &mut text, &resolve, look, window);
        }
        if sticky.truncated && row + 1 == sticky.count {
            let column = last_column.map_or(0, |column| column + 2);
            if column < term.columns() {
                text.push(&Cell { c: '…', ..Cell::default() }, column, look.colors.foreground);
            }
        }
        let baseline = f32::from(y) + metrics.cell_height - metrics.descent;
        paint_row_text(text, origin.x, px((baseline * metrics.scale).round() / metrics.scale), look, window);
    }
}

/// The cell's text joins its row's, shaped and painted later; underline and strikethrough paint now.
fn push_cell_text(cell: &Cell, column: usize, fg: Rgba, cell_bounds: Bounds<Pixels>, line: &mut RowText, resolve: &dyn Fn(Color, bool) -> Rgba, look: &Look, window: &mut Window) {
    let metrics = look.metrics;
    let flags = cell.flags;
    if cell.c == '\0' || flags.contains(Flags::HIDDEN) {
        return;
    }
    if !cell.zerowidth.is_empty() || (cell.c != ' ' && (!look.custom_glyphs || !glyphs::paint(cell.c, cell_bounds, metrics.scale, fg, window))) {
        line.push(cell, column, fg);
    }
    let decoration_width = cell_bounds.size.width;
    if flags.intersects(Flags::ALL_UNDERLINES) {
        let underline_color = cell.underline_color().map_or(fg, |color| resolve(color, false));
        let style = UnderlineStyle { thickness: px(1.), color: Some(Hsla::from(underline_color)), wavy: flags.contains(Flags::UNDERCURL) };
        window.paint_underline(point(cell_bounds.origin.x, cell_bounds.bottom() - px(metrics.descent.max(2.)) + px(1.)), decoration_width, &style);
    }
    if flags.contains(Flags::STRIKEOUT) {
        let style = StrikethroughStyle { thickness: px(1.), color: Some(Hsla::from(fg)) };
        window.paint_strikethrough(point(cell_bounds.origin.x, cell_bounds.origin.y + px((metrics.cell_height / 2.).round())), decoration_width, &style);
    }
}

/// xterm's color lookup: an OSC 4/10/11 override, else the theme palette, bold colors brightened when
/// `drawBoldTextInBrightColors` is on.
fn resolve_color(color: Color, bold: bool, overrides: &ColorOverrides, look: &Look) -> Rgba {
    let colors = look.colors;
    let index = match color {
        Color::Spec(rgb) => return rgba(rgb.r, rgb.g, rgb.b),
        Color::Indexed(index) if bold && look.draw_bold_text_in_bright_colors && index < 8 => index as usize + 8,
        Color::Indexed(index) => index as usize,
        Color::Foreground => 256,
        Color::Background => 257,
    };
    if let Some(rgb) = overrides[index] {
        return rgba(rgb.r, rgb.g, rgb.b);
    }
    match index {
        0..256 => colors.palette[index],
        256 => colors.foreground,
        _ => colors.background,
    }
}

/// `cursorStyleInactive`: outline, block, line, underline or none while the terminal is not focused.
fn inactive_shape(style: &str) -> Option<CursorShape> {
    match style {
        "outline" => Some(CursorShape::HollowBlock),
        "block" => Some(CursorShape::Block),
        "line" => Some(CursorShape::Beam),
        "underline" => Some(CursorShape::Underline),
        _ => None,
    }
}

/// The monaco scrollbar xterm.js 6 uses for its viewport (Viewport.ts `_sync`): the canvas is the visible size,
/// every buffer line the scroll size.
pub fn scrollbar(instance: &TerminalInstance, cell_height: f32) -> Scrollbar {
    let term = &instance.term;
    let (rows, history) = (term.screen_lines() as f32, term.history_size());
    let top_row = history.saturating_sub(term.display_offset()) as f32;
    Scrollbar::new(0., rows * cell_height, (rows + history as f32) * cell_height, top_row * cell_height)
}

/// The track over the grid's rows at the right edge of the xterm element.
pub fn scrollbar_track(xterm: Bounds<Pixels>, instance: &TerminalInstance, bar: Scrollbar, width: f32) -> Bounds<Pixels> {
    Bounds::new(point(xterm.right() - px(width), xterm.origin.y + px(instance.grid_top)), size(px(width), px(bar.track)))
}

pub fn slider_bounds(track: Bounds<Pixels>, bar: Scrollbar) -> Bounds<Pixels> {
    Bounds::new(point(track.origin.x, track.origin.y + px(bar.slider_position)), size(track.size.width, px(bar.slider_size)))
}

/// `_addScrollbar`'s DomScrollableElement: a 10px horizontal slider over the pane's bottom, sized to the part of
/// the fixed width xterm it shows.
pub fn paint_horizontal_scrollbar(pane: Bounds<Pixels>, xterm: Bounds<Pixels>, look: &Look, window: &mut Window) {
    let track = f32::from(pane.size.width);
    // `scrollWidth: this._fixedCols * charWidth + 40`
    let scroll_width = f32::from(xterm.size.width) - GUTTER - look.scrollbar_width + 40.;
    if scroll_width <= track {
        return;
    }
    let slider_width = (track * track / scroll_width).max(20.);
    let left = (track - slider_width) * f32::from(pane.origin.x - xterm.origin.x) / (scroll_width - track);
    let slider = Bounds::new(point(pane.origin.x + px(left), pane.bottom() - px(10.)), size(px(slider_width), px(10.)));
    window.paint_quad(fill(slider, look.scrollbar_slider));
}

/// xterm.js OverviewRulerRenderer: a left and top border, then each mark a third of the ruler wide at its line,
/// 6 to 12 pixels tall by the pixels a line gets.
fn paint_overview_ruler(canvas: Bounds<Pixels>, buffer_lines: usize, ruler: &OverviewRuler, window: &mut Window) {
    let (width, height) = (f32::from(canvas.size.width), f32::from(canvas.size.height));
    window.paint_quad(fill(Bounds::new(canvas.origin, size(px(1.), canvas.size.height)), ruler.border));
    window.paint_quad(fill(Bounds::new(canvas.origin + point(px(1.), px(0.)), size(px(width - 1.), px(1.))), ruler.border));
    let outer = ((width - 1.) / 3.).floor();
    let center = ((width - 1.) / 3.).ceil();
    let mark_height = (height / buffer_lines as f32).clamp(6., 12.).round();
    let y = |line: i64| ((height - 1.) * line as f32 / buffer_lines as f32 - mark_height / 2.).round();
    for &(line, color, right) in &ruler.marks {
        let x = if right { 1. + outer + center } else { 1. };
        window.paint_quad(fill(Bounds::new(canvas.origin + point(px(x), px(y(line))), size(px(outer), px(mark_height))), color));
    }
    if let Some((line, color)) = ruler.navigation {
        window.paint_quad(fill(Bounds::new(canvas.origin + point(px(1.), px(y(line))), size(px(width - 1.), px(mark_height))), color));
    }
}

#[derive(Default)]
struct RowText {
    text: String,
    cells: Vec<CellText>,
    next_column: usize,
}

impl RowText {
    fn push(&mut self, cell: &Cell, column: usize, fg: Rgba) {
        // A sparse row omits blanks and custom-drawn glyphs. Do not let the
        // shaper turn "=  >" into "=>", or ligate across a color/cursor edge.
        if self.cells.last().is_some_and(|previous| column != self.next_column || previous.fg != fg) {
            self.text.push(' ');
        }
        let start = self.text.len();
        self.text.push(cell.c);
        self.text.extend(&cell.zerowidth);
        self.cells.push(CellText { start, column, fg, bold: cell.flags.contains(Flags::BOLD), italic: cell.flags.contains(Flags::ITALIC) });
        self.next_column = column + if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
    }
}

struct CellText {
    /// The byte offset of the cell's text in its row.
    start: usize,
    column: usize,
    fg: Rgba,
    bold: bool,
    italic: bool,
}

fn paint_row_text(line: RowText, left: Pixels, baseline: Pixels, look: &Look, window: &mut Window) {
    let font_size = px(look.metrics.font_size);
    layout_row(line, point(left, baseline), look.metrics, &look.font_features, window, |window, origin, font_id, glyph, fg| {
        let result = if glyph.is_emoji {
            window.paint_emoji(origin, font_id, glyph.id, font_size)
        } else {
            window.paint_glyph(origin, font_id, glyph.id, font_size, Hsla::from(fg))
        };
        if let Err(error) = result {
            eprintln!("[terminal] painting a glyph: {error}");
        }
    });
}

/// Shape a row once. Keep offsets within each grapheme but restart at the
/// terminal column after it, independent of fallback advances and ligatures.
fn layout_row(
    line: RowText,
    baseline: gpui::Point<Pixels>,
    metrics: &CellMetrics,
    features: &FontFeatures,
    window: &mut Window,
    mut emit: impl FnMut(&mut Window, gpui::Point<Pixels>, gpui::FontId, &gpui::ShapedGlyph, Rgba),
) {
    if line.cells.is_empty() {
        return;
    }
    let mut runs: Vec<TextRun> = Vec::new();
    let mut run_style = None;
    for (index, cell) in line.cells.iter().enumerate() {
        let end = line.cells.get(index + 1).map_or(line.text.len(), |next| next.start);
        let style = (cell.bold, cell.italic);
        match runs.last_mut() {
            Some(run) if run_style == Some(style) => run.len += end - cell.start,
            _ => {
                runs.push(TextRun { len: end - cell.start, font: metrics.font(cell.bold, cell.italic, features), color: Hsla::default(), background_color: None, underline: None, strikethrough: None });
                run_style = Some(style);
            }
        }
    }
    let font_size = px(metrics.font_size);
    let shaped = window.text_system().shape_line(SharedString::from(line.text), font_size, &runs, None);
    let mut cell_index = 0;
    let mut cluster_x = None;
    for run in &shaped.runs {
        for glyph in &run.glyphs {
            if glyph.index < line.cells[cell_index].start {
                // BiDi and fallback runs need not be emitted in byte order.
                cell_index = line.cells.partition_point(|cell| cell.start <= glyph.index).saturating_sub(1);
                cluster_x = None;
            }
            while cell_index + 1 < line.cells.len() && line.cells[cell_index + 1].start <= glyph.index {
                cell_index += 1;
                cluster_x = None;
            }
            let cell = &line.cells[cell_index];
            if glyph.index > cell.start && shaped.text.as_bytes().get(glyph.index) == Some(&b' ') {
                continue; // An artificial separator between nonadjacent cells.
            }
            let offset = glyph.position.x - *cluster_x.get_or_insert(glyph.position.x);
            let origin = baseline + point(px(cell.column as f32 * metrics.cell_width) + offset, glyph.position.y);
            emit(window, origin, run.font_id, glyph, cell.fg);
        }
    }
}

fn rgba(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r: r as f32 / 255., g: g as f32 / 255., b: b as f32 / 255., a: 1. }
}

fn key(color: Rgba) -> [u32; 4] {
    [color.r, color.g, color.b, color.a].map(f32::to_bits)
}

/// The viewport cell under a position, with the side of the cell it is on (xterm's `getCoords`).
pub fn cell_at(bounds: Bounds<Pixels>, position: gpui::Point<Pixels>, instance: &TerminalInstance, metrics: &CellMetrics) -> (i32, usize, Side) {
    let term = &instance.term;
    let origin = grid_origin(bounds, instance);
    let x = f32::from(position.x - origin.x).max(0.);
    let y = f32::from(position.y - origin.y);
    let column = ((x / metrics.cell_width) as usize).min(term.columns() - 1);
    let side = if x - column as f32 * metrics.cell_width < metrics.cell_width / 2. { Side::Left } else { Side::Right };
    let row = (y / metrics.cell_height).floor() as i32;
    (row, column, side)
}
