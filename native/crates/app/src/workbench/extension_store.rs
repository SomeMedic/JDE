//! Shared extension artwork and JDE's catalog entry points.
use gpui::{AnyElement, prelude::*};
use super::Workbench;
use crate::extensions_model::Extension;

#[cfg(feature = "jde-ui")]
mod picker;
#[cfg(feature = "jde-ui")]
pub(super) use picker::Search;
#[cfg(feature = "jde-ui")]
use {
    std::{path::Path, sync::{Arc, LazyLock}},
    gpui::{Context, Div, Image, ImageFormat, ObjectFit, Window, div, img, px},
    crate::{commands::Outcome, editor::TextDocument, notifications::{Notification, Severity}},
    super::extension_editor::EXTENSION_EDITOR_SCHEME,
};

impl Workbench {
    pub(super) fn jde_extension_icon(&self, extension: &Extension, size: f32) -> AnyElement {
        #[cfg(feature = "jde-ui")]
        if let Some(key) = aurora_key(&extension.identifier().id) {
            return self.jde_aurora_icon(key, size).into_any_element();
        }
        self.extension_icon(extension, size).into_any_element()
    }
}

#[cfg(feature = "jde-ui")]
pub(super) fn aurora_key(id: &str) -> Option<&'static str> {
    Some(match id.to_ascii_lowercase().as_str() {
        "rust-lang.rust-analyzer" => "rust",
        "vadimcn.vscode-lldb" => "lldb",
        "tamasfe.even-better-toml" => "toml",
        "fill-labs.dependi" => "cargo",
        "ms-vscode.hexeditor" => "hex",
        "ms-python.python" => "python",
        "redhat.vscode-yaml" => "yaml",
        "bradlc.vscode-tailwindcss" => "tailwind",
        "esbenp.prettier-vscode" => "prettier",
        "dbaeumer.vscode-eslint" => "eslint",
        "ms-azuretools.vscode-docker" => "dockerfile",
        "golang.go" => "go",
        "vue.volar" => "vue",
        "usernamehw.errorlens" => "log",
        "svelte.svelte-vscode" => "svelte",
        "graphql.vscode-graphql" => "graphql",
        "ms-python.debugpy" => "python-traceback",
        "charliermarsh.ruff" => "ruff",
        "detachhead.basedpyright" => "pyproject",
        "ms-toolsai.jupyter" => "jupyter",
        "github.vscode-github-actions" => "github-actions",
        "hashicorp.terraform" => "terraform",
        "ms-kubernetes-tools.vscode-kubernetes-tools" => "kubernetes",
        "christian-kohler.npm-intellisense" | "wix.vscode-import-cost" => "npm",
        "yoavbls.pretty-ts-errors" => "jsconfig",
        "fwcd.kotlin" => "kotlin",
        "vscjava.vscode-gradle" => "gradle",
        "swiftlang.swift-vscode" | "sweetpad.sweetpad" => "swift",
        "dart-code.dart-code" => "dart",
        "dart-code.flutter" => "flutter",
        "redhat.java" | "vscjava.vscode-java-debug" | "vscjava.vscode-java-test" => "java",
        "vscjava.vscode-maven" => "maven",
        "llvm-vs-code-extensions.vscode-clangd" => "cpp",
        "ms-vscode.cmake-tools" => "cmake",
        "muhammad-sammy.csharp" => "csharp",
        "bmewburn.vscode-intelephense-client" | "xdebug.php-debug" => "php",
        "shopify.ruby-lsp" => "ruby",
        "sumneko.lua" => "lua",
        "ecmel.vscode-html-css" | "pranaygp.vscode-css-peek" => "css",
        "ritwickdey.liveserver" => "html",
        "mhutchie.git-graph" => "git-merge",
        "codezombiech.gitignore" => "gitignore",
        "mtxr.sqltools" | "mtxr.sqltools-driver-pg" => "sql",
        "mtxr.sqltools-driver-mysql" => "mysql",
        "mtxr.sqltools-driver-sqlite" => "sqlite",
        "mongodb.mongodb-vscode" => "mongodb",
        "orta.vscode-jest" => "jest",
        "vitest.explorer" => "vitest",
        "ms-playwright.playwright" => "playwright",
        "humao.rest-client" => "http",
        "yzhang.markdown-all-in-one" | "davidanson.vscode-markdownlint" => "markdown",
        "bierner.markdown-mermaid" => "mermaid",
        "mads-hartmann.bash-ide-vscode" | "timonwong.shellcheck" => "shell",
        "ms-vscode.powershell" => "powershell",
        "ziglang.vscode-zig" => "zig",
        "scalameta.metals" => "scala",
        "elixir-lsp.elixir-ls" => "elixir",
        "haskell.haskell" => "haskell",
        "reditorsupport.r" => "r",
        "astro-build.astro-vscode" => "astro",
        "denoland.vscode-deno" => "deno",
        "streetsidesoftware.code-spell-checker" | "streetsidesoftware.code-spell-checker-russian" => "text",
        "myriad-dreamin.tinymist" => "typst",
        "redhat.vscode-xml" => "xml",
        _ => return None,
    })
}

// Rasterize the bundled 24 px Aurora artwork once per asset, including
// enough pixels for the inspector at Retina scale. GPUI runs this off-thread.
#[cfg(feature = "jde-ui")]
#[derive(Clone)]
struct CatalogIcon;

#[cfg(feature = "jde-ui")]
impl gpui::Asset for CatalogIcon {
    type Source = std::path::PathBuf;
    type Output = Option<Arc<gpui::RenderImage>>;

    fn load(path: Self::Source, cx: &mut gpui::App) -> impl Future<Output = Self::Output> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move { renderer.render_single_frame(&std::fs::read(path).ok()?, 8.).ok() }
    }
}

#[cfg(feature = "jde-ui")]
pub(super) const COLLECTIONS_PATH: &str = "/jde/collections";

#[cfg(feature = "jde-ui")]
fn label(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

#[cfg(feature = "jde-ui")]
pub(super) fn collections_title() -> &'static str {
    label("Extension Sets", "Наборы расширений")
}

#[cfg(feature = "jde-ui")]
impl Workbench {
    pub(super) fn jde_aurora_icon(&self, key: &'static str, size: f32) -> Div {
        let path = self.app_root.join("extensions/jde-design/icons/aurora").join(format!("{key}.svg"));
        let icon = img(move |window: &mut Window, cx: &mut gpui::App| window.use_asset::<CatalogIcon>(&path, cx).flatten().map(Ok));
        div().flex_none().size(px(size)).child(icon.size_full())
    }

    pub(super) fn jde_collection_art(&self, index: usize) -> Div {
        static ART: LazyLock<[Arc<Image>; 4]> = LazyLock::new(|| [
            include_bytes!("extension_store/rust.svg").as_slice(),
            include_bytes!("extension_store/web.svg").as_slice(),
            include_bytes!("extension_store/python.svg").as_slice(),
            include_bytes!("extension_store/devops.svg").as_slice(),
        ].map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Svg, bytes.to_vec()))));
        div().absolute().inset_0().size_full().child(img(ART[index].clone()).size_full().object_fit(ObjectFit::Cover))
    }

    pub(super) fn register_extension_store_commands(&mut self) {
        self.commands.register("jde.extensions.collections", |w, _, window, cx| {
            w.open_extension_collections(window, cx);
            Outcome::done()
        });
        self.commands.register("jde.extensions.quickSearch", |w, _, window, cx| {
            w.open_extension_search(window, cx);
            Outcome::done()
        });
        self.commands.register("jde.extensions.installSelection", |w, _, window, cx| {
            w.choose_extension(None, true, window, cx)
        });
        self.commands.register("jde.extensions.bookmarks", |w, _, window, cx| {
            let ids = w.bookmarked_extension_ids();
            if ids.is_empty() {
                w.notify(Notification::new(Severity::Info, label("Bookmark an extension in its details to find it here.", "Добавьте расширение в закладки на его странице.")));
                cx.notify();
            } else {
                let query = ids.iter().map(|id| format!("@id:{id}")).collect::<Vec<_>>().join(" ");
                w.search_extensions(&query, window, cx);
            }
            Outcome::done()
        });
    }

    fn open_extension_collections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = Path::new(COLLECTIONS_PATH);
        self.close_modal_editor(window, cx);
        self.leave_locked_group(EXTENSION_EDITOR_SCHEME, path);
        if let Some(index) = self.editors.editors.iter().position(|editor| editor.document().is(EXTENSION_EDITOR_SCHEME, path)) {
            self.editors.activate(index);
        } else {
            let doc = TextDocument::from_text(EXTENSION_EDITOR_SCHEME, path, "", "utf8".into(), None, &self.languages, &self.settings.lock().unwrap());
            self.editors.open(doc, false);
        }
        self.editors_changed(cx);
        self.prepare_extension_collections(cx);
        cx.notify();
    }

    pub(super) fn invalidate_store_results(&mut self, cx: &mut Context<Self>) {
        self.extension_collections = Default::default();
        if self.editors.editors.iter().any(|e| e.document().is(EXTENSION_EDITOR_SCHEME, Path::new(COLLECTIONS_PATH))) {
            self.prepare_extension_collections(cx);
        }
        self.refresh_extension_search(cx);
    }
}
