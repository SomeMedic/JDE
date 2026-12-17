//! Grid-fitted Box Drawing and Block Elements. Like Ghostty's sprite font,
//! join strokes at the cell edges instead of scaling a font's ink box.

use gpui::{Bounds, PathBuilder, Pixels, Rgba, Window, fill, point, px, size};

pub(super) fn paint(c: char, bounds: Bounds<Pixels>, scale: f32, mut color: Rgba, window: &mut Window) -> bool {
    if !('─'..='▟').contains(&c) {
        return false;
    }
    // Round absolute edges so adjacent cells share the same device pixel
    // even with a fractional pane origin or unrounded DOM cell width.
    let snap = |p: Pixels| (f32::from(p) * scale).round() as i32;
    let (left, top) = (snap(bounds.origin.x), snap(bounds.origin.y));
    let (w, h) = (snap(bounds.right()) - left, snap(bounds.bottom()) - top);
    if w < 3 || h < 3 {
        return false;
    }
    let thickness = (scale.round() as i32).clamp(1, w.min(h) / 3);
    let at = |x: f32, y: f32| point(px((left as f32 + x) / scale), px((top as f32 + y) / scale));
    if ('╭'..='╳').contains(&c) {
        let mut path = PathBuilder::stroke(px(thickness as f32 / scale));
        let center = |n: i32| ((n - thickness) / 2) as f32 + thickness as f32 / 2.;
        let (x, y) = (center(w), center(h));
        let (w, h) = (w as f32, h as f32);
        if c <= '╰' {
            let right = matches!(c, '╭' | '╰');
            let down = matches!(c, '╭' | '╮');
            let radius = x.min(w - x).min(y).min(h - y);
            path.move_to(at(if right { w } else { 0. }, y));
            path.line_to(at(if right { x + radius } else { x - radius }, y));
            path.curve_to(at(x, if down { y + radius } else { y - radius }), at(x, y));
            path.line_to(at(x, if down { h } else { 0. }));
        } else {
            if c != '╲' {
                path.move_to(at(0., h));
                path.line_to(at(w, 0.));
            }
            if c != '╱' {
                path.move_to(at(0., 0.));
                path.line_to(at(w, h));
            }
        }
        let Ok(path) = path.build() else { return false };
        let bounds = Bounds::from_corners(at(0., 0.), at(w, h));
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| window.paint_path(path, color));
        return true;
    }

    if ('░'..='▓').contains(&c) {
        color.a *= (c as u32 - '░' as u32 + 1) as f32 * 0.25;
    }
    rectangles(c, w, h, thickness, |x0, y0, x1, y1| {
        let x0 = x0.clamp(0, w);
        let y0 = y0.clamp(0, h);
        let x1 = x1.clamp(0, w);
        let y1 = y1.clamp(0, h);
        if x1 > x0 && y1 > y0 {
            let extent = size(px((x1 - x0) as f32 / scale), px((y1 - y0) as f32 / scale));
            window.paint_quad(fill(Bounds::new(at(x0 as f32, y0 as f32), extent), color));
        }
    });
    true
}

fn rectangles(c: char, w: i32, h: i32, t: i32, mut rect: impl FnMut(i32, i32, i32, i32)) {
    let fraction = |n: i32, eighths: i32| ((n * eighths + 4) / 8).max(1);
    match c {
        '▀' => rect(0, 0, w, fraction(h, 4)),
        '▁'..='▇' => rect(0, fraction(h, '█' as i32 - c as i32).min(h - 1), w, h),
        '█' | '░'..='▓' => rect(0, 0, w, h),
        '▉'..='▏' => rect(0, 0, fraction(w, '▐' as i32 - c as i32), h),
        '▐' => rect(fraction(w, 4).min(w - 1), 0, w, h),
        '▔' => rect(0, 0, w, fraction(h, 1)),
        '▕' => rect(w - fraction(w, 1), 0, w, h),
        '▖'..='▟' => {
            // Bits in reading order, upper left through lower right.
            let mask = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14][c as usize - '▖' as usize];
            let (x, y) = (fraction(w, 4), fraction(h, 4));
            if mask & 1 != 0 {
                rect(0, 0, x, y);
            }
            if mask & 2 != 0 {
                rect(x, 0, w, y);
            }
            if mask & 4 != 0 {
                rect(0, y, x, h);
            }
            if mask & 8 != 0 {
                rect(x, y, w, h);
            }
        }
        '┄'..='┋' | '╌'..='╏' => {
            let count = if c >= '╌' {
                2
            } else if c >= '┈' {
                4
            } else {
                3
            };
            let vertical = c as u32 & 2 != 0;
            let (length, span) = if vertical { (h, w) } else { (w, h) };
            let thickness = t * (1 + (c as i32 & 1));
            let start = (span - thickness) / 2;
            for i in 0..count {
                let a = i * length / count;
                let b = ((i + 1) * length / count - t).max(a + 1);
                if vertical {
                    rect(start, a, start + thickness, b);
                } else {
                    rect(a, start, b, start + thickness);
                }
            }
        }
        _ => {
            let [left, right, up, down] = ARMS[c as usize - '─' as usize];
            axis(w, h, t, [left, right, up, down], &mut rect);
            axis(h, w, t, [up, down, left, right], |y0, x0, y1, x1| rect(x0, y0, x1, y1));
        }
    }
}

/// Draw both halves along one axis. A double corner joins its inner rails
/// separately from its outer rails, keeping the channel open through the turn.
fn axis(length: i32, span: i32, t: i32, [a, b, above, below]: [u8; 4], mut rect: impl FnMut(i32, i32, i32, i32)) {
    if a == 0 && b == 0 {
        return;
    }
    let cross = above.max(below);
    if a == b && cross == 0 {
        if a == 3 {
            let center = (span - t) / 2;
            rect(0, center - t, length, center);
            rect(0, center + t, length, center + 2 * t);
        } else {
            let thickness = i32::from(a) * t;
            let start = (span - thickness) / 2;
            rect(0, start, length, start + thickness);
        }
        return;
    }
    let extent = if cross == 3 { 3 * t } else { i32::from(cross) * t };
    let near = (length - extent) / 2;
    let far = near + extent;
    for (from_start, style) in [(true, a), (false, b)] {
        if style == 0 {
            continue;
        }
        let mut stroke = |y, thickness, inner| {
            let (x0, x1) = if from_start {
                (0, if inner { near + t } else { far })
            } else {
                (if inner { far - t } else { near }, length)
            };
            rect(x0, y, x1, y + thickness);
        };
        if style == 3 {
            let center = (span - t) / 2;
            stroke(center - t, t, above == 3);
            stroke(center + t, t, below == 3);
        } else {
            let thickness = i32::from(style) * t;
            stroke((span - thickness) / 2, thickness, false);
        }
    }
}

/// U+2500..U+257F, left/right/up/down from each Unicode character name.
/// 0 absent, 1 light, 2 heavy, 3 double. Dashes, arcs and diagonals use
/// their own geometry.
#[rustfmt::skip]
const ARMS: [[u8; 4]; 128] = [
    [1,1,0,0], [2,2,0,0], [0,0,1,1], [0,0,2,2], // ─━│┃
    [0,0,0,0], [0,0,0,0], [0,0,0,0], [0,0,0,0], // ┄┅┆┇
    [0,0,0,0], [0,0,0,0], [0,0,0,0], [0,0,0,0], // ┈┉┊┋
    [0,1,0,1], [0,2,0,1], [0,1,0,2], [0,2,0,2], // ┌┍┎┏
    [1,0,0,1], [2,0,0,1], [1,0,0,2], [2,0,0,2], // ┐┑┒┓
    [0,1,1,0], [0,2,1,0], [0,1,2,0], [0,2,2,0], // └┕┖┗
    [1,0,1,0], [2,0,1,0], [1,0,2,0], [2,0,2,0], // ┘┙┚┛
    [0,1,1,1], [0,2,1,1], [0,1,2,1], [0,1,1,2], // ├┝┞┟
    [0,1,2,2], [0,2,2,1], [0,2,1,2], [0,2,2,2], // ┠┡┢┣
    [1,0,1,1], [2,0,1,1], [1,0,2,1], [1,0,1,2], // ┤┥┦┧
    [1,0,2,2], [2,0,2,1], [2,0,1,2], [2,0,2,2], // ┨┩┪┫
    [1,1,0,1], [2,1,0,1], [1,2,0,1], [2,2,0,1], // ┬┭┮┯
    [1,1,0,2], [2,1,0,2], [1,2,0,2], [2,2,0,2], // ┰┱┲┳
    [1,1,1,0], [2,1,1,0], [1,2,1,0], [2,2,1,0], // ┴┵┶┷
    [1,1,2,0], [2,1,2,0], [1,2,2,0], [2,2,2,0], // ┸┹┺┻
    [1,1,1,1], [2,1,1,1], [1,2,1,1], [2,2,1,1], // ┼┽┾┿
    [1,1,2,1], [1,1,1,2], [1,1,2,2], [2,1,2,1], // ╀╁╂╃
    [1,2,2,1], [2,1,1,2], [1,2,1,2], [2,2,2,1], // ╄╅╆╇
    [2,2,1,2], [2,1,2,2], [1,2,2,2], [2,2,2,2], // ╈╉╊╋
    [0,0,0,0], [0,0,0,0], [0,0,0,0], [0,0,0,0], // ╌╍╎╏
    [3,3,0,0], [0,0,3,3], [0,3,0,1], [0,1,0,3], // ═║╒╓
    [0,3,0,3], [3,0,0,1], [1,0,0,3], [3,0,0,3], // ╔╕╖╗
    [0,3,1,0], [0,1,3,0], [0,3,3,0], [3,0,1,0], // ╘╙╚╛
    [1,0,3,0], [3,0,3,0], [0,3,1,1], [0,1,3,3], // ╜╝╞╟
    [0,3,3,3], [3,0,1,1], [1,0,3,3], [3,0,3,3], // ╠╡╢╣
    [3,3,0,1], [1,1,0,3], [3,3,0,3], [3,3,1,0], // ╤╥╦╧
    [1,1,3,0], [3,3,3,0], [3,3,1,1], [1,1,3,3], // ╨╩╪╫
    [3,3,3,3], [0,0,0,0], [0,0,0,0], [0,0,0,0], // ╬╭╮╯
    [0,0,0,0], [0,0,0,0], [0,0,0,0], [0,0,0,0], // ╰╱╲╳
    [1,0,0,0], [0,0,1,0], [0,1,0,0], [0,0,0,1], // ╴╵╶╷
    [2,0,0,0], [0,0,2,0], [0,2,0,0], [0,0,0,2], // ╸╹╺╻
    [1,2,0,0], [0,0,1,2], [2,1,0,0], [0,0,2,1], // ╼╽╾╿
];

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(c: char, width: i32, height: i32, thickness: i32) -> Vec<Vec<bool>> {
        let mut raster = vec![vec![false; width as usize]; height as usize];
        rectangles(c, width, height, thickness, |x0, y0, x1, y1| {
            assert!(0 <= x0 && x0 < x1 && x1 <= width, "{c}: {x0}..{x1}");
            assert!(0 <= y0 && y0 < y1 && y1 <= height, "{c}: {y0}..{y1}");
            for y in y0..y1 {
                raster[y as usize][x0 as usize..x1 as usize].fill(true);
            }
        });
        raster
    }

    #[test]
    fn every_straight_frame_and_block_stays_inside_its_cell() {
        for (w, h, t) in [(7, 20, 1), (8, 21, 1), (15, 40, 2)] {
            for c in ('─'..='▟').filter(|c| !('╭'..='╳').contains(c)) {
                let raster = pixels(c, w, h, t);
                assert!(raster.iter().flatten().any(|&pixel| pixel), "empty {c}");
            }
            for (horizontal, vertical, corner) in [('─', '│', '┌'), ('━', '┃', '┏'), ('═', '║', '╔')] {
                let bends = pixels(corner, w, h, t);
                let across = pixels(horizontal, w, h, t);
                let down = pixels(vertical, w, h, t);
                assert_eq!(bends.last(), down.first());
                for (a, b) in bends.iter().zip(across) {
                    assert_eq!(a.last(), b.first());
                }
            }
            let cross = pixels('╬', w, h, t);
            assert!(!cross[((h - t) / 2) as usize][((w - t) / 2) as usize]);
            assert!(pixels('█', w, h, t).iter().flatten().all(|&pixel| pixel));
            for (a, b) in [('▌', '▐'), ('▀', '▄'), ('▚', '▞')] {
                let left = pixels(a, w, h, t);
                let right = pixels(b, w, h, t);
                assert!(left.iter().flatten().zip(right.iter().flatten()).all(|(a, b)| a != b));
            }
        }
    }
}
