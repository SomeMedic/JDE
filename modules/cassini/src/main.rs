//! Cassini. The only file handles belong to the JDE broker. Renderers run
//! inside this signed module, without write, process or network grants.
#![forbid(unsafe_code)]
mod legacy;
mod office;
mod pdf;
mod shelf;

use base64::{Engine, engine::general_purpose::STANDARD};
use jde_module_sdk::{Context, Permission, Value, json, serve};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc::RecvTimeoutError,
    time::Duration,
};

const MAX_INPUT: usize = 64 * 1024 * 1024;
const MAX_OUTPUT: usize = 48 * 1024 * 1024;
const PART: usize = 320 * 1024;
const INVALID: &str = "invalid_request";
type Result<T> = std::result::Result<T, String>;

fn template() -> String {
    let css = [
        include_str!("../../strata/ui/fonts.css"),
        include_str!("../ui/style.css"),
    ]
    .join("\n");
    let js = [
        include_str!("../ui/reader.js"),
        include_str!("../ui/office.js"),
        include_str!("../ui/app.js"),
    ]
    .join("\n;\n");
    include_str!("../ui/index.html")
        .replace("/*CSS*/", &css)
        .replace(
            "<!--FOLIO-->",
            include_str!("../../../port/preview/icons/pebble/cassini.svg"),
        )
        .replace("/*JS*/", &js)
}

fn read(ctx: &mut Context<'_>, path: &str) -> Result<Vec<u8>> {
    let mut data = vec![];
    let mut retries = 0;
    loop {
        let response = ctx.project_io("read", json!({"path":path,"offset":data.len()}));
        let chunk = match response {
            Err(e) if e == "rate_limited" && retries < 15 => {
                retries += 1;
                std::thread::sleep(Duration::from_millis(85));
                continue;
            }
            other => other?,
        };
        retries = 0;
        let size = chunk["size"].as_u64().ok_or(INVALID)? as usize;
        if size > MAX_INPUT {
            return Err("document_too_large".into());
        }
        if data.is_empty() {
            data.reserve_exact(size);
        }
        let bytes = STANDARD
            .decode(chunk["data"].as_str().ok_or(INVALID)?)
            .map_err(|_| INVALID)?;
        if data.len() + bytes.len() > size {
            return Err("conflict".into());
        }
        let empty = bytes.is_empty();
        data.extend(bytes);
        if chunk["eof"] == true && data.len() == size {
            return Ok(data);
        }
        if empty || data.len() == size {
            return Err("conflict".into());
        }
    }
}

struct Book {
    path: String,
    fingerprint: u64,
    pdf: Option<pdf::Document>,
}
impl Book {
    fn load(path: &str, bytes: Vec<u8>) -> Result<(Self, Value)> {
        let format = shelf::format(path)?;
        if bytes.is_empty() {
            return Err("invalid_document".into());
        }
        let mut hash = DefaultHasher::new();
        bytes.hash(&mut hash);
        let mut book = Self {
            path: path.into(),
            fingerprint: hash.finish(),
            pdf: None,
        };
        let mut info = match format.as_str() {
            "pdf" => {
                let doc = pdf::Document::open(bytes)?;
                let info = doc.info();
                book.pdf = Some(doc);
                info
            }
            "doc" => legacy::parse(&bytes)?,
            _ => office::parse(&bytes, &format)?,
        };
        info["path"] = json!(path);
        info["format"] = json!(format);
        Ok((book, info))
    }
}

#[derive(Default)]
struct Session {
    shelf: Option<shelf::Shelf>,
    book: Option<Book>,
    pending: Option<Transfer>,
}
fn field<'a>(args: &'a Value, k: &str) -> Result<&'a str> {
    args[k].as_str().ok_or_else(|| INVALID.into())
}
fn number(args: &Value, k: &str) -> Result<usize> {
    args[k]
        .as_u64()
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| INVALID.into())
}
impl Session {
    fn run(&mut self, ctx: &mut Context<'_>, input: &Value) -> Result<Value> {
        let args = &input["args"];
        let op = field(input, "operation")?;
        let shelf = self.shelf.as_mut().ok_or("unavailable")?;
        let path = field(args, "path")?;
        match op {
            "list" => {
                let mut rows = ctx.project_io("list", json!({"path":path}))?;
                rows.as_array_mut().ok_or(INVALID)?.retain(|r| {
                    r["dir"] == true || r["name"].as_str().is_some_and(|s| shelf::format(s).is_ok())
                });
                Ok(rows)
            }
            "forget" => shelf.update(ctx, input["revision"].as_u64(), path, 0, None),
            "open" => {
                shelf::format(path)?;
                self.book = None;
                let (book, mut info) = Book::load(path, read(ctx, path)?)?;
                let (position, changed) = shelf.restore(path, book.fingerprint);
                info["position"] = position;
                info["changed"] = json!(changed);
                // Preserve all 64 bits across the JavaScript boundary.
                info["fingerprint"] = json!(format!("{:016x}", book.fingerprint));
                self.book = Some(book);
                Ok(info)
            }
            "close" => {
                self.book = None;
                Ok(Value::Null)
            }
            _ => {
                let book = self
                    .book
                    .as_ref()
                    .filter(|b| b.path == path)
                    .ok_or("stale_document")?;
                if op == "save" {
                    return shelf.update(
                        ctx,
                        input["revision"].as_u64(),
                        path,
                        book.fingerprint,
                        Some(args["position"].clone()),
                    );
                }
                let pdf = book.pdf.as_ref().ok_or(INVALID)?;
                let page = number(args, "page")?;
                match op {
                    "render" => {
                        let width = number(args, "width")?;
                        if !(120..=2400).contains(&width) {
                            return Err(INVALID.into());
                        }
                        pdf.render(page, width as u32)
                    }
                    "text" => pdf.text(page).map(Value::String),
                    _ => Err(INVALID.into()),
                }
            }
        }
    }
}

// Pull one bounded UTF-8 segment per request. This preserves host backpressure
// even when the webview is backgrounded while opening a large illustrated file.
struct Transfer {
    id: String,
    text: String,
    offset: usize,
}
impl Transfer {
    fn next(&mut self) -> Value {
        let start = self.offset;
        self.offset = self
            .text
            .floor_char_boundary((start + PART).min(self.text.len()));
        json!({"kind":"part","id":self.id,"chunk":&self.text[start..self.offset],"last":self.offset==self.text.len()})
    }
}

fn run(ctx: &mut Context<'_>, locale: &str, initial: Option<&str>) -> Result<Value> {
    let events = ctx.open_view(template())?;
    let mut session = Session::default();
    while !ctx.cancelled() {
        let input = match events.recv_timeout(Duration::from_millis(200)) {
            Ok(value) => value,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if input["action"] == "ready" {
            session = Session::default();
            match shelf::Shelf::load(ctx) {
                Ok(shelf) => {
                    ctx.post_message(shelf.state(locale, initial))?;
                    session.shelf = Some(shelf);
                }
                Err(e) => ctx.post_message(json!({"kind":"state","locale":locale,"error":e}))?,
            }
            continue;
        }
        let Ok(id) = field(&input, "id") else {
            continue;
        };
        if input["action"] != "cassini"
            || id.is_empty()
            || id.len() > 48
            || !id.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            continue;
        }
        if input["operation"] == "part" {
            if let Some(transfer) = session.pending.as_mut().filter(|t| t.id == id) {
                ctx.post_message(transfer.next())?;
                if transfer.offset == transfer.text.len() {
                    session.pending = None;
                }
            } else {
                ctx.post_message(json!({"kind":"response","id":id,"error":"stale_document"}))?;
            }
            continue;
        }
        session.pending = None;
        let result =
            catch_unwind(AssertUnwindSafe(|| session.run(ctx, &input))).unwrap_or_else(|_| {
                session.book = None;
                Err("invalid_document".into())
            });
        let reply = match result {
            Ok(value) => {
                let text = serde_json::to_string(&value).map_err(|_| "invalid_data")?;
                if text.len() > MAX_OUTPUT {
                    json!({"kind":"response","id":id,"error":"limit_exceeded"})
                } else if text.len() > PART {
                    let mut transfer = Transfer {
                        id: id.into(),
                        text,
                        offset: 0,
                    };
                    let reply = transfer.next();
                    session.pending = Some(transfer);
                    reply
                } else {
                    json!({"kind":"response","id":id,"result":value})
                }
            }
            Err(e) => json!({"kind":"response","id":id,"error":e}),
        };
        ctx.post_message(reply)?;
    }
    Ok(Value::Null)
}

fn main() -> std::io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--render") => {
            print!("{}", template());
            return Ok(());
        }
        Some("--licenses") => {
            print!("{}", include_str!("../THIRD-PARTY-NOTICES.txt"));
            return Ok(());
        }
        _ => {}
    }
    serve(|ctx, task| {
        if task.command != "open" {
            return Err("unknown_command".into());
        }
        if !ctx.allows(Permission::ReadDocuments) || !ctx.allows(Permission::Interactive) {
            return Err("permission_denied".into());
        }
        run(
            ctx,
            if task.is_russian() { "ru" } else { "en" },
            task.args["input"]["path"].as_str(),
        )
    })
}

#[cfg(test)]
mod tests;
