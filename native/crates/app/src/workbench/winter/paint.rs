//! The art is made of tiny atlas-cached silhouettes, round quads and springs. It doesn't
//! create interactive elements, install fonts, load files or change the editor's layout.
use gpui::{App, Bounds, Pixels, Window, fill, point, px, rgb, size};

use super::{Breeze, Geometry, Layer, Rect, Sky};

fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

struct Brush<'a> {
    window: &'a mut Window,
    cx: &'a App,
}

impl Brush<'_> {
    fn rect(&mut self, [x, y, w, h]: Rect, radius: f32, color: u32, alpha: f32) {
        self.window.paint_quad(fill(bounds(x, y, w, h), rgb(color).opacity(alpha)).corner_radii(px(radius)));
    }

    fn circle(&mut self, x: f32, y: f32, r: f32, color: u32, alpha: f32) {
        self.rect([x - r, y - r, r * 2., r * 2.], r, color, alpha);
    }

    fn shape(&mut self, shape: Shape, [x, y, w, h]: Rect, color: u32, alpha: f32) {
        let (key, svg) = shape.data();
        let _ = self.window.paint_svg(bounds(x, y, w, h), key.into(), Some(svg.as_bytes()), Default::default(), rgb(color).opacity(alpha).into(), self.cx);
    }
}

enum Shape {
    Star,
    Flake,
    Spruce,
    Cap,
    Bow,
    Strand,
}

impl Shape {
    fn data(&self) -> (&'static str, &'static str) {
        match self {
            Self::Star => ("winter/star", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 0l3.7 7.4 8.3 1.2-6 5.9 1.5 8.4L12 19l-7.5 3.9L6 14.5 0 8.6l8.3-1.2z"/></svg>"#),
            Self::Flake => ("winter/flake", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="black" stroke-width="1.55" stroke-linecap="round" d="M8 1v14M2 4.5l12 7M2 11.5l12-7M6 3l2 2 2-2M6 13l2-2 2 2M2 7l2-1 .2-2M14 9l-2 1-.2 2M14 7l-2-1-.2-2M2 9l2 1 .2 2"/></svg>"#),
            Self::Spruce => ("winter/spruce", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 26 40"><path d="M13 0L6 14l3-1L3 25l4-1-7 16h26l-7-16 4 1-6-12 3 1z"/></svg>"#),
            Self::Cap => ("winter/cap", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 18"><path d="M0 13Q12-8 29 5l7 10-10-4v7Q13 12 0 13"/></svg>"#),
            Self::Bow => ("winter/bow", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 9"><path d="M10 8C-1 7 0-5 10 8C20-5 21 7 10 8Z" fill="none" stroke="black" stroke-width="1.7"/></svg>"#),
            Self::Strand => ("winter/strand", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 26" preserveAspectRatio="none"><path d="M0 0Q80 49 160 0" stroke="black" stroke-width="1.6" fill="none"/></svg>"#),
        }
    }
}

fn inside([x, y, w, h]: Rect, a: f32, b: f32) -> bool {
    a >= x && a <= x + w && b >= y && b <= y + h
}

// Reduce contrast over dense text, line numbers and controls. This uses the existing five
// rectangles; it never enumerates spans, document lines, matches or Explorer nodes.
impl Geometry {
    fn opacity(self, x: f32, y: f32) -> f32 {
        if y < self.title || y > self.height - self.status { return 0.28; }
        if let Some([a, b, w, _]) = self.editor.filter(|r| inside(*r, x, y)) {
            if y < b + 73. || x < a + 68. { return 0.22; }
            return 0.19 + ((x - a - w * 0.54) / 135.).clamp(0., 1.) * 0.78;
        }
        if let Some([a, b, w, _]) = self.panel.filter(|r| inside(*r, x, y)) {
            if y < b + 42. { return 0.23; }
            return 0.22 + ((x - a - w * 0.57) / 125.).clamp(0., 1.) * 0.42;
        }
        if self.rail.is_some_and(|r| inside(r, x, y)) { return 0.5; }
        0.29
    }
}

impl Sky {
    pub fn paint(&self, window: &mut Window, cx: &App) {
        let mut brush = Brush { window, cx };
        for bank in &self.banks {
            for (i, &depth) in bank.heights.iter().enumerate() {
                if depth < 0.35 { continue; }
                let x = bank.x + i as f32 * bank.step;
                let width = bank.step * 1.64;
                let alpha = (depth * 0.61).min(0.9);
                brush.rect([x - width / 2., bank.y - depth, width, depth + 0.7], 1.7, 0xb9dbdf, alpha);
                if depth > 2. {
                    brush.rect([x - width / 2., bank.y - depth, width, 1.35], 0.7, 0xe9ffff, alpha * 0.89);
                }
            }
        }
        for f in &self.flakes {
            let a = f.alpha * self.geometry.opacity(f.x, f.y);
            if f.crystal {
                let r = f.r.round();
                brush.shape(Shape::Flake, [f.x - r, f.y - r, r * 2., r * 2.], 0xdff6fc, a);
            } else {
                brush.circle(f.x, f.y, f.r, 0xecfcff, a);
            }
        }
        for d in &self.dust {
            brush.circle(d.x, d.y, 1.1, 0xecfcff, 1. - d.age / 0.83);
        }
    }
}

#[derive(Default, Copy, Clone)]
struct Spring {
    offset: f32,
    speed: f32,
}

impl Spring {
    fn advance(&mut self, dt: f32, breeze: Breeze, x: f32, y: f32, lamp: bool) -> bool {
        let [dx, dy] = breeze.point.map_or([500., 500.], |[a, b]| [a - x, b - y]);
        let proximity = (1. - dx.hypot(dy) / if lamp { 67. } else { 98. }).max(0.);
        let target = (dx / 32.).clamp(-1., 1.) * proximity * if lamp { 2.6 } else { 7.5 };
        let (stiffness, drag) = if lamp { (139., 7.2) } else { (88., 5.4) };
        self.speed += dt * ((target - self.offset) * stiffness - drag * self.speed - breeze.velocity[0] * proximity * 0.69);
        self.offset = (self.offset + self.speed * dt).clamp(-10., 10.);
        if (self.offset - target).abs() + self.speed.abs() < 0.04 {
            self.offset = target;
            self.speed = 0.;
            return false;
        }
        true
    }
}

// One small arch to the left of the command center and two larger ones on the right,
// each shortened or omitted before it reaches a project control or window button.
#[derive(Clone, Copy)]
struct Arch {
    x: f32,
    width: f32,
    scale: f32,
}

impl Arch {
    fn at(self, t: f32) -> [f32; 2] {
        [self.x + t * self.width, self.scale * (98. * t * (1. - t) - 3.)]
    }
}

fn arches(g: Geometry) -> impl Iterator<Item = (usize, Arch)> {
    let edge = if cfg!(target_os = "macos") { 174. } else { 315. };
    let start = g.width / 2. + 193.;
    let right = ((g.width - edge - start) / 2.).clamp(0., 173.);
    let left = (g.width / 2. - 200. - 402.).clamp(0., 128.);
    [Arch { x: g.width / 2. - 195. - left, width: left, scale: (left / 160.).min(0.77) },
     Arch { x: g.width - edge - right * 2., width: right, scale: (right / 160.).min(0.93) },
     Arch { x: g.width - edge - right, width: right, scale: (right / 160.).min(0.93) }]
        .into_iter().enumerate().filter(move |(_, a)| g.title > 0. && a.width >= 64.)
}

#[derive(Default)]
pub(super) struct Decor {
    lamps: [[Spring; 8]; 3],
    pendants: [[Spring; 3]; 3],
    pointer: Option<[f32; 2]>,
    bounce: f32,
    sway: f32,
}

impl Decor {
    pub fn advance(&mut self, dt: f32, breeze: Breeze, g: Geometry) -> bool {
        let mut moving = false;
        self.pointer = breeze.point;
        for (n, arch) in arches(g) {
            for (i, spring) in self.lamps[n].iter_mut().enumerate() {
                let [x, y] = arch.at((i as f32 + 1.) / 9.);
                moving |= spring.advance(dt, breeze, x, y + 9., true);
            }
            for (i, spring) in self.pendants[n].iter_mut().enumerate() {
                let [x, y] = arch.at([0.19, 0.5, 0.84][i]);
                moving |= spring.advance(dt, breeze, x, y + 25., false);
            }
        }
        let mut near: f32 = 0.;
        let mut tilt = 0.;
        if let Some([x, y]) = self.pointer {
            for [a, b, w, h] in [g.side, g.panel].into_iter().flatten() {
                let dx = x - a - w + 62.;
                let dy = y - b - h + if g.side == Some([a, b, w, h]) { 91. } else { 22. };
                let power = (1. - dx.hypot(dy) / 176.).max(0.);
                if power > near {
                    near = power;
                    tilt = (dx / 36.).clamp(-1., 1.) * power;
                }
            }
        }
        let k = 1. - (-dt * 13.).exp();
        self.bounce += (near - self.bounce) * k;
        self.sway += (tilt - self.sway) * k;
        moving || (near - self.bounce).abs() + (tilt - self.sway).abs() > 0.005
    }

    pub fn paint(&self, view: &Layer, window: &mut Window, cx: &App) {
        let mut brush = Brush { window, cx };
        let g = view.geometry;
        for (n, arch) in arches(g) {
            brush.garland(arch, n, self);
        }
        if let Some([x, y, w, h]) = g.panel && view.terminal && w > 330. && h > 108. {
            // A small, translucent edge motif, leaving the full cell grid clickable.
            let right = x + w - 12.;
            let bottom = y + h - 4.;
            for (i, height) in [16., 28., 19., 32., 24., 13.].into_iter().enumerate() {
                brush.tree(right - 9. - i as f32 * 15., bottom, height, self.sway, 0.32);
            }
            brush.gift(right - 39., bottom - self.bounce * 4., 13., 0xd25f4d, 0.67);
            brush.gift(right - 25., bottom - self.bounce * 3., 9., 0x39ac94, 0.71);
        }
        // The Explorer's first child is the already-laid-out virtual list (not its rows).
        // Place Vesper in real unused space only. Never cover the last file or pane header.
        if let Some([x, y, width, height]) = g.side
            && let Some(scroll) = view.explorer.as_ref()
            && let Some(rows) = scroll.bounds_for_item(0)
        {
            let area = scroll.bounds();
            let bottom = f32::from(area.bottom()) - 6.;
            let free = bottom - f32::from(rows.bottom());
            let center = x + width / 2.;
            if width > 144. && free >= 35. && bottom <= y + height && bottom > y + 70. {
                let s = ((free - 3.) / 49.).clamp(0.62, 1.);
                let offset = self.sway;
                for i in 0..7 {
                    brush.tree(center + (i as f32 - 3.) * 18. * s, bottom, (15. + (i % 3) as f32 * 5.) * s, offset, 0.53);
                }
                let tx = center - 32. * s;
                brush.tree(tx, bottom, 36. * s, offset, 1.);
                brush.shape(Shape::Star, [tx - 5. * s + offset * 3., bottom - 44. * s, 10. * s, 10. * s], 0xffdb7a, 1.);
                for (i, (dx, dy)) in [(-5., -15.), (4., -24.), (-1., -28.), (7., -9.), (1., -12.)].into_iter().enumerate() {
                    brush.circle(tx + (dx + offset * 3.) * s, bottom + dy * s, 1.6 * s, LIGHTS[i], 1.);
                }
                brush.gift(center, bottom - self.bounce * 4., 13. * s, 0xd45b52, 1.);
                brush.pilot(center + 31. * s, bottom - 3. * self.bounce, s, self.pointer);
            }
        }
    }
}

const LIGHTS: [u32; 6] = [0xffc868, 0xff7762, 0x8ceec4, 0xffcb72, 0x8bc8ff, 0xf79481];

impl Brush<'_> {
    fn garland(&mut self, arch: Arch, n: usize, decor: &Decor) {
        let s = arch.scale;
        self.shape(Shape::Strand, [arch.x, -3. * s, arch.width, 26. * s], 0x569679, 0.92);
        for (i, lamp) in decor.lamps[n].iter().enumerate() {
            let [x, y] = arch.at((i as f32 + 1.) / 9.);
            let r = 3.4 * s;
            let color = LIGHTS[(i + 2 * n) % LIGHTS.len()];
            let dx = lamp.offset * s;
            self.rect([x - s + dx * 0.5, y, 2. * s, 6. * s], s, 0xabc4a4, 1.);
            self.circle(x + dx, y + 9. * s, 8. * s, color, 0.091);
            self.rect([x + dx - r, y + 4. * s, r * 2., 9.4 * s], r, color, 0.98);
            self.circle(x + dx - s, y + 6.8 * s, s, 0xfff6d2, 0.86);
        }
        for (i, spring) in decor.pendants[n].iter().enumerate() {
            if n == 0 && i != 1 { continue; }
            let [x, y] = arch.at([0.19, 0.5, 0.84][i]);
            let length = [24., 37., 20.][i] * s;
            let dx = spring.offset * s;
            let end = y + length - dx.powi(2) / (2. * length);
            let line = (end - y) / 6.;
            for j in 0..6 {
                self.rect([x - 0.5 + dx * (j as f32 + 0.5) / 6., y + line * j as f32, 1., line + 0.5], 0., 0xe3c988, 0.76);
            }
            let x = x + dx;
            if i == 1 {
                self.circle(x, end, 16. * s, 0xffdd85, 0.12);
                self.shape(Shape::Star, [x - 10. * s, end - 10. * s, 20. * s, 20. * s], 0xffd675, 1.);
            } else {
                let color = if i == 0 { 0xdc6051 } else if n == 1 { 0xefae4d } else { 0x229c89 };
                self.rect([x - 2.6 * s, end - 11. * s, 5.2 * s, 4. * s], s, 0xffd893, 1.);
                self.circle(x, end, 8.4 * s, color, 1.);
                self.shape(Shape::Flake, [x - 6. * s, end - 6. * s, 12. * s, 12. * s], 0xffecc4, 1.);
            }
        }
    }

    fn tree(&mut self, x: f32, y: f32, height: f32, sway: f32, alpha: f32) {
        let width = (height * 0.65).round();
        self.shape(Shape::Spruce, [x + 3. * sway - width / 2., y - height, width, height], 0x4d9479, alpha);
        self.shape(Shape::Spruce, [x + 3. * sway - width * 0.15, y - height, width * 0.3, height * 0.38], 0xc3ebd5, alpha * 0.77);
    }

    fn gift(&mut self, x: f32, y: f32, w: f32, color: u32, alpha: f32) {
        self.rect([x - w / 2., y - w * 0.83, w, w * 0.83], 1., color, alpha);
        self.rect([x - w * 0.58, y - w, w * 1.16, w * 0.28], 1., color, alpha);
        self.rect([x - w * 0.1, y - w, w * 0.2, w], 0., 0xffdb72, alpha);
        self.shape(Shape::Bow, [x - w * 0.52, y - w * 1.41, w * 1.04, w * 0.48], 0xffd479, alpha);
    }

    fn pilot(&mut self, x: f32, bottom: f32, s: f32, pointer: Option<[f32; 2]>) {
        let y = bottom - s * 22.;
        let [dx, dy] = pointer.map_or([0., 0.], |[a, b]| {
            let near = (1. - (a - x).hypot(b - y) / 200.).max(0.);
            [((a - x) / 34.).clamp(-1., 1.) * near * 2., ((b - y) / 28.).clamp(-1., 1.) * near * 1.55]
        });
        let white = 0xeaf0e8;
        for offset in [-5., 5.] {
            self.rect([x + (offset - 3.) * s, y + 14. * s, 6. * s, 8. * s], 3. * s, 0xb7dacc, 1.);
            self.circle(x + offset * 2.45 * s, y + 11. * s, 3.6 * s, 0x84edc5, 1.);
        }
        self.rect([x - 10. * s, y + 5. * s, 20. * s, 13. * s], 5. * s, white, 1.);
        self.rect([x - 4. * s, y + 11. * s, 8. * s, 5. * s], 2. * s, 0x319c7e, 1.);
        self.rect([x - 16. * s, y - 14. * s, 32. * s, 24. * s], 11. * s, white, 1.);
        self.rect([x - 13. * s, y - 10. * s, 26. * s, 17. * s], 8.5 * s, 0x122c32, 1.);
        for offset in [-6., 3.] {
            self.rect([x + (dx + offset) * s, y + (dy - 4.3) * s, 3. * s, 5.7 * s], 1.5 * s, 0x90f4d2, 1.);
        }
        self.shape(Shape::Cap, [x - 14. * s, y - 25. * s, 36. * s, 18. * s], 0xe65d54, 1.);
        self.rect([x - 14. * s, y - 14. * s, 26. * s, 4.4 * s], 2.2 * s, 0xfff4e1, 1.);
        self.circle(x + 21. * s, y - 10. * s, s * 3.5, 0xfff4e1, 1.);
    }
}
