//! Page-at-a-time PDF rasterization and a matching selectable text layer.
//! Only the module sees the original bytes. No URL, script, annotation action,
//! attachment or external stream resolver is passed to the host or the reader.
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageEncoder, RgbaImage, codecs::png::PngEncoder, imageops};
use pdf_oxide::{
    PdfDocument,
    geometry::Rect,
    outline::{Destination, OutlineItem},
    page_read_options::{PageReadOptions, RunningArtifacts},
    rendering::{RenderOptions, render_page_fit},
};
use serde_json::{Value, json};

const INVALID: &str = "invalid_document";
const LIMIT: &str = "limit_exceeded";
const MAX_PAGES: usize = 20_000;
const MAX_SPANS: usize = 16_384;
const MAX_TEXT: usize = 512 * 1024;
const MAX_OUTLINE: usize = 512;
const MAX_RASTER: u64 = 8_000_000;

pub struct Document {
    file: PdfDocument,
    pages: usize,
}

impl Document {
    pub fn open(bytes: Vec<u8>) -> Result<Self, String> {
        if !bytes.starts_with(b"%PDF-") {
            return Err(INVALID.into());
        }
        // The default running-header classifier reads other pages on the first
        // extraction. Reading a page must not start a whole-document scan.
        let file = PdfDocument::from_bytes(bytes)
            .map_err(|_| INVALID)?
            .with_page_read_options(
                PageReadOptions::default().with_running_artifacts(RunningArtifacts::Off),
            );
        if file.is_encrypted() {
            return Err("encrypted".into());
        }
        let pages = file.page_count().map_err(|_| INVALID)?;
        if pages == 0 {
            return Err(INVALID.into());
        }
        if pages > MAX_PAGES {
            return Err(LIMIT.into());
        }
        let document = Self { file, pages };
        document.frame(0)?;
        Ok(document)
    }

    pub fn info(&self) -> Value {
        let mut outline = Vec::new();
        if let Ok(Some(roots)) = self.file.get_outline() {
            let mut remaining = MAX_OUTLINE;
            self.collect_outline(&roots, 0, &mut remaining, &mut outline);
        }
        json!({"pages": self.pages, "outline": outline, "warnings": []})
    }

    fn collect_outline(
        &self,
        items: &[OutlineItem],
        level: usize,
        remaining: &mut usize,
        out: &mut Vec<Value>,
    ) {
        for item in items {
            if *remaining == 0 {
                break;
            }
            *remaining -= 1;
            let index = match &item.dest {
                Some(Destination::PageIndex(index)) => Some(*index),
                Some(Destination::Named(name)) => {
                    self.file.resolve_named_destination(name).ok().flatten()
                }
                None => None,
            };
            if let Some(index) = index.filter(|&i| i < self.pages) {
                let title: String = item
                    .title
                    .chars()
                    .take(160)
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                if !title.trim().is_empty() {
                    out.push(
                        json!({"title": title.trim(), "page": index + 1, "level": level.min(3)}),
                    );
                }
            }
            if level < 32 {
                self.collect_outline(&item.children, level + 1, remaining, out);
            }
        }
    }

    fn index(&self, page: usize) -> Result<usize, String> {
        if !(1..=self.pages).contains(&page) {
            return Err("invalid_request".into());
        }
        Ok(page - 1)
    }

    fn frame(&self, index: usize) -> Result<Frame, String> {
        let page = self.file.get_page_info(index).map_err(|_| INVALID)?;
        Frame::new(page.media_box, page.crop_box, page.rotation)
    }

    pub fn text(&self, page: usize) -> Result<String, String> {
        let index = self.index(page)?;
        let frame = self.frame(index)?;
        let mut text = String::new();
        self.read_spans(index, &frame, |s, _| text.push_str(s))?;
        Ok(text)
    }

    // Search offsets and DOM selection must agree even when adjacent runs use
    // different fonts. A font change alone does not imply a word boundary.
    fn read_spans(
        &self,
        index: usize,
        frame: &Frame,
        mut emit: impl FnMut(&str, Rect),
    ) -> Result<(), String> {
        let spans = self
            .file
            .extract_visible_spans(index)
            .map_err(|_| INVALID)?;
        if spans.len() > MAX_SPANS {
            return Err(LIMIT.into());
        }
        let mut bytes = 0;
        let mut previous: Option<Rect> = None;
        let mut trailing_space = false;
        for span in spans {
            let Some(bounds) = frame.visible(span.page_bbox(), span.page_rotation_applied) else {
                continue;
            };
            let mut text = span.text;
            text.retain(|c| !c.is_control() || c.is_whitespace());
            if text.is_empty() {
                continue;
            }
            if let Some(last) = previous
                && !trailing_space
                && !text.starts_with(char::is_whitespace)
            {
                let overlap = last.bottom().min(bounds.bottom()) - last.y.max(bounds.y);
                if overlap < last.height.min(bounds.height) * 0.3 {
                    text.insert(0, '\n');
                } else if bounds.x - last.right() > bounds.height.min(last.height) * 0.13 {
                    text.insert(0, ' ');
                }
            }
            bytes += text.len();
            if bytes > MAX_TEXT {
                return Err(LIMIT.into());
            }
            trailing_space = text.ends_with(char::is_whitespace);
            previous = Some(bounds);
            emit(&text, bounds);
        }
        Ok(())
    }

    pub fn render(&self, page: usize, width: u32) -> Result<Value, String> {
        let index = self.index(page)?;
        if !(120..=2400).contains(&width) {
            return Err("invalid_request".into());
        }
        let frame = self.frame(index)?;
        let thumbnail = width <= 150;
        let mut options = if thumbnail {
            RenderOptions::default().as_raw()
        } else {
            RenderOptions::default().as_jpeg(92)
        };
        options.max_output_pixels = if thumbnail { 48_000 } else { MAX_RASTER };
        let height = if thumbnail { 320 } else { 3840 };
        let raster =
            render_page_fit(&self.file, index, width, height, &options).map_err(|_| INVALID)?;
        if raster.width == 0 || raster.height == 0 || raster.data.len() > 12 * 1024 * 1024 {
            return Err(LIMIT.into());
        }
        if thumbnail {
            let rgba =
                RgbaImage::from_raw(raster.width, raster.height, raster.data).ok_or(INVALID)?;
            return preview(rgba);
        }
        let mut spans = Vec::new();
        let viewport = frame.viewport;
        let result = self.read_spans(index, &frame, |text, bounds| {
            spans.push(json!({
                "text": text,
                "x": (bounds.x - viewport.x) / viewport.width,
                "y": (viewport.bottom() - bounds.bottom()) / viewport.height,
                "w": bounds.width / viewport.width, "h": bounds.height / viewport.height,
            }));
        });
        // An unreadable character map must not hide a viewable page. Never
        // expose a partial text layer as if it represented the full page.
        if result.is_err() {
            spans.clear();
        }
        Ok(json!({
            "src": format!("data:image/jpeg;base64,{}", STANDARD.encode(raster.data)),
            "width": raster.width, "height": raster.height, "spans": spans,
            "textUnavailable": result.is_err()
        }))
    }
}

// Sidebar snapshots contain several thumbnails. Downsample high-entropy scans
// instead of sending an unbounded image or rendering a PDF page a second time.
fn preview(mut image: RgbaImage) -> Result<Value, String> {
    loop {
        let (width, height) = image.dimensions();
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&image, width, height, image::ExtendedColorType::Rgba8)
            .map_err(|_| INVALID)?;
        if png.len() <= 12 * 1024 {
            return Ok(json!({
                "src": format!("data:image/png;base64,{}", STANDARD.encode(png)),
                "width": width, "height": height, "spans": []
            }));
        }
        image = imageops::resize(
            &image,
            (width * 3 / 4).max(1),
            (height * 3 / 4).max(1),
            imageops::FilterType::Triangle,
        );
    }
}

struct Frame {
    media: Rect,
    viewport: Rect,
    rotation: i32,
}

impl Frame {
    fn new(media: Rect, crop: Option<Rect>, rotation: i32) -> Result<Self, String> {
        let valid = |r: Rect| {
            [r.x, r.y, r.width, r.height]
                .iter()
                .all(|v| v.abs() <= 1_000_000.0)
                && r.width >= 1.0
                && r.height >= 1.0
        };
        if !valid(media) || crop.is_some_and(|r| !valid(r)) {
            return Err(LIMIT.into());
        }
        let visible = crop.and_then(|r| r.intersection(&media)).unwrap_or(media);
        if !valid(visible)
            || visible.width.max(visible.height) > visible.width.min(visible.height) * 256.0
        {
            return Err(LIMIT.into());
        }
        let rotation = rotation.rem_euclid(360);
        let viewport = rotate(visible, media, rotation);
        Ok(Self {
            media,
            viewport,
            rotation,
        })
    }

    fn visible(&self, bounds: Rect, applied: i32) -> Option<Rect> {
        // Extracted runs can already be in the displayed frame on sideways
        // pages. Only rotate runs still expressed in default PDF user space.
        let rect = if applied == 0 {
            rotate(bounds, self.media, self.rotation)
        } else {
            bounds
        };
        if ![rect.x, rect.y, rect.width, rect.height]
            .iter()
            .all(|n| n.is_finite())
        {
            return None;
        }
        self.viewport
            .intersection(&rect)
            .filter(|r| r.width > 0. && r.height > 0.)
    }
}

fn rotate(rect: Rect, media: Rect, rotation: i32) -> Rect {
    let x = rect.x - media.x;
    let y = rect.y - media.y;
    let (w, h) = (rect.width, rect.height);
    let (x, y, w, h) = match rotation {
        90 => (y, media.width - x - w, h, w),
        180 => (media.width - x - w, media.height - y - h, w, h),
        270 => (media.height - y - h, x, h, w),
        _ => (x, y, w, h),
    };
    Rect::new(media.x + x, media.y + y, w, h)
}

#[cfg(test)]
mod tests;
