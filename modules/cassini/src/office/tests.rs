use super::*;
use image::{DynamicImage, ImageFormat};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for &(path, contents) in parts {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(contents).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn png() -> Vec<u8> {
    let mut data = Cursor::new(Vec::new());
    DynamicImage::new_rgba8(1, 1)
        .write_to(&mut data, ImageFormat::Png)
        .unwrap();
    data.into_inner()
}

#[test]
fn word_reads_runs_and_raster_data_but_not_macros_or_remote_links() {
    let doc = r#"<w:document xmlns:w="word" xmlns:r="relationships" xmlns:a="drawing"><w:body>
      <w:p><w:pPr><w:pStyle w:val="h2"/><w:jc w:val="center"/></w:pPr>
        <w:r><w:t>План </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>полёта</w:t></w:r>
        <w:del><w:r><w:t>discarded</w:t></w:r></w:del></w:p>
      <w:p><w:r><w:instrText>SECRET</w:instrText><w:br w:type="page"/>
        <w:drawing><a:extent cx="914400" cy="457200"/><a:docPr descr="Тест"/><a:blip r:embed="i1"/></w:drawing>
        <w:drawing><a:blip r:embed="i2"/></w:drawing></w:r></w:p>
      <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Этап</w:t></w:r></w:p></w:tc>
        <w:tc><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
      <w:p><w:hyperlink r:id="x"><w:r><w:t>Сайт</w:t></w:r></w:hyperlink></w:p>
      </w:body></w:document>"#;
    let styles = r#"<w:styles xmlns:w="word"><w:style w:styleId="h2"><w:name w:val="heading 2"/></w:style></w:styles>"#;
    let rels = r#"<Relationships>
      <Relationship Id="i1" Type="test/image" Target="media/photo.png"/>
      <Relationship Id="i2" Type="test/image" Target="media/remote.png" TargetMode="External"/>
      <Relationship Id="x" Type="test/hyperlink" Target="https://example.com/SECRET" TargetMode="External"/>
      </Relationships>"#;
    let bytes = archive(&[
        ("word/document.xml", doc.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/photo.png", &png()),
        ("word/media/remote.png", &png()),
        ("word/vbaProject.bin", b"SECRET"),
    ]);
    let result = parse(&bytes, "docx").unwrap();
    let blocks = &result["blocks"];
    assert_eq!(blocks[0]["text"], "План полёта");
    assert_eq!(blocks[0]["level"], 2);
    assert_eq!(blocks[0]["align"], "center");
    assert_eq!(blocks[0]["runs"][1]["bold"], true);
    assert_eq!(blocks[1]["type"], "break");
    assert_eq!(blocks[2]["alt"], "Тест");
    assert_eq!(blocks[2]["width"], 96);
    assert_eq!(blocks[2]["height"], 48);
    assert!(
        blocks[2]["src"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(blocks[3]["rows"], json!([["Этап", "1"]]));
    assert_eq!(blocks[4]["text"], "Сайт");
    assert_eq!(result["warnings"], json!([REFLOW, OMITTED]));
    assert!(!result.to_string().contains("SECRET"));
}

fn odt(body: &str) -> Vec<u8> {
    let xml = format!(
        r#"<office:document-content xmlns:office="o" xmlns:t="text" xmlns:s="styles" xmlns:d="draw">
        <office:automatic-styles>
          <s:style s:name="T1"><s:text-properties s:font-style="italic"/></s:style>
          <s:style s:name="P1"><s:paragraph-properties s:break-before="page"/></s:style>
          <t:list-style s:name="L1"><t:list-level-style-number/></t:list-style>
        </office:automatic-styles>
        <office:body><office:text>{body}</office:text></office:body></office:document-content>"#
    );
    archive(&[("content.xml", xml.as_bytes()), ("Pictures/p.png", &png())])
}

#[test]
fn odt_reads_list_markers_and_spacing_table_headers_and_automatic_styles() {
    let bytes = odt(r#"
        <t:h t:outline-level="3">Данные</t:h>
        <t:p>A<t:s t:c="2"/><t:span t:style-name="T1">Б</t:span><t:tab/>В<t:line-break/>Г</t:p>
        <t:list t:style-name="L1"><t:list-item><t:p>Сейчас</t:p></t:list-item></t:list>
        <t:p t:style-name="P1"><d:frame d:width="2.54cm" d:height="36pt"><d:image d:href="Pictures/p.png"/></d:frame></t:p>
        <t:table><t:table-header-rows><t:table-row><t:table-cell><t:p>Год</t:p></t:table-cell></t:table-row></t:table-header-rows>
        <t:table-row t:number-rows-repeated="2"><t:table-cell><t:p>2026</t:p></t:table-cell></t:table-row></t:table>
    "#);
    let parsed = parse(&bytes, "odt").unwrap();
    let b = &parsed["blocks"];
    assert_eq!(b[0]["level"], 3);
    assert_eq!(b[1]["text"], "A  Б\tВ\nГ");
    assert_eq!(b[1]["runs"][1]["italic"], true);
    assert_eq!(b[2]["text"], "1. Сейчас");
    assert_eq!(b[3]["type"], "break");
    assert_eq!(b[4]["type"], "image");
    assert_eq!(b[4]["width"], 96);
    assert_eq!(b[4]["height"], 48);
    assert_eq!(b[5]["rows"], json!([["Год"], ["2026"], ["2026"]]));
    assert_eq!(parsed["warnings"], json!([REFLOW]));
}

#[test]
fn broken_encrypted_or_overly_deep_packages_never_yield_partial_text() {
    assert_eq!(parse(b"not a zip", "docx").unwrap_err(), INVALID);
    assert_eq!(parse(&odt(""), "docx").unwrap_err(), INVALID);
    let dtd = br#"<!DOCTYPE document [<!ENTITY x SYSTEM "file:///ignored">]><document><body><p>&x;</p></body></document>"#;
    assert_eq!(
        parse(&archive(&[("word/document.xml", dtd)]), "docx").unwrap_err(),
        INVALID
    );
    let encrypted = archive(&[(
        "META-INF/manifest.xml",
        b"<manifest><encryption-data/></manifest>",
    )]);
    assert_eq!(parse(&encrypted, "odt").unwrap_err(), ENCRYPTED);
    let deep = format!("{}{}", "<t:span>".repeat(70), "</t:span>".repeat(70));
    assert_eq!(parse(&odt(&deep), "odt").unwrap_err(), TOO_LARGE);
    let repeat = r#"<t:table><t:table-row t:number-rows-repeated="999999999"><t:table-cell/></t:table-row></t:table>"#;
    assert_eq!(parse(&odt(repeat), "odt").unwrap_err(), TOO_LARGE);
    assert_eq!(
        parse(&odt(r#"<t:p><t:s t:c="999999999"/></t:p>"#), "odt").unwrap_err(),
        TOO_LARGE
    );
}

#[test]
fn external_and_non_raster_images_are_ignored() {
    let bytes = odt(r#"<t:p><d:image d:href="https://example.com/p.png"/>
        <d:image d:href="Pictures/../secret.png"/>
        <d:image><office:binary-data>PHN2Zy8+</office:binary-data></d:image>
        Кириллица</t:p>"#);
    let parsed = parse(&bytes, "odt").unwrap();
    assert_eq!(parsed["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(
        parsed["blocks"][0]["text"].as_str().unwrap().trim(),
        "Кириллица"
    );
    assert!(
        parsed["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w == OMITTED)
    );
}
