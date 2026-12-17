//! Station's camera and its independent layers. Geometry and timing follow the approved
//! orbits.js and scenes.js. Static artwork is embedded and decoded by GPUI's asset loader.
//! The caller owns the clock, so a hidden station never schedules a frame on its own.
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::{Arc, LazyLock};

use gpui::{AnyElement, Bounds, Div, Image, ImageFormat, ObjectFit, PathBuilder, RenderImage, StyledImage, canvas, div, fill, img, point, prelude::*, px, rgb, size};

const INTRO: f32 = 4.4;
#[cfg(test)]
const HERO: f32 = 7.32;

// Keep the same encoded image handle across frames and windows. Rebuilding an Image
// on every draw would copy the bytes and cause the decoder to run again.
macro_rules! sprite {
    ($name:literal) => {{
        static LAYER: LazyLock<Arc<Image>> =
            LazyLock::new(|| Arc::new(Image::from_bytes(ImageFormat::Webp, include_bytes!(concat!("../../../../../port/preview/sky/", $name, ".webp")).to_vec())));
        LAYER.clone()
    }};
}

fn progress(t: f32, start: f32, end: f32) -> f32 {
    ((t - start) / (end - start)).clamp(0., 1.)
}

fn ramp(t: f32, start: f32, end: f32) -> f32 {
    let v = progress(t, start, end);
    v * v * (3. - 2. * v)
}

fn remaining(t: f32, start: f32, end: f32) -> f32 {
    (1. - progress(t, start, end)).powi(3)
}

// A fixed seed keeps particles on continuous trajectories across view resizes.
struct PointLight {
    u: f32,
    v: f32,
    depth: f32,
    phase: f32,
    direction: (f32, f32),
}

fn lights<const N: usize>(mut seed: u32) -> [PointLight; N] {
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as f32 / 4294967296.
    };
    std::array::from_fn(|_| {
        let u = random();
        PointLight { u, v: random(), depth: random(), phase: random(), direction: (TAU * u).sin_cos() }
    })
}

fn stars(t: f32, scale: f32, settle: f32, burst: f32, depth: f32) -> impl IntoElement {
    static SKY: LazyLock<[PointLight; 235]> = LazyLock::new(|| lights(8732129));
    static FLIGHT: LazyLock<[PointLight; 248]> = LazyLock::new(|| lights(7831));
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            if w <= 0. || h <= 0. {
                return;
            }
            let at = |x: f32, y: f32| point(bounds.left() + px(x), bounds.top() + px(y));
            let mut dot = |x: f32, y: f32, r: f32, ink: u32, opacity: f32| {
                if opacity > 0.035 {
                    let r = r.max(0.43);
                    if x + r <= 0. || x - r >= w || y + r <= 0. || y - r >= h {
                        return;
                    }
                    let quad = Bounds::new(at(x - r, y - r), size(px(r * 2.), px(r * 2.)));
                    window.paint_quad(fill(quad, rgb(ink).opacity(opacity)).corner_radii(px(r)));
                }
            };
            for (i, s) in SKY.iter().enumerate() {
                let x = (w * s.u - (0.7 + (i % 3).pow(2) as f32 * 1.55) * scale * t).rem_euclid(w);
                let y = h * s.v + 1.6 * scale * (TAU * s.phase + 0.22 * t).sin();
                let twinkle = 0.58 + 0.42 * (t * (0.7 + s.depth * 0.82) + s.phase * TAU).sin();
                let fade = progress((x - w / 2.).abs(), 161. * scale, 316. * scale).max(progress((y - h / 2.).abs(), 160. * scale, 280. * scale));
                let alpha = (0.15 + 0.66 * twinkle) * (fade + 0.08).min(1.);
                let radius = (s.phase.powi(3) * 1.35 + 0.32) * scale;
                if s.phase > 0.956 {
                    dot(x, y, radius * 2.6, 0xffc686, 0.15 * alpha);
                }
                dot(x, y, radius, if s.depth > 0.7 { 0xffdeae } else { 0xd6ecff }, alpha);
            }
            // Batch trails by tint instead of tessellating hundreds of individual strokes.
            let mut trails = (burst > 0.015).then(|| [PathBuilder::fill(), PathBuilder::fill(), PathBuilder::fill()]);
            let colors = [0x86f7d9, 0xbfc2ff, 0xffd3b7];
            let travel = 0.071 * t + 0.92 * ramp(t, -0.31, 2.43) + 0.15 * ramp(t, 0.37, 1.62);
            for s in FLIGHT.iter() {
                let p = (s.v + travel * (0.66 + 0.56 * s.depth)).fract();
                let radius = 47. + 938. * p.powf(2.33);
                let alpha =
                    (1. - depth) * (0.35 + 0.64 * s.depth) * ramp(p, 0.07, 0.49) * (1. - ramp(p, 0.82, 1.)) * progress(radius, 62. + 240. * settle, 248. + 240. * settle);
                if alpha < 0.04 {
                    continue;
                }
                let (dy, dx) = s.direction;
                let x = w / 2. + dx * radius * w / 1440.;
                let y = 0.47 * h + dy * radius * 0.742 * h / 900.;
                let tint = if s.phase < 0.37 {
                    0
                } else if s.phase < 0.7 {
                    1
                } else {
                    2
                };
                let r = (0.42 + 1.37 * s.phase) * scale;
                dot(x, y, r, colors[tint], alpha);
                if let Some(trails) = &mut trails {
                    let tail = (1.65 * p).min(1.) * (0.14 + 0.53 * s.phase) * burst;
                    let stroke = r * alpha;
                    let path = &mut trails[tint];
                    path.move_to(at(x - (x - w / 2.) * tail, y - (y - 0.47 * h) * tail));
                    path.line_to(at(x + dy * stroke, y - dx * stroke));
                    path.line_to(at(x - dy * stroke, y + dx * stroke));
                    path.close();
                }
            }
            if let Some(trails) = trails {
                for (path, ink) in trails.into_iter().zip(colors) {
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(ink).opacity(0.44 * burst));
                    }
                }
            }
        },
    )
    .absolute()
    .size_full()
}

fn layer(image: Arc<Image>, center: (f32, f32), extent: (f32, f32), alpha: f32) -> impl IntoElement {
    let (w, h) = extent;
    div()
        .absolute()
        .left(px(center.0 - w / 2.))
        .top(px(center.1 - h / 2.))
        .w(px(w))
        .h(px(h))
        .opacity(alpha.clamp(0., 1.))
        .child(img(image).size_full().object_fit(ObjectFit::Fill))
}

#[derive(Clone, Copy)]
struct Stage {
    width: f32,
    height: f32,
    scale: f32,
}

impl Stage {
    fn center(self, x: f32, y: f32) -> (f32, f32) {
        (self.width / 2. + (x - 720.) * self.scale, self.height / 2. + (y - 450.) * self.scale)
    }

    fn extent(self, w: f32, h: f32) -> (f32, f32) {
        (w * self.scale, h * self.scale)
    }

    fn landscape(self, mut scene: Div, t: f32, blank: bool) -> Div {
        let w = self.width;
        let s = self.scale;
        let bottom = self.height + (311. * remaining(t, 0.02, 1.53) - if blank { 21. } else { 0. }) * s;
        let fade = ramp(t, 0.06, 0.94);
        let rim = |x: f32, y: f32| (w * x / 1440., bottom + (y - 900.) * s);
        let day = ramp(t, 0.19, 1.52);
        scene = scene.child(layer(sprite!("day"), (w / 2., self.height - 250. * s), (w, 500. * s), day)).child(layer(sprite!("orbit"), rim(720., 798.), (w, 172. * s), fade));
        let moon = |angle: f32| (720. + 1390. * angle.cos(), 724. + 806. * (1. + angle.sin()));
        let (x, y) = moon(-FRAC_PI_2 - 0.397 + 0.14 * (0.125 * t).sin());
        scene = scene.child(layer(sprite!("moon"), rim(x, y), self.extent(54., 54.), fade));
        let (x, y) = moon(-FRAC_PI_2 + 0.451 - 0.119 * (0.13 * t).sin());
        let (sin, cos) = (t * 0.69 - 0.61).sin_cos();
        let satellite = || layer(sprite!("moon"), rim(x + 51. * cos, y + 23. * sin - 21. * cos), self.extent(17., 17.), fade);
        if sin < 0. {
            scene = scene.child(satellite());
        }
        scene = scene.child(layer(sprite!("ocean"), rim(x, y), self.extent(86., 86.), fade));
        if sin >= 0. {
            scene = scene.child(satellite());
        }
        let q = -FRAC_PI_2 - 0.19 + 0.175 * (0.13 * t).sin();
        let star = rim(720. + 1570. * q.cos(), 763. + 829. * (1. + q.sin()));
        let d = 42. + 7.8 * (3. * t).sin();
        scene.child(layer(sprite!("mint"), star, self.extent(d, d), fade)).child(layer(sprite!("ridge"), rim(720., 750.), (w, 360. * s), fade)).child(layer(
            sprite!("gold"),
            rim(894., 796.),
            self.extent(24., 24.),
            fade * (0.5 + 0.42 * (t * 4.).sin()),
        ))
    }
}

fn station(stage: Stage, mut scene: Div, t: f32, blank: bool, traveller: Option<Arc<RenderImage>>) -> Div {
    scene = stage.landscape(scene, t, blank);
    // Each comet has its own period and accelerates gently towards the rim.
    let warm = (t - 0.12).rem_euclid(12.) / 3.54;
    let cool = (t - 2.38).rem_euclid(11.) / 2.62;
    for (p, x, y, sprite, k) in
        [(warm, 458. - 391. * warm, -18. + 269. * warm, sprite!("ember"), 0.86), (cool, 1020. + 426. * cool, -17. + 191. * cool, sprite!("comet"), 0.58)]
    {
        if p < 1. {
            let at = (stage.width * x / 1440., stage.height * (y + p * p * 22.) / 900.);
            let k = k * (0.28 + (3.1 * p).sin() * 0.72);
            scene = scene.child(layer(sprite, at, stage.extent(360. * k, 240. * k), progress(p, 0., 0.2) * (1. - progress(p, 0.6875, 1.))));
        }
    }

    let drift = remaining(t, 0.04, 1.4);
    let x = 224. - 433. * drift + 16. * (t * 0.61).sin();
    let y = 384. + 99. * drift + 26. * (t * 0.74).cos();
    let r = if blank { 78. / 74. } else { 1. };
    let flank = |x: f32, y: f32| (stage.width * x / 1440., stage.height * y / 900.);
    let ice = flank(x + 105. + 31. * (t * 0.75).cos(), y - 136. + 17. * (t * 0.76).sin());
    scene = scene.child(layer(sprite!("moon"), ice, stage.extent(39., 39.), 1.)).child(layer(sprite!("rings"), flank(x, y), stage.extent(288. * r, 204. * r), 1.));

    let Some(image) = traveller else { return scene };
    let delay = remaining(t, 0.1, 1.55);
    let (x, y) = flank(1204. + 394. * delay - 23. * (t * 0.45).sin(), 389. + 91. * delay + 34. * (t * 0.9).sin());
    let scale = stage.scale * (0.98 + 0.018 * (t * 0.81).sin());
    let side = 396. * scale;
    // The asymmetric crop includes both the shooting star and Vesper's scarf.
    scene.child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let _ = window.paint_image(bounds, bounds, Default::default(), image, 0, false);
            },
        )
        .absolute()
        .left(px(x - 216. * scale))
        .top(px(y - 198. * scale))
        .size(px(side)),
    )
}

pub(super) fn background(width: f32, height: f32, t: f32, blank: bool, traveller: Option<Arc<RenderImage>>) -> AnyElement {
    let width = width.max(1.);
    let height = height.max(1.);
    let stage = Stage { width, height, scale: (width / 1440.).min(height / 900.) };
    let t = t.max(0.);
    let age = (t - INTRO).max(0.);
    let settle = ramp(t, 0.42, 2.43);
    let burst = ramp(t, -0.35, 0.93) * (1. - ramp(t, 1.11, 2.53));
    let depth = 0.82 * ramp(age, 0., 1.19);
    let zoom = 1.2 - 0.19 * settle + 0.027 * depth;
    let center = (width / 2., height / 2.);
    let brightness = (0.28 + settle * 0.33) * (1. - depth) + 0.955 * depth;
    let mut scene = div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .bg(rgb(0x070e21))
        .child(layer(sprite!("sky"), center, (width * zoom, height * zoom), brightness))
        .child(layer(sprite!("warp"), center, (width, height), (1. - depth) * (0.33 + 0.67 * burst)))
        .child(stars(t, stage.scale, settle, burst, depth));
    // The mint bloom tracks the real foreground mark, including the move from
    // horizontal wordmark to the raised project selection treatment.
    let lift = ramp(age, 0., 1.04);
    let mark = 1. - (if blank { 0.399 } else { 0.454 }) * lift;
    let cx = 720. - 227. * ramp(t, 1.29, 2.22) * mark;
    let cy = 416. - (if blank { 114. } else { 238. }) * lift;
    let halo = 0.09 + 0.27 * (-((t - 1.31) / 0.43).powi(2)).exp() - 0.048 * lift;
    scene = scene.child(layer(sprite!("light"), stage.center(cx, cy), stage.extent(576. * mark, 576. * mark), halo / 0.4));
    let line = progress(t, 1.24, 2.26);
    if line > 0. && line < 1. {
        let opacity = (line * PI).sin();
        scene = scene.child(layer(sprite!("streak"), stage.center(720., 541.), stage.extent(992., 16.), opacity)).child(layer(
            sprite!("mint"),
            stage.center(240. + line * 963., 541.),
            stage.extent(79., 79.),
            opacity,
        ));
    }
    if t > INTRO {
        scene = station(stage, scene, age, blank, traveller);
    }
    scene.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_station_layers_decode_and_rim_covers_the_raised_horizon() {
        let ridge = sprite!("ridge");
        for layer in [
            sprite!("sky"),
            sprite!("warp"),
            sprite!("day"),
            ridge.clone(),
            sprite!("orbit"),
            sprite!("streak"),
            sprite!("moon"),
            sprite!("ocean"),
            sprite!("rings"),
            sprite!("comet"),
            sprite!("ember"),
            sprite!("mint"),
            sprite!("gold"),
            sprite!("light"),
        ] {
            let pixels = image::load_from_memory_with_format(&layer.bytes, image::ImageFormat::WebP).unwrap().into_rgba8();
            assert!(pixels.pixels().any(|p| p[3] > 4));
            if Arc::ptr_eq(&layer, &ridge) {
                // In the blank state the plate rises 21 more points. It must still
                // cover the viewport at the centre, where the lower rim is visible.
                assert!(pixels.get_pixel(pixels.width() / 2, pixels.height() - 3)[3] > 240);
            }
        }
    }

    #[test]
    fn launch_and_station_share_the_same_camera_at_handoff() {
        assert_eq!(ramp(INTRO, 1.29, 2.22), 1.);
        assert_eq!(ramp(0., 0., 1.04), 0.);
        assert_eq!(remaining(0., 0.02, 1.53), 1.);
        assert_eq!(remaining(HERO - INTRO, 0.1, 1.55), 0.);
        assert_eq!(ramp(HERO - INTRO, 0.19, 1.52), 1.);
    }
}
