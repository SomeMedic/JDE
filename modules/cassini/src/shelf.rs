//! A separate, revision-checked reading list for each trusted workspace.
use jde_module_sdk::{Context, Value, json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const LIMIT: usize = 48;
const INVALID: &str = "invalid_data";

pub fn format(path: &str) -> Result<String, String> {
    if path.len() > 4096
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|p| matches!(p, "" | "." | "..") || p.len() > 255)
    {
        return Err("invalid_path".into());
    }
    let extension = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(extension.as_str(), "pdf" | "doc" | "docx" | "odt") {
        return Err("unsupported_format".into());
    }
    Ok(extension)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Position {
    page: usize,
    offset: f64,
    zoom: u16,
    fit: String,
    mode: String,
    section: String,
    bookmarks: BTreeSet<usize>,
    query: String,
    hit: usize,
}

impl Position {
    fn valid(&self) -> bool {
        (1..=20_000).contains(&self.page)
            && (0.0..=1.0).contains(&self.offset)
            && (25..=400).contains(&self.zoom)
            && matches!(self.fit.as_str(), "page" | "width" | "custom")
            && matches!(self.mode.as_str(), "atlas" | "spread" | "split")
            && matches!(
                self.section.as_str(),
                "pages" | "bookmarks" | "outline" | "search"
            )
            && self.bookmarks.len() <= 512
            && self.bookmarks.iter().all(|p| (1..=20_000).contains(p))
            && self.query.len() <= 512
            && !self.query.chars().any(char::is_control)
            && self.hit <= 10000
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    fingerprint: u64,
    position: Position,
}

#[derive(Default)]
pub struct Shelf {
    project: String,
    revision: u64,
    entries: Vec<Entry>,
}
impl Shelf {
    pub fn load(ctx: &mut Context<'_>) -> Result<Self, String> {
        let mut saved = ctx.workspace_load()?;
        let revision = saved["revision"].as_u64().ok_or(INVALID)?;
        let project = saved["name"].as_str().ok_or(INVALID)?.to_owned();
        let entries: Vec<Entry> = if revision == 0 && saved["value"].is_null() {
            vec![]
        } else {
            serde_json::from_value(saved["value"].take()).map_err(|_| INVALID)?
        };
        if entries.len() > LIMIT
            || entries
                .iter()
                .any(|e| format(&e.path).is_err() || !e.position.valid())
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            project,
            revision,
            entries,
        })
    }

    pub fn state(&self, locale: &str, initial: Option<&str>) -> Value {
        let recent: Vec<_> = self
            .entries
            .iter()
            .map(|e| json!({"path":e.path,"page":e.position.page}))
            .collect();
        json!({"kind":"state","locale":locale,"initial":initial,"project":self.project,"recent":recent,"revision":self.revision})
    }
    pub fn restore(&self, path: &str, fingerprint: u64) -> (Value, bool) {
        let Some(entry) = self.entries.iter().find(|e| e.path == path) else {
            return (Value::Null, false);
        };
        let mut pos = entry.position.clone();
        let changed = entry.fingerprint != fingerprint;
        if changed {
            pos.offset = 0.;
            pos.hit = 0;
            pos.query.clear();
            pos.section = "pages".into();
        }
        (json!(pos), changed)
    }

    pub fn update(
        &mut self,
        ctx: &mut Context<'_>,
        revision: Option<u64>,
        path: &str,
        fingerprint: u64,
        position: Option<Value>,
    ) -> Result<Value, String> {
        if revision != Some(self.revision) {
            return Err("conflict".into());
        }
        format(path)?;
        let mut next = self.entries.clone();
        next.retain(|e| e.path != path);
        if let Some(position) = position {
            let position: Position = serde_json::from_value(position).map_err(|_| INVALID)?;
            if !position.valid() {
                return Err(INVALID.into());
            }
            next.insert(
                0,
                Entry {
                    path: path.to_owned(),
                    fingerprint,
                    position,
                },
            );
        }
        next.truncate(LIMIT);
        self.revision = ctx.workspace_save(self.revision, json!(next))?;
        self.entries = next;
        Ok(json!({"revision":self.revision}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reading_state_is_typed_bounded_and_resets_stale_matches() {
        let mut p:Position=serde_json::from_value(json!({"page":2,"offset":0.6,"zoom":140,"fit":"width","mode":"split","section":"search","bookmarks":[1,2],"query":"Касси́ни","hit":1})).unwrap();
        assert!(p.valid());
        let shelf = Shelf {
            entries: vec![Entry {
                path: "папка/обзор.PDF".into(),
                fingerprint: 4,
                position: p.clone(),
            }],
            ..Default::default()
        };
        assert_eq!(shelf.restore("папка/обзор.PDF", 4), (json!(p), false));
        let (moved, changed) = shelf.restore("папка/обзор.PDF", 8);
        assert!(changed);
        assert_eq!(moved["query"], "");
        assert_eq!(moved["bookmarks"], json!([1, 2]));
        p.offset = 2.;
        assert!(!p.valid());
        for bad in [
            "../file.pdf",
            "file.docx.exe",
            "/x.pdf",
            "file.docm",
            "x\\y.odt",
        ] {
            assert!(format(bad).is_err());
        }
    }
}
