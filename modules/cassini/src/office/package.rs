//! Read individual parts into bounded buffers. No extraction to disk, relationship
//! resolution outside the package, or dispatch to an external application.
use super::{ENCRYPTED, INVALID, TOO_LARGE, attr};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use roxmltree::{Document, ParsingOptions};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use zip::{ZipArchive, result::ZipError};

const MIB: usize = 1024 * 1024;
pub(super) const BODY_LIMIT: usize = 12 * MIB;
pub(super) const STYLE_LIMIT: usize = 3 * MIB;
const IMAGE_LIMIT: usize = 6 * MIB;

pub(super) struct Package<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    links: HashMap<String, String>,
    image_bytes: usize,
    images_left: usize,
    pixels_left: u32,
}

impl<'a> Package<'a> {
    pub(super) fn open(data: &'a [u8], docx: bool) -> Result<Self, String> {
        // Password-protected modern Office documents are stored in a compound
        // container, unlike their ordinary ZIP counterparts.
        if docx && data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") {
            return Err(ENCRYPTED.into());
        }
        let zip = ZipArchive::new(Cursor::new(data)).map_err(|_| INVALID)?;
        if zip.len() > 8192 {
            return Err(TOO_LARGE.into());
        }
        let mut reader = Self {
            zip,
            links: HashMap::new(),
            image_bytes: 12 * MIB,
            images_left: 256,
            pixels_left: 64_000_000,
        };
        if docx {
            if let Some(rels) = reader.text("word/_rels/document.xml.rels", MIB)? {
                let doc = xml(&rels)?;
                for link in doc
                    .descendants()
                    .filter(|n| n.tag_name().name() == "Relationship")
                {
                    if attr(link, "TargetMode").is_some_and(|s| !s.eq_ignore_ascii_case("internal"))
                        || !attr(link, "Type").is_some_and(|s| s.ends_with("/image"))
                    {
                        continue;
                    }
                    if let (Some(id), Some(target)) = (attr(link, "Id"), attr(link, "Target")) {
                        let path = target.strip_prefix("/word/").unwrap_or(target);
                        if path.starts_with("media/") && path.len() <= 1024 && id.len() <= 256 {
                            reader.links.insert(id.to_owned(), format!("word/{path}"));
                        }
                    }
                }
            }
        } else if let Some(raw) = reader.text("META-INF/manifest.xml", MIB)?
            && xml(&raw)?
                .descendants()
                .any(|n| n.tag_name().name() == "encryption-data")
        {
            return Err(ENCRYPTED.into());
        }
        Ok(reader)
    }

    fn part(&mut self, name: &str, limit: usize) -> Result<Option<Vec<u8>>, String> {
        let file = match self.zip.by_name(name) {
            Ok(file) => file,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED)) => {
                return Err(ENCRYPTED.into());
            }
            Err(_) => return Err(INVALID.into()),
        };
        if file.size() > limit as u64 {
            return Err(TOO_LARGE.into());
        }
        let mut bytes = Vec::new();
        let size = file.size();
        file.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() > limit {
            return Err(TOO_LARGE.into());
        }
        if bytes.len() as u64 != size {
            return Err(INVALID.into());
        }
        Ok(Some(bytes))
    }

    pub(super) fn text(&mut self, name: &str, limit: usize) -> Result<Option<String>, String> {
        self.part(name, limit)?
            .map(|raw| String::from_utf8(raw).map_err(|_| INVALID.into()))
            .transpose()
    }

    pub(super) fn picture(&mut self, node: roxmltree::Node<'_, '_>) -> Option<String> {
        self.images_left = self.images_left.checked_sub(1)?;
        let limit = IMAGE_LIMIT.min(self.image_bytes);
        if limit == 0 {
            return None;
        }
        let bytes = if let Some(encoded) = node
            .children()
            .find(|n| n.tag_name().name() == "binary-data")
        {
            let raw = encoded.text()?;
            if raw.len() > limit * 2 {
                return None;
            }
            let packed: Vec<_> = raw.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            STANDARD.decode(packed).ok()?
        } else {
            let name = if node.tag_name().name() == "image" {
                let path = attr(node, "href")?;
                let path = path.strip_prefix("./").unwrap_or(path);
                if !path.starts_with("Pictures/") || path.len() > 1024 {
                    return None;
                }
                path.to_owned()
            } else {
                let id = attr(node, "embed").or_else(|| attr(node, "id"))?;
                self.links.get(id)?.clone()
            };
            if name.contains([':', '\\']) || name.split('/').any(|p| matches!(p, "" | ".." | ".")) {
                return None;
            }
            self.part(&name, limit).ok()??
        };
        if bytes.len() > limit {
            return None;
        }
        self.image_bytes -= bytes.len();
        // Whitelist raster data by its actual content, never the file extension
        // or the declared MIME type. SVG documents are not a supported image.
        let reader = ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?;
        let mime = match reader.format()? {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpeg",
            _ => return None,
        };
        let (w, h) = reader.into_dimensions().ok()?;
        if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 24_000_000 {
            return None;
        }
        self.pixels_left = self.pixels_left.checked_sub(w * h)?;
        Some(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(bytes)
        ))
    }
}

pub(super) fn xml(s: &str) -> Result<Document<'_>, String> {
    let opts = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 240_000,
        ..Default::default()
    };
    let doc = Document::parse_with_options(s, opts).map_err(|_| INVALID)?;
    // Check depth iteratively before recursive traversal of containers and runs.
    if doc.descendants().any(|n| n.ancestors().nth(64).is_some()) {
        return Err(TOO_LARGE.into());
    }
    Ok(doc)
}
