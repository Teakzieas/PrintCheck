//! The model view: a rotatable 3D view of the print and a top-down map,
//! showing model, brim, supports, interface, and whatever is printed over thin air.

use crate::analysis::{trim_float, Analysis};
use crate::geometry::{Geometry, CELL};
use crate::theme::{self, MUTED};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{Line, Plot, PlotPoints, VLine};

const BG: Color32 = Color32::from_rgb(22, 24, 28);
const BELOW: Color32 = Color32::from_rgb(58, 64, 76);
const SOLID: Color32 = Color32::from_rgb(150, 156, 168);
const BRIM: Color32 = Color32::from_rgb(72, 208, 132);
const SUPPORT: Color32 = Color32::from_rgb(64, 128, 235);
const INTERFACE: Color32 = Color32::from_rgb(245, 166, 35);
const OVERHANG: Color32 = Color32::from_rgb(250, 232, 90);
const AIR: Color32 = Color32::from_rgb(255, 48, 48);
const AIR_BRIDGE: Color32 = Color32::from_rgb(255, 96, 208);

pub struct GeoMap {
    layer: u32,
    whole: bool,
    three_d: bool,
    view: Option<crate::view3d::View3d>,
    tex: Option<egui::TextureHandle>,
    tex_key: (u32, bool),
}

impl GeoMap {
    pub fn new(a: &Analysis) -> Self {
        let layer = a.geometry.serious().first().map(|p| p.layer).unwrap_or(1);
        GeoMap { layer, whole: true, three_d: true, view: None, tex: None, tex_key: (0, false) }
    }

    fn render(&self, g: &Geometry) -> egui::ColorImage {
        let [x0, y0, x1, y1] = g.extent;
        let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
        let mut img = egui::ColorImage::new([w, h], BG);
        let mut put = |x: usize, y: usize, c: Color32| {
            if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
                img.pixels[(y1 - y) * w + (x - x0)] = c;
            }
        };
        if self.whole {
            for (x, y) in g.all_brim.cells() {
                put(x as usize, y as usize, BRIM);
            }
            for (x, y) in g.all_solid.cells() {
                put(x as usize, y as usize, SOLID);
            }
            for (x, y) in g.all_support.cells() {
                put(x as usize, y as usize, SUPPORT);
            }
            for (x, y) in g.all_interface.cells() {
                put(x as usize, y as usize, INTERFACE);
            }
            for y in y0..=y1 {
                for x in x0..=x1 {
                    if g.all_unsupported[y * g.w + x] > 0 {
                        put(x, y, AIR);
                    }
                }
            }
        } else if let Some(l) = g.layer(self.layer) {
            if let Some(prev) = g.layer(self.layer.saturating_sub(1)) {
                for (x, y) in prev.solid.cells() {
                    put(x as usize, y as usize, BELOW);
                }
                for (x, y) in prev.support.cells() {
                    put(x as usize, y as usize, BELOW);
                }
            }
            for (x, y) in l.brim.cells() {
                put(x as usize, y as usize, BRIM);
            }
            for (x, y) in l.solid.cells() {
                put(x as usize, y as usize, SOLID);
            }
            for (x, y) in l.support.cells() {
                put(x as usize, y as usize, SUPPORT);
            }
            for (x, y) in l.interface.cells() {
                put(x as usize, y as usize, INTERFACE);
            }
            for (x, y) in &l.overhang_walls {
                put(*x as usize, *y as usize, OVERHANG);
            }
            for (x, y, _, bridge) in &l.unsupported {
                put(*x as usize, *y as usize, if *bridge { AIR_BRIDGE } else { AIR });
            }
        }
        img
    }

    /// `height` is the height of the picture itself.
    pub fn ui(&mut self, ui: &mut egui::Ui, a: &Analysis, height: f32) {
        let g = &a.geometry;
        if g.is_empty() {
            ui.label("No extrusion moves were found to draw.");
            return;
        }
        let n = a.layer_count().max(1);
        self.layer = self.layer.clamp(1, n);
        if self.three_d && self.view.is_none() {
            self.view = Some(crate::view3d::View3d::new(g));
        }

        // Controls.
        ui.horizontal_wrapped(|ui| {
            if theme::segment(ui, self.three_d, "3D") {
                self.three_d = true;
            }
            if theme::segment(ui, !self.three_d, "Top-down") {
                self.three_d = false;
            }
            ui.add_space(10.0);
            if self.three_d {
                if let Some(v) = self.view.as_mut() {
                    ui.checkbox(&mut v.show_model, "Model + brim");
                    ui.checkbox(&mut v.show_support, "Supports");
                    ui.checkbox(&mut v.xray, "Red spots through the part");
                    ui.add_space(6.0);
                    ui.spacing_mut().slider_width = 240.0;
                    let max = v.max_layer();
                    ui.add(egui::Slider::new(&mut v.cut, 1..=max).text("cut at layer")).on_hover_text("Hide everything above this layer to look inside");
                    if ui.button("Reset view").clicked() {
                        v.reset_view();
                        v.cut = max;
                    }
                }
            } else {
                if theme::segment(ui, self.whole, "Whole print") {
                    self.whole = true;
                }
                if theme::segment(ui, !self.whole, "One layer") {
                    self.whole = false;
                }
                ui.add_enabled_ui(!self.whole, |ui| {
                    if ui.button("<").clicked() && self.layer > 1 {
                        self.layer -= 1;
                    }
                    ui.spacing_mut().slider_width = 300.0;
                    ui.add(egui::Slider::new(&mut self.layer, 1..=n).text("layer"));
                    if ui.button(">").clicked() && self.layer < n {
                        self.layer += 1;
                    }
                });
                if !self.whole {
                    if let Some(l) = g.layer(self.layer) {
                        ui.label(
                            RichText::new(format!(
                                "z {} mm  |  supports {} mm2  |  over nothing {} mm2",
                                trim_float(l.z, 2),
                                trim_float(l.support_area, 0),
                                trim_float(l.unsupported_area, 0)
                            ))
                            .color(MUTED),
                        );
                    }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            theme::chip(ui, SOLID, "model");
            theme::chip(ui, BRIM, "brim");
            theme::chip(ui, SUPPORT, "support");
            theme::chip(ui, INTERFACE, "support interface");
            theme::chip(ui, AIR, "printed over nothing");
            if self.three_d || !self.whole {
                theme::chip(ui, AIR_BRIDGE, "over nothing, as a bridge");
            }
            if !self.three_d && !self.whole {
                theme::chip(ui, OVERHANG, "slicer overhang wall");
                theme::chip(ui, BELOW, "layer below");
            }
            ui.add_space(8.0);
            let hint = if self.three_d { "Drag to rotate  |  scroll to zoom  |  right-drag or Shift-drag to pan  |  double-click to reset" } else { "Hover for position and object name" };
            ui.label(RichText::new(hint).color(MUTED).small());
        });
        ui.add_space(4.0);

        let key = (self.layer, self.whole);
        if !self.three_d && (self.tex.is_none() || self.tex_key != key) {
            let img = self.render(g);
            self.tex = Some(ui.ctx().load_texture("geomap", img, egui::TextureOptions::NEAREST));
            self.tex_key = key;
        }

        let [x0, y0, x1, y1] = g.extent;
        let (cw, ch) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        let avail = ui.available_width();
        let side_width = 330.0f32.min(avail * 0.32);
        let view_w = (avail - side_width - 20.0).max(300.0);
        let mut jump: Option<u32> = None;
        let three_d = self.three_d;
        ui.horizontal_top(|ui| {
            if three_d {
                if let Some(v) = self.view.as_mut() {
                    egui::Frame::none().rounding(8.0).fill(BG).show(ui, |ui| {
                        v.ui(ui, g, egui::vec2(view_w, height));
                    });
                }
            } else if let Some(tex) = &self.tex {
                let scale = (view_w / cw).min(height / ch).clamp(1.0, 10.0);
                let size = egui::vec2(cw * scale, ch * scale);
                ui.allocate_ui(egui::vec2(view_w, height), |ui| {
                    let resp = ui.add(egui::Image::new((tex.id(), size)).sense(egui::Sense::hover()));
                    if let Some(pos) = resp.hover_pos() {
                        let rel = pos - resp.rect.min;
                        let xm = (x0 as f64 + (rel.x / scale) as f64) * CELL;
                        let ym = (y1 as f64 + 1.0 - (rel.y / scale) as f64) * CELL;
                        let mut tip = format!("X {} Y {} mm", trim_float(xm, 0), trim_float(ym, 0));
                        let names: Vec<&str> = a.meta.object_boxes.iter().filter(|(_, b)| xm >= b[0] && xm <= b[2] && ym >= b[1] && ym <= b[3]).map(|(n, _)| n.as_str()).collect();
                        if !names.is_empty() {
                            tip.push_str(&format!("\n{}", names.join(" / ")));
                        }
                        resp.on_hover_text_at_pointer(tip);
                    }
                });
            }
            ui.vertical(|ui| {
                ui.set_width(side_width);
                ui.label(RichText::new("Area per layer").strong());
                let sup: Vec<[f64; 2]> = g.layers.iter().map(|l| [l.layer as f64, l.support_area]).collect();
                let air: Vec<[f64; 2]> = g.layers.iter().map(|l| [l.layer as f64, l.unsupported_area]).collect();
                let cur = self.layer as f64;
                let show_cursor = !three_d && !self.whole;
                let resp = Plot::new("geo_area")
                    .height(150.0)
                    .allow_scroll(false)
                    .allow_zoom(false)
                    .allow_drag(false)
                    .allow_boxed_zoom(false)
                    .show_axes([true, true])
                    .show(ui, |p| {
                        p.line(Line::new(PlotPoints::from(sup)).color(SUPPORT).name("support mm2"));
                        p.line(Line::new(PlotPoints::from(air)).color(AIR).width(2.0_f32).name("over nothing mm2"));
                        if show_cursor {
                            p.vline(VLine::new(cur).color(Color32::WHITE));
                        }
                        if p.response().clicked() {
                            p.pointer_coordinate().map(|c| c.x.round().max(1.0) as u32)
                        } else {
                            None
                        }
                    });
                if let Some(l) = resp.inner {
                    jump = Some(l);
                }
                ui.label(RichText::new("Blue: support area. Red: area over nothing. Click a layer to go there.").color(MUTED).small());
                ui.add_space(8.0);
                let serious = g.serious();
                if serious.is_empty() {
                    ui.label(RichText::new("Nothing sizeable is printed over thin air.").color(theme::GREEN));
                } else {
                    ui.label(RichText::new(format!("Printed over nothing ({})", serious.len())).strong());
                    egui::ScrollArea::vertical().id_salt("patches").max_height((height - 260.0).max(120.0)).show(ui, |ui| {
                        for p in serious.iter().take(80) {
                            let col = if p.severe() { theme::RED } else { theme::AMBER };
                            let text = format!(
                                "Layer {}  |  {} mm2  |  reaches {} mm{}",
                                p.layer,
                                trim_float(p.area, 0),
                                trim_float(p.reach, 0),
                                if p.mostly_bridge() { "  |  bridge" } else { "  |  NOT a bridge" }
                            );
                            if ui.add(egui::Button::new(RichText::new(text).small().color(col))).on_hover_text("Cut the model open at this layer").clicked() {
                                jump = Some(p.layer);
                            }
                        }
                    });
                }
            });
        });
        if let Some(l) = jump {
            self.layer = l.clamp(1, n);
            self.whole = false;
            if let Some(v) = self.view.as_mut() {
                v.cut = l.clamp(1, v.max_layer());
            }
        }
    }
}
