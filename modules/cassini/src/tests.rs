use super::*;

#[test]
fn offline_template_and_published_grants() {
    let html = template();
    assert!(html.starts_with("<!doctype html><html><head><!--CSP-->"));
    assert_eq!(html.matches("<!--CSP-->").count(), 1);
    assert!(html.contains("Cassini · Folio") && html.contains("nonce=\"JDE_NONCE\""));
    assert!(html.len() < 800 * 1024);
    let manifest: jde_module_sdk::Manifest =
        serde_json::from_str(include_str!("../module.json")).unwrap();
    manifest.validate().unwrap();
    assert_eq!(
        manifest.permissions,
        [Permission::Interactive, Permission::ReadDocuments]
    );
}
#[test]
fn unicode_transfer_round_trip_is_within_ipc_budget() {
    let text = "📖строка\"\\\n".repeat(95000);
    let mut transfer = Transfer {
        id: "1".into(),
        text: serde_json::to_string(&text).unwrap(),
        offset: 0,
    };
    let mut body = String::new();
    loop {
        let segment = transfer.next();
        assert!(segment.to_string().len() < 800 * 1024);
        body.push_str(segment["chunk"].as_str().unwrap());
        if segment["last"] == true {
            break;
        }
    }
    assert_eq!(serde_json::from_str::<String>(&body).unwrap(), text);
}
#[test]
fn all_formats_reject_damaged_contents() {
    for ext in ["pdf", "doc", "docx", "odt"] {
        assert!(Book::load(&format!("file.{ext}"), vec![0; 512]).is_err());
    }
}
#[test]
#[ignore = "requires the local four-format document set documented in VERIFICATION.md"]
fn office_and_pdf_fixtures() {
    for ext in ["doc", "docx", "odt", "pdf"] {
        let path = std::path::PathBuf::from(std::env::var_os("CASSINI_FIXTURES").unwrap())
            .join(format!("probe.{ext}"));
        let input = std::fs::read(&path).unwrap();
        let (book, info) = Book::load(&format!("probe.{ext}"), input.clone()).unwrap();
        if let Some(pdf) = book.pdf {
            assert!(info["pages"].as_u64().unwrap() >= 2);
            assert!(pdf.text(1).unwrap().contains("Сатурн"));
            assert!(pdf.text(2).unwrap().contains("Проверка"));
            for n in [1, 2] {
                for width in [126, 1280] {
                    assert!(pdf.render(n, width).unwrap()["src"].is_string());
                }
            }
        } else {
            let blocks = info["blocks"].as_array().unwrap();
            let visible = blocks
                .iter()
                .filter(|b| b["type"] != "image")
                .cloned()
                .collect::<Vec<_>>();
            eprintln!("{ext}: {visible:?}");
            for key in ["Сатурн", "Проверка", "Второй"] {
                assert!(json!(visible).to_string().contains(key), "{ext} {key}");
            }
            for kind in ["image", "table", "break"] {
                assert!(blocks.iter().any(|x| x["type"] == kind), "{ext} {kind}");
            }
        }
        assert_eq!(std::fs::read(path).unwrap(), input);
    }
}
