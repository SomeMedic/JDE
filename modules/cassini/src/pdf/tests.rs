use super::*;
use image::ImageFormat;
use std::fmt::Write;

fn stream(text: &str) -> String {
    format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len())
}

// Construct an ordinary cross-referenced PDF entirely in memory. The embedded
// Unicode map makes the selectable text different from the stream's raw bytes.
fn fixture() -> Vec<u8> {
    let mut pdf = String::from("%PDF-1.7\n");
    let mut xref = String::from("0000000000 65535 f \n");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /Outlines 7 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 320 440] /CropBox [10 10 310 430] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".into(),
        stream("0.1 0.3 0.8 rg 40 220 120 60 re f BT /F1 18 Tf 50 360 Td (ABCD) Tj ET"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding /ToUnicode 6 0 R >>".into(),
        stream("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n4 beginbfchar\n<41> <0422>\n<42> <0435>\n<43> <0441>\n<44> <0442>\nendbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend"),
        "<< /Type /Outlines /First 8 0 R /Last 8 0 R /Count 1 >>".into(),
        "<< /Title (Atlas) /Parent 7 0 R /Dest [3 0 R /Fit] >>".into(),
    ];
    let size = objects.len() + 1;
    for (index, object) in objects.iter().enumerate() {
        writeln!(xref, "{:010} 00000 n ", pdf.len()).unwrap();
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let offset = pdf.len();
    writeln!(
        pdf,
        "xref\n0 {size}\n{xref}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF"
    )
    .unwrap();
    pdf.into_bytes()
}

#[test]
fn outline_text_and_raster_share_the_same_page() {
    let doc = Document::open(fixture()).unwrap();
    let info = doc.info();
    assert_eq!(info["pages"], 1);
    assert_eq!(
        info["outline"][0],
        json!({"page": 1, "title": "Atlas", "level": 0})
    );
    let page = doc.render(1, 300).unwrap();
    assert_eq!(page["width"], 300);
    assert_eq!(page["height"], 420);
    let jpg = page["src"]
        .as_str()
        .unwrap()
        .strip_prefix("data:image/jpeg;base64,")
        .unwrap();
    let decoded =
        image::load_from_memory_with_format(&STANDARD.decode(jpg).unwrap(), ImageFormat::Jpeg)
            .unwrap()
            .to_rgb8();
    let pixel = decoded.get_pixel(80, 180);
    assert!(pixel[2] > 150 && pixel[0] < 90, "missing blue rectangle");
    let spans = page["spans"].as_array().unwrap();
    let text: String = spans.iter().map(|s| s["text"].as_str().unwrap()).collect();
    assert_eq!(text, doc.text(1).unwrap());
    assert!(text.contains("Тест"), "{text:?}");
    let first = &spans[0];
    assert!((0.10..0.20).contains(&first["x"].as_f64().unwrap()));
    assert!((0.08..0.23).contains(&first["y"].as_f64().unwrap()));
    let small = doc.render(1, 120).unwrap();
    assert_eq!(small["spans"], json!([]));
    assert!(
        small["src"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
}

#[test]
fn dense_preview_fits_the_navigator_budget() {
    let mut seed = 15u32;
    let original = RgbaImage::from_fn(150, 300, |_, _| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let [_, r, g, b] = seed.to_le_bytes();
        image::Rgba([r, g, b, 255])
    });
    let result = preview(original).unwrap();
    let raw = result["src"].as_str().unwrap().split_once(',').unwrap().1;
    assert!(raw.len() <= 16 * 1024);
    let decoded =
        image::load_from_memory_with_format(&STANDARD.decode(raw).unwrap(), ImageFormat::Png)
            .unwrap();
    assert_eq!(decoded.width(), result["width"].as_u64().unwrap() as u32);
    assert_eq!(decoded.height(), result["height"].as_u64().unwrap() as u32);
}

#[test]
fn rotated_crop_and_no_double_turn() {
    let media = Rect::new(5., 7., 300., 500.);
    let crop = Rect::new(25., 27., 200., 450.);
    let frame = Frame::new(media, Some(crop), -90).unwrap();
    assert_eq!(frame.viewport, Rect::new(35., 27., 450., 200.));
    let upright = Rect::new(45., 47., 80., 20.);
    let displayed = Rect::new(445., 47., 20., 80.);
    assert_eq!(frame.visible(upright, 0), Some(displayed));
    assert_eq!(frame.visible(displayed, 270), Some(displayed));
    assert!(frame.visible(Rect::new(5., 10., 8., 9.), 0).is_none());
}

#[test]
fn refuses_invalid_inputs_before_rasterization() {
    assert!(Document::open(b"not a PDF".to_vec()).is_err());
    assert!(Document::open(b"%PDF-1.4\ntruncated".to_vec()).is_err());
    let doc = Document::open(fixture()).unwrap();
    assert!(doc.render(0, 300).is_err());
    assert!(doc.text(2).is_err());
    assert!(doc.render(1, 0).is_err());
    assert!(doc.render(1, u32::MAX).is_err());
    assert!(Frame::new(Rect::new(0., 0., f32::MAX, 50.), None, 0).is_err());
    assert!(Frame::new(Rect::new(0., 0., 500., f32::NAN), None, 0).is_err());
}
