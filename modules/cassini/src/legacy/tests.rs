use super::*;
use std::io::Write;

fn fixture(flags: u16, corrupt_offset: bool) -> Vec<u8> {
    // First piece is compressed Cyrillic, second is UTF-16LE. A final
    // footnote is outside ccpText and must never reach the preview.
    let suffix = " • Cassini\r\u{13}HYPERLINK bad\u{14}Отчёт\u{15}\r";
    let text = format!("{suffix}private");
    let mut word = vec![0_u8; 512];
    for (offset, value) in [
        (0, 0xa5ec_u16),
        (2, 0xc1),
        (6, 0x419),
        (10, flags),
        (32, 14),
        (62, 22),
        (152, 34),
    ] {
        word[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    word[24..28].copy_from_slice(&512_u32.to_le_bytes());
    word[76..80].copy_from_slice(&(6 + suffix.encode_utf16().count() as u32).to_le_bytes());
    word.extend_from_slice(&[0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2]);
    word.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    let mut table = vec![1, 1, 0, 0, 2, 28, 0, 0, 0];
    for position in [0, 6, 6 + text.encode_utf16().count() as u32] {
        table.extend(position.to_le_bytes());
    }
    for address in [0x4000_0400, if corrupt_offset { u32::MAX } else { 518 }] {
        table.extend([0, 0]);
        table.extend(address.to_le_bytes());
        table.extend([0, 0]);
    }
    word[422..426].copy_from_slice(&(table.len() as u32).to_le_bytes());
    let mut doc = CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    doc.create_stream("WordDocument")
        .unwrap()
        .write_all(&word)
        .unwrap();
    let table_name = if flags & 0x200 == 0 {
        "0Table"
    } else {
        "1Table"
    };
    doc.create_stream(table_name)
        .unwrap()
        .write_all(&table)
        .unwrap();
    doc.create_stream("Macros")
        .unwrap()
        .write_all(b"not displayed")
        .unwrap();
    doc.into_inner().into_inner()
}

#[test]
fn decompresses_cyrillic_and_keeps_only_current_story_and_field_results() {
    for flags in [0, 0x200] {
        let result = parse(&fixture(flags, false)).unwrap();
        assert_eq!(
            result["blocks"],
            json!([
                {"type":"p","text":"Привет • Cassini"},
                {"type":"p","text":"Отчёт"}
            ])
        );
        assert!(!result["warnings"].as_array().unwrap().is_empty());
    }
}

#[test]
fn rejects_encryption_corrupt_offsets_and_non_documents() {
    for flags in [0x100, 0x8000] {
        assert_eq!(
            parse(&fixture(flags, false)).unwrap_err(),
            "encrypted_document"
        );
    }
    assert_eq!(parse(&fixture(0, true)).unwrap_err(), BAD);
    assert!(parse(b"not a Word file").is_err());
    assert!(plc_pcd(&[1, 255, 255, 2]).is_none());
    assert!(picture::inline(&[0; 200], 0).is_none());
}

#[test]
fn keeps_empty_cells_and_page_breaks() {
    let mut body = Body::default();
    for row in ["А\x07Б\x07В\x07", "Д\x07\x07Е\x07"] {
        let mut para = Format {
            table: true,
            ..Format::default()
        };
        for ch in row.chars() {
            body.push(ch, para, Format::default()).unwrap();
        }
        para.row_end = true;
        body.push('\x07', para, Format::default()).unwrap();
    }
    for ch in "\x0cГлава\r".chars() {
        body.push(ch, Format::default(), Format::default()).unwrap();
    }
    assert_eq!(
        body.finish()["blocks"],
        json!([
            {"type":"table","rows":[["А","Б","В"],["Д","","Е"]]},
            {"type":"break"}, {"type":"p","text":"Глава"}
        ])
    );
}

#[test]
fn maps_referenced_picture_and_page_properties_from_formatting_pages() {
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};

    let mut word = vec![0; 2048];
    let mut table = Vec::new();
    for (idx, page, properties) in [
        (12, 2_u32, &[9, 0x55, 8, 1, 3, 0x6a, 0, 0, 0, 0][..]),
        (13, 3_u32, &[3, 2, 0, 7, 0x24, 1][..]),
    ] {
        let fc = 154 + 8 * idx;
        word[fc..fc + 4].copy_from_slice(&(table.len() as u32).to_le_bytes());
        word[fc + 4..fc + 8].copy_from_slice(&12_u32.to_le_bytes());
        for address in [512, 514, page] {
            table.extend(address.to_le_bytes());
        }
        let start = page as usize * 512;
        let fkp = &mut word[start..start + 512];
        fkp[..8].copy_from_slice(&table[table.len() - 12..table.len() - 4]);
        fkp[8] = 250; // Word offset, not a byte offset.
        fkp[500..500 + properties.len()].copy_from_slice(properties);
        fkp[511] = 1;
    }

    let fmt = Formatting::new(&word, &table).unwrap();
    assert_eq!(fmt.character(514).picture, None);
    assert_eq!(fmt.character(512).picture, Some(0));
    assert!(fmt.paragraph(512).page_before);
    assert_eq!(fmt.paragraph(512).heading, 2);

    let mut image = Vec::new();
    PngEncoder::new(&mut image)
        .write_image(&[10, 20, 30], 1, 1, ExtendedColorType::Rgb8)
        .unwrap();
    let mut pic = vec![0; 68 + 8 + 36 + 8 + 17];
    pic.extend_from_slice(&image);
    let length = pic.len() as u32;
    pic[0..4].copy_from_slice(&length.to_le_bytes());
    pic[4..8].copy_from_slice(&[68, 0, 100, 0]);
    pic[70..72].copy_from_slice(&[7, 0xf0]);
    pic[72..76].copy_from_slice(&(length - 76).to_le_bytes());
    pic[112..116].copy_from_slice(&[0, 0x6e, 0x1e, 0xf0]);
    pic[116..120].copy_from_slice(&(length - 120).to_le_bytes());
    let mut body = Body {
        pictures: pic,
        ..Body::default()
    };
    body.push('\x01', fmt.paragraph(512), fmt.character(512))
        .unwrap();
    body.push('\x01', Format::default(), fmt.character(514))
        .unwrap();
    let doc = body.finish();
    assert_eq!(doc["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(
        doc["blocks"][0]["src"],
        picture::source("image/png", &image)
    );
    assert_eq!(doc["warnings"].as_array().unwrap().len(), 2);
}
