//! Structured, read-only OOXML/ODF import. The interface receives inert text,
//! formatting flags and whitelisted raster images, never a document's markup.
mod package;
mod styles;

use package::{BODY_LIMIT, Package, STYLE_LIMIT, xml};
use roxmltree::Node;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use styles::{Style, Styles};

const INVALID: &str = "invalid_document";
const TOO_LARGE: &str = "document_too_large";
const ENCRYPTED: &str = "encrypted_document";
const REFLOW: &str = "Office layout is approximate. Pagination and formatting may differ.";
const OMITTED: &str = "Some images or embedded objects could not be displayed.";

fn attr<'a>(n: Node<'a, '_>, key: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == key).map(|a| a.value())
}

fn child<'a, 'i>(n: Node<'a, 'i>, key: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == key)
}

fn val<'a>(n: Node<'a, '_>, key: &str) -> Option<&'a str> {
    child(n, key).and_then(|c| attr(c, "val"))
}

pub fn parse(data: &[u8], format: &str) -> Result<Value, String> {
    let docx = match format {
        "docx" => true,
        "odt" => false,
        _ => return Err("unsupported_format".into()),
    };
    let mut package = Package::open(data, docx)?;
    let (content, style_path) = if docx {
        ("word/document.xml", "word/styles.xml")
    } else {
        ("content.xml", "styles.xml")
    };
    let raw = package.text(content, BODY_LIMIT)?.ok_or(INVALID)?;
    let doc = xml(&raw)?;
    let root = doc.root_element();
    let body = child(root, "body").ok_or(INVALID)?;
    let body = match (docx, root.tag_name().name()) {
        (true, "document") => body,
        (false, "document-content") => child(body, "text").ok_or(INVALID)?,
        _ => return Err(INVALID.into()),
    };
    let mut styles = Styles::default();
    if let Some(s) = package.text(style_path, STYLE_LIMIT)? {
        styles.read(xml(&s)?.root_element());
    }
    if docx {
        if let Some(s) = package.text("word/numbering.xml", STYLE_LIMIT)? {
            styles.numbering(xml(&s)?.root_element());
        }
    } else if let Some(auto) = child(root, "automatic-styles") {
        styles.read(auto);
    }
    let mut reader = Reader {
        docx,
        package,
        styles,
        counters: HashMap::new(),
        text_left: 6 * 1024 * 1024,
        cells_left: 100_000,
        warnings: BTreeSet::from([REFLOW]),
        blocks: Vec::new(),
    };
    reader.walk(body, None)?;
    if reader.blocks.last().is_some_and(|b| b["type"] == "break") {
        reader.blocks.pop();
    }
    let mut result = json!({"warnings":reader.warnings});
    result["blocks"] = Value::Array(reader.blocks);
    Ok(result)
}

struct Reader<'a> {
    docx: bool,
    package: Package<'a>,
    styles: Styles,
    counters: HashMap<String, usize>,
    text_left: usize,
    cells_left: usize,
    warnings: BTreeSet<&'static str>,
    blocks: Vec<Value>,
}

#[derive(Default)]
struct Paragraph {
    runs: Vec<(Style, String)>,
    text: String,
    // In tables, collect image blocks after their parent table.
    in_table: bool,
    extras: Vec<Value>,
}

impl Paragraph {
    fn take(&mut self, style: Style) -> Value {
        let mut p = json!({"type":"p"});
        p["text"] = Value::String(std::mem::take(&mut self.text));
        if let Some(level) = style.level {
            p["level"] = level.into();
        }
        if let Some(align) = style.align {
            p["align"] = align.into();
        }
        if self.runs.iter().any(|(s, _)| {
            s.bold == Some(true) || s.italic == Some(true) || s.underline == Some(true)
        }) {
            p["runs"] = Value::Array(
                self.runs
                    .drain(..)
                    .map(|(s, text)| {
                        let mut run = json!({});
                        run["text"] = Value::String(text);
                        for (name, value) in [
                            ("bold", s.bold),
                            ("italic", s.italic),
                            ("underline", s.underline),
                        ] {
                            if value == Some(true) {
                                run[name] = true.into();
                            }
                        }
                        run
                    })
                    .collect(),
            );
        } else {
            self.runs.clear();
        }
        p
    }
}

impl Reader<'_> {
    fn emit(&mut self, block: Value) -> Result<(), String> {
        if self.blocks.len() >= 50_000 {
            return Err(TOO_LARGE.into());
        }
        if block["type"] != "break" || self.blocks.last().is_some_and(|b| b["type"] != "break") {
            self.blocks.push(block);
        }
        Ok(())
    }

    fn walk(&mut self, parent: Node<'_, '_>, mut marker: Option<String>) -> Result<(), String> {
        for n in parent.children().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "p" | "h" => {
                    let marker = marker.take().or_else(|| self.word_marker(n));
                    self.paragraph(n, marker.as_deref())?;
                }
                "tbl" | "table" => self.table(n)?,
                "list" if !self.docx => {
                    let ordered = self.styles.ordered(attr(n, "style-name").unwrap_or(""));
                    let mut index = 0usize;
                    for item in n.children().filter(|i| i.tag_name().name() == "list-item") {
                        index = attr(item, "start-value")
                            .and_then(|s| s.parse::<u32>().ok())
                            .map(|k| k as usize)
                            .unwrap_or(index + 1);
                        let prefix = if ordered {
                            format!("{index}. ")
                        } else {
                            "• ".into()
                        };
                        self.walk(item, Some(prefix))?;
                    }
                }
                "section" | "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo"
                | "table-of-content" | "index-body" | "index-title" | "text-box" => {
                    self.walk(n, None)?;
                }
                "altChunk" | "object" | "object-ole" => {
                    self.warnings.insert(OMITTED);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn word_marker(&mut self, n: Node<'_, '_>) -> Option<String> {
        if !self.docx {
            return None;
        }
        let props = child(n, "pPr")?;
        let key = child(props, "numPr")
            .and_then(|p| val(p, "numId"))
            .or_else(|| {
                val(props, "pStyle").filter(|id| matches!(*id, "ListBullet" | "ListNumber"))
            })?;
        if key == "0" {
            return None;
        }
        if key == "ListNumber" || self.styles.ordered(key) {
            let count = self.counters.entry(key.to_owned()).or_default();
            *count += 1;
            Some(format!("{count}. "))
        } else {
            Some("• ".into())
        }
    }

    fn paragraph(&mut self, n: Node<'_, '_>, marker: Option<&str>) -> Result<(), String> {
        let style = self.styles.resolve(n, Style::default());
        if style.before == Some(true) {
            self.emit(json!({"type":"break"}))?;
        }
        let start = self.blocks.len();
        let mut p = Paragraph::default();
        if let Some(prefix) = marker {
            self.append(&mut p, style, prefix)?;
        }
        self.inline(n, style, &mut p)?;
        if !p.text.is_empty() || self.blocks.len() == start {
            self.emit(p.take(style))?;
        }
        if style.after == Some(true) {
            self.emit(json!({"type":"break"}))?;
        }
        Ok(())
    }

    fn append(&mut self, p: &mut Paragraph, style: Style, s: &str) -> Result<(), String> {
        self.text_left = self.text_left.checked_sub(s.len()).ok_or(TOO_LARGE)?;
        p.text.push_str(s);
        if !p.in_table && !s.is_empty() {
            if let Some((prev, text)) = p.runs.last_mut()
                && *prev == style
            {
                text.push_str(s);
            } else {
                p.runs.push((style, s.to_owned()));
            }
        }
        Ok(())
    }

    fn inline(
        &mut self,
        node: Node<'_, '_>,
        style: Style,
        p: &mut Paragraph,
    ) -> Result<(), String> {
        for n in node.children() {
            if n.is_text() && !self.docx {
                self.append(p, style, n.text().unwrap_or(""))?;
                continue;
            }
            match n.tag_name().name() {
                "t" if self.docx => self.append(p, style, n.text().unwrap_or(""))?,
                "r" | "span" => self.inline(n, self.styles.resolve(n, style), p)?,
                "s" if !self.docx => {
                    let count = repeat(n, "c", 4096)?;
                    self.append(p, style, &" ".repeat(count))?;
                }
                "tab" => self.append(p, style, "\t")?,
                "noBreakHyphen" => self.append(p, style, "‑")?,
                "br" | "soft-page-break" if attr(n, "type") == Some("page") || !self.docx => {
                    if p.in_table {
                        self.append(p, style, "\n")?;
                    } else {
                        if !p.text.is_empty() {
                            self.emit(p.take(style))?;
                        }
                        self.emit(json!({"type":"break"}))?;
                    }
                }
                "br" | "cr" | "line-break" => self.append(p, style, "\n")?,
                "drawing" | "pict" | "frame" | "image" => {
                    if let Some(image) = n
                        .descendants()
                        .find(|v| matches!(v.tag_name().name(), "blip" | "imagedata" | "image"))
                        && let Some(src) = self.package.picture(image)
                    {
                        let alt = n
                            .descendants()
                            .find_map(|v| match v.tag_name().name() {
                                "docPr" => attr(v, "descr").or_else(|| attr(v, "title")),
                                "title" | "desc" => v.text(),
                                _ => None,
                            })
                            .unwrap_or("")
                            .chars()
                            .take(512)
                            .collect::<String>();
                        let mut block = json!({"type":"image","alt":alt});
                        block["src"] = Value::String(src);
                        image_size(n, &mut block);
                        if p.in_table {
                            p.extras.push(block);
                        } else {
                            if !p.text.is_empty() {
                                self.emit(p.take(style))?;
                            }
                            self.emit(block)?;
                        }
                    } else if let Some(text) = n
                        .descendants()
                        .find(|v| matches!(v.tag_name().name(), "txbxContent" | "text-box"))
                    {
                        self.inline(text, style, p)?;
                    } else {
                        self.warnings.insert(OMITTED);
                    }
                }
                "p" | "h" => {
                    if !p.text.is_empty() {
                        self.append(p, style, "\n")?;
                    }
                    self.inline(n, style, p)?;
                }
                "AlternateContent" => {
                    if let Some(choice) = child(n, "Choice").or_else(|| child(n, "Fallback")) {
                        self.inline(choice, style, p)?;
                    }
                }
                "object" | "object-ole" | "plugin" | "altChunk" => {
                    self.warnings.insert(OMITTED);
                }
                // Read cached field results and hyperlink labels as ordinary text.
                // Fields, tracked deletions, scripts and link targets stay inert.
                "hyperlink" | "a" | "fldSimple" | "sdt" | "sdtContent" | "ins" | "moveTo"
                | "smartTag" | "customXml" | "date" | "time" | "page-number" | "page-count"
                | "sequence" | "bookmark-ref" | "reference-ref" | "author-name"
                | "sender-lastname" | "user-field-get" | "variable-get" | "ruby" | "ruby-base"
                | "note-citation" | "index-entry-text" | "math" | "oMath" | "oMathPara" => {
                    self.inline(n, style, p)?
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn table(&mut self, n: Node<'_, '_>) -> Result<(), String> {
        let mut rows = Vec::new();
        let mut cell = Paragraph {
            in_table: true,
            ..Paragraph::default()
        };
        for row in n.descendants().filter(|r| {
            matches!(r.tag_name().name(), "tr" | "table-row")
                && r.ancestors()
                    .find(|v| matches!(v.tag_name().name(), "table" | "tbl"))
                    == Some(n)
        }) {
            let copies = repeat(row, "number-rows-repeated", 4096)?;
            if rows.len() + copies > 4096 {
                return Err(TOO_LARGE.into());
            }
            let mut cells = Vec::new();
            for c in row.children().filter(|c| {
                matches!(
                    c.tag_name().name(),
                    "tc" | "table-cell" | "covered-table-cell"
                )
            }) {
                let columns = repeat(c, "number-columns-repeated", 256)?;
                if cells.len() + columns > 256 {
                    return Err(TOO_LARGE.into());
                }
                self.cells_left = self
                    .cells_left
                    .checked_sub(columns * copies)
                    .ok_or(TOO_LARGE)?;
                self.inline(c, Style::default(), &mut cell)?;
                let text = std::mem::take(&mut cell.text);
                let extra_bytes = text
                    .len()
                    .checked_mul(columns * copies - 1)
                    .ok_or(TOO_LARGE)?;
                self.text_left = self.text_left.checked_sub(extra_bytes).ok_or(TOO_LARGE)?;
                cells.extend(std::iter::repeat_n(Value::String(text), columns));
            }
            if !cells.is_empty() {
                rows.extend(std::iter::repeat_n(Value::Array(cells), copies));
            }
        }
        if !rows.is_empty() {
            let mut table = json!({"type":"table"});
            table["rows"] = Value::Array(rows);
            self.emit(table)?;
        }
        for block in cell.extras {
            self.emit(block)?;
        }
        Ok(())
    }
}

// DrawingML uses 914,400 units per inch. OpenDocument frame lengths carry
// their units. Only send positive, bounded pixel counts to the rendering UI.
fn image_size(frame: Node<'_, '_>, block: &mut Value) {
    let extent = frame
        .descendants()
        .find(|v| v.tag_name().name() == "extent");
    for (key, axis) in [("width", "cx"), ("height", "cy")] {
        let pixels = if let Some(extent) = extent {
            attr(extent, axis)
                .and_then(|s| s.parse::<u64>().ok())
                .map(|n| n as f64 / 9525.0)
        } else {
            attr(frame, key).and_then(|s| {
                [
                    ("cm", 96.0 / 2.54),
                    ("mm", 96.0 / 25.4),
                    ("in", 96.0),
                    ("pt", 96.0 / 72.0),
                    ("pc", 16.0),
                    ("px", 1.0),
                ]
                .into_iter()
                .find_map(|(unit, scale)| {
                    let value = s.strip_suffix(unit)?.parse::<f64>().ok()?;
                    Some(value * scale)
                })
            })
        };
        if let Some(px) = pixels.filter(|x| (0.5..=8192.0).contains(x)) {
            block[key] = (px.round() as u32).into();
        }
    }
}

fn repeat(n: Node<'_, '_>, name: &str, max: usize) -> Result<usize, String> {
    let Some(s) = attr(n, name) else {
        return Ok(1);
    };
    s.parse()
        .ok()
        .filter(|v| (1..=max).contains(v))
        .ok_or_else(|| TOO_LARGE.into())
}

#[cfg(test)]
mod tests;
