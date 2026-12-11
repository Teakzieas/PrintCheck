//! A small software 3D view of the print, built from the per-layer grids.
//!
//! Only the surface of each layer is kept (cells with an empty neighbour, or
//! with nothing printed above them). Each is drawn as a small shaded square
//! with a depth buffer. No GPU code: it is fast enough to rotate live and
//! cannot fail on odd graphics drivers.

use crate::geometry::{Bits, Geometry, CELL};
use eframe::egui::{self, Color32};

/// Isometric home view: 45 degrees round, looking down along the cube diagonal.
const HOME_YAW: f32 = std::f32::consts::FRAC_PI_4;
const HOME_PITCH: f32 = 0.9553;

const CLASS_MODEL: u8 = 0;
const CLASS_SUPPORT: u8 = 1;
const CLASS_INTERFACE: u8 = 2;
const CLASS_BRIM: u8 = 3;
const CLASS_AIR: u8 = 4;
const CLASS_AIR_BRIDGE: u8 = 5;

#[derive(Clone, Copy)]
struct Voxel {
    x: u16,
    y: u16,
    layer: u16,
    class: u8,
    /// Outward direction of the surface: bit pattern of empty neighbours.
    nx: i8,
    ny: i8,
    top: bool,
    bottom: bool,
}

#[derive(Clone, Copy)]
struct OverVoxel {
    x: u16,
    y: u16,
    layer: u16,
    angle: u8,
    span: u8,
    supported: bool,
}

pub struct View3d {
    voxels: Vec<Voxel>,
    over: Vec<OverVoxel>,
    /// Highlight overhangs at least this many degrees from vertical.
    pub show_overhang: bool,
    pub overhang_deg: u8,
    z_of: Vec<f32>,
    centre: [f32; 3],
    radius: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub show_model: bool,
    pub show_support: bool,
    pub xray: bool,
    pub cut: u32,
    max_layer: u32,
    tex: Option<egui::TextureHandle>,
    key: ((i32, i32, i32, bool, bool, bool, u32, usize, usize, i32, i32), (bool, u8)),
    zbuf: Vec<f32>,
}

fn surface(cur: &Bits, above: Option<&Bits>, below: Option<&Bits>, class: u8, layer: u16, out: &mut Vec<Voxel>) {
    for (x, y) in cur.cells() {
        let (xi, yi) = (x as usize, y as usize);
        let l = xi == 0 || !cur.get(xi - 1, yi);
        let r = !cur.get(xi + 1, yi);
        let d = yi == 0 || !cur.get(xi, yi - 1);
        let u = !cur.get(xi, yi + 1);
        let top = above.map(|a| !a.get(xi, yi)).unwrap_or(true);
        // Undersides too: the floor of the part, and anything with air below it.
        let bottom = below.map(|b| !b.get(xi, yi)).unwrap_or(true);
        if l || r || d || u || top || bottom {
            out.push(Voxel { x, y, layer, class, nx: r as i8 - l as i8, ny: u as i8 - d as i8, top, bottom });
        }
    }
}

impl View3d {
    pub fn new(g: &Geometry) -> View3d {
        let mut voxels = Vec::new();
        let mut over = Vec::new();
        let mut z_of = vec![0.0f32; g.layers.iter().map(|l| l.layer as usize).max().unwrap_or(0) + 2];
        let empty = Bits::new(g.w, g.h);
        for (i, l) in g.layers.iter().enumerate() {
            z_of[l.layer as usize] = l.z as f32;
            let next = g.layers.get(i + 1);
            let layer = l.layer as u16;
            // Model = solid area minus where supports are drawn.
            let model = l.solid.and_not(&l.support);
            let any = |n: &crate::geometry::LayerGeo| {
                let mut a = n.solid.clone();
                a.or_with(&n.support);
                a
            };
            let above_any = next.map(any);
            let below_any = if i > 0 { g.layers.get(i - 1).map(any) } else { None };
            let below = below_any.as_ref();
            surface(&model, above_any.as_ref(), below, CLASS_MODEL, layer, &mut voxels);
            let sup_only = l.support.and_not(&l.interface);
            surface(&sup_only, above_any.as_ref(), below, CLASS_SUPPORT, layer, &mut voxels);
            surface(&l.interface, above_any.as_ref().or(Some(&empty)), below, CLASS_INTERFACE, layer, &mut voxels);
            let brim = l.brim.and_not(&l.solid).and_not(&l.support);
            surface(&brim, above_any.as_ref(), below, CLASS_BRIM, layer, &mut voxels);
            for o in &l.overhangs {
                over.push(OverVoxel { x: o.x, y: o.y, layer, angle: o.angle, span: o.span, supported: o.supported });
            }
            for (x, y, _, bridge) in &l.unsupported {
                voxels.push(Voxel { x: *x, y: *y, layer, class: if *bridge { CLASS_AIR_BRIDGE } else { CLASS_AIR }, nx: 0, ny: 0, top: true, bottom: true });
            }
        }
        let [x0, y0, x1, y1] = g.extent;
        let zmax = g.layers.iter().map(|l| l.z as f32).fold(0.0, f32::max);
        let centre = [(x0 + x1 + 1) as f32 * CELL as f32 / 2.0, (y0 + y1 + 1) as f32 * CELL as f32 / 2.0, zmax / 2.0];
        let dx = (x1 - x0 + 1) as f32 * CELL as f32;
        let dy = (y1 - y0 + 1) as f32 * CELL as f32;
        let radius = (dx * dx + dy * dy + zmax * zmax).sqrt() / 2.0;
        let max_layer = g.layers.iter().map(|l| l.layer).max().unwrap_or(1);
        View3d {
            voxels,
            over,
            show_overhang: true,
            overhang_deg: 45,
            z_of,
            centre,
            radius: radius.max(10.0),
            yaw: HOME_YAW,
            pitch: HOME_PITCH,
            zoom: 1.5,
            pan: [0.0, 0.0],
            show_model: true,
            show_support: true,
            xray: true,
            cut: max_layer,
            max_layer,
            tex: None,
            key: ((0, 0, 0, false, false, false, 0, 0, 0, 0, 0), (false, 0)),
            zbuf: Vec::new(),
        }
    }

    pub fn reset_view(&mut self) {
        self.yaw = HOME_YAW;
        self.pitch = HOME_PITCH;
        self.zoom = 1.5;
        self.pan = [0.0, 0.0];
    }

    pub fn max_layer(&self) -> u32 {
        self.max_layer
    }

    fn render(&mut self, g: &Geometry, w: usize, h: usize) -> egui::ColorImage {
        let bg = Color32::from_rgb(22, 24, 28);
        let mut img = egui::ColorImage::new([w, h], bg);
        self.zbuf.clear();
        self.zbuf.resize(w * h, f32::INFINITY);
        let scale = (w.min(h) as f32 / (2.0 * self.radius)) * self.zoom;
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let (hw, hh) = (w as f32 / 2.0 + self.pan[0], h as f32 / 2.0 + self.pan[1]);
        // Light fixed to the camera, from the upper left.
        let light = [-0.45f32, -0.35, 0.82];
        let half = ((scale * CELL as f32 * 0.5).ceil() as i32).max(1);
        // When layers are thinner than a pixel, skip some of them.
        let layer_px = 0.2 * scale * sp.abs().max(0.15);
        let step = (0.8 / layer_px.max(0.01)).floor().clamp(1.0, 6.0) as u16;
        let base = |class: u8| -> [f32; 3] {
            match class {
                CLASS_MODEL => [168.0, 174.0, 186.0],
                CLASS_SUPPORT => [64.0, 128.0, 235.0],
                CLASS_INTERFACE => [245.0, 166.0, 35.0],
                CLASS_BRIM => [72.0, 208.0, 132.0],
                CLASS_AIR_BRIDGE => [255.0, 96.0, 208.0],
                _ => [255.0, 48.0, 48.0],
            }
        };
        let project = |v: &Voxel, z: f32| -> (f32, f32, f32) {
            let x = (v.x as f32 + 0.5) * CELL as f32 - self.centre[0];
            let y = (v.y as f32 + 0.5) * CELL as f32 - self.centre[1];
            let zz = z - self.centre[2];
            let xr = x * cy - y * sy;
            let yr = x * sy + y * cy;
            // Camera looks down at `pitch` from vertical (0 = straight down).
            let sx = xr * scale + hw;
            let sy2 = hh - (yr * cp + zz * sp) * scale;
            let depth = yr * sp - zz * cp;
            (sx, sy2, depth)
        };
        let mut air: Vec<(i32, i32, f32, u8)> = Vec::new();
        for v in &self.voxels {
            if v.layer as u32 > self.cut {
                continue;
            }
            let is_air = v.class >= CLASS_AIR;
            if !is_air {
                let is_model = v.class == CLASS_MODEL || v.class == CLASS_BRIM;
                if (is_model && !self.show_model) || (!is_model && !self.show_support) {
                    continue;
                }
                // Level of detail: side cells of skipped layers are dropped, tops are kept.
                let at_cut = v.layer as u32 == self.cut;
                if step > 1 && !v.top && !v.bottom && !at_cut && v.layer % step != 0 {
                    continue;
                }
            }
            let z = self.z_of[v.layer as usize];
            let (px, py, depth) = project(v, z);
            let (ix, iy) = (px as i32, py as i32);
            if ix < -half || iy < -half || ix >= w as i32 + half || iy >= h as i32 + half {
                continue;
            }
            if is_air {
                air.push((ix, iy, depth, v.class));
                continue;
            }
            // Shade from the surface direction, rotated with the view.
            let top = v.top || v.layer as u32 == self.cut;
            // Seen from below, the underside is the face that matters.
            let from_below = cp < 0.0;
            let zdir = if from_below && v.bottom { -1.0 } else if top { 1.0 } else if v.bottom { -1.0 } else { 0.0 };
            let (nx, ny, nz) = if zdir != 0.0 && v.nx == 0 && v.ny == 0 {
                (0.0, 0.0, zdir)
            } else {
                let n = [v.nx as f32, v.ny as f32, 0.8 * zdir];
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(0.001);
                (n[0] / len, n[1] / len, n[2] / len)
            };
            let vx = nx * cy - ny * sy;
            let vy = (nx * sy + ny * cy) * cp + nz * sp;
            let vz = -(nx * sy + ny * cy) * sp + nz * cp;
            let lambert = (vx * light[0] - vy * light[1] + vz * light[2]).max(0.0);
            let shade = 0.38 + 0.62 * lambert;
            let b = base(v.class);
            let col = Color32::from_rgb((b[0] * shade) as u8, (b[1] * shade) as u8, (b[2] * shade) as u8);
            for dy in -half..=half {
                let yy = iy + dy;
                if yy < 0 || yy >= h as i32 {
                    continue;
                }
                for dx in -half..=half {
                    let xx = ix + dx;
                    if xx < 0 || xx >= w as i32 {
                        continue;
                    }
                    let i = yy as usize * w + xx as usize;
                    if depth < self.zbuf[i] {
                        self.zbuf[i] = depth;
                        img.pixels[i] = col;
                    }
                }
            }
        }
        // The cut itself: the whole cross-section of that layer, so the part does not look hollow.
        if self.cut < self.max_layer {
            if let Some(l) = g.layer(self.cut) {
                let z = self.z_of[l.layer as usize];
                let model = l.solid.and_not(&l.support);
                let sup_only = l.support.and_not(&l.interface);
                let facing = (cp * light[2] + sp * -light[1]).max(0.0);
                let shade = 0.38 + 0.62 * facing;
                for (bits, class, on) in [(&model, CLASS_MODEL, self.show_model), (&sup_only, CLASS_SUPPORT, self.show_support), (&l.interface, CLASS_INTERFACE, self.show_support), (&l.brim, CLASS_BRIM, self.show_model)] {
                    if !on {
                        continue;
                    }
                    let b = base(class);
                    let col = Color32::from_rgb((b[0] * shade) as u8, (b[1] * shade) as u8, (b[2] * shade) as u8);
                    for (x, y) in bits.cells() {
                        let v = Voxel { x, y, layer: l.layer as u16, class, nx: 0, ny: 0, top: true, bottom: false };
                        let (px, py, depth) = project(&v, z);
                        let (ix, iy) = (px as i32, py as i32);
                        for dy in -half..=half {
                            let yy = iy + dy;
                            if yy < 0 || yy >= h as i32 {
                                continue;
                            }
                            for dx in -half..=half {
                                let xx = ix + dx;
                                if xx < 0 || xx >= w as i32 {
                                    continue;
                                }
                                let i = yy as usize * w + xx as usize;
                                if depth < self.zbuf[i] {
                                    self.zbuf[i] = depth;
                                    img.pixels[i] = col;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Overhang highlight: every surface step steeper than the chosen angle.
        // Yellow has support under it; orange to red does not, redder when flatter.
        if self.show_overhang {
            let thr = self.overhang_deg;
            let max_layer = self.max_layer;
            for o in &self.over {
                if o.angle < thr || o.layer as u32 > self.cut {
                    continue;
                }
                let col = if o.supported {
                    [250.0, 226.0, 84.0]
                } else {
                    let t = ((o.angle as f32 - 40.0) / 50.0).clamp(0.0, 1.0);
                    [255.0, 160.0 - 110.0 * t, 40.0 + 10.0 * t]
                };
                for dl in 0..o.span.max(1) as u32 {
                    let layer = o.layer as u32 + dl;
                    if layer > self.cut || layer > max_layer {
                        break;
                    }
                    let v = Voxel { x: o.x, y: o.y, layer: layer as u16, class: CLASS_MODEL, nx: 0, ny: 0, top: false, bottom: true };
                    let (px, py, depth) = project(&v, self.z_of[layer as usize]);
                    let (ix, iy) = (px as i32, py as i32);
                    for dy in -half..=half {
                        let yy = iy + dy;
                        if yy < 0 || yy >= h as i32 {
                            continue;
                        }
                        for dx in -half..=half {
                            let xx = ix + dx;
                            if xx < 0 || xx >= w as i32 {
                                continue;
                            }
                            let i = yy as usize * w + xx as usize;
                            if depth <= self.zbuf[i] + 1.2 {
                                img.pixels[i] = Color32::from_rgb(col[0] as u8, col[1] as u8, col[2] as u8);
                                self.zbuf[i] = self.zbuf[i].min(depth);
                            } else if self.xray && !o.supported {
                                let p = img.pixels[i];
                                let mix = |a: u8, c: f32| (a as f32 * 0.72 + c * 0.28) as u8;
                                img.pixels[i] = Color32::from_rgb(mix(p.r(), col[0]), mix(p.g(), col[1]), mix(p.b(), col[2]));
                            }
                        }
                    }
                }
            }
        }
        // Unsupported spots last: bright, a little larger, and optionally visible through the part.
        let big = half + 1;
        for (ix, iy, depth, class) in air {
            let b = base(class);
            for dy in -big..=big {
                let yy = iy + dy;
                if yy < 0 || yy >= h as i32 {
                    continue;
                }
                for dx in -big..=big {
                    let xx = ix + dx;
                    if xx < 0 || xx >= w as i32 {
                        continue;
                    }
                    let i = yy as usize * w + xx as usize;
                    let visible = depth <= self.zbuf[i] + 1.5;
                    if visible {
                        img.pixels[i] = Color32::from_rgb(b[0] as u8, b[1] as u8, b[2] as u8);
                        self.zbuf[i] = self.zbuf[i].min(depth);
                    } else if self.xray {
                        let p = img.pixels[i];
                        let mix = |a: u8, c: f32| (a as f32 * 0.45 + c * 0.55) as u8;
                        img.pixels[i] = Color32::from_rgb(mix(p.r(), b[0]), mix(p.g(), b[1]), mix(p.b(), b[2]));
                    }
                }
            }
        }
        img
    }

    /// Draws the view and handles rotating and zooming. Returns the widget response.
    pub fn ui(&mut self, ui: &mut egui::Ui, g: &Geometry, size: egui::Vec2) -> egui::Response {
        let (w, h) = ((size.x as usize).clamp(200, 1400), (size.y as usize).clamp(200, 1000));
        let key = (((self.yaw * 500.0) as i32, (self.pitch * 500.0) as i32, (self.zoom * 200.0) as i32, self.show_model, self.show_support, self.xray, self.cut, w, h, self.pan[0] as i32, self.pan[1] as i32), (self.show_overhang, self.overhang_deg));
        if self.tex.is_none() || key != self.key {
            let img = self.render(g, w, h);
            match &mut self.tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.tex = Some(ui.ctx().load_texture("view3d", img, egui::TextureOptions::LINEAR)),
            }
            self.key = key;
        }
        let tex = self.tex.as_ref().unwrap();
        let resp = ui.add(egui::Image::new((tex.id(), egui::vec2(w as f32, h as f32))).sense(egui::Sense::click_and_drag()));
        let panning = resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) || (resp.dragged() && ui.input(|i| i.modifiers.shift));
        if panning {
            let d = resp.drag_delta();
            self.pan[0] += d.x;
            self.pan[1] += d.y;
        } else if resp.dragged_by(egui::PointerButton::Primary) {
            let d = resp.drag_delta();
            self.yaw += d.x * 0.01;
            // Same direction as Bambu Studio: dragging down tips the view towards the top.
            self.pitch = (self.pitch - d.y * 0.01).clamp(0.0, std::f32::consts::PI);
        }
        if resp.hovered() {
            // The wheel zooms here instead of scrolling the page, towards the pointer.
            let (pinch, wheel) = ui.input(|i| (i.zoom_delta(), i.raw_scroll_delta.y));
            let factor = if pinch != 1.0 { pinch } else if wheel != 0.0 { (1.0 + wheel * 0.0022).clamp(0.5, 2.0) } else { 1.0 };
            if factor != 1.0 {
                let new_zoom = (self.zoom * factor).clamp(0.4, 20.0);
                let f = new_zoom / self.zoom;
                if let Some(p) = resp.hover_pos() {
                    let c = resp.rect.center();
                    let (rx, ry) = (p.x - c.x, p.y - c.y);
                    self.pan[0] = rx - (rx - self.pan[0]) * f;
                    self.pan[1] = ry - (ry - self.pan[1]) * f;
                }
                self.zoom = new_zoom;
                ui.input_mut(|i| {
                    i.smooth_scroll_delta = egui::Vec2::ZERO;
                    i.raw_scroll_delta = egui::Vec2::ZERO;
                });
            }
        }
        if resp.double_clicked() {
            self.reset_view();
        }
        self.view_cube(ui, &resp);
        resp
    }

    /// The orientation cube in the top right corner. Clicking a face looks at
    /// the print from that side; the Home button goes back to the isometric view.
    fn view_cube(&mut self, ui: &mut egui::Ui, resp: &egui::Response) {
        use std::f32::consts::{FRAC_PI_2, PI};
        let size = 30.0f32;
        let centre = egui::pos2(resp.rect.right() - 62.0, resp.rect.top() + 84.0);
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // Same projection as the model: returns screen offset and how much it faces the camera.
        let proj = |v: [f32; 3]| -> (egui::Vec2, f32) {
            let xr = v[0] * cy - v[1] * sy;
            let yr = v[0] * sy + v[1] * cy;
            (egui::vec2(xr * size, -(yr * cp + v[2] * sp) * size), -yr * sp + v[2] * cp)
        };
        // normal, four corners, label, view (yaw, pitch)
        let faces: [([f32; 3], [[f32; 3]; 4], &str, f32, f32); 6] = [
            ([0.0, 0.0, 1.0], [[-1.0, -1.0, 1.0], [1.0, -1.0, 1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]], "Top", 0.0, 0.0),
            ([0.0, 0.0, -1.0], [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [-1.0, 1.0, -1.0]], "Bottom", 0.0, PI),
            ([0.0, -1.0, 0.0], [[-1.0, -1.0, -1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, -1.0, 1.0]], "Front", 0.0, FRAC_PI_2),
            ([0.0, 1.0, 0.0], [[-1.0, 1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [-1.0, 1.0, 1.0]], "Back", PI, FRAC_PI_2),
            ([1.0, 0.0, 0.0], [[1.0, -1.0, -1.0], [1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [1.0, -1.0, 1.0]], "Right", -FRAC_PI_2, FRAC_PI_2),
            ([-1.0, 0.0, 0.0], [[-1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, 1.0, 1.0], [-1.0, -1.0, 1.0]], "Left", FRAC_PI_2, FRAC_PI_2),
        ];
        let inside = |pts: &[egui::Pos2], p: egui::Pos2| -> bool {
            let mut sign = 0.0f32;
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
                if cross.abs() < 1e-4 {
                    continue;
                }
                if sign == 0.0 {
                    sign = cross.signum();
                } else if cross.signum() != sign {
                    return false;
                }
            }
            true
        };
        let pointer = resp.hover_pos();
        let painter = ui.painter_at(resp.rect);
        painter.circle_filled(centre, size * 1.95, egui::Color32::from_rgba_unmultiplied(10, 12, 16, 150));
        let mut snap: Option<(f32, f32)> = None;
        for (normal, corners, label, yaw, pitch) in faces {
            let facing = proj(normal).1;
            if facing <= 0.02 {
                continue;
            }
            let pts: Vec<egui::Pos2> = corners.iter().map(|c| centre + proj(*c).0).collect();
            let hovered = pointer.map(|p| inside(&pts, p)).unwrap_or(false);
            let shade = 0.55 + 0.45 * facing;
            let fill = if hovered {
                egui::Color32::from_rgb(38, 198, 176)
            } else {
                egui::Color32::from_rgb((74.0 * shade) as u8, (82.0 * shade) as u8, (100.0 * shade) as u8)
            };
            painter.add(egui::Shape::convex_polygon(pts.clone(), fill, egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(150, 160, 180))));
            if facing > 0.42 {
                let mid = centre + proj(normal).0;
                let colour = if hovered { egui::Color32::BLACK } else { egui::Color32::from_rgb(230, 234, 242) };
                painter.text(mid, egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(10.5), colour);
            }
            if hovered && resp.clicked() {
                snap = Some((yaw, pitch));
            }
        }
        if let Some((yaw, pitch)) = snap {
            self.yaw = yaw;
            self.pitch = pitch;
            self.pan = [0.0, 0.0];
        }
        let home = egui::Rect::from_center_size(egui::pos2(centre.x, resp.rect.top() + 18.0), egui::vec2(64.0, 22.0));
        if ui.put(home, egui::Button::new(egui::RichText::new("Home").small().strong())).on_hover_text("Back to the isometric view").clicked() {
            self.reset_view();
        }
    }
}
