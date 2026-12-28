//! MS-DOC PlcBteChpx/PlcBtePapx map file offsets to 512-byte formatting
//! pages. Reading these markers keeps an empty table cell distinct from the
//! end of a row and ties each image to its actual placeholder in the text.
use super::{BAD, LARGE, field, long, short};

#[derive(Clone, Copy, Default)]
pub(super) struct Format {
    pub hidden: bool,
    pub picture: Option<usize>,
    pub heading: usize,
    pub page_before: bool,
    pub table: bool,
    pub row_end: bool,
}

struct Run {
    start: usize,
    end: usize,
    style: Format,
}

pub(super) struct Formatting {
    character: Vec<Run>,
    paragraph: Vec<Run>,
}

impl Formatting {
    pub fn new(word: &[u8], table: &[u8]) -> Result<Self, String> {
        Ok(Self {
            character: runs(word, field(word, table, 12).ok_or(BAD)?, false)?,
            paragraph: runs(word, field(word, table, 13).ok_or(BAD)?, true)?,
        })
    }

    pub fn character(&self, offset: usize) -> Format {
        lookup(&self.character, offset)
    }

    pub fn paragraph(&self, offset: usize) -> Format {
        lookup(&self.paragraph, offset)
    }
}

fn lookup(runs: &[Run], offset: usize) -> Format {
    runs.get(runs.partition_point(|run| run.end <= offset))
        .filter(|run| offset >= run.start)
        .map(|run| run.style)
        .unwrap_or_default()
}

fn runs(word: &[u8], bins: &[u8], paragraph: bool) -> Result<Vec<Run>, String> {
    let mut runs = Vec::new();
    if bins.is_empty() {
        return Ok(runs);
    }
    if bins.len() % 8 != 4 {
        return Err(BAD.into());
    }
    let pages = (bins.len() - 4) / 8;
    if pages > 16_384 {
        return Err(LARGE.into());
    }
    let stride = if paragraph { 13 } else { 1 };
    for i in 0..pages {
        let pos = (long(bins, (pages + 1 + i) * 4).ok_or(BAD)? & 0x3f_ffff) * 512;
        let page = word.get(pos..pos + 512).ok_or(BAD)?;
        let count = usize::from(page[511]);
        let descriptors = (count + 1) * 4;
        if descriptors + count * stride > 511 {
            return Err(BAD.into());
        }
        for j in 0..count {
            let offset = usize::from(page[descriptors + j * stride]) * 2;
            if offset == 0 {
                continue;
            }
            let start = long(page, j * 4).ok_or(BAD)?;
            let end = long(page, (j + 1) * 4).ok_or(BAD)?;
            let mut block = page.get(offset..511).ok_or(BAD)?;
            let size = usize::from(*block.first().ok_or(BAD)?);
            block = &block[1..];
            let len = if !paragraph {
                size
            } else if size != 0 {
                size * 2 - 1
            } else {
                let words = usize::from(*block.first().ok_or(BAD)?);
                block = &block[1..];
                words * 2
            };
            let payload = block.get(..len).ok_or(BAD)?;
            let style = properties(payload, paragraph);
            if runs.len() >= 200_000 {
                return Err(LARGE.into());
            }
            runs.push(Run { start, end, style });
        }
    }
    runs.sort_unstable_by_key(|run| run.end);
    Ok(runs)
}

fn properties(mut bytes: &[u8], paragraph: bool) -> Format {
    let mut fmt = Format::default();
    if paragraph {
        if let Some(level @ 1..=6) = short(bytes, 0) {
            fmt.heading = level;
        }
        bytes = bytes.get(2..).unwrap_or_default();
    }
    while let Some(sprm) = short(bytes, 0) {
        bytes = &bytes[2..];
        let size = match sprm >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            6 if sprm == 0xd608 => 1 + short(bytes, 0).unwrap_or_default(),
            6 => 1 + usize::from(bytes.first().copied().unwrap_or_default()),
            _ => 3,
        };
        let Some(operand) = bytes.get(..size) else {
            break;
        };
        match sprm {
            0x0800 | 0x083c | 0x0802 if !paragraph => fmt.hidden |= operand[0] == 1,
            0x6a03 if !paragraph => fmt.picture = long(operand, 0),
            0x2407 => fmt.page_before = operand[0] == 1,
            0x2416 => fmt.table = operand[0] == 1,
            0x2417 => fmt.row_end = operand[0] == 1,
            0x2640 if operand[0] < 6 => fmt.heading = usize::from(operand[0]) + 1,
            _ => {}
        }
        bytes = &bytes[size..];
    }
    fmt
}
