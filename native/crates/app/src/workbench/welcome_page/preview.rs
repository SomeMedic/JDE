//! Welcome in a workspace uses the working set, not the global project picker.
//! Courses run on the regular gettingStartedService model and its stored progress.
use super::*;
use crate::input_box::InputBox;
use crate::walkthroughs::Step;
use crate::workbench::{
    art::{self, Playback, Traveller},
    input_box_view::{InputId, InputLook, InputView},
};
use gpui::{AppContext, Entity, Image, ImageFormat, ObjectFit, Render, Rgba, StyledImage, linear_color_stop, linear_gradient, rgb};
use std::sync::LazyLock;
use std::time::Instant;

#[derive(Default)]
pub(in crate::workbench) struct Guides {
    pub(super) catalog: bool,
    pub(in crate::workbench) query: InputBox,
    pub(in crate::workbench) view: InputView,
    pub(in crate::workbench) focus: Option<FocusHandle>,
    filter: Filter,
    editing: bool,
    pilot: Option<(bool, Entity<Pilot>)>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Started,
    Completed,
}

impl Filter {
    fn accepts(self, done: usize, total: usize) -> bool {
        total > 0
            && match self {
                Self::All => true,
                Self::Started => done > 0 && done < total,
                Self::Completed => done == total,
            }
    }
}

pub(super) fn local(en: &'static str, ru: &'static str) -> &'static str {
    if crate::nls::is_russian() { ru } else { en }
}

const NEW: &str = "workbench.action.files.newUntitledFile";
const FIND: &str = "workbench.action.findInFiles";
const FILE: &str = "workbench.action.quickOpen";
const TERM: &str = "workbench.action.terminal.toggleTerminal";
const KEYS: &str = "workbench.action.openGlobalKeybindings";
const NEWS: &str = "update.showCurrentReleaseNotes";
const THEME: &str = "workbench.action.selectTheme";
const SCM: &str = "workbench.view.scm";
const EXT: &str = "workbench.view.extensions";
const SETTINGS: &str = "workbench.action.openSettings";
const IDS: [&str; 6] = ["jde.welcome", "jde.git", "jde.terminal", "jde.extensions", "jde.navigation", "jde.appearance"];

pub(super) fn is_jde(id: &str) -> bool {
    IDS.contains(&id)
}

// Contributed courses are namespaced by walkthroughs::from_extension. Built-in
// source labels are localized, so filtering on "Built-In" leaks old tours in RU.
fn in_catalog(guide: &Walkthrough) -> bool {
    is_jde(&guide.id) || guide.id.contains('#')
}

fn step(id: &str, title: &str, text: &str, command: &str) -> Step {
    let empty = String::new();
    Step {
        id: id.into(),
        title: title.into(),
        description: vec![vec![Node::Text(text.into())], vec![Node::Link { label: local("Try It", "Попробовать").into(), href: format!("command:{command}"), title: None }]],
        // Several lessons open the same view. Only the user's confirmation counts
        // as completing an exercise, never an unrelated command in another tab.
        completion_events: Vec::new(),
        when: None,
        // The Preview draws a native example instead of allocating an embedded browser.
        media: Media::Image { paths: ThemePaths { dark: empty.clone(), light: empty.clone(), hc_dark: empty.clone(), hc_light: empty }, alt_text: title.into() },
    }
}

fn course(index: usize, icon: &'static str, title: &str, description: &str, mut steps: Vec<Step>) -> Walkthrough {
    let id = IDS[index];
    for step in &mut steps {
        step.id = format!("{id}#{}", step.id);
        step.completion_events = vec![format!("onEvent:{}", step.id)];
    }
    Walkthrough {
        id: id.into(),
        title: title.into(),
        page_title: title.into(),
        description: description.into(),
        is_featured: false,
        next: None,
        icon: Icon::Codicon(icon.into()),
        when: None,
        order: index,
        source: crate::nls::tr(walkthroughs::BUILT_IN_SOURCE).into(),
        steps,
    }
}

pub(super) fn courses() -> [Walkthrough; 6] {
    let find = || {
        step(
            "find",
            local("Find a File", "Найдите файл"),
            local(
                "Type part of a filename. JDE searches the whole project, so you don’t need to know the exact path.",
                "Введите часть имени файла. JDE покажет совпадения во всём проекте, даже если вы не знаете точный путь.",
            ),
            FILE,
        )
    };
    let terminal = || {
        step(
            "terminal",
            local("Open the Terminal", "Откройте терминал"),
            local(
                "Run commands in the project folder. Use the bottom panel to open and switch between terminals.",
                "Запускайте команды в папке проекта. В нижней панели можно открыть несколько терминалов и переключаться между ними.",
            ),
            TERM,
        )
    };
    let theme = || {
        step(
            "theme",
            local("Pick a Theme", "Выберите тему"),
            local(
                "Use the arrow keys to preview a theme. Press Enter to apply it or Escape to cancel.",
                "Перейдите по темам стрелками. Нажмите Enter, чтобы применить тему, или Esc, чтобы вернуться к прежней.",
            ),
            THEME,
        )
    };
    [
        course(
            0,
            "book",
            local("Get Started with JDE", "Знакомство с JDE"),
            local("Explore your files and run a command", "От дерева файлов до первой команды"),
            vec![
                step(
                    "files",
                    local("Explore Your Files", "Изучите дерево файлов"),
                    local(
                        "Open Explorer and expand a folder. Double-click a file to keep it open in a tab.",
                        "Откройте «Файлы» и разверните папку. Двойной щелчок по файлу закрепит его во вкладке.",
                    ),
                    "workbench.view.explorer",
                ),
                theme(),
                find(),
                terminal(),
                step(
                    "extensions",
                    local("Set Up Extensions", "Настройте расширения"),
                    local(
                        "Find tools for the languages used in your project and review their descriptions.",
                        "Найдите инструменты для языков вашего проекта и прочитайте их описание.",
                    ),
                    EXT,
                ),
            ],
        ),
        course(
            1,
            "git-branch",
            local("Git Basics", "Основы Git"),
            local("Branches, changes and your first commit", "Ветки, изменения и первый коммит"),
            vec![
                step(
                    "branch",
                    local("Check Your Branch", "Проверьте ветку"),
                    local(
                        "Open Source Control to see the current repository. The active branch appears in the status bar.",
                        "Откройте управление версиями. Текущая ветка репозитория видна в строке состояния.",
                    ),
                    SCM,
                ),
                step(
                    "new",
                    local("Create a Branch", "Создайте ветку"),
                    local(
                        "Choose Create Branch in the branch menu and give your changes a short, descriptive name.",
                        "Откройте меню ветки и выберите «Создать ветку». Дайте ветке короткое и понятное название.",
                    ),
                    "git.checkout",
                ),
                step(
                    "review",
                    local("Review Changes", "Проверьте изменения"),
                    local(
                        "Select a changed file in Source Control to compare your edits with the last commit.",
                        "Выберите изменённый файл в панели Git, чтобы сравнить его с последним коммитом.",
                    ),
                    SCM,
                ),
                step(
                    "commit",
                    local("Commit Changes", "Сделайте коммит"),
                    local(
                        "Stage the files you want to include, enter a message and review the selection before committing.",
                        "Добавьте нужные файлы в индекс. Напишите сообщение и проверьте список перед коммитом.",
                    ),
                    SCM,
                ),
            ],
        ),
        course(
            2,
            "terminal",
            local("Using the Terminal", "Работа с терминалом"),
            local("Profiles, tabs and commands", "Профили, вкладки и команды"),
            vec![
                terminal(),
                step(
                    "new",
                    local("Create a Tab", "Создайте вкладку"),
                    local("Open a second terminal to keep the first command running while you work.", "Откройте второй терминал. В первом можно оставить запущенную команду."),
                    "workbench.action.terminal.new",
                ),
                step(
                    "profile",
                    local("Choose a Profile", "Выберите профиль"),
                    local(
                        "Choose the shell that should start in new terminals. Existing sessions stay open.",
                        "Выберите оболочку для новых терминалов. Открытые сеансы продолжат работать.",
                    ),
                    "workbench.action.terminal.selectDefaultShell",
                ),
            ],
        ),
        course(
            3,
            "extensions",
            local("Extensions", "Расширения"),
            local("Find, install and configure extensions", "Поиск, установка и настройка"),
            vec![
                step(
                    "search",
                    local("Find an Extension", "Найдите расширение"),
                    local("Enter the name of a language or tool in the Extensions search box.", "Введите название языка или инструмента в поиске расширений."),
                    EXT,
                ),
                step(
                    "description",
                    local("View Details", "Откройте описание"),
                    local(
                        "Select an extension to see its publisher, features and installation instructions.",
                        "Выберите расширение. Проверьте издателя и посмотрите возможности и инструкции по установке.",
                    ),
                    EXT,
                ),
                step(
                    "manage",
                    local("Manage Extensions", "Управляйте расширениями"),
                    local(
                        "Review installed extensions. You can disable one for the current workspace only.",
                        "Откройте установленные расширения. Любое из них можно отключить только для текущей рабочей области.",
                    ),
                    "workbench.extensions.action.installedExtensions",
                ),
            ],
        ),
        course(
            4,
            "keyboard",
            local("Quick Navigation", "Быстрая навигация"),
            local("Project search and keyboard shortcuts", "Поиск в проекте и сочетания клавиш"),
            vec![
                find(),
                step(
                    "line",
                    local("Go to Line", "Перейдите к строке"),
                    local(
                        "In a source file, enter a line number. Add a colon and a column to move to an exact position.",
                        "В открытом файле введите номер строки. Через двоеточие можно указать столбец.",
                    ),
                    "workbench.action.gotoLine",
                ),
                step(
                    "search",
                    local("Open Search", "Откройте поиск"),
                    local(
                        "Find text across all files in your project. Narrow the search with file patterns.",
                        "Ищите текст во всех файлах проекта. Чтобы сузить поиск, укажите маску файлов.",
                    ),
                    FIND,
                ),
                step(
                    "keys",
                    local("Change Keyboard Shortcuts", "Измените сочетания клавиш"),
                    local("Search for a command, select its shortcut and record your preferred keys.", "Найдите команду, выберите её сочетание клавиш и введите новое."),
                    KEYS,
                ),
            ],
        ),
        course(
            5,
            "color-mode",
            local("Appearance", "Оформление"),
            local("Themes, fonts and panel layout", "Темы, шрифты и расположение панелей"),
            vec![
                theme(),
                step(
                    "font",
                    local("Change the Font", "Измените шрифт"),
                    local(
                        "Choose the editor font and size. Check readability in the code preview.",
                        "Выберите шрифт и размер текста редактора. Проверьте результат на примере кода.",
                    ),
                    SETTINGS,
                ),
                step(
                    "indent",
                    local("Adjust Indentation", "Настройте отступы"),
                    local("Select spaces or tabs and set the tab width in Settings.", "Выберите пробелы или табуляцию и укажите ширину отступа в настройках."),
                    SETTINGS,
                ),
                step(
                    "layout",
                    local("Move the Side Bar", "Переместите панель"),
                    local(
                        "Move the side bar to the opposite edge. Repeat the command to move it back.",
                        "Переместите боковую панель к противоположному краю. Повторите команду, чтобы вернуть её.",
                    ),
                    "workbench.action.toggleSidebarPosition",
                ),
            ],
        ),
    ]
}

/// Shared with the What's New tab. Assets are immutable and independent of the window scale.
pub(in crate::workbench) fn celestial(name: &'static str) -> Arc<Image> {
    macro_rules! sprite {
        ($name:literal) => {{
            static ART: LazyLock<Arc<Image>> =
                LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Webp, include_bytes!(concat!("../../../../../../port/preview/sky/", $name, ".webp")).to_vec())));
            ART.clone()
        }};
    }
    match name {
        "orbit" => sprite!("orbit"),
        "rings" => sprite!("rings"),
        "moon" => sprite!("moon"),
        "ridge" => sprite!("ridge"),
        "mint" => sprite!("mint"),
        "gold" => sprite!("gold"),
        _ => sprite!("sky"),
    }
}

// Vesper owns the display-linked redraw request. The tabs, guide list and tree
// are not invalidated when the next astronaut pose is available.
struct Pilot {
    actor: Traveller,
    start: Instant,
    reduced: bool,
}

impl Render for Pilot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = !self.reduced && window.is_window_active() && window.is_visible();
        let age = 4.64 + if playing { self.start.elapsed().as_secs_f32() } else { 0. };
        let pose = self.actor.frame(age, if playing { Playback::Playing } else { Playback::Still }, window, cx);
        if playing {
            window.request_animation_frame();
        }
        div().size_full().children(pose.map(|image| {
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let _ = window.paint_image(bounds, bounds, Default::default(), image, 0, false);
                },
            )
            .size_full()
        }))
    }
}

fn display(label: impl Into<SharedString>, size: f32) -> Div {
    div().font_family("JDE Halo Display").font_weight(FontWeight::SEMIBOLD).text_size(px(size)).line_height(px((size * 1.22).ceil())).child(label.into())
}

fn row() -> Div {
    div().flex().items_center().gap(px(10.))
}

fn project_file(workspace: &config::workspace::Workspace, path: &Path) -> Option<String> {
    let folder = workspace.folder_of(path)?;
    let relative = path.strip_prefix(folder.local_path()?).ok()?;
    if relative.components().any(|part| matches!(part, std::path::Component::ParentDir)) {
        return None;
    }
    let dir = relative.parent()?.to_string_lossy();
    Some(if dir.is_empty() {
        folder.name.clone()
    } else if workspace.folders.len() == 1 {
        dir.into_owned()
    } else {
        format!("{}/{dir}", folder.name)
    })
}

impl Workbench {
    pub(in crate::workbench) fn welcome_preview_icon(&self, path: &Path, height: f32, foreground: Rgba) -> Option<Div> {
        if path != Path::new(GETTING_STARTED_PATH) {
            return None;
        }
        if self.welcome.category.is_some() {
            return self.predefined_file_icon("compass", height, foreground);
        }
        if self.welcome.guides.catalog {
            return self.predefined_file_icon("book", height, foreground);
        }
        self.file_icons.as_ref()?;
        Some(div().flex_none().flex().items_center().h(px(height)).child(art::logo(16.)))
    }

    pub(super) fn sync_welcome_art(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.welcome_page_active();
        let catalog = self.welcome.guides.catalog && self.welcome.category.is_none();
        if catalog && self.welcome.guides.focus.is_none() {
            self.welcome.guides.focus = Some(cx.focus_handle());
        }
        let editing = active && catalog && self.welcome.guides.focus.as_ref().is_some_and(|f| f.is_focused(window));
        if self.welcome.guides.editing && !editing {
            self.welcome.guides.view.reset();
        }
        self.welcome.guides.editing = editing;
        if !active || catalog || self.welcome.category.is_some() {
            self.welcome.guides.pilot = None;
            return;
        }
        let reduced = cfg!(test) || self.is_motion_reduced() || self.quick_inputs.current().is_some() || self.webview_covered();
        if self.welcome.guides.pilot.as_ref().is_none_or(|(was, _)| *was != reduced) {
            let pilot = cx.new(|cx: &mut Context<Pilot>| {
                cx.on_release_in(window, |pilot, window, _| pilot.actor.release(window)).detach();
                Pilot { actor: Traveller::default(), start: Instant::now(), reduced }
            });
            self.welcome.guides.pilot = Some((reduced, pilot));
        }
    }

    pub(super) fn open_guides(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_welcome_page(false, window, cx);
        self.welcome.previous = None;
        self.scroll_prev(window);
        self.welcome.guides.catalog = true;
        self.welcome.guides.filter = Filter::All;
        self.welcome.guides.query = InputBox::default();
        self.welcome.guides.focus.get_or_insert_with(|| cx.focus_handle());
        self.focus_welcome_slide(window, cx);
    }

    pub(super) fn focus_welcome_slide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.welcome.guides.view.reset();
        self.welcome.guides.editing = false;
        if let Some(focus) = &self.welcome.focus {
            window.focus(focus, cx);
        }
        self.editors_changed(cx);
        cx.notify();
    }

    pub(super) fn guide_key_down(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.welcome.guides.catalog || self.welcome.category.is_some() {
            return false;
        }
        let guides = &self.welcome.guides;
        let Some(focus) = &guides.focus else { return false };
        if guides.view.marked.is_some() {
            return false;
        }
        if key == "tab" {
            if focus.is_focused(window) {
                self.focus_welcome_slide(window, cx);
            } else {
                window.focus(focus, cx);
                cx.notify();
            }
            return true;
        }
        if !focus.is_focused(window) {
            return false;
        }
        match key {
            "enter" => {
                let id = self.filtered_guides(window).first().map(|(course, _, _)| course.id.clone());
                if let Some(id) = id {
                    self.focus_welcome_slide(window, cx);
                    self.select_category(&id, window, cx);
                }
            }
            "escape" if !guides.query.value.is_empty() => {
                self.welcome.guides.query = InputBox::default();
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    pub(super) fn preview_welcome_slide(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let size = self.welcome.size.get();
        let width = f32::from(size.width).max(1.);
        let height = f32::from(size.height).max(1.);
        // Extension walkthroughs retain their contributed Markdown, videos, links and command actions.
        let (id, body) = if let Some(course) = self.welcome.category.as_deref() {
            if !is_jde(course) {
                return None;
            }
            let guide = self.walkthroughs().get(course)?;
            let turn = self.service_passage("jde-walkthrough", 2 + IDS.iter().position(|id| *id == course).unwrap_or_default(), window);
            ("jde-lesson", self.lesson(guide, width, turn, window, cx))
        } else if self.welcome.guides.catalog {
            let turn = self.service_passage("jde-walkthrough", 1, window);
            ("jde-guides", self.guides_catalog(window, width, turn, cx))
        } else {
            let turn = self.service_passage("jde-walkthrough", 0, window);
            ("jde-welcome", self.welcome_home(width, height, turn, cx))
        };
        let page = div().id(id).debug_selector(move || id.into()).bg(self.color("editor.background")).text_size(px(14.)).line_height(px(20.)).child(body);
        Some(self.dom_scrollable(id, None, page, cx).size_full())
    }

    fn home_button_base(&self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
        let label = label.into();
        row().id(id.into()).role(Role::Button).aria_label(label).cursor_pointer().rounded(px(9.)).px(px(9.)).py(px(8.))
    }

    fn home_button(&self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
        let hover = self.color("toolbar.hoverBackground");
        self.home_button_base(id, label).hover(move |d| d.bg(hover))
    }

    fn home_primary(&self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Stateful<Div> {
        let hover = self.color("button.hoverBackground");
        let button = self.home_button_base(id, label);
        button.bg(self.color("button.background")).text_color(self.foreground_or("button.foreground")).font_weight(FontWeight::SEMIBOLD).px(px(15.)).hover(move |d| d.bg(hover))
    }

    fn home_command(&self, cmd: &'static str, icon: &'static str, text: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let primary = cmd == NEW;
        let ink = self.foreground_or(if primary {
            "button.foreground"
        } else if cmd == FILE {
            "textLink.foreground"
        } else {
            "foreground"
        });
        let button = if primary { self.home_primary(cmd, text) } else { self.home_button(cmd, text) };
        button
            .text_color(ink)
            .when(cmd != FILE, |b| b.child(self.icon(icon, 17., 16., ink)))
            .when(cmd == FILE, |b| b.gap(px(6.)).px(px(4.)))
            .child(text)
            .when(cmd == FILE, |b| b.children(self.welcome_keybinding_label(FILE).map(|key| self.welcome_keycap(key))))
            .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                w.keep_welcome_page(window, cx);
                drop(w.execute_command(cmd, vec![], window, cx));
            }))
    }

    fn welcome_keycap(&self, key: String) -> Div {
        div().px(px(6.)).py(px(1.)).rounded(px(5.)).bg(self.color("toolbar.hoverBackground")).text_size(px(12.)).text_color(self.foreground_or("descriptionForeground")).child(key)
    }

    fn welcome_hero(&self, width: f32, height: f32, inner: f32, cx: &mut Context<Self>) -> Div {
        let narrow = width < 730.;
        let scale = (width / 1120.).clamp(0.73, 1.15);
        let h = (height * 0.38).clamp(if narrow { 240. } else { 216. }, 336.);
        let sky = div()
            .absolute()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x304266))
            .child(img(celestial("sky")).size_full().object_fit(ObjectFit::Cover).opacity(0.31))
            .child(img(celestial("orbit")).absolute().w(px(width * 1.1)).h(px(h * 0.53)).right(px(-width * 0.3)).bottom_0())
            .child(img(celestial("ridge")).absolute().w(px(width * 0.95)).h(px(h * 0.58)).right(px(-width * 0.16)).bottom(px(-h * 0.19)).opacity(0.68))
            .child(img(celestial("rings")).absolute().w(px(144. * scale)).h(px(102. * scale)).right(px(8.)).top(px(h * 0.1)))
            .child(img(celestial("moon")).absolute().size(px(38. * scale)).right(px(width * 0.4)).top(px(h * 0.28)).opacity(0.66))
            .child(img(celestial("mint")).absolute().size(px(32.)).right(px(width * 0.31)).top(px(29.)))
            .child(img(celestial("gold")).absolute().size(px(30.)).right(px(width * 0.09)).bottom(px(h * 0.22)));
        let bg = self.color("editor.background");
        let transparent = Rgba { a: 0., ..bg };
        let canvas = div()
            .absolute()
            .size_full()
            .child(sky)
            .child(div().absolute().size_full().bg(linear_gradient(90., linear_color_stop(bg, 0.22), linear_color_stop(transparent, 0.78))))
            .child(div().absolute().size_full().bg(linear_gradient(180., linear_color_stop(transparent, 0.69), linear_color_stop(bg, 1.))));
        let pilot = self.welcome.guides.pilot.as_ref().map(|(_, p)| {
            let side = (h * 1.02).min(width * 0.30);
            div().absolute().right(px(width * 0.145)).top(px((h - side) * 0.46)).size(px(side)).child(p.clone().cached(gpui::StyleRefinement::default().absolute().size_full()))
        });
        let name = self.workspace().map(|folder| folder.label()).filter(|s| !s.is_empty()).unwrap_or_else(|| "JDE".into());
        let brand =
            row().text_color(self.foreground_or("textLink.foreground")).max_w(px(inner * 0.65)).child(art::logo(35.)).child(display(name, 21.).flex_1().min_w_0().truncate());
        let actions = row()
            .flex_wrap()
            .gap(px(8.))
            .mt(px(18.))
            .child(self.home_command(NEW, "new-file", local("New File", "Новый файл"), cx))
            .child(self.home_command(FIND, "search", local("Search in Project", "Найти в проекте"), cx))
            .child(self.home_command(TERM, "terminal", local("Terminal", "Терминал"), cx));
        div().relative().w_full().flex().flex_col().justify_center().items_center().min_h(px(h)).py(px(18.)).child(canvas).when(!narrow, |d| d.children(pilot)).child(
            div()
                .w(px(inner))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(brand)
                .child(display(local("Welcome", "Добро пожаловать"), if narrow { 30. } else { 44. * scale }))
                .child(actions),
        )
    }

    fn welcome_home(&self, width: f32, height: f32, turn: crate::workbench::motion::Passage, cx: &mut Context<Self>) -> Div {
        let inset = (width * 0.06).clamp(12., 78.);
        let inner = (width - 2. * inset).clamp(1., 985.);
        let compact = height < 670.;
        let stacked = inner < 702.;
        let gap = if stacked { 25. } else { (width * 0.069).min(98.) };
        let column = if stacked { inner } else { (inner - gap) / 2. };
        let muted = self.foreground_or("descriptionForeground");
        let accent = self.foreground_or("textLink.foreground");
        let heading = if column < 386. { 19. } else { 22. };
        let left_title = row().w_full().justify_between().flex_wrap().mb(px(10.)).child(display(local("Recent Files", "Недавние файлы"), heading)).child(self.home_command(
            FILE,
            "go-to-file",
            local("Find File", "Найти файл"),
            cx,
        ));
        let mut files = div().debug_selector(|| "welcome-left-column".into()).w(px(column)).flex().flex_col().child(left_title);
        let recents = self.quick_access.editor_history.entries.iter().filter_map(|path| Some((path, project_file(self.workspace()?, path)?))).take(4);
        let mut found = false;
        for (i, (path, parent)) in recents.enumerate() {
            found = true;
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let path = path.clone();
            files = files.child(
                self.home_button(format!("welcome-recent-open-{i}"), path.to_string_lossy().into_owned())
                    .w_full()
                    .min_h(px(46.))
                    .gap(px(12.))
                    .child(self.guide_file_icon(&path))
                    .child(div().min_w_0().flex_1().truncate().child(name))
                    .child(div().min_w_0().max_w(relative(0.42)).truncate().text_color(muted).font_family("JDE Halo Mono").text_size(px(12.)).child(parent))
                    .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                        w.keep_welcome_page(window, cx);
                        w.open_file(path.clone(), true, window, cx);
                    })),
            );
        }
        if !found {
            files = files.child(
                div().py(px(15.)).text_color(muted).child(local("Files you open in this project will appear here.", "Здесь появятся файлы, которые вы откроете в этом проекте.")),
            );
        }
        let all = local("All", "Все");
        let right_title = row().w_full().justify_between().mb(px(10.)).child(display(local("Guides", "Руководства"), heading)).child(
            self.home_button("welcome-all", all)
                .debug_selector(|| "welcome-all".into())
                .text_color(accent)
                .child(all)
                .child(self.icon("chevron-right", 15., 14., accent))
                .on_click(cx.listener(|w, _: &ClickEvent, window, cx| w.open_guides(window, cx))),
        );
        let mut guides = div().debug_selector(|| "welcome-right-column".into()).w(px(column)).flex().flex_col().gap(px(3.)).child(right_title);
        for (index, id) in IDS.iter().take(3).enumerate() {
            let Some(course) = self.walkthroughs().get(id) else { continue };
            let done = course.steps.iter().filter(|s| self.walkthroughs().is_done(&s.id)).count();
            let total = course.steps.len();
            guides = guides.child(self.course_button(course, done, total, if index == 0 { Card::Resume } else { Card::Link }, cx));
        }
        let columns = div().w(px(inner)).flex().when(stacked, |d| d.flex_col()).gap(px(gap)).mt(px(if compact { 14. } else { 31. })).mb(px(22.)).child(turn.reveal(files, 1)).child(turn.reveal(guides, 2));
        let checked = self.setting(STARTUP_EDITOR_KEY) == "welcomePage";
        let label = local("Show when opening a folder", "Показывать при открытии папки");
        let check = self
            .home_button("welcome-show-on-startup", label)
            .role(Role::CheckBox)
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .rounded(px(5.))
                    .when(checked, |d| d.bg(self.color("button.background")).child(self.icon("check", 16., 14., self.foreground_or("button.foreground"))))
                    .when(!checked, |d| d.border_1().border_color(muted)),
            )
            .child(label)
            .on_click(cx.listener(move |w, _: &ClickEvent, _, cx| {
                w.update_setting(STARTUP_EDITOR_KEY, json!(if checked { "none" } else { "welcomePage" }));
                cx.notify();
            }));
        let footer = row()
            .text_color(muted)
            .text_size(px(13.))
            .flex_wrap()
            .mt_auto()
            .w(px(inner))
            .mb(px(if compact { 12. } else { 27. }))
            .child(check)
            .child(div().flex_1())
            .child(self.home_command(KEYS, "record-keys", local("Keyboard Shortcuts", "Сочетания клавиш"), cx))
            .child(self.home_command(NEWS, "sparkle", local("What's New", "Что нового"), cx));
        div().min_h(px(height)).w_full().flex().flex_col().items_center().child(turn.reveal(self.welcome_hero(width, height, inner, cx), 0)).child(columns).child(turn.fade(footer, 2))
    }

    fn guide_file_icon(&self, path: &Path) -> Div {
        let fg = self.foreground_or("icon.foreground");
        self.file_icons
            .as_ref()
            .and_then(|icons| icons.file_icon(path, self.languages.language_of(path, ""), self.theme.kind, 16., 20., fg))
            .unwrap_or_else(|| self.icon("file", 20., 17., fg))
    }

    fn course_button(&self, guide: &Walkthrough, done: usize, total: usize, kind: Card, cx: &mut Context<Self>) -> Stateful<Div> {
        let index = IDS.iter().position(|id| *id == guide.id).unwrap_or(3);
        let (glyph, tint) =
            [("book", 0x9ceedd), ("git-branch", 0xfdc38f), ("terminal", 0x9cd6fd), ("extensions", 0xc6a6ff), ("keyboard", 0xf4c2ed), ("color-mode", 0xffde90)][index];
        let muted = self.foreground_or("descriptionForeground");
        let bright = self.foreground_or("textLink.foreground");
        let tint = rgb(tint);
        let catalog = kind == Card::Catalog;
        let link = kind == Card::Link;
        let background = self.color("sideBar.background");
        let artwork = div()
            .relative()
            .flex_none()
            .overflow_hidden()
            .w(px(75.))
            .h(px(if catalog { 75. } else { 60. }))
            .rounded(px(15.))
            .flex()
            .items_center()
            .justify_center()
            .bg(linear_gradient(137., linear_color_stop(rgb(0x29354b), 0.), linear_color_stop(crate::theme::color_mix(tint, 0.42, rgb(0x15203a)), 1.)))
            .child(img(celestial("sky")).size_full().absolute().object_fit(ObjectFit::Cover).opacity(0.31))
            .child(img(celestial("orbit")).absolute().w(px(150.)).h(px(48.)).opacity(0.7))
            .child(img(celestial("mint")).absolute().top(px(1.)).right_0().size(px(23.)))
            .child(self.icon(glyph, 36., 29., tint));
        let label = if done == total {
            local("Completed", "Завершено").to_owned()
        } else if done == 0 && catalog {
            if crate::nls::is_russian() {
                format!(
                    "{} {}",
                    total,
                    if (11..=14).contains(&(total % 100)) {
                        "шагов"
                    } else {
                        match total % 10 {
                            1 => "шаг",
                            2..=4 => "шага",
                            _ => "шагов",
                        }
                    }
                )
            } else {
                format!("{} {}", total, if total == 1 { "step" } else { "steps" })
            }
        } else {
            format!("{} {} {}", done, local("of", "из"), total)
        };
        let progress = row()
            .text_color(muted)
            .text_size(px(13.))
            .mt(px(if catalog { 7. } else { 4. }))
            .when(done == total, |d| d.child(self.icon("check", 15., 14., bright)))
            .when((done > 0 || !catalog) && done < total, |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("progress-{}", guide.id)))
                        .role(Role::ProgressIndicator)
                        .aria_min_numeric_value(0.)
                        .aria_max_numeric_value(total as f64)
                        .aria_numeric_value(done as f64)
                        .aria_label(label.clone())
                        .flex_1()
                        .max_w(px(if catalog { 90. } else { 155. }))
                        .h(px(5.))
                        .rounded(px(3.))
                        .bg(muted.opacity(0.18))
                        .child(div().w(relative(done as f32 / total as f32)).h_full().bg(bright).rounded(px(3.))),
                )
            })
            .child(label);
        let info = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(div().font_weight(if link { FontWeight::NORMAL } else { FontWeight::SEMIBOLD }).text_size(px(if catalog { 16. } else { 14. })).child(guide.title.clone()))
            .when(catalog, |d| d.child(div().mt(px(3.)).text_size(px(13.)).text_color(muted).child(guide.description.clone())))
            .when(!link, |d| d.child(progress));
        let id = guide.id.clone();
        let hover = self.color("list.hoverBackground");
        self.home_button_base(format!("welcome-guide-{id}"), guide.title.clone())
            .w_full()
            .gap(px(15.))
            .rounded(px(15.))
            .px(px(15.))
            .min_h(px(match kind {
                Card::Catalog => 128.,
                Card::Resume => 87.,
                Card::Link => 45.,
            }))
            .when(!link, |d| d.bg(background).py(px(13.)).child(artwork))
            .when(link, |d| d.child(self.icon(glyph, 20., 18., if self.theme.kind.is_light() { bright } else { tint })))
            .child(info)
            .child(self.icon("chevron-right", 16., 14., muted))
            .hover(move |d| d.bg(hover))
            .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                w.focus_welcome_slide(window, cx);
                w.select_category(&id, window, cx);
            }))
    }

    fn filtered_guides(&self, window: &Window) -> Vec<(&Walkthrough, usize, usize)> {
        let context = self.welcome_context(window);
        let filter = self.welcome.guides.filter;
        let q = self.welcome.guides.query.value.trim().to_lowercase();
        self.walkthroughs()
            .walkthroughs
            .iter()
            .filter(|g| in_catalog(g))
            .filter(|g| walkthroughs::when_holds(g.when.as_deref(), &context))
            .filter(|g| q.is_empty() || g.title.to_lowercase().contains(&q) || g.description.to_lowercase().contains(&q))
            .filter_map(|g| {
                let (done, total) = self.walkthroughs().stats(g, &context);
                filter.accepts(done, total).then_some((g, done, total))
            })
            .collect()
    }

    fn guide_back(&self, label: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let muted = self.foreground_or("descriptionForeground");
        self.home_button("guide-back", label)
            .debug_selector(|| "guide-back".into())
            .text_color(muted)
            .child(self.icon("arrow-left", 16., 16., muted))
            .child(label)
            .on_click(cx.listener(|w, _: &ClickEvent, window, cx| w.welcome_escape(window, cx)))
    }

    fn guides_catalog(&self, window: &mut Window, width: f32, turn: crate::workbench::motion::Passage, cx: &mut Context<Self>) -> Div {
        let state = &self.welcome.guides;
        let accent = self.foreground_or("textLink.foreground");
        let heading = local("Guides", "Руководства");
        let placeholder = local("Search Guides", "Найти руководство");
        let focused = state.focus.as_ref().is_some_and(|f| f.is_focused(window));
        let look = InputLook { focused, password: false, placeholder: Some(placeholder.into()) };
        let search = row()
            .id("guide-search")
            .debug_selector(|| "guide-search".into())
            .cursor_text()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|w, _, window, cx| {
                    if let Some(focus) = &w.welcome.guides.focus
                        && !focus.is_focused(window)
                    {
                        window.focus(focus, cx);
                        cx.notify();
                    }
                }),
            )
            .w(px(298.))
            .max_w_full()
            .h(px(40.))
            .px(px(13.))
            .rounded(px(10.))
            .bg(self.color("input.background"))
            .border_1()
            .border_color(if focused { accent } else { self.color("input.border") })
            .child(self.icon("search", 16., 16., accent))
            .child(div().flex().flex_1().min_w_0().h(px(20.)).child(self.input_text(InputId::WelcomeGuides, look, cx)));
        let title = row().mt(px(11.)).justify_between().flex_wrap().child(display(heading, 30.)).child(search);
        let mut filters = row().flex_wrap().mt(px(21.)).mb(px(22.));
        for (id, filter, label) in [
            ("filter-all", Filter::All, local("All", "Все")),
            ("filter-started", Filter::Started, local("In Progress", "В процессе")),
            ("filter-complete", Filter::Completed, local("Completed", "Завершённые")),
        ] {
            let active = state.filter == filter;
            filters = filters.child(
                self.home_button(id, label)
                    .debug_selector(move || id.into())
                    .py(px(6.))
                    .px(px(14.))
                    .rounded(px(18.))
                    .bg(self.color("toolbar.hoverBackground"))
                    .when(active, |d| d.text_color(accent).bg(accent.opacity(0.12)))
                    .child(label)
                    .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                        w.welcome.guides.filter = filter;
                        w.focus_welcome_slide(window, cx);
                    })),
            );
        }
        let filter = self.section_passage("jde-guide-filter", self.welcome.guides.filter as usize, window);
        let list = self.filtered_guides(window);
        let mut cards = div().flex().flex_col().gap(px(14.));
        for (i, group) in list.chunks(if width < 820. { 1 } else { 2 }).enumerate() {
            let mut line = div().flex().gap(px(14.));
            for (g, done, total) in group {
                line = line.child(div().flex_1().min_w_0().flex().child(self.course_button(g, *done, *total, Card::Catalog, cx)));
            }
            if group.len() == 1 && width >= 820. {
                line = line.child(div().flex_1().min_w_0());
            }
            cards = cards.child(turn.reveal(line, i + 1));
        }
        if list.is_empty() {
            let clear = local("Clear Filters", "Сбросить фильтры");
            cards = cards.child(
                div().flex().flex_col().items_center().gap(px(15.)).mt(px(32.)).child(art::vesper(104., 0.4)).child(display(local("No results", "Ничего не найдено"), 19.)).child(
                    self.home_button("reset-guides", clear).text_color(accent).child(clear).on_click(cx.listener(|w, _: &ClickEvent, window, cx| w.open_guides(window, cx))),
                ),
            );
        }
        let content = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(985.))
            .mx_auto()
            .child(row().child(self.guide_back(local("Welcome", "Добро пожаловать"), cx)))
            .child(turn.fade(title, 0))
            .child(turn.fade(filters, 0))
            .child(filter.reveal(cards, 0));
        div().w_full().px(px((width * 0.06).clamp(12., 78.))).py(px(if width > 950. { 38. } else { 20. })).child(content)
    }

    fn lesson(&self, guide: &Walkthrough, width: f32, turn: crate::workbench::motion::Passage, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let accent = self.foreground_or("textLink.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let fg = self.foreground_or("button.foreground");
        let current = guide.steps.iter().position(|s| Some(s.id.as_str()) == self.welcome.step.as_deref()).unwrap_or_default();
        let Some(step) = guide.steps.get(current) else { return div() };
        let change = self.section_passage("jde-lesson-step", current, window);
        let narrow = width < 800.;
        let mut menu = div().flex().flex_col().gap(px(5.)).when(narrow, |d| d.w_full()).when(!narrow, |d| d.w(px((width * 0.26).min(296.))).flex_none());
        let mut done = 0;
        for (index, item) in guide.steps.iter().enumerate() {
            let checked = self.walkthroughs().is_done(&item.id);
            let active = index == current;
            done += usize::from(checked);
            let circle = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(13.))
                .size(px(26.))
                .text_size(px(13.))
                .text_color(muted)
                .bg(muted.opacity(0.13))
                .when(checked, |d| d.bg(accent.opacity(0.14)))
                .when(active, |d| d.bg(self.color("button.background")).text_color(fg))
                .when(checked, |d| d.child(self.icon("check", 16., 15., if active { fg } else { accent })))
                .when(!checked, |d| d.child((index + 1).to_string()));
            let id = item.id.clone();
            menu = menu.child(
                self.home_button(format!("step-{id}"), item.title.clone())
                    .w_full()
                    .min_h(px(if narrow { 38. } else { 50. }))
                    .px(px(12.))
                    .rounded(px(12.))
                    .when(active, |d| d.bg(accent.opacity(0.12)).text_color(accent).font_weight(FontWeight::SEMIBOLD))
                    .child(circle)
                    .child(div().min_w_0().flex_1().child(item.title.clone()))
                    .on_click(cx.listener(move |w, _: &ClickEvent, window, cx| {
                        w.select_step(&id, window);
                        cx.notify();
                    })),
            );
        }
        let mark_all = local("Mark All Steps Complete", "Отметить все шаги");
        menu = menu.child(
            self.home_button("guide-mark-all", mark_all)
                .mt(px(18.))
                .text_color(muted)
                .child(self.icon("check-all", 18., 16., muted))
                .child(mark_all)
                .on_click(cx.listener(|w, _: &ClickEvent, window, cx| w.mark_all_done(window, cx))),
        );
        let total = guide.steps.len();
        let progress = format!("{} {} {} · {}%", done, local("of", "из"), total, (done * 100 + total / 2) / total);
        let heading = row().mt(px(11.)).justify_between().flex_wrap().child(display(guide.title.clone(), 30.)).child(div().text_color(muted).child(progress));
        let mut detail = div().min_w_0().flex().flex_col().pt(px(6.)).when(narrow, |d| d.w_full()).when(!narrow, |d| d.flex_1());
        let mut actions = row().mt(px(24.)).justify_between().flex_wrap();
        if let Some((label, link, _)) = step.description.get(1).and_then(walkthroughs::as_button) {
            let command = link.strip_prefix("command:").unwrap_or(link);
            let header =
                row().justify_between().flex_wrap().child(display(step.title.clone(), 23.)).children(self.welcome_keybinding_label(command).map(|key| self.welcome_keycap(key)));
            detail = detail.child(change.reveal(header, 0));
            if let Some(Node::Text(text)) = step.description.first().and_then(|line| line.first()) {
                let description = div().max_w(px(555.)).mt(px(13.)).text_size(px(15.)).line_height(px(24.)).text_color(muted).child(text.clone());
                detail = detail.child(change.reveal(description, 1));
            }
            detail = detail.child(change.reveal(self.lesson_sample(command), 1));
            let href = link.to_string();
            actions = actions.child(self.home_button("guide-try", label.to_owned()).text_color(muted).child(self.icon("play", 15., 13., muted)).child(label.to_owned()).on_click(
                cx.listener(move |w, _: &ClickEvent, window, cx| {
                    w.keep_welcome_page(window, cx);
                    w.run_step_command(&href, window, cx)
                }),
            ));
        }
        let id = step.id.clone();
        let next = guide.steps.get(current + 1).map(|next| next.id.clone());
        let label = if next.is_none() {
            local("Finish", "Завершить")
        } else if self.walkthroughs().is_done(&id) {
            local("Next", "Следующий")
        } else {
            local("Done, Next", "Готово, дальше")
        };
        actions = actions.child(
            self.home_primary("guide-complete", label).debug_selector(|| "guide-complete".into()).child(label).child(self.icon("arrow-right", 16., 15., fg)).on_click(cx.listener(
                move |w, _: &ClickEvent, window, cx| {
                    if !w.walkthroughs().is_done(&id) {
                        w.toggle_step_completion(&id, window, cx);
                    }
                    if let Some(next) = &next {
                        w.select_step(next, window);
                        cx.notify();
                    } else {
                        w.welcome_escape(window, cx);
                    }
                },
            )),
        );
        let columns = div().flex().mt(px(36.)).gap(px(if narrow { 16. } else { 42. })).when(narrow, |d| d.flex_col()).child(turn.fade(menu, 1)).child(turn.reveal(detail.child(actions), 2));
        let content =
            div().flex().flex_col().w_full().max_w(px(985.)).mx_auto().child(row().child(self.guide_back(local("Guides", "Руководства"), cx))).child(turn.reveal(heading, 0)).child(columns);
        div().w_full().px(px((width * 0.06).clamp(12., 78.))).py(px(if width > 950. { 38. } else { 20. })).child(content)
    }

    fn lesson_sample(&self, command: &str) -> Div {
        let accent = self.foreground_or("textLink.foreground");
        let muted = self.foreground_or("descriptionForeground");
        let (icon, query, rows) = match command {
            TERM | "workbench.action.terminal.new" | "workbench.action.terminal.selectDefaultShell" => {
                ("terminal", "orbit > cargo test", [("flight", "ok"), ("navigation", "ok"), ("telemetry", "ok")])
            }
            SCM | "git.checkout" => ("git-branch", "main", [("flight.rs", "M"), ("flight_test.rs", "A"), ("flight.md", "M")]),
            EXT | "workbench.extensions.action.installedExtensions" => {
                ("extensions", "Rust", [("rust-analyzer", "rust-lang"), ("CodeLLDB", "vadimcn"), ("Even Better TOML", "tamasfe")])
            }
            THEME => {
                ("color-mode", local("Theme", "Тема"), [(local("Moon Dust", "Лунная пыль"), "D"), (local("Eclipse", "Затмение"), "A"), (local("Seafoam", "Морская пена"), "I")])
            }
            SETTINGS | "workbench.action.toggleSidebarPosition" => (
                "settings-gear",
                local("Settings", "Настройки"),
                [(local("Font", "Шрифт"), "JDE Halo Mono"), (local("Size", "Размер"), "14"), (local("Indentation", "Отступы"), "4")],
            ),
            KEYS => (
                "keyboard",
                local("Keyboard Shortcuts", "Сочетания клавиш"),
                [(local("Find File", "Найти файл"), "⌘P"), (local("Search", "Поиск"), "⇧⌘F"), (local("Commands", "Команды"), "⇧⌘P")],
            ),
            _ => (
                "search",
                match command {
                    "workbench.action.gotoLine" => ":42:6",
                    "workbench.view.explorer" => "Orbit",
                    _ => "fligh│",
                },
                [("flight.rs", "src/mission"), ("flight_test.rs", "tests"), ("flight.md", "docs")],
            ),
        };
        let mut sample = div()
            .relative()
            .flex()
            .flex_col()
            .rounded(px(14.))
            .p(px(10.))
            .w(relative(0.8))
            .max_w(px(495.))
            .text_size(px(13.))
            .font_family("JDE Halo Mono")
            .bg(self.color("sideBar.background"))
            .child(row().min_h(px(33.)).px(px(11.)).mb(px(6.)).border_1().border_color(accent).rounded(px(8.)).child(self.icon(icon, 16., 14., muted)).child(query));
        for (index, (name, path)) in rows.into_iter().enumerate() {
            sample = sample.child(
                row()
                    .min_h(px(33.))
                    .px(px(11.))
                    .rounded(px(7.))
                    .when(index == 0, |d| d.bg(accent.opacity(0.13)).text_color(accent))
                    .when(icon == "search" || icon == "git-branch", |d| d.child(self.guide_file_icon(Path::new(name))))
                    .child(div().min_w_0().flex_1().truncate().child(name))
                    .child(div().max_w(relative(0.5)).truncate().text_size(px(12.)).text_color(muted).child(path)),
            );
        }
        div()
            .relative()
            .mt(px(24.))
            .w_full()
            .min_h(px(255.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(19.))
            .overflow_hidden()
            .bg(rgb(0x304266))
            .child(img(celestial("sky")).size_full().absolute().object_fit(ObjectFit::Cover).opacity(0.31))
            .child(img(celestial("moon")).absolute().size(px(52.)).top(px(13.)).right(px(25.)))
            .child(sample)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    Resume,
    Link,
    Catalog,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welcome_recent_files_never_includes_a_sibling_project_or_escape() {
        let project = config::workspace::Workspace::folder(PathBuf::from("/work/Orbit"));
        assert_eq!(project_file(&project, Path::new("/work/Orbit/src/main.rs")).as_deref(), Some("src"));
        assert_eq!(project_file(&project, Path::new("/work/Orbit/README.md")).as_deref(), Some("Orbit"));
        assert!(project_file(&project, Path::new("/work/OrbitX/README.md")).is_none());
        assert!(project_file(&project, Path::new("/work/Orbit/../other/README.md")).is_none());
        assert!(project_file(&project, Path::new("/work/Orbit")).is_none());
    }

    #[test]
    fn localized_courses_keep_progress_and_shared_commands_do_not_complete_other_steps() {
        let mut model = Walkthroughs::load(None, None);
        let context = HashMap::<String, Value>::new();
        for course in courses() {
            model.register(course, &context);
        }
        assert_eq!(model.walkthroughs.len(), 6);
        assert!(model.progress_by_event(&format!("onCommand:{SCM}")).is_empty());
        assert!(model.progress_step("jde.git#branch"));
        let _language = crate::nls::test_pack::russian();
        assert!(walkthroughs::built_in(Path::new("/app")).iter().all(|guide| !in_catalog(guide)));
        let mut ru = Walkthroughs::load(Some(&model.progress_json()), None);
        for course in courses() {
            assert!(in_catalog(&course));
            let original = model.get(&course.id).unwrap();
            assert_ne!(original.title, course.title);
            assert_eq!(original.steps.len(), course.steps.len());
            for (en, localized) in original.steps.iter().zip(&course.steps) {
                assert_ne!(en.title, localized.title);
                assert_eq!(en.id, localized.id);
                assert_eq!(walkthroughs::as_button(&en.description[1]).unwrap().1, walkthroughs::as_button(&localized.description[1]).unwrap().1);
            }
            ru.register(course, &context);
        }
        let (done, total) = ru.stats(ru.get("jde.git").unwrap(), &context);
        assert_eq!((done, total), (1, 4));
        assert!(Filter::Started.accepts(done, total));
        assert!(!Filter::Completed.accepts(done, total));
        assert!(Filter::Completed.accepts(total, total));
        assert!(!Filter::Started.accepts(total, total));
    }

    #[gpui::test]
    fn welcome_guides_search_open_and_return(cx: &mut gpui::TestAppContext) {
        let app_root = Path::new(env!("VSCODE_SRC")).to_path_buf();
        let theme = crate::theme::load_theme(&[exthost::scan::scan_extension(&app_root.join("extensions/theme-defaults"), true).unwrap()], "Dark Modern").unwrap();
        let (app, cx) = cx.add_window_view(|_, cx| {
            Workbench::new(
                theme,
                app_root,
                None,
                crate::languages::Languages::new(&[]),
                crate::default_settings(),
                crate::host_sync::HostSync::new(std::sync::mpsc::channel().0),
                cx,
            )
        });
        cx.simulate_resize(gpui::size(px(1350.), px(880.)));
        app.update_in(cx, |w, window, cx| w.open_guides(window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("jde-guides").is_some());
        app.update_in(cx, |w, window, cx| {
            assert!(w.guide_key_down("tab", window, cx));
            assert!(w.welcome.guides.focus.as_ref().unwrap().is_focused(window));
        });
        cx.run_until_parked();
        cx.simulate_input("git");
        cx.run_until_parked();
        app.update_in(cx, |w, window, cx| {
            assert_eq!(w.welcome.guides.query.value, "git");
            assert_eq!(w.filtered_guides(window)[0].0.id, "jde.git");
            assert!(w.guide_key_down("enter", window, cx));
            assert_eq!(w.welcome.category.as_deref(), Some("jde.git"));
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("jde-lesson").is_some());
        let next = cx.debug_bounds("guide-complete").expect("lesson has a completion action");
        cx.simulate_click(next.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        app.update_in(cx, |w, window, cx| {
            assert!(w.walkthroughs().is_done("jde.git#branch"));
            assert_eq!(w.welcome.step.as_deref(), Some("jde.git#new"));
            w.welcome_escape(window, cx);
            assert_eq!(w.welcome.guides.query.value, "git");
            assert!(w.welcome.guides.catalog);
            w.welcome_escape(window, cx);
            assert!(!w.welcome.guides.catalog);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("jde-welcome").is_some());
    }
}
