//! Where is the print standing on something, and where is it printed over thin air?
//!
//! Every layer is drawn onto a coarse top-down grid of the plate (1 mm cells).
//! A cell of the model is "unsupported" when nothing solid and no support is
//! within one cell of it in the layer below. This is deliberately tolerant: a
//! normal sloped overhang moves less than a cell per layer and is not flagged,
//! only near-horizontal surfaces that start in mid-air are.
//!
//! Also collected here: how much of each object touches the bed, and how
//! narrow that footprint is compared with the height of the object.

use std::collections::HashMap;

pub const CELL: f64 = 1.0;
/// Cells this far (in cells) from anything below still count as supported.
const TOLERANCE: usize = 1;
const MAX_DEPTH: u8 = 60;
/// Layer distances at which a new cell is compared with what is below it.
/// A sloped surface that steps one cell sideways every k layers is caught at that k.
const LOOK_BACK: [usize; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 15, 20];
/// Sideways step, in cells, that the comparison can resolve (one cell of tolerance plus half a cell).
const STEP_CELLS: f64 = 1.5;

/// A cell where the part grows sideways over the layers below.
#[derive(Clone, Copy, Debug)]
pub struct Overhang {
    pub x: u16,
    pub y: u16,
    /// Angle from vertical in degrees: 0 is a vertical wall, 90 a flat ceiling.
    pub angle: u8,
    /// Number of layers this step of the surface lasts.
    pub span: u8,
    /// Support material is directly underneath.
    pub supported: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    OuterWall,
    OverhangWall,
    Bridge,
    Model,
    Brim,
    Support,
    Interface,
    Ignore,
}

#[derive(Clone, Debug, Default)]
pub struct Bits {
    pub w: usize,
    pub h: usize,
    words: usize,
    pub data: Vec<u64>,
}

impl Bits {
    pub fn new(w: usize, h: usize) -> Bits {
        let words = (w + 63) / 64;
        Bits { w, h, words, data: vec![0; words * h] }
    }
    #[inline]
    pub fn set(&mut self, x: usize, y: usize) {
        if x < self.w && y < self.h {
            self.data[y * self.words + x / 64] |= 1u64 << (x % 64);
        }
    }
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        x < self.w && y < self.h && (self.data[y * self.words + x / 64] >> (x % 64)) & 1 == 1
    }
    pub fn clear(&mut self) {
        self.data.iter_mut().for_each(|v| *v = 0);
    }
    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|v| *v == 0)
    }
    pub fn count(&self) -> usize {
        self.data.iter().map(|v| v.count_ones() as usize).sum()
    }
    pub fn or_with(&mut self, o: &Bits) {
        for (a, b) in self.data.iter_mut().zip(&o.data) {
            *a |= *b;
        }
    }
    pub fn and_not(&self, o: &Bits) -> Bits {
        let mut r = self.clone();
        for (a, b) in r.data.iter_mut().zip(&o.data) {
            *a &= !*b;
        }
        r
    }
    pub fn and(&self, o: &Bits) -> Bits {
        let mut r = self.clone();
        for (a, b) in r.data.iter_mut().zip(&o.data) {
            *a &= *b;
        }
        r
    }
    /// Grows every set cell by one cell in all eight directions.
    pub fn dilate(&self) -> Bits {
        let mut horiz = Bits::new(self.w, self.h);
        for y in 0..self.h {
            let row = &self.data[y * self.words..(y + 1) * self.words];
            for i in 0..self.words {
                let mut v = row[i] | (row[i] << 1) | (row[i] >> 1);
                if i > 0 {
                    v |= row[i - 1] >> 63;
                }
                if i + 1 < self.words {
                    v |= row[i + 1] << 63;
                }
                horiz.data[y * self.words + i] = v;
            }
        }
        let mut out = horiz.clone();
        for y in 0..self.h {
            for i in 0..self.words {
                let mut v = horiz.data[y * self.words + i];
                if y > 0 {
                    v |= horiz.data[(y - 1) * self.words + i];
                }
                if y + 1 < self.h {
                    v |= horiz.data[(y + 1) * self.words + i];
                }
                out.data[y * self.words + i] = v;
            }
        }
        out
    }
    /// True when any cell within `r` cells of (x, y) is set.
    pub fn dilate_get(&self, x: usize, y: usize, r: usize) -> bool {
        for yy in y.saturating_sub(r)..=(y + r).min(self.h.saturating_sub(1)) {
            for xx in x.saturating_sub(r)..=(x + r).min(self.w.saturating_sub(1)) {
                if self.get(xx, yy) {
                    return true;
                }
            }
        }
        false
    }

    pub fn cells(&self) -> Vec<(u16, u16)> {
        let mut v = Vec::new();
        for y in 0..self.h {
            for i in 0..self.words {
                let mut word = self.data[y * self.words + i];
                while word != 0 {
                    let b = word.trailing_zeros() as usize;
                    v.push(((i * 64 + b) as u16, y as u16));
                    word &= word - 1;
                }
            }
        }
        v
    }
}

/// One connected patch of model printed over nothing, in one layer.
#[derive(Clone, Debug)]
pub struct Patch {
    pub layer: u32,
    pub z: f64,
    pub area: f64,
    pub bbox: [f64; 4],
    /// How far (mm) the patch reaches from the nearest thing underneath.
    pub reach: f64,
    /// Share of the patch the slicer printed as a bridge.
    pub bridge_share: f64,
    pub object: u32,
}

impl Patch {
    /// Worth a human look: sizeable and reaching well away from any support.
    pub fn serious(&self) -> bool {
        self.reach >= 3.0 && self.area >= 12.0
    }
    pub fn severe(&self) -> bool {
        self.reach >= 8.0 && self.area >= 60.0
    }
    pub fn mostly_bridge(&self) -> bool {
        self.bridge_share >= 0.5
    }
}

#[derive(Clone, Debug, Default)]
pub struct LayerGeo {
    pub layer: u32,
    pub z: f64,
    pub solid: Bits,
    pub support: Bits,
    pub interface: Bits,
    pub brim: Bits,
    /// (x, y, reach in cells, printed as bridge)
    pub unsupported: Vec<(u16, u16, u8, bool)>,
    pub overhang_walls: Vec<(u16, u16)>,
    pub overhangs: Vec<Overhang>,
    pub support_area: f64,
    pub unsupported_area: f64,
    pub overhang_wall_area: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Contact {
    pub object: u32,
    /// Area of the first layer of the object itself (without brim), mm2.
    pub area: f64,
    pub brim_area: f64,
    pub support_area: f64,
    /// Narrowest and widest extent of the first-layer footprint, mm.
    pub width: f64,
    pub length: f64,
    pub height: f64,
    sw: f64,
    sx: f64,
    sy: f64,
    sxx: f64,
    syy: f64,
    sxy: f64,
    mm: f64,
    brim_mm: f64,
    support_mm: f64,
}

impl Contact {
    pub fn slenderness(&self) -> f64 {
        if self.width > 0.0 {
            self.height / self.width
        } else {
            0.0
        }
    }
    pub fn risky(&self) -> bool {
        self.height >= 15.0 && (self.slenderness() >= 5.0 || (self.area > 0.0 && self.area < 60.0 && self.height >= 25.0))
    }
    pub fn very_risky(&self) -> bool {
        self.height >= 20.0 && self.slenderness() >= 10.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub w: usize,
    pub h: usize,
    pub layers: Vec<LayerGeo>,
    pub patches: Vec<Patch>,
    pub contacts: Vec<Contact>,
    /// Union over all layers, for the overview picture.
    pub all_solid: Bits,
    pub all_support: Bits,
    pub all_interface: Bits,
    pub all_brim: Bits,
    /// Deepest reach of any unsupported cell at that position (0 = none).
    pub all_unsupported: Vec<u8>,
    /// Bounding box of everything drawn, in cells: x0, y0, x1, y1 (inclusive).
    pub extent: [usize; 4],
}

impl Geometry {
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }
    pub fn serious(&self) -> Vec<&Patch> {
        self.patches.iter().filter(|p| p.serious()).collect()
    }
    /// Area (mm2) of overhang at least `min_angle` degrees from vertical: (with support under it, without).
    pub fn overhang_area(&self, min_angle: u8) -> (f64, f64) {
        let (mut with, mut without) = (0usize, 0usize);
        for l in &self.layers {
            for o in &l.overhangs {
                if o.angle >= min_angle {
                    if o.supported {
                        with += 1;
                    } else {
                        without += 1;
                    }
                }
            }
        }
        (with as f64 * CELL * CELL, without as f64 * CELL * CELL)
    }

    pub fn layer(&self, layer: u32) -> Option<&LayerGeo> {
        self.layers.iter().find(|l| l.layer == layer)
    }
}

pub struct GeoBuilder {
    w: usize,
    h: usize,
    model: Bits,
    support: Bits,
    interface: Bits,
    brim: Bits,
    bridge: Bits,
    overhang: Bits,
    loops: Vec<Vec<(f32, f32)>>,
    path: Vec<(f32, f32)>,
    path_outer: bool,
    prev_solid: Bits,
    prev_model: Bits,
    model_history: Vec<(f64, Bits)>,
    support_history: Vec<Bits>,
    object_grid: Vec<u32>,
    contacts: HashMap<u32, Contact>,
    tops: HashMap<u32, f64>,
    first_layer_height: f64,
    filament_area: f64,
    out: Geometry,
    any: bool,
}

impl GeoBuilder {
    pub fn new(bed_w: f64, bed_h: f64) -> GeoBuilder {
        let w = ((bed_w / CELL).ceil() as usize + 2).clamp(64, 600);
        let h = ((bed_h / CELL).ceil() as usize + 2).clamp(64, 600);
        GeoBuilder {
            w,
            h,
            model: Bits::new(w, h),
            support: Bits::new(w, h),
            interface: Bits::new(w, h),
            brim: Bits::new(w, h),
            bridge: Bits::new(w, h),
            overhang: Bits::new(w, h),
            loops: Vec::new(),
            path: Vec::new(),
            path_outer: false,
            prev_solid: Bits::new(w, h),
            prev_model: Bits::new(w, h),
            model_history: Vec::new(),
            support_history: Vec::new(),
            object_grid: vec![0; w * h],
            contacts: HashMap::new(),
            tops: HashMap::new(),
            first_layer_height: 0.2,
            filament_area: 2.405,
            out: Geometry { w, h, all_solid: Bits::new(w, h), all_support: Bits::new(w, h), all_interface: Bits::new(w, h), all_brim: Bits::new(w, h), all_unsupported: vec![0; w * h], extent: [usize::MAX, usize::MAX, 0, 0], ..Default::default() },
            any: false,
        }
    }

    pub fn set_first_layer(&mut self, height: f64, filament_diameter: f64) {
        if height > 0.0 {
            self.first_layer_height = height;
        }
        if filament_diameter > 0.0 {
            self.filament_area = std::f64::consts::PI * filament_diameter * filament_diameter / 4.0;
        }
    }

    fn close_path(&mut self) {
        if self.path_outer && self.path.len() >= 3 {
            self.loops.push(std::mem::take(&mut self.path));
        } else {
            self.path.clear();
        }
        self.path_outer = false;
    }

    /// A move without extrusion ends whatever wall loop was being traced.
    pub fn travel(&mut self) {
        if !self.path.is_empty() {
            self.close_path();
        }
    }

    /// One extruding move from (x0, y0) to (x1, y1).
    #[allow(clippy::too_many_arguments)]
    pub fn extrude(&mut self, kind: Kind, object: u32, layer: u32, z: f64, x0: f64, y0: f64, x1: f64, y1: f64, e_mm: f64) {
        if kind == Kind::Ignore {
            self.travel();
            return;
        }
        self.any = true;
        let len = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        // Rasterise.
        let steps = (len / (CELL * 0.5)).ceil().max(1.0) as usize;
        let first_layer = layer == 1;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let fx = x0 + (x1 - x0) * t;
            let fy = y0 + (y1 - y0) * t;
            if fx < 0.0 || fy < 0.0 {
                continue;
            }
            let (cx, cy) = ((fx / CELL) as usize, (fy / CELL) as usize);
            match kind {
                Kind::Support => self.support.set(cx, cy),
                Kind::Interface => {
                    self.support.set(cx, cy);
                    self.interface.set(cx, cy);
                }
                Kind::Brim => self.brim.set(cx, cy),
                _ => {
                    self.model.set(cx, cy);
                    if kind == Kind::Bridge {
                        self.bridge.set(cx, cy);
                    }
                    if kind == Kind::OverhangWall {
                        self.overhang.set(cx, cy);
                    }
                    if object != 0 && cx < self.w && cy < self.h {
                        self.object_grid[cy * self.w + cx] = object;
                    }
                }
            }
        }
        // Wall loops, for filling the inside of the part.
        match kind {
            Kind::OuterWall | Kind::OverhangWall => {
                if self.path.is_empty() {
                    self.path.push((x0 as f32, y0 as f32));
                }
                self.path.push((x1 as f32, y1 as f32));
                if kind == Kind::OuterWall {
                    self.path_outer = true;
                }
            }
            _ => self.travel(),
        }
        // Bed contact and height per object.
        if object != 0 {
            let is_model = !matches!(kind, Kind::Support | Kind::Interface | Kind::Brim);
            if is_model {
                let top = self.tops.entry(object).or_insert(0.0);
                if z > *top {
                    *top = z;
                }
            }
            if first_layer {
                let c = self.contacts.entry(object).or_insert_with(|| Contact { object, ..Default::default() });
                match kind {
                    Kind::Brim => c.brim_mm += e_mm,
                    Kind::Support | Kind::Interface => c.support_mm += e_mm,
                    _ => {
                        c.mm += e_mm;
                        let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                        let w = len.max(0.01);
                        c.sw += w;
                        c.sx += w * mx;
                        c.sy += w * my;
                        c.sxx += w * (mx * mx + (x1 - x0).powi(2) / 12.0);
                        c.syy += w * (my * my + (y1 - y0).powi(2) / 12.0);
                        c.sxy += w * (mx * my + (x1 - x0) * (y1 - y0) / 12.0);
                    }
                }
            }
        }
    }

    fn fill_loops(&self) -> Bits {
        let mut out = Bits::new(self.w, self.h);
        if self.loops.is_empty() {
            return out;
        }
        let mut rows: Vec<Vec<f32>> = vec![Vec::new(); self.h];
        for lp in &self.loops {
            let n = lp.len();
            for i in 0..n {
                let (ax, ay) = lp[i];
                let (bx, by) = lp[(i + 1) % n];
                if ay == by {
                    continue;
                }
                let (lo, hi) = if ay < by { (ay, by) } else { (by, ay) };
                // Rows whose centre line (y + 0.5) lies in [lo, hi).
                let r0 = ((lo as f64 / CELL - 0.5).ceil().max(0.0)) as usize;
                let r1 = ((hi as f64 / CELL - 0.5).ceil().max(0.0)) as usize;
                for r in r0..r1.min(self.h) {
                    let yc = (r as f32 + 0.5) * CELL as f32;
                    let t = (yc - ay) / (by - ay);
                    rows[r].push(ax + t * (bx - ax));
                }
            }
        }
        for (r, xs) in rows.iter_mut().enumerate() {
            if xs.len() < 2 {
                continue;
            }
            xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            for pair in xs.chunks(2) {
                if pair.len() < 2 {
                    break;
                }
                let c0 = ((pair[0] as f64 / CELL - 0.5).ceil().max(0.0)) as usize;
                let c1 = ((pair[1] as f64 / CELL - 0.5).floor()) as i64;
                let mut c = c0;
                while (c as i64) <= c1 && c < self.w {
                    out.set(c, r);
                    c += 1;
                }
            }
        }
        out
    }

    /// Called when a layer is complete.
    pub fn end_layer(&mut self, layer: u32, z: f64) {
        self.travel();
        if layer == 0 {
            self.reset_layer();
            return;
        }
        let mut solid = self.fill_loops();
        solid.or_with(&self.model);

        let mut lg = LayerGeo { layer, z, ..Default::default() };
        if layer > 1 && !self.model.is_empty() {
            let mut below = self.prev_solid.clone();
            for s in &self.support_history {
                below.or_with(s);
            }
            let mut near = below.clone();
            for _ in 0..TOLERANCE {
                near = near.dilate();
            }
            let unsupported = self.model.and_not(&near);
            if !unsupported.is_empty() {
                // Reach: how many cells away from anything underneath.
                let mut depth: HashMap<(u16, u16), u8> = HashMap::new();
                let mut front = near;
                let mut remaining = unsupported.clone();
                let mut d: u8 = 1;
                while !remaining.is_empty() && d < MAX_DEPTH {
                    front = front.dilate();
                    let hit = remaining.and(&front);
                    for c in hit.cells() {
                        depth.insert(c, d);
                    }
                    remaining = remaining.and_not(&front);
                    d += 1;
                }
                for c in remaining.cells() {
                    depth.insert(c, MAX_DEPTH);
                }
                // Connected patches.
                let mut seen: HashMap<(u16, u16), bool> = HashMap::new();
                for start in unsupported.cells() {
                    if seen.contains_key(&start) {
                        continue;
                    }
                    let mut stack = vec![start];
                    seen.insert(start, true);
                    let (mut n, mut nb, mut maxd) = (0usize, 0usize, 0u8);
                    let mut bb = [start.0, start.1, start.0, start.1];
                    let mut objs: HashMap<u32, usize> = HashMap::new();
                    while let Some((x, y)) = stack.pop() {
                        n += 1;
                        let dd = *depth.get(&(x, y)).unwrap_or(&1);
                        let is_bridge = self.bridge.get(x as usize, y as usize);
                        if is_bridge {
                            nb += 1;
                        }
                        maxd = maxd.max(dd);
                        bb = [bb[0].min(x), bb[1].min(y), bb[2].max(x), bb[3].max(y)];
                        let o = self.object_grid[y as usize * self.w + x as usize];
                        if o != 0 {
                            *objs.entry(o).or_default() += 1;
                        }
                        lg.unsupported.push((x, y, dd, is_bridge));
                        for dy in -1i32..=1 {
                            for dx in -1i32..=1 {
                                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                                if nx < 0 || ny < 0 {
                                    continue;
                                }
                                let k = (nx as u16, ny as u16);
                                if unsupported.get(nx as usize, ny as usize) && !seen.contains_key(&k) {
                                    seen.insert(k, true);
                                    stack.push(k);
                                }
                            }
                        }
                    }
                    if n >= 3 {
                        let object = objs.into_iter().max_by_key(|(_, c)| *c).map(|(o, _)| o).unwrap_or(0);
                        self.out.patches.push(Patch {
                            layer,
                            z,
                            area: n as f64 * CELL * CELL,
                            bbox: [bb[0] as f64 * CELL, bb[1] as f64 * CELL, (bb[2] as f64 + 1.0) * CELL, (bb[3] as f64 + 1.0) * CELL],
                            reach: maxd as f64 * CELL + (TOLERANCE as f64 * CELL),
                            bridge_share: nb as f64 / n as f64,
                            object,
                        });
                    }
                }
                lg.unsupported_area = lg.unsupported.len() as f64 * CELL * CELL;
                for (x, y, dd, _) in &lg.unsupported {
                    let i = *y as usize * self.w + *x as usize;
                    if self.out.all_unsupported[i] < *dd {
                        self.out.all_unsupported[i] = *dd;
                    }
                }
            }
        }
        // Overhang angle of every cell that is new in this layer.
        if layer > 1 && !solid.is_empty() {
            // Only cells that were really extruded in this layer; the filled area is for looking down, not up.
            let fresh = self.model.and_not(&self.prev_model);
            if !fresh.is_empty() {
                let mut sup_near = Bits::new(self.w, self.h);
                for s in &self.support_history {
                    sup_near.or_with(s);
                }
                let sup_near = sup_near.dilate();
                let mut left = fresh;
                let n = self.model_history.len();
                for k in LOOK_BACK {
                    if k > n || left.is_empty() {
                        break;
                    }
                    let (zk, below) = &self.model_history[n - k];
                    let over = left.and_not(below);
                    if over.is_empty() {
                        continue;
                    }
                    let rise = (z - zk).max(0.01);
                    let angle = (STEP_CELLS * CELL / rise).atan().to_degrees().round().clamp(0.0, 90.0) as u8;
                    for (x, y) in over.cells() {
                        // Nothing at all nearby below: a flat ceiling.
                        let flat = k == 1 && !self.prev_solid.dilate_get(x as usize, y as usize, 2);
                        lg.overhangs.push(Overhang { x, y, angle: if flat { 90 } else { angle }, span: k.min(255) as u8, supported: sup_near.get(x as usize, y as usize) });
                    }
                    left = left.and_not(&over);
                }
            }
        }
        lg.overhang_walls = self.overhang.cells();
        lg.overhang_wall_area = lg.overhang_walls.len() as f64 * CELL * CELL;
        lg.support_area = self.support.count() as f64 * CELL * CELL;

        self.out.all_solid.or_with(&solid);
        self.out.all_support.or_with(&self.support);
        self.out.all_interface.or_with(&self.interface);
        self.out.all_brim.or_with(&self.brim);
        lg.brim = self.brim.clone();
        lg.solid = solid.clone();
        lg.support = self.support.clone();
        lg.interface = self.interface.clone();
        self.out.layers.push(lg);

        // Model only (no supports), grown by one cell, for the overhang comparison of later layers.
        let model_only = solid.and_not(&self.support);
        self.model_history.push((z, model_only.dilate()));
        if self.model_history.len() > 20 {
            self.model_history.remove(0);
        }
        self.prev_model = model_only;
        self.prev_solid = solid;
        self.support_history.push(self.support.clone());
        if self.support_history.len() > 3 {
            self.support_history.remove(0);
        }
        self.reset_layer();
    }

    fn reset_layer(&mut self) {
        self.model.clear();
        self.support.clear();
        self.interface.clear();
        self.brim.clear();
        self.bridge.clear();
        self.overhang.clear();
        self.loops.clear();
        self.path.clear();
        self.path_outer = false;
        self.object_grid.iter_mut().for_each(|v| *v = 0);
    }

    pub fn finish(mut self) -> Geometry {
        if !self.any {
            return Geometry::default();
        }
        // Extent of everything, for cropping the picture.
        let mut ext = [usize::MAX, usize::MAX, 0usize, 0usize];
        let mut all = self.out.all_solid.clone();
        all.or_with(&self.out.all_support);
        all.or_with(&self.out.all_brim);
        for (x, y) in all.cells() {
            let (x, y) = (x as usize, y as usize);
            ext = [ext[0].min(x), ext[1].min(y), ext[2].max(x), ext[3].max(y)];
        }
        if ext[0] == usize::MAX {
            ext = [0, 0, self.w - 1, self.h - 1];
        }
        let m = 4;
        self.out.extent = [ext[0].saturating_sub(m), ext[1].saturating_sub(m), (ext[2] + m).min(self.w - 1), (ext[3] + m).min(self.h - 1)];

        let mut contacts: Vec<Contact> = self.contacts.into_values().collect();
        for c in &mut contacts {
            let k = self.filament_area / self.first_layer_height;
            c.area = c.mm * k;
            c.brim_area = c.brim_mm * k;
            c.support_area = c.support_mm * k;
            c.height = self.tops.get(&c.object).copied().unwrap_or(0.0);
            if c.sw > 0.0 {
                let (mx, my) = (c.sx / c.sw, c.sy / c.sw);
                let vxx = (c.sxx / c.sw - mx * mx).max(0.0);
                let vyy = (c.syy / c.sw - my * my).max(0.0);
                let vxy = c.sxy / c.sw - mx * my;
                let tr = vxx + vyy;
                let det = vxx * vyy - vxy * vxy;
                let disc = (tr * tr / 4.0 - det).max(0.0).sqrt();
                let (l1, l2) = (tr / 2.0 + disc, (tr / 2.0 - disc).max(0.0));
                // A uniformly filled strip of width w has variance w^2 / 12 across it.
                c.length = (12.0 * l1).sqrt();
                c.width = (12.0 * l2).sqrt().max(0.4);
            }
        }
        contacts.retain(|c| c.mm > 0.0);
        contacts.sort_by(|a, b| b.slenderness().partial_cmp(&a.slenderness()).unwrap_or(std::cmp::Ordering::Equal));
        self.out.contacts = contacts;
        self.out.patches.sort_by(|a, b| (b.reach * b.area.sqrt()).partial_cmp(&(a.reach * a.area.sqrt())).unwrap_or(std::cmp::Ordering::Equal));
        self.out
    }
}

/// Splits an arc move into short straight pieces. `i`, `j` are the centre offsets.
pub fn arc_points(x0: f64, y0: f64, x1: f64, y1: f64, i: f64, j: f64, clockwise: bool) -> Vec<(f64, f64)> {
    let (cx, cy) = (x0 + i, y0 + j);
    let r = (i * i + j * j).sqrt();
    if r < 1e-6 || r > 2000.0 {
        return vec![(x1, y1)];
    }
    let a0 = (y0 - cy).atan2(x0 - cx);
    let mut a1 = (y1 - cy).atan2(x1 - cx);
    let two_pi = std::f64::consts::TAU;
    if clockwise {
        while a1 >= a0 {
            a1 -= two_pi;
        }
    } else {
        while a1 <= a0 {
            a1 += two_pi;
        }
    }
    let sweep = a1 - a0;
    let n = ((sweep.abs() * r) / 1.0).ceil().clamp(1.0, 720.0) as usize;
    let mut pts = Vec::with_capacity(n);
    for k in 1..n {
        let a = a0 + sweep * (k as f64 / n as f64);
        pts.push((cx + r * a.cos(), cy + r * a.sin()));
    }
    pts.push((x1, y1));
    pts
}
