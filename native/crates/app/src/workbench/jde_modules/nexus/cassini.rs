//! Cassini publishes bounded, read-only display data. Only this host owns the
//! editor grid, the Files switch, the sash and the lifetime of a split.
use super::{CASSINI, Command, Kind, Panel, Row, Workbench, tr};
use crate::editor_grid::Direction;
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{
    Context, Div, FontWeight, Image, ImageFormat, ObjectFit, Stateful, Window, div, img,
    prelude::*, px, uniform_list,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

#[derive(Default, Clone, Copy)]
pub(super) struct Layout {
    // Restore only a split requested here and still in its original position.
    split: Option<(u32, u32)>,
    before_spread: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Section {
    Pages,
    Outline,
    Bookmarks,
    Search,
    Files,
}

pub(super) struct Document {
    pub(super) title: String,
    pub(super) section: Section,
    pub(super) status: String,
    summary: String,
    query: String,
    images: Vec<Option<Arc<Image>>>,
    first_page: usize,
    page_count: usize,
}

fn plain(s: &str) -> bool {
    s.len() <= 1024
        && !s.chars().any(|ch| {
            ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn thumbnail(value: &str) -> Option<Arc<Image>> {
    // Never let a document supply an arbitrary URL, SVG, file path or animated image.
    // Only the signed module's small page previews enter GPUI's raster cache.
    let value = value
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(value);
    if value.len() > 44 * 1024 {
        return None;
    }
    let png = STANDARD.decode(value).ok()?;
    if png.get(..16)? != b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"
        || !(1..=256).contains(&u32::from_be_bytes(png.get(16..20)?.try_into().ok()?))
        || !(1..=320).contains(&u32::from_be_bytes(png.get(20..24)?.try_into().ok()?))
    {
        return None;
    }
    // Skip compressed data by length rather than scanning it for chunk names.
    // Preview encoders only need pixel data, a palette and color/density hints.
    let mut chunks = png.get(33..)?;
    let mut has_data = false;
    loop {
        let len = u32::from_be_bytes(chunks.get(..4)?.try_into().ok()?) as usize;
        let chunk = chunks.get(4..8)?;
        chunks = chunks.get(len.checked_add(12)?..)?;
        match chunk {
            b"IDAT" => has_data = true,
            b"IEND" if has_data && len == 0 && chunks.is_empty() => break,
            b"PLTE" | b"tRNS" | b"sRGB" | b"gAMA" | b"cHRM" | b"pHYs" => {}
            _ => return None,
        }
    }
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
}

impl Document {
    pub(super) fn parse(input: &mut Value) -> Option<Self> {
        let section: Section = serde_json::from_value(input.get_mut("section")?.take()).ok()?;
        let title = input["title"].as_str().unwrap_or_default();
        let query = input["query"].as_str().unwrap_or_default();
        if !plain(title) || !plain(query) {
            return None;
        }
        let name = title
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Cassini");
        let title = name.to_owned();
        let query = query.to_owned();
        let pages = input["pages"].as_u64().unwrap_or_default();
        let page = input["page"].as_u64().unwrap_or(1).clamp(1, pages.max(1));
        let locked = tr("Read Only", "Только чтение");
        let format = title
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_uppercase())
            .filter(|f| matches!(f.as_str(), "PDF" | "DOC" | "DOCX" | "ODT"));
        let summary = match format {
            Some(f) if pages > 0 => {
                let unit = match (pages % 100, pages % 10) {
                    (11..=14, _) => tr("pages", "страниц"),
                    (_, 1) if pages == 1 => tr("page", "страница"),
                    (_, 1) => tr("pages", "страница"),
                    (_, 2..=4) => tr("pages", "страницы"),
                    _ => tr("pages", "страниц"),
                };
                format!("{f} · {pages} {unit}")
            }
            Some(f) => f,
            None => tr("Project Documents", "Документы проекта").to_owned(),
        };
        let status = if pages > 0 {
            format!("{locked} · {page} / {pages}")
        } else {
            locked.to_owned()
        };
        let rows = input["rows"].as_array_mut()?;
        let first_page = usize::from(
            section == Section::Pages && rows.first().is_some_and(|r| r["kind"] == "previous"),
        );
        let page_count = rows.iter().filter(|r| r["kind"] == "page").count();
        let mut images = Vec::with_capacity(rows.len());
        let mut previews = 0;
        for (index, row) in rows.iter_mut().enumerate() {
            let object = row.as_object_mut()?;
            let kind = object.get("kind")?.as_str()?;
            if !plain(object.get("label")?.as_str()?) {
                return None;
            }
            if section == Section::Pages {
                let valid = match kind {
                    "page" => (first_page..first_page + page_count).contains(&index),
                    "previous" => index == 0,
                    "more" => index == first_page + page_count,
                    "group" => page_count == 0,
                    _ => false,
                };
                if !valid {
                    return None;
                }
            } else if kind == "page" {
                return None;
            }
            let is_page = kind == "page";
            let image = match object.remove("thumbnail") {
                None | Some(Value::Null) => None,
                Some(Value::String(data)) if is_page && previews < 48 => {
                    previews += 1;
                    Some(thumbnail(&data)?)
                }
                _ => return None,
            };
            images.push(image);
        }
        Some(Self {
            title,
            section,
            status,
            summary,
            query,
            images,
            first_page,
            page_count,
        })
    }

    // Paging controls occupy a full-width line, rows of pages have two columns.
    pub(super) fn slot(&self, index: usize) -> usize {
        if self.page_count == 0 || index < self.first_page {
            return index;
        }
        if index >= self.first_page + self.page_count {
            self.page_count.div_ceil(2)
        } else {
            (index - self.first_page) / 2
        }
    }

    fn row_indices(&self, line: usize) -> (usize, Option<usize>) {
        if self.page_count == 0 {
            return (line, None);
        }
        let end = self.first_page + self.page_count;
        let index = (self.first_page + line * 2).min(end);
        (index, (index + 1 < end).then_some(index + 1))
    }
}

impl Workbench {
    pub(in crate::workbench::jde_modules) fn cassini_mode(
        &mut self,
        message: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.navigator_view().filter(|v| v.module == CASSINI) else {
            return;
        };
        let Some(mut layout) = view.navigator.as_ref().and_then(|nav| nav.cassini) else {
            return;
        };
        let Some(job) = self.modules.running.as_ref() else {
            return;
        };
        if !self.workspace_trust.is_trusted()
            || self
                .modules
                .view
                .as_ref()
                .is_none_or(|current| current.handle != view.handle)
            || job.project.is_none()
            || job.project.as_deref() != self.cassini_project()
        {
            return;
        }
        let Some(mode @ ("atlas" | "spread" | "split")) = message["mode"].as_str() else {
            return;
        };
        let panel = view.handle.clone();
        let group = self.editors.id;
        let left = self.group_in_direction(Direction::Left);
        let mut command = None;
        if mode == "split" && left.is_none() {
            // Leave a useful editor behind even when the viewer was the only tab.
            if !self
                .editors
                .editors
                .iter()
                .any(|e| matches!(e.document().scheme.as_str(), "file" | "untitled"))
            {
                self.open_untitled_with_contents("", window, cx);
                let Some((id, index)) = self.webview_editor_group(&panel) else {
                    return;
                };
                self.activate_group(id);
                self.editors.activate(index);
            }
            command = Some("workbench.action.moveEditorToRightGroup");
        } else if mode != "split"
            && let Some((source, target)) = layout.split.take()
            && group == target
            && left == Some(source)
        {
            command = Some("workbench.action.moveEditorToLeftGroup");
        }
        if let Some(command) = command {
            let result = self.execute_command(command, vec![], window, cx);
            crate::workbench::keyboard::report_failure(result, cx);
            if mode == "split" && self.editors.id != group {
                layout.split = Some((group, self.editors.id));
            }
        }
        if self.navigator_view().is_none_or(|v| v.handle != panel) {
            return;
        }
        if let Some(nav) = self.nexus_navigation_mut() {
            if mode == "spread" {
                layout.before_spread.get_or_insert(nav.visible);
                nav.visible = false;
            } else if let Some(visible) = layout.before_spread.take() {
                nav.visible = visible;
            }
            nav.cassini = Some(layout);
        }
        cx.notify();
    }
}

impl Panel<'_> {
    pub(super) fn cassini_body(&self, doc: &Document, cx: &mut Context<Workbench>) -> Div {
        let w = self.workbench;
        let muted = w.foreground_or("descriptionForeground");
        let accent = w.foreground_or("modernActivityBarItem.activeForeground");
        let active = w.color("modernActivityBarItem.activeBackground");
        let title_path = std::path::Path::new(&doc.title);
        let glyph = w
            .file_icons
            .as_ref()
            .and_then(|icons| icons.file_icon(title_path, "", w.theme.kind, 21., 26., muted))
            .map(|file| file.into_any_element())
            .unwrap_or_else(|| w.module_icon(CASSINI, "Cassini", 21., accent));
        let label = tr("Project Documents", "Документы проекта");
        let title = self
            .button("cassini-open".into(), label, Command::Tool("files"), cx)
            .flex_none()
            .h(px(60.))
            .mx(px(8.))
            .px(px(8.))
            .gap(px(9.))
            .child(glyph)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(doc.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(muted)
                            .text_size(px(12.))
                            .child(doc.summary.clone()),
                    ),
            )
            .child(w.icon("chevron-down", 14., 13., muted));
        let mut tools = div()
            .flex_none()
            .flex()
            .gap(px(3.))
            .px(px(8.))
            .pt(px(2.))
            .pb(px(9.))
            .mb(px(8.))
            .border_b_1()
            .border_color(w.color("sideBar.border"));
        for (section, key, icon, text) in [
            (Section::Pages, "pages", "layout", tr("Pages", "Страницы")),
            (
                Section::Outline,
                "outline",
                "list-unordered",
                tr("Outline", "Структура"),
            ),
            (
                Section::Bookmarks,
                "bookmarks",
                "bookmark",
                tr("Bookmarks", "Закладки"),
            ),
            (Section::Search, "search", "search", tr("Search", "Поиск")),
        ] {
            let selected = section == doc.section;
            let tool = if selected {
                self.button(format!("cassini-{key}"), text, Command::Tool(key), cx)
                    .h(px(29.))
                    .flex_1()
                    .px(px(6.))
                    .justify_center()
                    .gap(px(4.))
                    .bg(active)
                    .text_color(accent)
                    .child(w.icon(icon, 15., 14., accent))
                    .child(div().min_w_0().truncate().child(text))
            } else {
                self.tool(key, icon, text, Command::Tool(key), cx)
                    .h(px(29.))
                    .w(px(30.))
                    .when(doc.section == Section::Files, |b| b.flex_1())
            };
            tools = tools.child(tool);
        }
        let mut body = w
            .side_bar_frame()
            .min_w_0()
            .text_size(px(13.))
            .child(title)
            .child(tools);
        if doc.section == Section::Search {
            let prompt = tr("Find in Document", "Найти в документе");
            let text = if doc.query.is_empty() {
                prompt
            } else {
                &doc.query
            };
            body = body.child(
                self.button("cassini-query".into(), prompt, Command::Tool("search"), cx)
                    .flex_none()
                    .h(px(32.))
                    .mx(px(9.))
                    .mb(px(6.))
                    .px(px(8.))
                    .bg(w.color("input.background"))
                    .border_1()
                    .border_color(w.color("input.border"))
                    .child(w.icon("search", 15., 14., muted))
                    .child(div().min_w_0().truncate().child(text.to_owned())),
            );
        }
        let rows = &self.nav.data.rows;
        let handle = self.handle.clone();
        if rows.is_empty() {
            let empty = match doc.section {
                Section::Bookmarks => tr("No bookmarks yet", "Пока нет закладок"),
                Section::Search if doc.query.is_empty() => {
                    tr("Enter a search term", "Введите текст для поиска")
                }
                Section::Search => tr("No results", "Ничего не найдено"),
                Section::Outline => tr("No headings found", "Заголовки не найдены"),
                Section::Pages | Section::Files => tr("No documents yet", "Пока нет документов"),
            };
            body = body.child(
                div()
                    .px(px(16.))
                    .pt(px(6.))
                    .text_color(muted)
                    .flex_1()
                    .child(empty),
            );
        } else {
            let count = if doc.page_count > 0 {
                doc.page_count.div_ceil(2)
            } else {
                rows.len()
            };
            if doc.page_count > 0 && doc.first_page == 1 {
                body = body.child(self.row(0, &rows[0], cx).flex_none());
            }
            let list = uniform_list(
                "cassini-rows",
                count,
                cx.processor(move |w, range: std::ops::Range<usize>, _, cx| {
                    let Some(nav) = w.nexus_navigation() else {
                        return Vec::new();
                    };
                    let Some(doc) = nav.data.document.as_ref() else {
                        return Vec::new();
                    };
                    let panel = Panel {
                        workbench: w,
                        nav,
                        handle: handle.clone(),
                    };
                    range
                        .filter_map(|line| {
                            let (index, other) = doc.row_indices(line);
                            let row = nav.data.rows.get(index)?;
                            Some(match row.kind {
                                Kind::Page => {
                                    let mut pair = div()
                                        .flex()
                                        .w_full()
                                        .min_w_0()
                                        .h(px(146.))
                                        .px(px(8.))
                                        .gap(px(4.))
                                        .child(panel.page(doc, index, row, cx));
                                    if let Some(second) =
                                        other.and_then(|j| nav.data.rows.get(j).map(|r| (j, r)))
                                    {
                                        pair = pair.child(panel.page(doc, second.0, second.1, cx));
                                    } else {
                                        pair = pair.child(div().flex_1())
                                    }
                                    pair
                                }
                                Kind::Search => panel.hit(doc, index, row, cx),
                                _ => panel
                                    .row(index, row, cx)
                                    .when(doc.section == Section::Search, |r| r.h(px(76.))),
                            })
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.nav.scroll)
            .flex_1()
            .min_h_0()
            .w_full();
            body = body.child(list);
            if doc.page_count > 0 && rows.last().is_some_and(|r| r.kind == Kind::More) {
                let last = rows.len() - 1;
                body = body.child(self.row(last, &rows[last], cx).flex_none());
            }
        }
        let selected = doc.section == Section::Files;
        let color = if selected { accent } else { muted };
        body.child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(w.color("sideBar.border"))
                .p(px(8.))
                .child(
                    self.button(
                        "cassini-documents".into(),
                        label,
                        Command::Tool("files"),
                        cx,
                    )
                    .w_full()
                    .h(px(30.))
                    .px(px(7.))
                    .text_color(color)
                    .when(selected, |b| b.bg(active))
                    .child(w.icon("folder-opened", 17., 16., color))
                    .child(div().flex_1().truncate().child(label))
                    .child(w.icon("chevron-right", 15., 14., color)),
                ),
        )
    }

    fn page(
        &self,
        doc: &Document,
        index: usize,
        row: &Row,
        cx: &mut Context<Workbench>,
    ) -> Stateful<Div> {
        let w = self.workbench;
        let accent = w.foreground_or("modernActivityBarItem.activeForeground");
        let muted = w.foreground_or("descriptionForeground");
        let caption = row
            .count
            .map(|n| n.to_string())
            .unwrap_or_else(|| row.label.clone());
        let mut sheet = div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .max_w(px(100.))
            .h(px(118.))
            .flex_none()
            .p(px(3.))
            .rounded(px(6.))
            .when(row.selected, |d| d.border_2().border_color(accent));
        if let Some(image) = &doc.images[index] {
            sheet = sheet.child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            sheet = sheet.child(
                div()
                    .size_full()
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(muted.opacity(0.08))
                    .child(w.icon("file", 25., 24., muted)),
            );
        }
        self.button(
            format!("cassini-item-{index}"),
            &row.label,
            Command::Row(index, false),
            cx,
        )
        .flex_col()
        .flex_1()
        .justify_center()
        .h_full()
        .gap(px(2.))
        .child(sheet.when(row.live, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(4.))
                    .right(px(8.))
                    .child(w.icon("bookmark", 16., 15., accent)),
            )
        }))
        .child(
            div()
                .text_size(px(12.))
                .text_color(if row.selected { accent } else { muted })
                .truncate()
                .child(caption),
        )
    }

    fn hit(&self, doc: &Document, index: usize, row: &Row, cx: &mut Context<Workbench>) -> Div {
        let w = self.workbench;
        let muted = w.foreground_or("descriptionForeground");
        let accent = w.foreground_or("modernActivityBarItem.activeForeground");
        let color = if row.selected { accent } else { muted };
        let page = tr("Page", "Страница");
        let title = row
            .count
            .map(|n| format!("{page} {n}"))
            .unwrap_or_else(|| tr("Result", "Результат").into());
        let mut text = gpui::StyledText::new(row.label.clone());
        if !doc.query.is_empty() {
            let lc = row.label.to_lowercase();
            let query = doc.query.to_lowercase();
            // Lowercasing can change UTF-8 lengths. Never address the original string
            // with an offset from a differently sized representation.
            if let Some(start) = lc.find(&query)
                && let Some(slice) = row.label.get(start..start + query.len())
                && slice.to_lowercase() == query
            {
                text = text.with_highlights([(
                    start..start + query.len(),
                    gpui::HighlightStyle {
                        background_color: Some(w.color("charts.yellow").opacity(0.23).into()),
                        ..Default::default()
                    },
                )]);
            }
        }
        let button = self
            .button(
                format!("cassini-item-{index}"),
                &format!("{title} · {}", row.label),
                Command::Row(index, false),
                cx,
            )
            .flex_col()
            .items_start()
            .justify_center()
            .flex_1()
            .h_full()
            .px(px(9.))
            .gap(px(4.))
            .overflow_hidden()
            .when(row.selected, |b| {
                b.bg(w.color("modernActivityBarItem.activeBackground"))
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(color)
                    .child(w.icon("file", 13., 12., color))
                    .child(title),
            )
            .child(
                div()
                    .max_h(px(36.))
                    .line_height(px(18.))
                    .w_full()
                    .overflow_hidden()
                    .child(text),
            );
        div()
            .w_full()
            .min_w_0()
            .h(px(76.))
            .flex()
            .px(px(8.))
            .py(px(2.))
            .child(button)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{HORIZON, MISSION, NEXUS, Snapshot};
    use super::*;
    use serde_json::json;

    #[test]
    fn cassini_only_accepts_bounded_page_previews() {
        let page = json!({"kind":"page","label":"1","level":0,"count":1,
            "thumbnail":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="});
        let mut source = json!({"revision":1,"title":"docs/Сатурн.pdf","pages":5,"section":"pages","rows":[page]});
        let snapshot = Snapshot::parse(source.clone(), CASSINI).unwrap();
        let doc = snapshot.document.unwrap();
        assert_eq!(doc.title, "Сатурн.pdf");
        assert!(doc.images[0].is_some());
        for other in [MISSION, HORIZON, NEXUS] {
            assert!(Snapshot::parse(source.clone(), other).is_none());
        }
        let mut large = STANDARD
            .decode(source["rows"][0]["thumbnail"].as_str().unwrap())
            .unwrap();
        large[16..20].copy_from_slice(&10000_u32.to_be_bytes());
        for value in [
            "https://host/image".into(),
            "x".repeat(100000),
            STANDARD.encode(large),
            STANDARD.encode(b"<svg/>"),
        ] {
            source["rows"][0]["thumbnail"] = json!(value);
            assert!(Snapshot::parse(source.clone(), CASSINI).is_none());
        }
        source["rows"] = json!([{"kind":"document","label":"manual.odt","level":0}]);
        assert!(Snapshot::parse(source.clone(), CASSINI).is_none());
        source["section"] = json!("files");
        assert!(Snapshot::parse(source.clone(), CASSINI).is_some());
        source["title"] = json!("evil\u{202e}fdp.exe");
        assert!(Snapshot::parse(source, CASSINI).is_none());
    }

    #[test]
    fn cassini_paging_keeps_original_row_indices_in_two_columns() {
        let page = json!({"kind":"page","label":"page","level":0});
        let mut source = json!({"section":"pages","rows":[
            {"kind":"previous","label":"Previous"},page,page,page,page,page,
            {"kind":"more","label":"More"}
        ]});
        let doc = Document::parse(&mut source).unwrap();
        assert_eq!(doc.row_indices(0), (1, Some(2)));
        assert_eq!(doc.row_indices(1), (3, Some(4)));
        assert_eq!(doc.row_indices(2), (5, None));
        assert_eq!(doc.slot(1), 0);
        assert_eq!(doc.slot(2), 0);
        assert_eq!(doc.slot(5), 2);
    }
}
