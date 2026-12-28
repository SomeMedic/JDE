//! Suggest likely loopback URLs from known package scripts. Never evaluate shell
//! syntax, start a process, disclose script contents or scan the user's machine.
use jde_module_sdk::{Value, json};

pub(super) fn suggestions(text: &str) -> Vec<Value> {
    if text.len() > 256 * 1024 {
        return vec![];
    }
    let Ok(package) = text.parse::<Value>() else {
        return vec![];
    };
    let mut result = vec![];
    for key in ["dev", "start", "serve", "preview", "storybook"] {
        if let Some(script) = package["scripts"][key].as_str()
            && let Some((name, port)) = server(script)
        {
            let url = format!("http://localhost:{port}/");
            if !result.iter().any(|v: &Value| v["url"] == url) {
                result.push(json!({"name":name,"url":url}));
            }
        }
    }
    result
}

fn server(script: &str) -> Option<(&'static str, u16)> {
    if script.len() > 512 || script.contains(['|', '&', '$', ';', '\n', '\r', '>', '<', '\u{60}']) {
        return None;
    }
    let mut words = script.split_ascii_whitespace().peekable();
    let (name, default) = match words.next()? {
        "vite" if words.peek() == Some(&"preview") => ("Vite Preview", 4173),
        "vite" if words.peek() != Some(&"build") => ("Vite", 5173),
        "next" if matches!(words.next(), Some("dev" | "start")) => ("Next.js", 3000),
        "nuxt" | "nuxi" if words.next() == Some("dev") => ("Nuxt", 3000),
        "react-scripts" if words.next() == Some("start") => ("React", 3000),
        "astro" if matches!(words.next(), Some("dev" | "preview")) => ("Astro", 4321),
        "ng" if words.next() == Some("serve") => ("Angular", 4200),
        "vue-cli-service" if words.next() == Some("serve") => ("Vue", 8080),
        "webpack" if words.next() == Some("serve") => ("Webpack", 8080),
        "storybook" if words.next() == Some("dev") => ("Storybook", 6006),
        _ => return None,
    };
    let mut port = default;
    while let Some(word) = words.next() {
        let value = if matches!(word, "--port" | "-p") {
            words.next()?
        } else if let Some(value) = word.strip_prefix("--port=") {
            value
        } else {
            continue;
        };
        port = value.parse::<u16>().ok().filter(|&n| n != 0)?;
    }
    Some((name, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_suggestions_not_commands() {
        let actual = suggestions(
            r#"{"scripts":{"dev":"vite --port=3001","start":"next start -p 3001","serve":"webpack serve --port 8500","preview":"vite preview","storybook":"storybook dev -p 6090"}}"#,
        );
        assert_eq!(actual.len(), 4);
        assert_eq!(
            actual[0],
            json!({"name":"Vite","url":"http://localhost:3001/"})
        );
        assert_eq!(actual[1]["url"], "http://localhost:8500/");
        assert_eq!(actual[2]["url"], "http://localhost:4173/");
        assert_eq!(actual[3]["url"], "http://localhost:6090/");
    }

    #[test]
    fn ignores_bad_or_ambiguous_commands_and_never_echoes_script_arguments() {
        for s in [
            "vite --port 0",
            "vite --port 99999",
            "next dev -p",
            "vite --port $PORT",
            "vite && next dev",
            "echo vite",
            "vite build",
        ] {
            assert_eq!(server(s), None);
        }
        assert!(suggestions("invalid json").is_empty());
        let got = suggestions(r#"{"scripts":{"dev":"vite --host other.example"}}"#);
        assert_eq!(got[0]["url"], "http://localhost:5173/");
        assert!(!format!("{got:?}").contains("other.example"));
    }
}
