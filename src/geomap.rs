//! Top-down picture of the plate: model, supports, interface, and whatever is
//! printed over thin air, for the whole print or one layer at a time.

use crate::analysis::{trim_float, Analysis};
use crate::geometry::{Geometry, CELL};
use eframe::egui::{self, Color32, RichText};
use egui_plot::{Line, Plot, PlotPoints, VLine};

const BG: Color32 = Color32::from_rgb(22, 24, 28);
const BELOW: Color32 = Color32::from_rgb(58, 64, 76);
const SOLID: Color32 = Color32::from_rgb(150, 156, 168);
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
        // Start on the worst spot if there is one.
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

    pub fn ui(&mut self, ui: &mut egui::Ui, a: &Analysis) {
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
        ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(self.three_d, "3D").on_hover_text("Rotatable 3D view of the print").clicked() {
                self.three_d = true;
            }
            if ui.selectable_label(!self.three_d, "Top-down map").clicked() {
                self.three_d = false;
            }
            ui.separator();
            if self.three_d {
                if let Some(v) = self.view.as_mut() {
                    ui.checkbox(&mut v.show_model, "Model");
                    ui.checkbox(&mut v.show_support, "Supports");
                    ui.checkbox(&mut v.xray, "See red spots through the part");
                    ui.spacing_mut().slider_width = 260.0;
                    let max = v.max_layer();
                    ui.add(egui::Slider::new(&mut v.cut, 1..=max).text("cut at layer")).on_hover_text("Hide everything above this layer to look inside");
                    if ui.button("-").clicked() {
                        v.zoom = (v.zoom / 1.25).max(0.4);
                    }
                    if ui.button("+").clicked() {
                        v.zoom = (v.zoom * 1.25).min(12.0);
                    }
                    ui.label(RichText::new("Drag to rotate, Ctrl + scroll or +/- to zoom, double-click to reset.").weak().small());
                }
            }
        });
        ui.add_enabled_ui(!self.three_d, |ui| ui.horizontal_wrapped(|ui| {
            if ui.selectable_label(self.whole, "Whole print").on_hover_text("Everything stacked: every place that ever has supports, and every place ever printed over nothing").clicked() {
                self.whole = true;
            }
            if ui.selectable_label(!self.whole, "One layer").clicked() {
                self.whole = false;
            }
            ui.add_enabled_ui(!self.whole, |ui| {
                if ui.button("<").clicked() && self.layer > 1 {
                    self.layer -= 1;
                }
                ui.spacing_mut().slider_width = 320.0;
                ui.add(egui::Slider::new(&mut self.layer, 1..=n).text("layer"));
                if ui.button(">").clicked() && self.layer < n {
                    self.layer += 1;
                }
            });
            if !self.whole {
                if let Some(l) = g.layer(self.layer) {
                    ui.label(RichText::new(format!(
                        "z {} mm | supports {} mm2 | over nothing {} mm2 | slicer overhang walls {} mm2",
                        trim_float(l.z, 2),
                        trim_float(l.support_area, 0),
                        trim_float(l.unsupported_area, 0),
                        trim_float(l.overhang_wall_area, 0)
                    ))
                    .weak());
                }
            }
        }));
        ui.horizontal_wrapped(|ui| {
            let chip = |ui: &mut egui::Ui, c: Color32, t: &str| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2.0, c);
                ui.label(RichText::new(t).small());
            };
            chip(ui, SOLID, "model");
            chip(ui, SUPPORT, "support");
            chip(ui, INTERFACE, "support interface");
            chip(ui, AIR, "printed over nothing");
            if self.three_d || !self.whole {
                chip(ui, AIR_BRIDGE, "over nothing, printed as a bridge");
            }
            if !self.three_d && !self.whole {
                chip(ui, OVERHANG, "wall the slicer marked as overhang");
                chip(ui, BELOW, "the layer below");
            }
        });

        let key = (self.layer, self.whole);
        if self.tex.is_none() || self.tex_key != key {
            let img = self.render(g);
            self.tex = Some(ui.ctx().load_texture("geomap", img, egui::TextureOptions::NEAREST));
            self.tex_key = key;
        }

        let [x0, y0, x1, y1] = g.extent;
        let (cw, ch) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        let avail = ui.available_width();
        let side_width = 420.0f32.min(avail * 0.4);
        let scale = ((avail - side_width - 24.0).max(200.0) / cw).min(560.0 / ch).clamp(1.0, 8.0);
        let mut jump: Option<u32> = None;
        let three_d = self.three_d;
        ui.horizontal_top(|ui| {
            if three_d {
                if let Some(v) = self.view.as_mut() {
                    let wide = (avail - side_width - 24.0).clamp(300.0, 1000.0);
                    v.ui(ui, egui::vec2(wide, 560.0));
                }
            } else if let Some(tex) = &self.tex {
                let size = egui::vec2(cw * scale, ch * scale);
                let resp = ui.add(egui::Image::new((tex.id(), size)).sense(egui::Sense::hover()));
                if let Some(pos) = resp.hover_pos() {
                    let rel = pos - resp.rect.min;
                    let x = x0 as f64 + (rel.x / scale) as f64;
                    let y = y1 as f64 + 1.0 - (rel.y / scale) as f64;
                    let (xm, ym) = (x * CELL, y * CELL);
                    let mut tip = format!("X {} Y {} mm", trim_float(xm, 0), trim_float(ym, 0));
                    let names: Vec<&str> = a.meta.object_boxes.iter().filter(|(_, b)| xm >= b[0] && xm <= b[2] && ym >= b[1] && ym <= b[3]).map(|(n, _)| n.as_str()).collect();
                    if !names.is_empty() {
                        tip.push_str(&format!("\n{}", names.join(" / ")));
                    }
                    resp.on_hover_text_at_pointer(tip);
                }
            }
            ui.vertical(|ui| {
                ui.set_width(side_width);
                ui.label(RichText::new("Area per layer").strong());
                let sup: Vec<[f64; 2]> = g.layers.iter().map(|l| [l.layer as f64, l.support_area]).collect();
                let air: Vec<[f64; 2]> = g.layers.iter().map(|l| [l.layer as f64, l.unsupported_area]).collect();
                let ovh: Vec<[f64; 2]> = g.layers.iter().map(|l| [l.layer as f64, l.overhang_wall_area]).collect();
                let cur = self.layer as f64;
                let whole = self.whole;
                let resp = Plot::new("geo_area")
                    .height(190.0)
                    .allow_scroll(false)
                    .allow_zoom(false)
                    .allow_drag(false)
                    .allow_boxed_zoom(false)
                    .x_axis_label("Layer (click to go there)")
                    .y_axis_label("mm2")
                    .show(ui, |p| {
                        p.line(Line::new(PlotPoints::from(sup)).color(SUPPORT).name("support"));
                        p.line(Line::new(PlotPoints::from(ovh)).color(OVERHANG).name("slicer overhang walls"));
                        p.line(Line::new(PlotPoints::from(air)).color(AIR).width(2.0_f32).name("over nothing"));
                        if !whole {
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
                ui.add_space(6.0);
                let serious = g.serious();
                if serious.is_empty() {
                    ui.label(RichText::new("No sizeable area is printed over nothing.").color(crate::viewer::GREEN));
                } else {
                    ui.label(RichText::new(format!("Printed over nothing ({})", serious.len())).strong());
                    egui::ScrollArea::vertical().id_salt("patches").max_height(300.0).show(ui, |ui| {
                        for p in serious.iter().take(60) {
                            let col = if p.severe() { crate::viewer::RED } else { crate::viewer::AMBER };
                            let text = format!(
                                "Layer {}: {} mm2, reaches {} mm{}",
                                p.layer,
                                trim_float(p.area, 0),
                                trim_float(p.reach, 0),
                                if p.mostly_bridge() { ", bridge" } else { ", NOT a bridge" }
                            );
                            if ui.add(egui::Button::new(RichText::new(text).small().color(col))).on_hover_text("Show this layer on the map").clicked() {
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
            // In 3D, cut the print open at that layer so the spot is on top.
            if let Some(v) = self.view.as_mut() {
                v.cut = l.clamp(1, v.max_layer());
            }
        }
    }
}
