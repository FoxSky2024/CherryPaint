//! Herramientas: formas, selección, relleno, transformación, filtros e importación.

use crate::color::{mul255, over, Rgba};
use crate::doc::{new_tile, Doc, Layer, TILE};
use crate::engine::Engine;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Brush,
    Line,
    Rect,
    Ellipse,
    Fill,
    LassoFill,
    SelectRect,
    SelectLasso,
    Wand,
    Move,
}

impl Mode {
    pub const ALL: [Mode; 10] = [
        Mode::Brush,
        Mode::Line,
        Mode::Rect,
        Mode::Ellipse,
        Mode::Fill,
        Mode::LassoFill,
        Mode::SelectRect,
        Mode::SelectLasso,
        Mode::Wand,
        Mode::Move,
    ];

    pub fn is_shape(self) -> bool {
        matches!(self, Mode::Line | Mode::Rect | Mode::Ellipse)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    Invert,
    Grayscale,
    /// De -1 (negro) a 1 (blanco).
    Brightness,
    /// De -1 a 1.
    Contrast,
    /// De -1 (sin color) a 1.
    Saturation,
    /// La cantidad es el radio en píxeles.
    Blur,
}

impl Filter {
    pub const ALL: [Filter; 6] = [
        Filter::Invert,
        Filter::Grayscale,
        Filter::Brightness,
        Filter::Contrast,
        Filter::Saturation,
        Filter::Blur,
    ];
}

/// Contorno de una forma como lista de puntos.
pub(crate) fn outline(mode: Mode, a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    match mode {
        Mode::Rect => vec![a, (b.0, a.1), b, (a.0, b.1), a],
        Mode::Ellipse => {
            let (cx, cy) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let (rx, ry) = ((b.0 - a.0).abs() / 2.0, (b.1 - a.1).abs() / 2.0);
            let n = ((rx.max(ry) * 0.7) as usize).clamp(48, 720);
            (0..=n)
                .map(|i| {
                    let (sin, cos) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
                    (cx + rx * cos, cy + ry * sin)
                })
                .collect()
        }
        _ => vec![a, b],
    }
}

/// Máscara del tamaño del lienzo con el interior de un polígono (regla par-impar).
fn polygon_mask(w: u32, h: u32, points: &[(f32, f32)]) -> Vec<u8> {
    let mut mask = vec![0u8; w as usize * h as usize];
    let mut xs = Vec::new();
    for y in 0..h {
        let cy = y as f32 + 0.5;
        xs.clear();
        for (i, &a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            if (a.1 <= cy) != (b.1 <= cy) {
                xs.push(a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.chunks_exact(2) {
            let from = (pair[0] - 0.5).ceil().clamp(0.0, w as f32) as usize;
            let to = (pair[1] - 0.5).ceil().clamp(0.0, w as f32) as usize;
            let row = y as usize * w as usize;
            mask[row + from..row + to.max(from)].fill(255);
        }
    }
    mask
}

/// Zona conectada a (x, y) cuyo color se parece al del punto de partida.
fn flood(w: u32, h: u32, x: u32, y: u32, tolerance: u8, color_at: impl Fn(u32, u32) -> Rgba) -> Vec<u8> {
    let target = color_at(x, y);
    let close = |p: Rgba| (0..4).all(|c| p[c].abs_diff(target[c]) <= tolerance);
    let mut mask = vec![0u8; w as usize * h as usize];
    let index = |x: u32, y: u32| y as usize * w as usize + x as usize;
    let mut stack = vec![(x, y)];
    while let Some((x, y)) = stack.pop() {
        if mask[index(x, y)] != 0 || !close(color_at(x, y)) {
            continue;
        }
        let free = |mask: &[u8], x: u32| mask[index(x, y)] == 0 && close(color_at(x, y));
        let (mut left, mut right) = (x, x);
        while left > 0 && free(&mask, left - 1) {
            left -= 1;
        }
        while right + 1 < w && free(&mask, right + 1) {
            right += 1;
        }
        mask[index(left, y)..=index(right, y)].fill(255);
        for ny in [y.checked_sub(1), (y + 1 < h).then_some(y + 1)].into_iter().flatten() {
            // Basta una semilla por cada tramo contiguo de la fila vecina.
            let mut inside = false;
            for nx in left..=right {
                let open = mask[index(nx, ny)] == 0 && close(color_at(nx, ny));
                if open && !inside {
                    stack.push((nx, ny));
                }
                inside = open;
            }
        }
    }
    mask
}

/// Caja [x0, y0, x1, y1) de los píxeles que cumplen la condición dentro de `area`.
fn tight_box(area: [u32; 4], keep: impl Fn(u32, u32) -> bool) -> Option<[u32; 4]> {
    let mut found: Option<[u32; 4]> = None;
    for y in area[1]..area[3] {
        for x in area[0]..area[2] {
            if keep(x, y) {
                let b = found.get_or_insert([x, y, x + 1, y + 1]);
                *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    found
}

/// Caja de los bloques con pintura de una capa.
fn tile_box(doc: &Doc, layer: &Layer) -> Option<[u32; 4]> {
    let mut found: Option<[u32; 4]> = None;
    for (i, _) in layer.tiles.iter().enumerate().filter(|(_, t)| t.is_some()) {
        let (x, y) = ((i as u32 % doc.cols) * TILE, (i as u32 / doc.cols) * TILE);
        let n = [x, y, (x + TILE).min(doc.width), (y + TILE).min(doc.height)];
        found = Some(found.map_or(n, |a| [a[0].min(n[0]), a[1].min(n[1]), a[2].max(n[2]), a[3].max(n[3])]));
    }
    found
}

fn box_blur(buf: &mut [Rgba], w: usize, h: usize, r: usize) {
    let mut line = Vec::new();
    // Una pasada por filas y otra por columnas, con suma deslizante.
    for (count, len, step, stride) in [(h, w, 1, w), (w, h, w, 1)] {
        for n in 0..count {
            line.clear();
            line.extend((0..len).map(|i| buf[n * stride + i * step]));
            let mut sum = [0u32; 4];
            let size = (2 * r + 1) as u32;
            // Fuera de la zona hay transparencia.
            for p in line.iter().take(r + 1) {
                (0..4).for_each(|c| sum[c] += p[c] as u32);
            }
            for i in 0..len {
                buf[n * stride + i * step] = sum.map(|v| ((v + size / 2) / size) as u8);
                if i + r + 1 < len {
                    (0..4).for_each(|c| sum[c] += line[i + r + 1][c] as u32);
                }
                if i >= r {
                    (0..4).for_each(|c| sum[c] -= line[i - r][c] as u32);
                }
            }
        }
    }
}

fn adjust(filter: Filter, amount: f32, p: Rgba) -> Rgba {
    let a = p[3] as f32;
    if a == 0.0 {
        return p;
    }
    // Los canales están premultiplicados: el máximo de cada uno es el alfa.
    let rgb = [p[0] as f32, p[1] as f32, p[2] as f32];
    let luma = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
    let amount = amount.clamp(-1.0, 1.0);
    let out = rgb.map(|c| match filter {
        Filter::Invert => a - c,
        Filter::Grayscale => luma,
        Filter::Brightness if amount >= 0.0 => c + (a - c) * amount,
        Filter::Brightness => c * (1.0 + amount),
        Filter::Contrast => (c - a / 2.0) * (1.0 + amount) + a / 2.0,
        Filter::Saturation => luma + (c - luma) * (1.0 + amount),
        Filter::Blur => c,
    });
    let q = out.map(|c| c.round().clamp(0.0, a) as u8);
    [q[0], q[1], q[2], p[3]]
}

impl Engine {
    // ---- Selección ----

    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    pub fn selected_at(&self, x: u32, y: u32) -> bool {
        self.selection
            .as_ref()
            .is_none_or(|m| m[y as usize * self.doc.width as usize + x as usize] != 0)
    }

    fn set_selection(&mut self, mask: Vec<u8>) {
        // Una selección vacía equivale a no tener selección.
        self.selection = mask.iter().any(|&v| v != 0).then(|| Rc::new(mask));
        self.invalidate();
    }

    pub fn deselect(&mut self) {
        self.pointer_up();
        self.selection = None;
        self.invalidate();
    }

    pub fn select_all(&mut self) {
        self.pointer_up();
        let n = self.doc.width as usize * self.doc.height as usize;
        self.set_selection(vec![255; n]);
    }

    pub fn invert_selection(&mut self) {
        self.pointer_up();
        if let Some(m) = &self.selection {
            let flipped = m.iter().map(|v| 255 - v).collect();
            self.set_selection(flipped);
        }
    }

    // ---- Edición directa de píxeles ----

    /// Cambia los píxeles seleccionados de una zona como un solo paso del historial.
    fn edit_pixels(&mut self, area: [u32; 4], mut f: impl FnMut(u32, u32, Rgba) -> Rgba) {
        let layer = self.doc.active;
        let cols = self.doc.cols;
        let mut before = Vec::new();
        for r in area[1] / TILE..area[3].div_ceil(TILE) {
            for c in area[0] / TILE..area[2].div_ceil(TILE) {
                let i = (r * cols + c) as usize;
                let (ox, oy) = (c * TILE, r * TILE);
                let original = self.doc.layers[layer].tiles[i].clone();
                let mut changed: Option<Vec<u8>> = None;
                for y in area[1].max(oy)..area[3].min(oy + TILE) {
                    for x in area[0].max(ox)..area[2].min(ox + TILE) {
                        if !self.selected_at(x, y) {
                            continue;
                        }
                        let k = (((y - oy) * TILE + (x - ox)) * 4) as usize;
                        let old: Rgba = original.as_ref().map_or([0; 4], |t| [t[k], t[k + 1], t[k + 2], t[k + 3]]);
                        let new = f(x, y, old);
                        if new != old {
                            let data = changed.get_or_insert_with(|| original.as_ref().map_or_else(|| new_tile().to_vec(), |t| t.to_vec()));
                            data[k..k + 4].copy_from_slice(&new);
                        }
                    }
                }
                if let Some(data) = changed {
                    // Un bloque que queda vacío se libera.
                    self.doc.layers[layer].tiles[i] = data.iter().any(|&v| v != 0).then(|| Rc::new(data));
                    self.mark_tile(i);
                    before.push((i, original));
                }
            }
        }
        if !before.is_empty() {
            self.record_pixels(before);
        }
    }

    fn editable(&self) -> bool {
        self.doc.layers[self.doc.active].visible
    }

    // ---- Relleno y varita ----

    fn region_at(&self, x: f32, y: f32) -> Option<Vec<u8>> {
        let (w, h) = (self.doc.width, self.doc.height);
        if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
            return None;
        }
        let layer = &self.doc.layers[self.doc.active];
        let all = self.fill_all_layers;
        Some(flood(w, h, x as u32, y as u32, self.fill_tolerance, |x, y| {
            if all {
                self.doc.composite_pixel(x, y)
            } else {
                layer.raw(self.doc.cols, x, y)
            }
        }))
    }

    /// Pinta una zona con el color y la opacidad del pincel.
    fn paint_region(&mut self, mask: &[u8], grow: bool) {
        let (w, h) = (self.doc.width, self.doc.height);
        let at = |x: u32, y: u32| mask[y as usize * w as usize + x as usize] != 0;
        let Some(mut b) = tight_box([0, 0, w, h], at) else { return };
        b = [b[0].saturating_sub(1), b[1].saturating_sub(1), (b[2] + 1).min(w), (b[3] + 1).min(h)];
        let a = (self.brush.opacity * 255.0).round() as u32;
        let c = self.color;
        let ink: Rgba = [
            mul255(c[0] as u32, a) as u8,
            mul255(c[1] as u32, a) as u8,
            mul255(c[2] as u32, a) as u8,
            a as u8,
        ];
        let lock = self.doc.layers[self.doc.active].alpha_lock;
        self.edit_pixels(b, |x, y, old| {
            if at(x, y) {
                if lock {
                    crate::engine::paint_locked(old, self_color(ink), a)
                } else {
                    over(old, ink)
                }
            } else if grow
                && !lock
                && [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)]
                    .iter()
                    .any(|&(nx, ny)| nx < w && ny < h && at(nx, ny))
            {
                // El píxel de margen va por detrás para no tapar las líneas.
                over(ink, old)
            } else {
                old
            }
        });
    }

    // ---- Final de un arrastre de herramienta ----

    pub(crate) fn finish_drag(&mut self, mode: Mode, points: &[(f32, f32)]) {
        let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
            return;
        };
        let (w, h) = (self.doc.width, self.doc.height);
        match mode {
            Mode::Fill if self.editable() => {
                if let Some(mask) = self.region_at(last.0, last.1) {
                    self.paint_region(&mask, true);
                }
            }
            Mode::Wand => match self.region_at(last.0, last.1) {
                Some(mask) => self.set_selection(mask),
                None => self.deselect(),
            },
            Mode::LassoFill if self.editable() && points.len() > 2 => {
                let mask = polygon_mask(w, h, points);
                self.paint_region(&mask, false);
            }
            Mode::SelectRect => {
                let corners = outline(Mode::Rect, first, last);
                self.set_selection(polygon_mask(w, h, &corners));
            }
            Mode::SelectLasso => self.set_selection(polygon_mask(w, h, points)),
            Mode::Move if self.editable() => {
                let (dx, dy) = ((last.0 - first.0).round(), (last.1 - first.1).round());
                if dx != 0.0 || dy != 0.0 {
                    self.remap(1.0, 0.0, (dx, dy));
                }
            }
            _ => {}
        }
    }

    // ---- Transformaciones ----

    /// Escala, gira (grados) y desplaza lo seleccionado de la capa activa.
    fn remap(&mut self, scale: f32, degrees: f32, shift: (f32, f32)) {
        let (w, h) = (self.doc.width, self.doc.height);
        let source = self.doc.layers[self.doc.active].clone();
        let cols = self.doc.cols;
        let selection = self.selection.clone();
        let chosen = |x: u32, y: u32| selection.as_ref().is_none_or(|m| m[y as usize * w as usize + x as usize] != 0);
        let Some(tiles) = tile_box(&self.doc, &source) else { return };
        let Some(content) = tight_box(tiles, |x, y| chosen(x, y) && source.raw(cols, x, y)[3] != 0) else {
            return;
        };
        let center = ((content[0] + content[2]) as f32 / 2.0, (content[1] + content[3]) as f32 / 2.0);
        let (sin, cos) = degrees.to_radians().sin_cos();
        let forward = |x: f32, y: f32| {
            let (u, v) = ((x - center.0) * scale, (y - center.1) * scale);
            (center.0 + u * cos - v * sin + shift.0, center.1 + u * sin + v * cos + shift.1)
        };
        let inverse = |x: f32, y: f32| {
            let (u, v) = (x - center.0 - shift.0, y - center.1 - shift.1);
            (center.0 + (u * cos + v * sin) / scale, center.1 + (v * cos - u * sin) / scale)
        };
        // Zona de destino: las cuatro esquinas transformadas.
        let mut to = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (x, y) in [
            (content[0], content[1]),
            (content[2], content[1]),
            (content[0], content[3]),
            (content[2], content[3]),
        ] {
            let p = forward(x as f32, y as f32);
            to = [to[0].min(p.0), to[1].min(p.1), to[2].max(p.0), to[3].max(p.1)];
        }
        let clamp = |v: f32, max: u32| v.clamp(0.0, max as f32);
        let area = [
            content[0].min(clamp(to[0].floor() - 1.0, w) as u32),
            content[1].min(clamp(to[1].floor() - 1.0, h) as u32),
            content[2].max(clamp(to[2].ceil() + 1.0, w) as u32),
            content[3].max(clamp(to[3].ceil() + 1.0, h) as u32),
        ];
        let lifted = |x: i64, y: i64| -> Rgba {
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 || !chosen(x as u32, y as u32) {
                [0; 4]
            } else {
                source.raw(cols, x as u32, y as u32)
            }
        };
        let sample = |x: f32, y: f32| -> Rgba {
            let (fx, fy) = (x - 0.5, y - 0.5);
            let (x0, y0) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - x0, fy - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let mut sum = [0.0f32; 4];
            for (dx, dy, weight) in [
                (0, 0, (1.0 - tx) * (1.0 - ty)),
                (1, 0, tx * (1.0 - ty)),
                (0, 1, (1.0 - tx) * ty),
                (1, 1, tx * ty),
            ] {
                if weight > 0.001 {
                    let p = lifted(x0 + dx, y0 + dy);
                    (0..4).for_each(|c| sum[c] += p[c] as f32 * weight);
                }
            }
            sum.map(|v| v.round().min(255.0) as u8)
        };
        // La selección se libera mientras se escribe, porque el destino puede quedar fuera.
        let moved = self.selection.take();
        self.edit_pixels(area, |x, y, old| {
            let remaining = if chosen(x, y) { [0; 4] } else { old };
            let p = inverse(x as f32 + 0.5, y as f32 + 0.5);
            over(remaining, sample(p.0, p.1))
        });
        // La selección acompaña a lo que se movió.
        self.selection = moved.map(|m| {
            let mut out = vec![0u8; m.len()];
            for y in 0..h {
                for x in 0..w {
                    let p = inverse(x as f32 + 0.5, y as f32 + 0.5);
                    if p.0 >= 0.0 && p.1 >= 0.0 && p.0 < w as f32 && p.1 < h as f32 && m[(p.1 as u32 * w + p.0 as u32) as usize] != 0 {
                        out[(y * w + x) as usize] = 255;
                    }
                }
            }
            Rc::new(out)
        });
        self.invalidate();
    }

    pub fn transform(&mut self, scale: f32, degrees: f32) {
        self.pointer_up();
        if self.editable() && scale.is_finite() && degrees.is_finite() && (scale != 1.0 || degrees != 0.0) {
            self.remap(scale.clamp(0.05, 8.0), degrees, (0.0, 0.0));
        }
    }

    /// Voltea la capa activa respecto al centro del lienzo.
    pub fn flip(&mut self, horizontal: bool) {
        self.pointer_up();
        if !self.editable() {
            return;
        }
        let (w, h, cols) = (self.doc.width, self.doc.height, self.doc.cols);
        let source = self.doc.layers[self.doc.active].clone();
        let selection = self.selection.take();
        self.edit_pixels([0, 0, w, h], |x, y, _| {
            if horizontal {
                source.raw(cols, w - 1 - x, y)
            } else {
                source.raw(cols, x, h - 1 - y)
            }
        });
        self.selection = selection;
        self.invalidate();
    }

    // ---- Filtros ----

    pub fn filter(&mut self, filter: Filter, amount: f32) {
        self.pointer_up();
        if !self.editable() || !amount.is_finite() {
            return;
        }
        let (w, h, cols) = (self.doc.width, self.doc.height, self.doc.cols);
        let source = self.doc.layers[self.doc.active].clone();
        let Some(mut area) = tile_box(&self.doc, &source) else { return };
        if filter != Filter::Blur {
            self.edit_pixels(area, |_, _, old| adjust(filter, amount, old));
            return;
        }
        let radius = amount.round().clamp(0.0, 100.0) as u32;
        if radius == 0 {
            return;
        }
        // Tres desenfoques de caja se parecen mucho a uno gaussiano.
        let pass = radius.div_ceil(2);
        let margin = pass * 3;
        area = [
            area[0].saturating_sub(margin),
            area[1].saturating_sub(margin),
            (area[2] + margin).min(w),
            (area[3] + margin).min(h),
        ];
        let (bw, bh) = ((area[2] - area[0]) as usize, (area[3] - area[1]) as usize);
        let mut buf = Vec::with_capacity(bw * bh);
        for y in area[1]..area[3] {
            buf.extend((area[0]..area[2]).map(|x| source.raw(cols, x, y)));
        }
        for _ in 0..3 {
            box_blur(&mut buf, bw, bh, pass as usize);
        }
        let lock = source.alpha_lock;
        self.edit_pixels(area, |x, y, old| {
            let new = buf[(y - area[1]) as usize * bw + (x - area[0]) as usize];
            if !lock {
                return new;
            }
            if new[3] == 0 {
                return old;
            }
            let keep = |c: u8| ((c as u32 * old[3] as u32 + new[3] as u32 / 2) / new[3] as u32).min(old[3] as u32) as u8;
            [keep(new[0]), keep(new[1]), keep(new[2]), old[3]]
        });
    }

    // ---- Importar ----

    /// Pone una imagen RGBA (sin premultiplicar) en una capa nueva, centrada.
    pub fn import_image(&mut self, width: u32, height: u32, rgba: &[u8]) -> bool {
        let size = (width as u64) * (height as u64) * 4;
        if width == 0 || height == 0 || size != rgba.len() as u64 || self.doc.layers.len() >= Doc::MAX_LAYERS {
            return false;
        }
        let (left, top) = (
            (self.doc.width as i64 - width as i64) / 2,
            (self.doc.height as i64 - height as i64) / 2,
        );
        self.restructure(0, |d| {
            let mut layer = d.blank_layer();
            for y in 0..height {
                for x in 0..width {
                    let (cx, cy) = (left + x as i64, top + y as i64);
                    let i = ((y * width + x) * 4) as usize;
                    let a = rgba[i + 3] as u32;
                    if a == 0 || cx < 0 || cy < 0 || cx >= d.width as i64 || cy >= d.height as i64 {
                        continue;
                    }
                    let (cx, cy) = (cx as u32, cy as u32);
                    let tile = layer.tiles[((cy / TILE) * d.cols + cx / TILE) as usize].get_or_insert_with(new_tile);
                    let k = (((cy % TILE) * TILE + cx % TILE) * 4) as usize;
                    let p = [
                        mul255(rgba[i] as u32, a) as u8,
                        mul255(rgba[i + 1] as u32, a) as u8,
                        mul255(rgba[i + 2] as u32, a) as u8,
                        a as u8,
                    ];
                    Rc::make_mut(tile)[k..k + 4].copy_from_slice(&p);
                }
            }
            d.active += 1;
            d.layers.insert(d.active, layer);
        });
        true
    }
}

/// Color sin premultiplicar de una tinta premultiplicada.
fn self_color(ink: Rgba) -> [u8; 3] {
    let c = crate::color::unpremultiply(ink);
    [c[0], c[1], c[2]]
}
