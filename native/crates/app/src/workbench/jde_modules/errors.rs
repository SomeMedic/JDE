use super::tr;

/// Translate the manager's stable failure codes. Unknown diagnostics from
/// third-party modules remain plain text and carry a recognizable JDE prefix.
pub(super) fn describe(error: &str) -> String {
    let message = match error {
        "invalid_answer" | "invalid_prompt" => tr(
            "The module prompt or answer is invalid.",
            "Некорректный запрос или ответ в диалоге модуля.",
        ),
        "prompt_limit" => tr(
            "The module requested too many prompts.",
            "Модуль превысил лимит диалогов.",
        ),
        "module_exited" => tr(
            "The module stopped unexpectedly.",
            "Модуль неожиданно завершил работу.",
        ),
        "module_timeout" => tr(
            "The module stopped responding.",
            "Модуль перестал отвечать.",
        ),
        "module_busy" | "Catalog settings are busy" => tr(
            "The module is busy in another window or process.",
            "Модуль занят в другом окне или процессе.",
        ),
        "untrusted_project" => tr(
            "This action requires a trusted project.",
            "Для этого действия нужен доверенный проект.",
        ),
        "permission_denied" => tr(
            "This action exceeds the module’s permissions.",
            "У модуля нет разрешения на это действие.",
        ),
        "unknown_module" | "unknown_command" | "Module is disabled" => tr(
            "This command is unavailable. Reopen Modules to refresh the list.",
            "Команда недоступна. Откройте модули ещё раз, чтобы обновить список.",
        ),
        "missing_executable" | "invalid_executable" | "Missing module executable" => tr(
            "Reinstall the module to restore its executable.",
            "Переустановите модуль для восстановления исполняемого файла.",
        ),
        "sandbox_unavailable" | "watchdog_failed" => tr(
            "JDE could not start the module safely.",
            "JDE не удалось безопасно запустить модуль.",
        ),
        "invocation_cycle" => tr(
            "A cycle or too many nested module calls were detected.",
            "Обнаружен цикл или слишком много вложенных вызовов модулей.",
        ),
        "frame_limit" | "limit_exceeded" | "request_limit" => tr(
            "The module reached its request or data limit.",
            "Модуль исчерпал лимит запросов или данных.",
        ),
        "invalid_frame" | "protocol_error" | "invalid_request" => tr(
            "The module sent an invalid request or response.",
            "Модуль отправил некорректный запрос или ответ.",
        ),
        "protocol_mismatch" | "Incompatible module protocol" | "Incompatible JDE version" => tr(
            "The module is incompatible with this version of JDE.",
            "Модуль несовместим с этой версией JDE.",
        ),
        "Module does not support this platform" => tr(
            "The module doesn’t support this Mac.",
            "Модуль не поддерживает этот Mac.",
        ),
        "invalid_setting" | "invalid_settings" | "unknown_setting" => tr(
            "Check the module setting and its value.",
            "Проверьте настройку модуля и её значение.",
        ),
        "settings_write_failed" | "settings_too_large" | "settings_unavailable" => tr(
            "JDE could not save the module settings.",
            "JDE не удалось сохранить настройки модуля.",
        ),
        "Invalid Ed25519 encoding" | "Invalid publisher key" => tr(
            "Enter the publisher’s 64-digit hexadecimal public key.",
            "Введите открытый ключ издателя из 64 шестнадцатеричных цифр.",
        ),
        "Invalid module source" | "Expected an absolute .json path or HTTPS URL" => tr(
            "Use an absolute .json path or HTTPS URL.",
            "Укажите полный путь к файлу .json или ссылку HTTPS.",
        ),
        e if e.starts_with("Catalog URLs must") => tr(
            "Use an HTTPS .json URL without credentials, query or fragment.",
            "Укажите ссылку HTTPS на файл .json без паролей, параметров и фрагмента.",
        ),
        "Module HTTPS transfer failed" | "Invalid HTTPS status or response size" => tr(
            "The module download failed. Check the source and your connection.",
            "Ошибка загрузки модуля. Проверьте источник и подключение к сети.",
        ),
        "Publisher key differs from the profile pin" | "Module source is no longer trusted" => tr(
            "The source or publisher no longer matches the trusted key.",
            "Источник или издатель больше не соответствует доверенному ключу.",
        ),
        "Remove this source before changing its publisher key" => tr(
            "Remove the source before changing its key.",
            "Удалите источник перед изменением его ключа.",
        ),
        "An update must have a newer version" => tr(
            "An update must be newer than the installed version.",
            "Обновление должно быть новее установленной версии.",
        ),
        "No rollback version available" => tr(
            "No previous version is available.",
            "Предыдущая версия недоступна.",
        ),
        "wrong_profile"
        | "catalog_mismatch"
        | "Module details no longer match the reviewed catalog entry" => tr(
            "Package details changed. Review the catalog again.",
            "Сведения о пакете изменились. Проверьте каталог ещё раз.",
        ),
        e if e.contains("checksum") || e.contains("signature") => tr(
            "The module failed verification.",
            "Модуль не прошёл проверку подлинности.",
        ),
        "cancelled" => tr("Module operation cancelled.", "Операция модуля отменена."),
        _ => {
            return format!(
                "{} · {}",
                tr("Module Error", "Ошибка модуля"),
                error.chars().take(400).collect::<String>()
            );
        }
    };
    message.into()
}
