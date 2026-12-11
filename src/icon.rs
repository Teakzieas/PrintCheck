//! The PrintCheck logo, drawn in code, and an .ico file made from it.
//! No dependencies: this file is also compiled into the build script.

/// The logo as RGBA pixels, `size` x `size`.
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut px = vec![0u8; (size * size * 4) as usize];
    let seg = |px_: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let (vx, vy) = (bx - ax, by - ay);
        let t = (((px_ - ax) * vx + (py - ay) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
        ((px_ - ax - t * vx).powi(2) + (py - ay - t * vy).powi(2)).sqrt()
    };
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = ((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
            let r = 0.22;
            let dx = (fx - 0.5).abs() - (0.5 - r);
            let dy = (fy - 0.5).abs() - (0.5 - r);
            let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() - r;
            let a = (0.5 - outside * s).clamp(0.0, 1.0);
            let d = seg(fx, fy, 0.24, 0.53, 0.43, 0.72).min(seg(fx, fy, 0.43, 0.72, 0.78, 0.30));
            let tick = (0.5 - (d - 0.075) * s).clamp(0.0, 1.0);
            let bg = [18.0, 140.0, 126.0];
            let i = ((y * size + x) * 4) as usize;
            for c in 0..3 {
                px[i + c] = (bg[c] * (1.0 - tick) + 255.0 * tick) as u8;
            }
            px[i + 3] = (a * 255.0) as u8;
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
