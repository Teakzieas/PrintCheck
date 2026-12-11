//! The PrintCheck logo, drawn in code, and an .ico file made from it.
//! No dependencies: this file is also compiled into the build script.
//!
//! The design, in a 256 x 256 frame (docs/images/logo.svg is the same drawing):
//! - a rounded square (corner radius 56) with a diagonal gradient from teal
//!   (20,184,166) at the top left to indigo (79,70,229) at the bottom right,
//!   and a faint white sheen over the top half;
//! - a bold white check mark, 30 wide with round ends, over a soft shadow;
//! - three white "printed layer" bars under it, each narrower and fainter
//!   than the one above.
//! Small sizes keep it simple so it stays sharp in the tray: below 32 px there
//! are no bars and the check is larger and centred, at 32 px there are two bars.

/// Gradient ends.
const TEAL: [f32; 3] = [20.0, 184.0, 166.0];
const INDIGO: [f32; 3] = [79.0, 70.0, 229.0];
/// Shadow under the check mark.
const SHADOW: [f32; 3] = [30.0, 27.0, 75.0];

/// Samples per pixel along each axis (4 x 4 = 16 samples per pixel).
const SS: u32 = 4;

/// Distance from point `p` to the segment `a`-`b`.
fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    ((p.0 - a.0 - t * vx).powi(2) + (p.1 - a.1 - t * vy).powi(2)).sqrt()
}

/// Distance from `p` to a polyline.
fn poly_dist(p: (f32, f32), pts: &[(f32, f32)]) -> f32 {
    pts.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
}

/// Signed distance to a rounded rectangle centred on `c` with half extents `h`
/// and corner radius `r` (negative inside).
fn rrect_dist(p: (f32, f32), c: (f32, f32), h: (f32, f32), r: f32) -> f32 {
    let dx = (p.0 - c.0).abs() - (h.0 - r);
    let dy = (p.1 - c.1).abs() - (h.1 - r);
    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Blend `src` with opacity `a` over `dst`.
fn over(dst: &mut [f32; 3], src: [f32; 3], a: f32) {
    for c in 0..3 {
        dst[c] = dst[c] * (1.0 - a) + src[c] * a;
    }
}

/// The logo as RGBA pixels, `size` x `size`, straight (not premultiplied) alpha.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let small = size < 32;
    // All geometry is in the 256-unit frame.
    let (check, half_w): (&[(f32, f32)], f32) = if small {
        (&[(52.0, 132.0), (106.0, 186.0), (204.0, 76.0)], 20.0)
    } else {
        (&[(62.0, 96.0), (106.0, 140.0), (194.0, 52.0)], 15.0)
    };
    // Layer bars: centre y, half width, opacity. Half height 7, round ends.
    let all_bars = [(178.0f32, 64.0f32, 0.95f32), (200.0, 52.0, 0.7), (222.0, 40.0, 0.45)];
    let bars: &[(f32, f32, f32)] = match size {
        0..=31 => &[],
        32..=47 => &all_bars[..2],
        _ => &all_bars,
    };
    let shadow = !small;

    let scale = 256.0 / size as f32;
    let n = SS * SS;
    let mut px = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            // Accumulate premultiplied colour and coverage over the samples.
            let mut acc = [0.0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let p = (
                        (x as f32 + (sx as f32 + 0.5) / SS as f32) * scale,
                        (y as f32 + (sy as f32 + 0.5) / SS as f32) * scale,
                    );
                    if rrect_dist(p, (128.0, 128.0), (128.0, 128.0), 56.0) > 0.0 {
                        continue;
                    }
                    // Diagonal gradient.
                    let t = ((p.0 + p.1) / 512.0).clamp(0.0, 1.0);
                    let mut col = [0.0f32; 3];
                    for c in 0..3 {
                        col[c] = TEAL[c] + (INDIGO[c] - TEAL[c]) * t;
                    }
                    // Sheen over the top half.
                    let sheen = 0.16 * (1.0 - p.1 / 140.0).max(0.0);
                    over(&mut col, [255.0; 3], sheen);
                    // Soft shadow: the check moved down 5 and blurred.
                    if shadow {
                        let d = poly_dist((p.0, p.1 - 5.0), check);
                        let a = 0.3 * (1.0 - smoothstep(half_w - 8.0, half_w + 8.0, d));
                        over(&mut col, SHADOW, a);
                    }
                    for &(cy, hw, op) in bars {
                        if rrect_dist(p, (128.0, cy), (hw, 7.0), 7.0) <= 0.0 {
                            over(&mut col, [255.0; 3], op);
                        }
                    }
                    if poly_dist(p, check) <= half_w {
                        col = [255.0; 3];
                    }
                    for c in 0..3 {
                        acc[c] += col[c];
                    }
                    acc[3] += 1.0;
                }
            }
            let i = ((y * size + x) * 4) as usize;
            if acc[3] > 0.0 {
                for c in 0..3 {
                    px[i + c] = (acc[c] / acc[3]).round().clamp(0.0, 255.0) as u8;
                }
                px[i + 3] = (acc[3] / n as f32 * 255.0).round() as u8;
            }
        }
    }
    px
}

/// A Windows .ico file with the logo in several sizes.
pub fn ico_bytes() -> Vec<u8> {
    let sizes = [16u32, 24, 32, 48, 64, 256];
    let mut images: Vec<Vec<u8>> = Vec::new();
    for &n in &sizes {
        let rgba = icon_rgba(n);
        let mut d: Vec<u8> = Vec::new();
        // BITMAPINFOHEADER; the height counts the colour image plus the mask.
        d.extend_from_slice(&40u32.to_le_bytes());
        d.extend_from_slice(&(n as i32).to_le_bytes());
        d.extend_from_slice(&((n * 2) as i32).to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&32u16.to_le_bytes());
        d.extend_from_slice(&[0u8; 24]);
        // Pixels bottom-up, BGRA.
        for y in (0..n).rev() {
            for x in 0..n {
                let i = ((y * n + x) * 4) as usize;
                d.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        // 1-bit mask, rows padded to 32 bits. All zero: the alpha channel decides.
        let row = ((n + 31) / 32 * 4) as usize;
        d.extend(std::iter::repeat(0u8).take(row * n as usize));
        images.push(d);
    }
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (n, img) in sizes.iter().zip(&images) {
        let b = if *n >= 256 { 0u8 } else { *n as u8 };
        out.extend_from_slice(&[b, b, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += img.len();
    }
    for img in images {
        out.extend(img);
    }
    out
}
