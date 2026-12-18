//! A read-only project command and a second command that works without a project.
#![forbid(unsafe_code)]

use jde_module_sdk::{json, serve};

fn main() -> std::io::Result<()> {
    serve(|ctx, task| {
        let ru = task.is_russian();
        let counts = match task.command.as_str() {
            "summary" => {
                let path: String = task.setting("document")?;
                ctx.progress(
                    10,
                    if ru {
                        "Читаю документ"
                    } else {
                        "Reading document"
                    },
                )?;
                let file = ctx.read(path)?;
                ctx.check_cancelled()?;
                let counts = json!({
                    "lines": file.text.lines().count(),
                    "words": file.text.split_whitespace().count(),
                });
                ctx.store("counts", counts.clone())?;
                ctx.progress(100, if ru { "Готово" } else { "Done" })?;
                counts
            }
            "last" => ctx.load("counts")?,
            _ => return Err("unknown_command".into()),
        };
        if counts.is_null() {
            return Ok(json!(if ru {
                "Пока нет результатов"
            } else {
                "No counts yet"
            }));
        }
        let (lines, words) = (&counts["lines"], &counts["words"]);
        Ok(json!(if ru {
            format!("Строк: {lines} · Слов: {words}")
        } else {
            format!("Lines: {lines} · Words: {words}")
        }))
    })
}
