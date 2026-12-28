use super::{attr, child, val};
use roxmltree::Node;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Style {
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub level: Option<u8>,
    pub align: Option<&'static str>,
    pub before: Option<bool>,
    pub after: Option<bool>,
}

#[derive(Default)]
pub(super) struct Styles {
    entries: HashMap<String, (Style, String)>,
    ordered: HashMap<String, bool>,
}

fn heading(name: &str) -> Option<u8> {
    let lower = name.to_lowercase().replace("_20_", " ");
    let name = lower.trim();
    if matches!(name, "title" | "название") {
        return Some(1);
    }
    let rank = name
        .strip_prefix("heading")
        .or_else(|| name.strip_prefix("заголовок"))?;
    rank.trim()
        .parse::<u8>()
        .ok()
        .filter(|v| *v > 0)
        .map(|v| v.min(6))
}

fn align(text: &str) -> Option<&'static str> {
    match text {
        "left" | "start" => Some("left"),
        "center" => Some("center"),
        "right" | "end" => Some("right"),
        "both" | "justify" => Some("justify"),
        _ => None,
    }
}

fn toggle(n: Node<'_, '_>, tag: &str) -> Option<bool> {
    child(n, tag).map(|v| !matches!(attr(v, "val"), Some("false" | "0" | "off" | "none")))
}

impl Style {
    fn over(self, base: Self) -> Self {
        Self {
            bold: self.bold.or(base.bold),
            italic: self.italic.or(base.italic),
            underline: self.underline.or(base.underline),
            level: self.level.or(base.level),
            align: self.align.or(base.align),
            before: self.before.or(base.before),
            after: self.after.or(base.after),
        }
    }

    fn properties(mut self, node: Node<'_, '_>) -> Self {
        if let Some(p) = child(node, "pPr") {
            if let Some(level) = val(p, "outlineLvl").and_then(|s| s.parse::<u8>().ok()) {
                self.level = (level < 9).then(|| (level + 1).min(6));
            }
            self.align = val(p, "jc").and_then(align).or(self.align);
            self.before = toggle(p, "pageBreakBefore").or(self.before);
            if let Some(section) = child(p, "sectPr") {
                self.after = Some(!matches!(
                    val(section, "type"),
                    Some("continuous" | "nextColumn")
                ));
            }
        }
        if let Some(r) = child(node, "rPr") {
            self.bold = toggle(r, "b").or(self.bold);
            self.italic = toggle(r, "i").or(self.italic);
            self.underline = toggle(r, "u").or(self.underline);
        }
        if let Some(p) = child(node, "paragraph-properties") {
            self.align = attr(p, "text-align").and_then(align).or(self.align);
            self.before = attr(p, "break-before").map(|b| b == "page").or(self.before);
            self.after = attr(p, "break-after").map(|b| b == "page").or(self.after);
        }
        if let Some(r) = child(node, "text-properties") {
            self.bold = attr(r, "font-weight").map(|v| matches!(v, "bold" | "700" | "800" | "900"));
            self.italic = attr(r, "font-style").map(|v| matches!(v, "italic" | "oblique"));
            self.underline = attr(r, "text-underline-style").map(|v| v != "none");
        }
        self
    }
}

impl Styles {
    pub(super) fn read(&mut self, root: Node<'_, '_>) {
        for n in root.descendants().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "style" => {
                    let Some(id) = attr(n, "styleId").or_else(|| attr(n, "name")) else {
                        continue;
                    };
                    let parent = val(n, "basedOn")
                        .or_else(|| attr(n, "parent-style-name"))
                        .unwrap_or("");
                    if id.len() > 256 || parent.len() > 256 {
                        continue;
                    }
                    let level = val(n, "name").and_then(heading).or_else(|| heading(id));
                    let style = Style {
                        level,
                        ..Style::default()
                    }
                    .properties(n);
                    self.entries
                        .insert(id.to_owned(), (style, parent.to_owned()));
                }
                "list-style" => {
                    if let Some(name) = attr(n, "name") {
                        self.ordered.insert(
                            name.to_owned(),
                            child(n, "list-level-style-number").is_some(),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn numbering(&mut self, root: Node<'_, '_>) {
        let mut formats = HashMap::new();
        for n in root
            .children()
            .filter(|c| c.tag_name().name() == "abstractNum")
        {
            if let (Some(id), Some(lvl)) = (attr(n, "abstractNumId"), child(n, "lvl")) {
                formats.insert(id, !matches!(val(lvl, "numFmt"), Some("bullet" | "none")));
            }
        }
        for n in root.children().filter(|c| c.tag_name().name() == "num") {
            if let (Some(id), Some(key)) = (attr(n, "numId"), val(n, "abstractNumId")) {
                self.ordered
                    .insert(id.to_owned(), formats.get(key).copied().unwrap_or(false));
            }
        }
    }

    pub(super) fn ordered(&self, key: &str) -> bool {
        self.ordered.get(key).copied().unwrap_or(false)
    }

    pub(super) fn resolve(&self, n: Node<'_, '_>, base: Style) -> Style {
        let name = child(n, "pPr")
            .and_then(|p| val(p, "pStyle"))
            .or_else(|| child(n, "rPr").and_then(|r| val(r, "rStyle")))
            .or_else(|| attr(n, "style-name"));
        let mut style = Style::default();
        if let Some(mut id) = name.filter(|s| s.len() <= 256) {
            // Bound both cycles in user-defined styles and the cost per run.
            for _ in 0..12 {
                let Some((entry, parent)) = self.entries.get(id) else {
                    style.level = style.level.or_else(|| heading(id));
                    break;
                };
                style = style.over(*entry);
                if parent.is_empty() {
                    break;
                }
                id = parent;
            }
        }
        if n.tag_name().name() == "h" {
            style.level = Some(
                attr(n, "outline-level")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(1)
                    .clamp(1, 6),
            );
        }
        style.over(base).properties(n)
    }
}
