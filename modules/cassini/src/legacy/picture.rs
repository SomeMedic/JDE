//! Inline pictures only. Follow PICF → OfficeArtFBSE → OfficeArtBlip records
//! in the Data stream, never search arbitrary document bytes for images.
use super::{long, short};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use std::io::Cursor;

pub(super) fn inline(data: &[u8], offset: usize) -> Option<(&'static str, &[u8])> {
    let pic = data.get(offset..offset + long(data, offset)?)?;
    if short(pic, 4)? != 68 || short(pic, 6)? != 100 {
        return None;
    }
    let mut records = pic.get(68..)?;
    for _ in 0..16 {
        let size = long(records, 4)?;
        let payload = records.get(8..8 + size)?;
        if short(records, 2)? == 0xf007 {
            let blip = payload.get(36 + usize::from(*payload.get(33)?)..)?;
            let (mime, format) = match short(blip, 2)? {
                0xf01d | 0xf02a => ("image/jpeg", ImageFormat::Jpeg),
                0xf01e => ("image/png", ImageFormat::Png),
                _ => return None,
            };
            let uids = if short(blip, 0)? & 0x10 == 0 { 16 } else { 32 };
            let image = blip.get(8 + uids + 1..8 + long(blip, 4)?)?;
            if image.len() > 8 * 1024 * 1024 {
                return None;
            }
            let (w, h) = ImageReader::with_format(Cursor::new(image), format)
                .into_dimensions()
                .ok()?;
            if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 16_000_000 {
                return None;
            }
            return Some((mime, image));
        }
        records = records.get(8 + size..)?;
    }
    None
}

pub(super) fn source(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", STANDARD.encode(bytes))
}
