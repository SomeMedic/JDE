//! Read the main Word 97–2003 story. Only follow the current CLX text pieces
//! and referenced inline pictures. Fast-saved data, field instructions, VBA,
//! links, OLE objects and other stories are never used as fallback content.
mod formatting;
mod picture;

use cfb::CompoundFile;
use encoding_rs::{WINDOWS_1251, WINDOWS_1252};
use formatting::{Format, Formatting};
use serde_json::{Value, json};
use std::io::{Cursor, Read};

const BAD: &str = "invalid_document";
const LARGE: &str = "document_too_large";
const MAX_CHARS: usize = 4_000_000;
const MAX_BLOCKS: usize = 40_000;

fn short(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?) as usize)
}

fn long(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?) as usize)
}

fn stream(
    doc: &mut CompoundFile<Cursor<&[u8]>>,
    name: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let mut source = doc.open_stream(name).map_err(|_| BAD)?;
    if source.len() > limit as u64 {
        return Err(LARGE.into());
    }
    let mut bytes = vec![0; source.len() as usize];
    source.read_exact(&mut bytes).map_err(|_| BAD)?;
    Ok(bytes)
}

// FibRgFcLcb97 follows 14 short words and 22 long words.
fn field<'a>(word: &[u8], table: &'a [u8], n: usize) -> Option<&'a [u8]> {
    let i = 154 + n * 8;
    let start = long(word, i)?;
    table.get(start..start + long(word, i + 4)?)
}

fn plc_pcd(mut clx: &[u8]) -> Option<&[u8]> {
    // A CLX contains zero or more property records followed by one Pcdt.
    while clx.first() == Some(&1) {
        clx = clx.get(3 + short(clx, 1)?..)?;
    }
    if clx.first() != Some(&2) {
        return None;
    }
    let pcs = clx.get(5..5 + long(clx, 1)?)?;
    (pcs.len() >= 16 && pcs.len() % 12 == 4 && long(pcs, 0) == Some(0)).then_some(pcs)
}

pub fn parse(data: &[u8]) -> Result<Value, String> {
    if data.len() > 64 * 1024 * 1024 {
        return Err(LARGE.into());
    }
    let mut doc = CompoundFile::open(Cursor::new(data)).map_err(|_| BAD)?;
    if doc.is_stream("EncryptedPackage") {
        return Err("encrypted_document".into());
    }
    let word = stream(&mut doc, "WordDocument", data.len())?;
    if short(&word, 0) != Some(0xa5ec) {
        return Err(BAD.into());
    }
    let flags = short(&word, 10).ok_or(BAD)?;
    if flags & 0x8100 != 0 {
        return Err("encrypted_document".into());
    }
    if !(0xc1..=0x112).contains(&short(&word, 2).ok_or(BAD)?) {
        return Err("unsupported_format".into());
    }
    if short(&word, 32) != Some(14)
        || short(&word, 62) != Some(22)
        || short(&word, 152).ok_or(BAD)? < 34
    {
        return Err(BAD.into());
    }
    let chars = long(&word, 76).ok_or(BAD)?;
    if chars > MAX_CHARS {
        return Err(LARGE.into());
    }
    let table = stream(
        &mut doc,
        if flags & 0x200 == 0 {
            "0Table"
        } else {
            "1Table"
        },
        data.len(),
    )?;
    let pieces = plc_pcd(field(&word, &table, 33).ok_or(BAD)?).ok_or(BAD)?;
    let count = (pieces.len() - 4) / 12;
    if count > 200_000 {
        return Err(LARGE.into());
    }
    if long(pieces, count * 4).ok_or(BAD)? < chars {
        return Err(BAD.into());
    }
    let mut body = Body::default();
    if doc.is_stream("Data") {
        body.pictures = stream(&mut doc, "Data", data.len())?;
    }
    let fmt = Formatting::new(&word, &table)?;
    let encoding = match short(&word, 6).ok_or(BAD)? & 0x3ff {
        0x02 | 0x19 | 0x22 | 0x23 | 0x2f => WINDOWS_1251,
        _ => WINDOWS_1252,
    };
    let mut cp = 0;
    for i in 0..count {
        if cp == chars {
            break;
        }
        let end = long(pieces, (i + 1) * 4).ok_or(BAD)?.min(chars);
        let len = end.checked_sub(cp).ok_or(BAD)?;
        let descriptor = long(pieces, (count + 1) * 4 + i * 8 + 2).ok_or(BAD)?;
        let compressed = descriptor & 0x4000_0000 != 0;
        let mut fc = descriptor & 0x3fff_ffff;
        if compressed {
            fc /= 2;
        }
        if fc < long(&word, 24).ok_or(BAD)? || fc < 426 {
            return Err(BAD.into());
        }
        let width = if compressed { 1 } else { 2 };
        let bytes = word.get(fc..fc + width * len).ok_or(BAD)?;
        let text = if compressed {
            encoding.decode_without_bom_handling(bytes).0
        } else {
            encoding_rs::UTF_16LE.decode_without_bom_handling(bytes).0
        };
        for ch in text.chars() {
            let run = fmt.character(fc);
            if body.visible(ch)? && !run.hidden {
                body.push(ch, fmt.paragraph(fc), run)?;
            }
            fc += width * ch.len_utf16();
        }
        cp = end;
    }
    if cp != chars {
        return Err(BAD.into());
    }
    Ok(body.finish())
}

#[derive(Default)]
struct Body {
    blocks: Vec<Value>,
    fields: Vec<bool>,
    pictures: Vec<u8>,
    image_count: usize,
    image_bytes: usize,
    omitted_image: bool,
    paragraph: String,
    in_paragraph: bool,
    row: Vec<String>,
    rows: Vec<Vec<String>>,
    cells: usize,
}

impl Body {
    fn visible(&mut self, ch: char) -> Result<bool, String> {
        match ch {
            '\u{13}' => {
                if self.fields.len() == 32 {
                    return Err(BAD.into());
                }
                self.fields.push(false);
            }
            '\u{14}' => {
                if let Some(field) = self.fields.last_mut() {
                    *field = true;
                }
            }
            '\u{15}' => {
                self.fields.pop();
            }
            _ => return Ok(!self.fields.contains(&false)),
        }
        Ok(false)
    }

    fn push(&mut self, ch: char, para: Format, run: Format) -> Result<(), String> {
        if !self.in_paragraph && para.page_before {
            self.flush(0);
            self.page();
        }
        self.in_paragraph = true;
        match ch {
            '\x07' => {
                self.in_paragraph = false;
                if para.row_end
                    || (!para.table && !self.row.is_empty() && self.paragraph.is_empty())
                {
                    self.end_row();
                } else {
                    self.cells += 1;
                    if self.cells > 100_000 || self.row.len() >= 256 {
                        return Err(LARGE.into());
                    }
                    self.row.push(std::mem::take(&mut self.paragraph));
                }
            }
            '\r' if para.table => self.paragraph.push('\n'),
            '\r' | '\x0c' => {
                self.flush(para.heading);
                if ch == '\x0c' {
                    self.page();
                }
            }
            '\x01' => {
                self.image_count += 1;
                if self.image_count <= 128
                    && let Some(offset) = run.picture
                    && let Some((mime, payload)) = picture::inline(&self.pictures, offset)
                {
                    self.image_bytes += payload.len();
                    if self.image_bytes > 12 * 1024 * 1024 {
                        return Err(LARGE.into());
                    }
                    let src = picture::source(mime, payload);
                    self.flush(para.heading);
                    self.blocks.push(json!({"type":"image", "src":src}));
                    self.in_paragraph = true;
                } else {
                    self.omitted_image = true;
                }
            }
            '\x08' => self.omitted_image = true,
            '\x0b' | '\n' => self.paragraph.push('\n'),
            '\x1e' => self.paragraph.push('\u{2011}'),
            '\t' => self.paragraph.push('\t'),
            _ if !ch.is_control() => self.paragraph.push(ch),
            _ => {}
        }
        if self.blocks.len() > MAX_BLOCKS || self.rows.len() > MAX_BLOCKS {
            return Err(LARGE.into());
        }
        Ok(())
    }

    fn end_row(&mut self) {
        if !self.row.is_empty() {
            self.rows.push(std::mem::take(&mut self.row));
        }
    }

    fn flush(&mut self, heading: usize) {
        self.in_paragraph = false;
        self.end_row();
        if !self.rows.is_empty() {
            self.blocks.push(json!({"type":"table", "rows":self.rows}));
            self.rows.clear();
        }
        if !self.paragraph.is_empty() {
            let mut block = json!({"type":"p", "text":self.paragraph});
            if heading != 0 {
                block["level"] = json!(heading);
            }
            self.blocks.push(block);
            self.paragraph.clear();
        }
    }

    fn page(&mut self) {
        if self.blocks.last().is_some_and(|b| b["type"] != "break") {
            self.blocks.push(json!({"type":"break"}));
        }
    }

    fn finish(mut self) -> Value {
        self.flush(0);
        if self.blocks.last().is_some_and(|b| b["type"] == "break") {
            self.blocks.pop();
        }
        if self.blocks.is_empty() {
            self.blocks.push(json!({"type":"p","text":""}));
        }
        let mut warnings = vec![
            "Legacy Word preview approximates layout and may omit formatting, floating objects, headers and footnotes.",
        ];
        if self.omitted_image {
            warnings.push("Some images or embedded objects could not be displayed.");
        }
        let mut result = json!({"warnings":warnings});
        result["blocks"] = Value::Array(self.blocks);
        result
    }
}

#[cfg(test)]
mod tests;
