//! The cooling and temperature chart.
//!
//! Zoomed out it draws, per layer, the range each output moved in (a band from
//! minimum to maximum). Zoomed in far enough it switches to the exact step
//! line built from every single change.

use crate::analysis::{Analysis, OutputKind, Phase, END_LAYER};
use crate::report::fmt_minutes;
use eframe::egui::{self, Color32, RichText, Stroke};
use egui_plot::{AxisHints, GridMark, HPlacement, Line, LineStyle, Plot, PlotPoint, PlotPoints, Polygon, Text, VLine};

/// Nozzle temperatures are drawn on the same 0-100 scale as the fans: 100 = 300 C.
const TEMP_SCALE: f64 = 3.0;
/// Below this many layers in view the exact step lines are drawn.
const DETAIL_LAYERS: f64 = 30.0;

const FILAMENT_COLOURS: [Color32; 6] = [
    Color32::from_rgb(66, 133, 244),
    Color32::from_rgb(244, 160, 0),
    Color32::from_rgb(52, 168, 83),
    Color32::from_rgb(171, 71, 188),
    Color32::from_rgb(0, 172, 193),
    Color32::from_rgb(240, 98, 146),
];

pub fn filament_colour(index: u32) -> Color32 {
    FILAMENT_COLOURS[index as usize % FILAMENT_COLOURS.len()]
}

fn output_colour(a: &Analysis, out: usize) -> Color32 {
    let o = &a.outputs[out];
    let nth = a.outputs.iter().take(out).filter(|x| x.kind == o.kind).count();
    match o.kind {
        OutputKind::Fan => [Color32::from_rgb(80, 200, 255), Color32::from_rgb(130, 220, 120), Color32::from_rgb(200, 140, 255), Color32::from_rgb(255, 130, 190), Color32::from_rgb(160, 160, 160)][nth % 5],
        OutputKind::Temp => [Color32::from_rgb(255, 120, 70), Color32::from_rgb(255, 205, 60), Color32::from_rgb(255, 80, 120), Color32::from_rgb(220, 160, 110)][nth % 4],
        OutputKind::Duct => Color32::from_rgb(180, 180, 180),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum XMode {
    Layer,
    Time,
}

struct Seg {
    x0: [f64; 2], // [layer mode, time mode]
    x1: [f64; 2],
    value: f32,
}

pub struct Timeline {
    mode: XMode,
    /// Per output: indices of its events during the print, in order.
    by_output: Vec<Vec<usize>>,
    filament_segs: Vec<Seg>,
    duct_segs: Vec<(usize, Vec<Seg>)>,
    reset: bool,
    n_layers: u32,
    total_min: f64,
    shown: Vec<bool>,
}

impl Timeline {
    pub fn new(a: &Analysis) -> Self {
        let n_layers = a.layer_count();
        let total_min = a.print_layers().map(|l| l.t_end).fold(0.0, f64::max);
        let end = [n_layers as f64 + 1.0, total_min];
        let mut by_output = vec![Vec::new(); a.outputs.len()];
        for (i, e) in a.events.iter().enumerate() {
            if e.phase == Phase::Print && e.layer >= 1 && e.layer != END_LAYER {
                by_output[e.out].push(i);
            }
        }
        let first = a.print_layers().next();
        let start = [1.0, first.map(|l| l.t_start).unwrap_or(0.0)];

        // Which filament is active, as segments between changes.
        let mut filament_segs = Vec::new();
        let mut cur = a.first_filament.or_else(|| a.changes.first().map(|c| c.from)).unwrap_or(0);
        let mut x = start;
        for c in &a.changes {
            let cx = [c.layer as f64 + c.frac as f64, c.t];
            filament_segs.push(Seg { x0: x, x1: cx, value: cur as f32 });
            cur = c.to;
            x = cx;
        }
        filament_segs.push(Seg { x0: x, x1: end, value: cur as f32 });

        // Duct state segments.
        let mut duct_segs = Vec::new();
        for (oi, o) in a.outputs.iter().enumerate() {
            if o.kind != OutputKind::Duct {
                continue;
            }
            let mut segs = Vec::new();
            let mut val = first.map(|l| l.start[oi]).unwrap_or(f32::NAN);
            let mut x = start;
            for &ei in &by_output[oi] {
                let e = &a.events[ei];
                let ex = [e.layer as f64 + e.frac as f64, e.t];
                if !val.is_nan() {
                    segs.push(Seg { x0: x, x1: ex, value: val });
                }
                val = e.new;
                x = ex;
            }
            if !val.is_nan() {
                segs.push(Seg { x0: x, x1: end, value: val });
            }
            duct_segs.push((oi, segs));
        }
        let shown = vec![true; a.outputs.len()];
        Timeline { mode: XMode::Layer, by_output, filament_segs, duct_segs, reset: true, n_layers, total_min, shown }
    }

    /// Switches the bottom axis between layer and print time.
    pub fn set_time_axis(&mut self, on: bool) {
        let want = if on { XMode::Time } else { XMode::Layer };
        if self.mode != want {
            self.mode = want;
            self.reset = true;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, a: &Analysis) {
        if self.n_layers == 0 {
            ui.label("No layers were found in this file.");
            return;
        }
        ui.horizontal(|ui| {
            ui.label("Bottom axis:");
            if ui.selectable_label(self.mode == XMode::Layer, "Layer").clicked() && self.mode != XMode::Layer {
                self.mode = XMode::Layer;
                self.reset = true;
            }
            if ui.selectable_label(self.mode == XMode::Time, "Print time").clicked() && self.mode != XMode::Time {
                self.mode = XMode::Time;
                self.reset = true;
            }
            if ui.button("Show whole print").clicked() {
                self.reset = true;
            }
            ui.label(RichText::new("Ctrl + scroll or right-drag a box to zoom, drag to pan, double-click to reset. Click a legend entry to hide a line.").color(crate::theme::MUTED).small());
        });
        ui.label(
            RichText::new("Zoomed out: each band is the range a value moved in during that layer. Zoom in to about 30 layers to see every single change. Left scale: fan %. Right scale: nozzle temperature.")
                .color(crate::theme::MUTED)
                .small(),
        );

        // Our own legend: tick boxes above the chart, so nothing covers the lines.
        ui.horizontal_wrapped(|ui| {
            for (oi, o) in a.outputs.iter().enumerate() {
                if o.kind == OutputKind::Duct {
                    continue;
                }
                let col = output_colour(a, oi);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 4.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 1.0, col);
                ui.checkbox(&mut self.shown[oi], RichText::new(&o.label).small());
            }
            ui.label(RichText::new("| strips under the chart: active filament, duct state | dashed lines: filament changes (yellow = support/model switch)").color(crate::theme::MUTED).small());
        });

        let m = if self.mode == XMode::Layer { 0 } else { 1 };
        let layers: Vec<&crate::analysis::LayerStat> = a.print_layers().collect();
        let layer_x = |l: &crate::analysis::LayerStat| -> (f64, f64) {
            if m == 0 {
                (l.layer as f64, l.layer as f64 + 1.0)
            } else {
                (l.t_start, l.t_end.max(l.t_start))
            }
        };
        let full = if m == 0 { (1.0, self.n_layers as f64 + 1.0) } else { (layers.first().map(|l| l.t_start).unwrap_or(0.0), self.total_min.max(1.0)) };

        let hover_layers = layers.clone();
        let time_mode = m == 1;
        let fmt = move |_name: &str, p: &PlotPoint| -> String {
            let l = if time_mode {
                hover_layers.iter().find(|l| p.x >= l.t_start && p.x < l.t_end).or(hover_layers.last())
            } else {
                hover_layers.iter().find(|l| l.layer as f64 <= p.x && p.x < l.layer as f64 + 1.0)
            };
            let l = match l {
                Some(l) => l,
                None => return String::new(),
            };
            let mut s = format!("Layer {}  (z {} mm)\n{} - {}", l.layer, crate::analysis::trim_float(l.z, 2), fmt_minutes(l.t_start), fmt_minutes(l.t_end));
            let fil: Vec<String> = l.filaments.iter().map(|f| a.filament_name(*f)).collect();
            if !fil.is_empty() {
                s.push_str(&format!("\nFilament: {}", fil.join(" + ")));
            }
            for (i, o) in a.outputs.iter().enumerate() {
                if l.min[i].is_nan() {
                    continue;
                }
                if l.min[i] == l.max[i] {
                    s.push_str(&format!("\n{}: {}", o.label, o.fmt(l.min[i])));
                } else {
                    s.push_str(&format!("\n{}: {} to {}", o.label, o.fmt(l.min[i]), o.fmt(l.max[i])));
                }
            }
            s
        };

        let x_label = if m == 0 { "Layer" } else { "Print time" };
        let mut plot = Plot::new("timeline")
            .height(430.0)
            .allow_scroll(false)
            .allow_zoom([true, false])
            .allow_drag([true, false])
            .allow_boxed_zoom(true)
            .include_y(-26.0)
            .include_y(106.0)
            .x_axis_label(x_label)
            .label_formatter(fmt)
            .custom_y_axes(vec![
                AxisHints::new_y().label("Fan speed %").formatter(|mark: GridMark, _r: &std::ops::RangeInclusive<f64>| if (0.0..=100.0).contains(&mark.value) { format!("{:.0}%", mark.value) } else { String::new() }),
                AxisHints::new_y().label("Nozzle C").placement(HPlacement::Right).formatter(|mark: GridMark, _r: &std::ops::RangeInclusive<f64>| if (0.0..=100.0).contains(&mark.value) { format!("{:.0} C", mark.value * TEMP_SCALE) } else { String::new() }),
            ]);
        if m == 1 {
            plot = plot.x_axis_formatter(|mark: GridMark, _r: &std::ops::RangeInclusive<f64>| fmt_minutes(mark.value.max(0.0)));
        } else {
            plot = plot.x_axis_formatter(|mark: GridMark, _r: &std::ops::RangeInclusive<f64>| if mark.value.fract() == 0.0 && mark.value >= 1.0 { format!("{:.0}", mark.value) } else { String::new() });
        }
        if self.reset {
            plot = plot.reset();
        }
        let reset = self.reset;
        self.reset = false;

        plot.show(ui, |pui| {
            if reset {
                pui.set_plot_bounds(egui_plot::PlotBounds::from_min_max([full.0, -26.0], [full.1, 106.0]));
            }
            let b = pui.plot_bounds();
            let (vx0, vx1) = (b.min()[0], b.max()[0]);
            // How many layers are in view decides between bands and exact lines.
            let in_view = layers.iter().filter(|l| {
                let (x0, x1) = layer_x(l);
                x1 >= vx0 && x0 <= vx1
            }).count() as f64;
            let detail = in_view <= DETAIL_LAYERS;

            // Filament band and duct strip under the chart.
            for s in &self.filament_segs {
                let idx = s.value as u32;
                let col = filament_colour(idx);
                rect(pui, s.x0[m], s.x1[m], -12.0, -3.0, col.gamma_multiply(0.85), &format!("Filament {}", a.filament_name(idx)));
                let mid = (s.x0[m].max(vx0) + s.x1[m].min(vx1)) / 2.0;
                if (s.x1[m].min(vx1) - s.x0[m].max(vx0)) > (vx1 - vx0) * 0.06 {
                    pui.text(Text::new(PlotPoint::new(mid, -7.5), RichText::new(a.filament_name(idx)).color(Color32::BLACK).small()));
                }
            }
            for (oi, segs) in &self.duct_segs {
                let o = &a.outputs[*oi];
                for s in segs {
                    let closed = s.value != 0.0;
                    let col = if closed { Color32::from_rgb(200, 110, 60) } else { Color32::from_rgb(70, 150, 210) };
                    let state = o.fmt(s.value);
                    rect(pui, s.x0[m], s.x1[m], -24.0, -15.0, col.gamma_multiply(0.8), &format!("{}: {}", o.label, state));
                    let mid = (s.x0[m].max(vx0) + s.x1[m].min(vx1)) / 2.0;
                    if (s.x1[m].min(vx1) - s.x0[m].max(vx0)) > (vx1 - vx0) * 0.15 {
                        pui.text(Text::new(PlotPoint::new(mid, -19.5), RichText::new(format!("{}: {}", o.label, state)).color(Color32::BLACK).small()));
                    }
                }
            }

            // Marker at every filament change.
            for c in &a.changes {
                let x = if m == 0 { c.layer as f64 + c.frac as f64 } else { c.t };
                let col = if c.crosses_support() { Color32::from_rgb(255, 214, 102) } else { Color32::from_gray(170) };
                pui.vline(VLine::new(x).color(col.gamma_multiply(0.7)).style(LineStyle::dashed_dense()).width(1.0_f32).name("Filament change"));
            }

            for (oi, o) in a.outputs.iter().enumerate() {
                if o.kind == OutputKind::Duct || !self.shown[oi] {
                    continue;
                }
                let scale = if o.kind == OutputKind::Temp { 1.0 / TEMP_SCALE } else { 1.0 };
                let col = output_colour(a, oi);
                let name = o.label.clone();
                if detail {
                    // Exact step line from the individual changes.
                    let mut pts: Vec<[f64; 2]> = Vec::new();
                    let evs = &self.by_output[oi];
                    let ex = |i: usize| {
                        let e = &a.events[evs[i]];
                        if m == 0 {
                            e.layer as f64 + e.frac as f64
                        } else {
                            e.t
                        }
                    };
                    let first_in = evs.partition_point(|&ei| {
                        let e = &a.events[ei];
                        (if m == 0 { e.layer as f64 + e.frac as f64 } else { e.t }) < vx0
                    });
                    // Value entering the view.
                    let mut val = if first_in > 0 {
                        a.events[evs[first_in - 1]].new
                    } else if let Some(&ei) = evs.first() {
                        a.events[ei].old
                    } else {
                        layers.first().map(|l| l.start[oi]).unwrap_or(f32::NAN)
                    };
                    if val.is_nan() {
                        val = layers.first().map(|l| l.start[oi]).unwrap_or(f32::NAN);
                    }
                    let left = vx0.max(full.0);
                    if !val.is_nan() {
                        pts.push([left, val as f64 * scale]);
                    }
                    let mut i = first_in;
                    while i < evs.len() && ex(i) <= vx1 {
                        let e = &a.events[evs[i]];
                        let x = ex(i);
                        if !val.is_nan() {
                            pts.push([x, val as f64 * scale]);
                        }
                        val = e.new;
                        pts.push([x, val as f64 * scale]);
                        i += 1;
                    }
                    if !val.is_nan() {
                        pts.push([vx1.min(full.1), val as f64 * scale]);
                    }
                    pui.line(Line::new(PlotPoints::from(pts)).color(col).width(2.0_f32).name(&name));
                } else {
                    // Band from minimum to maximum per layer, merged over identical neighbours.
                    let mut top: Vec<[f64; 2]> = Vec::new();
                    let mut bottom: Vec<[f64; 2]> = Vec::new();
                    let mut run: Option<(f64, f64, f32, f32)> = None;
                    let flush = |pui: &mut egui_plot::PlotUi, r: (f64, f64, f32, f32)| {
                        if r.3 > r.2 {
                            rect(pui, r.0, r.1, r.2 as f64 * scale, r.3 as f64 * scale, col.gamma_multiply(0.28), &name);
                        }
                    };
                    for l in &layers {
                        let (x0, x1) = layer_x(l);
                        let (lo, hi) = (l.min[oi], l.max[oi]);
                        if lo.is_nan() {
                            continue;
                        }
                        top.push([x0, hi as f64 * scale]);
                        top.push([x1, hi as f64 * scale]);
                        bottom.push([x0, lo as f64 * scale]);
                        bottom.push([x1, lo as f64 * scale]);
                        match run {
                            Some(r) if r.2 == lo && r.3 == hi => run = Some((r.0, x1, lo, hi)),
                            Some(r) => {
                                flush(pui, r);
                                run = Some((x0, x1, lo, hi));
                            }
                            None => run = Some((x0, x1, lo, hi)),
                        }
                    }
                    if let Some(r) = run {
                        flush(pui, r);
                    }
                    pui.line(Line::new(PlotPoints::from(top)).color(col).width(1.8_f32).name(&name));
                    pui.line(Line::new(PlotPoints::from(bottom)).color(col.gamma_multiply(0.6)).width(1.0_f32).name(&name));
                }
            }
        });
    }
}

fn rect(pui: &mut egui_plot::PlotUi, x0: f64, x1: f64, y0: f64, y1: f64, col: Color32, name: &str) {
    if x1 <= x0 {
        return;
    }
    let pts = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    pui.polygon(Polygon::new(PlotPoints::from(pts)).fill_color(col).stroke(Stroke::NONE).name(name).allow_hover(false));
}
