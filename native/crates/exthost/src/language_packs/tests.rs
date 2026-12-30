use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-language-packs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn language_pack(dir: &Path, language: &str) -> ScannedExtension {
    let location = dir.join(format!("ms-ceintl.vscode-language-pack-{language}"));
    std::fs::create_dir_all(location.join("translations/extensions")).unwrap();
    std::fs::write(location.join("translations/main.i18n.json"), r#"{"contents":{"vs/a":{"k":"Bonjour"}}}"#).unwrap();
    std::fs::write(location.join("translations/extensions/vscode.git.i18n.json"), r#"{"contents":{"package":{"displayName":"Git (fr)"}}}"#).unwrap();
    let description = json!({
        "version": "1.0.0",
        "contributes": { "localizations": [{
            "languageId": language, "languageName": "French", "localizedLanguageName": "français",
            "translations": [{ "id": "vscode", "path": "./translations/main.i18n.json" }, { "id": "vscode.git", "path": "./translations/extensions/vscode.git.i18n.json" }],
        }] },
    });
    ScannedExtension { id: format!("MS-CEINTL.vscode-language-pack-{language}"), location, description: description.into() }
}

#[test]
fn installed_packs_cannot_change_the_jde_display_language() {
    let dir = temp_dir("resolve");
    let packs = update_language_packs(&dir, &[language_pack(&dir, "fr")]).unwrap();
    assert_eq!(packs["fr"]["label"], "français");
    assert_eq!(packs["fr"]["extensions"][0]["extensionIdentifier"]["id"], "MS-CEINTL.vscode-language-pack-fr");
    assert_eq!(packs["fr"]["hash"].as_str().unwrap().len(), 32);
    assert_eq!(read_language_packs(&dir), packs, "written to languagepacks.json");
    assert_eq!(resolve_nls("fr-ca").language, "en", "installed packs must not introduce additional UI languages");
    assert_eq!(resolve_nls("de").language, "en", "no pack for the locale");
    assert_eq!(resolve_nls("en-gb").language, "en");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn invalid_localizations_are_skipped() {
    let mut extension = language_pack(&temp_dir("invalid"), "fr");
    std::sync::Arc::make_mut(&mut extension.description)["contributes"]["localizations"][0]["translations"] = json!([]);
    assert!(language_packs_from(&[extension]).is_empty());
}

#[test]
fn manifest_messages_from_the_pack_or_the_locale_file() {
    let dir = temp_dir("messages");
    let pack = language_pack(&dir, "fr");
    let packs = language_packs_from(&[pack]);
    let nls = Nls { user_locale: "fr".into(), language: "fr".into(), translations: packs["fr"]["translations"].as_object().unwrap().clone() };
    let git = dir.join("git");
    std::fs::create_dir_all(&git).unwrap();
    std::fs::write(git.join("package.nls.json"), r#"{"displayName":"Git","description":"Git SCM"}"#).unwrap();
    let messages = localized_messages(&git, "vscode.git", &nls, true).unwrap();
    assert_eq!((messages["displayName"].as_str(), messages["description"].as_str()), (Some("Git (fr)"), Some("Git SCM")));

    let user = dir.join("user");
    std::fs::create_dir_all(&user).unwrap();
    std::fs::write(user.join("package.nls.json"), r#"{"title":"Run"}"#).unwrap();
    std::fs::write(user.join("package.nls.zh-cn.json"), r#"{"title":"运行"}"#).unwrap();
    let chinese = Nls { user_locale: "zh-cn".into(), language: "zh-cn".into(), translations: Map::new() };
    assert_eq!(localized_messages(&user, "pub.user", &chinese, false).unwrap()["title"], "运行");
    assert_eq!(localized_messages(&user, "pub.user", &Nls::english("en"), false).unwrap()["title"], "Run");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `$fetchBundleContents` rejects as `fileService.readFile` does for a file that cannot be read; a built-in
/// bundle URI without a language pack is undefined.
#[test]
fn localization_requests_reject_a_missing_bundle() {
    let dir = temp_dir("serve");
    std::fs::write(dir.join("bundle.json"), "{}").unwrap();
    let uri = |path: &Path| json!({ "scheme": "file", "path": path.to_string_lossy() });
    assert_eq!(serve_localization("$fetchBundleContents", &[uri(&dir.join("bundle.json"))]), Ok(json!("{}")));
    let error = serve_localization("$fetchBundleContents", &[uri(&dir.join("missing.json"))]).unwrap_err();
    assert_eq!(error["$isError"], true);
    assert_eq!(serve_localization("$fetchBuiltInBundleUri", &[json!("vscode.git"), json!("xx")]), Ok(Value::Null));
}

#[test]
fn russian_is_built_in_for_regional_variants_and_extension_bundles() {
    for tag in ["ru", "ru-RU", "RU_by.UTF-8", " ru-KZ "] {
        assert_eq!(resolve_nls(tag).language, "ru");
    }
    for tag in ["", "en", "fr", "rus", "russian", "zh-cn", "pseudo"] {
        assert_eq!(resolve_nls(tag).language, "en");
    }
    let dir = temp_dir("ru");
    std::fs::write(dir.join("package.nls.json"), r#"{"colors.added":"Added","other":"Default"}"#).unwrap();
    let messages = localized_messages(&dir, "vscode.Git", &resolve_nls("ru"), true).unwrap();
    assert_eq!(messages["colors.added"], "Цвет для добавленных ресурсов.");
    assert_eq!(messages["other"], "Default");
    assert_eq!(localized_messages(&dir, "vscode.Git", &resolve_nls("ru"), false).unwrap()["colors.added"], "Added");
    let uri = serve_localization("$fetchBuiltInBundleUri", &[json!("vscode.git"), json!("ru")]).unwrap();
    assert_eq!(uri["scheme"], "jde-l10n");
    let bundle = serve_localization("$fetchBundleContents", &[uri]).unwrap();
    let translated: Value = serde_json::from_str(bundle.as_str().unwrap()).unwrap();
    assert!(translated["contents"]["bundle"].is_object());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn russian_manifest_only_builtins_have_a_runtime_bundle_without_masking_unknown_ids() {
    // extHostLocalizationService.ts requests a code bundle for every activated built-in,
    // even if its only translatable strings are in the manifest.
    for id in [
        "christian-kohler.path-intellisense",
        "rscode.apache",
        "rscode.dotenv-intellisense",
        "tombi-toml.tombi",
        "vscode.markdown-math",
        "vscode.search-result",
        "vscode.terminal-suggest",
    ] {
        let uri = serve_localization("$fetchBuiltInBundleUri", &[json!(id), json!("ru")]).unwrap();
        assert_eq!(uri, json!({"scheme": "jde-l10n", "path": format!("/{id}")}));
        let bundle = serve_localization("$fetchBundleContents", &[uri]).unwrap();
        let translated: Value = serde_json::from_str(bundle.as_str().unwrap()).unwrap();
        assert!(translated["contents"]["bundle"].is_object(), "{id}");
        if id == "christian-kohler.path-intellisense" {
            assert_eq!(
                translated["contents"]["literals"]["Show hidden files"],
                "Показывать скрытые файлы."
            );
        }
    }
    assert_eq!(
        serve_localization(
            "$fetchBuiltInBundleUri",
            &[json!("missing.builtin"), json!("ru")]
        ),
        Ok(Value::Null)
    );
    assert!(
        serve_localization(
            "$fetchBundleContents",
            &[json!({"scheme": "jde-l10n", "path": "/missing.builtin"})]
        )
        .is_err()
    );
}

#[test]
fn russian_builtin_command_categories_leave_identifiers_and_defaults_untouched() {
    let mut sample = json!({"contributes":{"commands":[{"command":"Calls","category":"Calls"}],"configuration":{"default":{"title":"Types"}}}});
    localize_builtin_labels("vscode.references-view", &mut sample);
    assert_eq!(sample["contributes"]["commands"][0], json!({"command":"Calls","category":"Вызовы"}));
    assert_eq!(sample["contributes"]["configuration"]["default"]["title"], "Types");
}
