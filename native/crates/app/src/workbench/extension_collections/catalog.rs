use super::{Collection, Group};

pub(super) const COLLECTIONS: &[Collection] = &[
    Collection {
        group: Group::Language,
        name: ("Rust", "Rust"),
        summary: ("Build, debug and test", "Сборка, отладка и тесты"),
        icon: "rust",
        entries: &[
            ("rust-lang.rust-analyzer", ("Completions, diagnostics and navigation for Rust.", "Автодополнение, диагностика и навигация по коду на Rust.")),
            ("vadimcn.vscode-lldb", ("Debug Rust, C and C++ with LLDB.", "Отладка Rust, C и C++ с помощью LLDB.")),
            ("tamasfe.even-better-toml", ("Validate and format Cargo.toml files.", "Проверка и форматирование файлов Cargo.toml.")),
            ("fill-labs.dependi", ("Dependency versions in Cargo.toml.", "Версии зависимостей Rust в Cargo.toml.")),
            ("usernamehw.errorlens", ("Show errors right next to the code.", "Отображение ошибок рядом с кодом.")),
            ("ms-vscode.hexeditor", ("Inspect binary files byte by byte.", "Просмотр двоичных файлов по байтам.")),
        ],
    },
    Collection {
        group: Group::Web,
        name: ("Web", "Веб"),
        summary: ("Components and styles", "Компоненты и стили"),
        icon: "tailwind",
        entries: &[
            ("bradlc.vscode-tailwindcss", ("Suggestions for Tailwind CSS classes.", "Подсказки для классов Tailwind CSS.")),
            ("vue.volar", ("Type checking in Vue components.", "Проверка типов в компонентах Vue.")),
            ("esbenp.prettier-vscode", ("Format code with Prettier.", "Форматирование кода с помощью Prettier.")),
            ("dbaeumer.vscode-eslint", ("Check JavaScript and TypeScript with ESLint.", "Проверка JavaScript и TypeScript через ESLint.")),
            ("svelte.svelte-vscode", ("Svelte component editing and diagnostics.", "Редактирование и проверка компонентов Svelte.")),
            ("graphql.vscode-graphql", ("Schema navigation and GraphQL validation.", "Навигация по схемам и проверка запросов GraphQL.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Python", "Python"),
        summary: ("Analysis and automation", "Анализ и автоматизация"),
        icon: "python",
        entries: &[
            ("ms-python.python", ("Select an interpreter and run Python.", "Выбор интерпретатора и запуск Python.")),
            ("ms-python.debugpy", ("Breakpoints and step-by-step debugging.", "Точки останова и пошаговая отладка.")),
            ("charliermarsh.ruff", ("Lint and format Python code.", "Проверка и форматирование кода Python.")),
            ("detachhead.basedpyright", ("Completions and type analysis.", "Автодополнение и анализ типов.")),
            ("ms-toolsai.jupyter", ("Run notebook cells in the editor.", "Запуск ячеек блокнота в редакторе.")),
        ],
    },
    Collection {
        group: Group::Infra,
        name: ("DevOps", "DevOps"),
        summary: ("Containers and services", "Контейнеры и сервисы"),
        icon: "dockerfile",
        entries: &[
            ("ms-azuretools.vscode-docker", ("Docker containers and images.", "Контейнеры и образы Docker.")),
            ("redhat.vscode-yaml", ("YAML schemas, validation and suggestions.", "Схемы, проверка и подсказки для YAML.")),
            ("github.vscode-github-actions", ("Inspect GitHub Actions workflows.", "Просмотр сценариев GitHub Actions.")),
            ("hashicorp.terraform", ("Terraform configuration and validation.", "Настройка и проверка конфигураций Terraform.")),
            ("ms-kubernetes-tools.vscode-kubernetes-tools", ("Explore Kubernetes resources.", "Просмотр ресурсов Kubernetes.")),
        ],
    },
    Collection {
        group: Group::Web,
        name: ("JS / TS", "JS / TS"),
        summary: ("JavaScript, TypeScript", "JavaScript, TypeScript"),
        icon: "javascript",
        entries: &[
            ("christian-kohler.npm-intellisense", ("Complete npm package names in imports.", "Подсказки имён пакетов npm при импорте.")),
            ("yoavbls.pretty-ts-errors", ("Read TypeScript errors in a structured view.", "Наглядное представление ошибок TypeScript.")),
            ("wix.vscode-import-cost", ("See the estimated size of imported packages.", "Оценка размера импортируемых пакетов.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Go", "Go"),
        summary: ("Go tools and tests", "Инструменты Go и тесты"),
        icon: "go",
        entries: &[
            ("golang.go", ("Use the Go SDK and gopls for navigation and tests.", "Навигация и тесты с Go SDK и gopls.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Kotlin", "Kotlin"),
        summary: ("Kotlin and Gradle", "Kotlin и Gradle"),
        icon: "kotlin",
        entries: &[
            ("fwcd.kotlin", ("Kotlin completions and diagnostics using a JDK.", "Подсказки и диагностика Kotlin с помощью JDK.")),
            ("vscjava.vscode-gradle", ("Browse Gradle projects and run tasks.", "Просмотр проектов и запуск задач Gradle.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Swift", "Swift"),
        summary: ("Swift and iOS", "Swift и iOS"),
        icon: "swift",
        entries: &[
            ("swiftlang.swift-vscode", ("Get completions and navigation with Swift installed.", "Подсказки и навигация с установленным Swift.")),
            ("sweetpad.sweetpad", ("Build iOS projects on macOS with Xcode.", "Сборка проектов для iOS в macOS с помощью Xcode.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Dart / Flutter", "Dart / Flutter"),
        summary: ("Apps and debugging", "Приложения и отладка"),
        icon: "flutter",
        entries: &[
            ("dart-code.dart-code", ("Edit and debug Dart code with the Dart SDK.", "Редактирование и отладка кода с Dart SDK.")),
            ("dart-code.flutter", ("Run and debug apps with the Flutter SDK.", "Запуск и отладка приложений с Flutter SDK.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Java", "Java"),
        summary: ("JDK, Maven and JUnit", "JDK, Maven и JUnit"),
        icon: "java",
        entries: &[
            ("redhat.java", ("Java diagnostics and refactoring with a JDK.", "Диагностика и рефакторинг Java с JDK.")),
            ("vscjava.vscode-java-debug", ("Step through Java code and inspect variables.", "Пошаговая отладка Java и просмотр переменных.")),
            ("vscjava.vscode-java-test", ("Run JUnit and TestNG tests.", "Запуск тестов JUnit и TestNG.")),
            ("vscjava.vscode-maven", ("Manage Maven projects and run goals.", "Управление проектами и запуск целей Maven.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("C / C++", "C / C++"),
        summary: ("clangd and CMake", "clangd и CMake"),
        icon: "cpp",
        entries: &[
            ("llvm-vs-code-extensions.vscode-clangd", ("Complete C and C++ code and find definitions with clangd.", "Подсказки и переход к определениям через clangd.")),
            ("ms-vscode.cmake-tools", ("Configure and build CMake projects.", "Настройка и сборка проектов CMake.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("C#", "C#"),
        summary: ("C# for .NET", "C# для .NET"),
        icon: "csharp",
        entries: &[
            ("muhammad-sammy.csharp", ("Community C# tools for .NET projects.", "Инструменты сообщества для C# и проектов .NET.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("PHP", "PHP"),
        summary: ("Intelephense and Xdebug", "Intelephense и Xdebug"),
        icon: "php",
        entries: &[
            ("bmewburn.vscode-intelephense-client", ("Find PHP symbols and complete code with Intelephense.", "Поиск символов и подсказки PHP с Intelephense.")),
            ("xdebug.php-debug", ("Debug PHP with Xdebug installed on the server.", "Отладка PHP с установленным на сервере Xdebug.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Ruby", "Ruby"),
        summary: ("Ruby LSP", "Поддержка Ruby LSP"),
        icon: "ruby",
        entries: &[
            ("shopify.ruby-lsp", ("Use Ruby LSP for navigation and code completion.", "Навигация и автодополнение через Ruby LSP.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Lua", "Lua"),
        summary: ("Lua language server", "Языковой сервер Lua"),
        icon: "lua",
        entries: &[
            ("sumneko.lua", ("Check Lua code and jump to definitions.", "Проверка кода Lua и переход к определениям.")),
        ],
    },
    Collection {
        group: Group::Web,
        name: ("HTML / CSS", "HTML / CSS"),
        summary: ("Markup and preview", "Разметка и просмотр"),
        icon: "html",
        entries: &[
            ("ecmel.vscode-html-css", ("Suggest CSS classes in HTML documents.", "Подсказки классов CSS в разметке HTML.")),
            ("pranaygp.vscode-css-peek", ("Jump from HTML to CSS rules.", "Переход из HTML к правилам CSS.")),
            ("ritwickdey.liveserver", ("Serve a local page and refresh it on changes.", "Локальный сервер с автообновлением страницы.")),
        ],
    },
    Collection {
        group: Group::Tools,
        name: ("Git", "Git"),
        summary: ("Branches and history", "Ветки и история"),
        icon: "git-merge",
        entries: &[
            ("mhutchie.git-graph", ("Explore branches and commits in a Git graph.", "Наглядный граф веток и коммитов Git.")),
            ("codezombiech.gitignore", ("Pick a .gitignore template from GitHub.", "Выбор шаблона .gitignore с GitHub.")),
        ],
    },
    Collection {
        group: Group::Data,
        name: ("SQL", "SQL"),
        summary: ("Queries and drivers", "Запросы и драйверы"),
        icon: "sql",
        entries: &[
            ("mtxr.sqltools", ("Connect to a database and run SQL queries.", "Подключение к базам и выполнение SQL-запросов.")),
            ("mtxr.sqltools-driver-pg", ("Add PostgreSQL and CockroachDB to SQLTools.", "Драйвер SQLTools для PostgreSQL и CockroachDB.")),
            ("mtxr.sqltools-driver-mysql", ("Add MySQL and MariaDB to SQLTools.", "Драйвер SQLTools для MySQL и MariaDB.")),
            ("mtxr.sqltools-driver-sqlite", ("Open local SQLite databases with SQLTools.", "Открытие локальных баз SQLite через SQLTools.")),
        ],
    },
    Collection {
        group: Group::Data,
        name: ("MongoDB", "MongoDB"),
        summary: ("Collections and Atlas", "Коллекции и Atlas"),
        icon: "mongodb",
        entries: &[
            ("mongodb.mongodb-vscode", ("Browse documents in MongoDB or Atlas.", "Просмотр документов в MongoDB или Atlas.")),
        ],
    },
    Collection {
        group: Group::Tools,
        name: ("Testing", "Тестирование"),
        summary: ("Jest, Vitest, Playwright", "Jest, Vitest, Playwright"),
        icon: "test",
        entries: &[
            ("orta.vscode-jest", ("Run Jest tests in a JavaScript or TypeScript project.", "Запуск тестов Jest в проектах JavaScript и TypeScript.")),
            ("vitest.explorer", ("Discover and run Vitest tests.", "Поиск и запуск тестов Vitest.")),
            ("ms-playwright.playwright", ("Run browser tests with Playwright Test.", "Запуск браузерных тестов Playwright Test.")),
        ],
    },
    Collection {
        group: Group::Tools,
        name: ("REST API", "REST API"),
        summary: ("HTTP requests", "HTTP-запросы"),
        icon: "http",
        entries: &[
            ("humao.rest-client", ("Send requests from .http files and view responses.", "Отправка запросов из файлов .http и просмотр ответов.")),
        ],
    },
    Collection {
        group: Group::Tools,
        name: ("Markdown", "Markdown"),
        summary: ("Docs and diagrams", "Документация и схемы"),
        icon: "markdown",
        entries: &[
            ("yzhang.markdown-all-in-one", ("Edit Markdown and generate a table of contents.", "Редактирование Markdown и создание оглавления.")),
            ("davidanson.vscode-markdownlint", ("Check Markdown syntax and style.", "Проверка синтаксиса и стиля Markdown.")),
            ("bierner.markdown-mermaid", ("Preview Mermaid diagrams in Markdown.", "Просмотр диаграмм Mermaid в Markdown.")),
        ],
    },
    Collection {
        group: Group::Infra,
        name: ("Bash", "Bash"),
        summary: ("Shell scripts", "Сценарии оболочки"),
        icon: "shell",
        entries: &[
            ("mads-hartmann.bash-ide-vscode", ("Get Bash completions and find definitions.", "Подсказки и переход к определениям в Bash.")),
            ("timonwong.shellcheck", ("Find common shell script errors with ShellCheck.", "Поиск ошибок в сценариях с помощью ShellCheck.")),
        ],
    },
    Collection {
        group: Group::Infra,
        name: ("PowerShell", "PowerShell"),
        summary: ("Scripts and modules", "Сценарии и модули"),
        icon: "powershell",
        entries: &[
            ("ms-vscode.powershell", ("Edit scripts and modules with PowerShell installed.", "Работа со сценариями и модулями при наличии PowerShell.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Zig", "Zig"),
        summary: ("Zig and ZLS", "Zig и ZLS"),
        icon: "zig",
        entries: &[
            ("ziglang.vscode-zig", ("Connect the editor to the Zig language server.", "Подключение языкового сервера Zig.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Scala", "Scala"),
        summary: ("Metals on the JVM", "Metals для JVM"),
        icon: "scala",
        entries: &[
            ("scalameta.metals", ("Navigate Scala projects with Metals and a JDK.", "Навигация по проектам Scala с Metals и JDK.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Elixir", "Elixir"),
        summary: ("ElixirLS", "Инструменты ElixirLS"),
        icon: "elixir",
        entries: &[
            ("elixir-lsp.elixir-ls", ("Complete and debug Elixir code with ElixirLS.", "Автодополнение и отладка Elixir через ElixirLS.")),
        ],
    },
    Collection {
        group: Group::Language,
        name: ("Haskell", "Haskell"),
        summary: ("Haskell language server", "Языковой сервер Haskell"),
        icon: "haskell",
        entries: &[
            ("haskell.haskell", ("Get diagnostics from Haskell Language Server.", "Диагностика кода через Haskell Language Server.")),
        ],
    },
    Collection {
        group: Group::Data,
        name: ("R", "R"),
        summary: ("Scripts and analysis", "Сценарии и анализ"),
        icon: "r",
        entries: &[
            ("reditorsupport.r", ("Work with scripts using a local R installation.", "Работа со сценариями в установленной среде R.")),
        ],
    },
    Collection {
        group: Group::Web,
        name: ("Astro", "Astro"),
        summary: ("Astro components", "Компоненты Astro"),
        icon: "astro",
        entries: &[
            ("astro-build.astro-vscode", ("Edit and check .astro components.", "Редактирование и проверка компонентов .astro.")),
        ],
    },
    Collection {
        group: Group::Web,
        name: ("Deno", "Deno"),
        summary: ("Deno projects", "Проекты Deno"),
        icon: "deno",
        entries: &[
            ("denoland.vscode-deno", ("Use the Deno language server in Deno projects.", "Языковой сервер Deno для проектов Deno.")),
        ],
    },
    Collection {
        group: Group::Tools,
        name: ("Spelling", "Орфография"),
        summary: ("English and Russian", "Английский и русский"),
        icon: "text",
        entries: &[
            ("streetsidesoftware.code-spell-checker", ("Check spelling in comments and identifiers.", "Проверка орфографии в комментариях и именах.")),
            ("streetsidesoftware.code-spell-checker-russian", ("Add a Russian dictionary to Code Spell Checker.", "Русский словарь для Code Spell Checker.")),
        ],
    },
    Collection {
        group: Group::Tools,
        name: ("Typst", "Typst"),
        summary: ("Typesetting", "Вёрстка документов"),
        icon: "typst",
        entries: &[
            ("myriad-dreamin.tinymist", ("Edit Typst documents with Tinymist.", "Редактирование документов Typst через Tinymist.")),
        ],
    },
    Collection {
        group: Group::Data,
        name: ("XML", "XML"),
        summary: ("Schemas and validation", "Схемы и проверка"),
        icon: "xml",
        entries: &[
            ("redhat.vscode-xml", ("Check XML and get suggestions from schemas.", "Проверка XML и подсказки по схемам.")),
        ],
    },
];
