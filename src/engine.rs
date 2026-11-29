//! Motor: entrada del puntero, trazos, historial, vista y dibujado en pantalla.

use crate::brush::{hash, Brush, Dab, Kind, Library, PRESETS};
use crate::color::{mul255, unpremultiply, Rgba};
use crate::doc::{new_tile, Doc, Layer, Tile, TILE, TILE_BYTES};
use crate::tools::{outline, Mode};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

const T: usize = TILE as usize;
/// Niveles reducidos de cada bloque (256, 128, 64, 32 y 16 px).
const LEVELS: usize = 5;
const HISTORY_BYTES: usize = 192 << 20;
/// Alcance máximo del estabilizador, en píxeles de pantalla.
const STABILIZER_REACH: f32 = 220.0;
/// Puntos que se guardan como mucho para corregir un trazo al terminarlo.
const MAX_PATH: usize = 20_000;
/// A menos de estos grados de un ángulo recto, la vista queda recta.
const SNAP_DEGREES: f32 = 4.0;
const OUTSIDE: Rgba = [58, 58, 62, 255];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    /// Giro en radianes, en el sentido de las agujas del reloj.
    pub angle: f32,
}

impl View {
    pub const MIN: f32 = 0.03;
    pub const MAX: f32 = 32.0;

    pub fn to_canvas(&self, sx: f32, sy: f32) -> (f32, f32) {
        let (sin, cos) = self.angle.sin_cos();
        let (dx, dy) = (sx - self.x, sy - self.y);
        ((dx * cos + dy * sin) / self.scale, (dy * cos - dx * sin) / self.scale)
    }

    pub fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        let (sin, cos) = self.angle.sin_cos();
        let (x, y) = (x * self.scale, y * self.scale);
        (x * cos - y * sin + self.x, x * sin + y * cos + self.y)
    }
}

fn snap_angle(angle: f32) -> f32 {
    let quarter = std::f32::consts::FRAC_PI_2;
    let right = (angle / quarter).round() * quarter;
    if (angle - right).abs() <= SNAP_DEGREES.to_radians() {
        wrap_angle(right)
    } else {
        angle
    }
}

/// Deja el ángulo entre -180 y 180 grados.
fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (a + PI).rem_euclid(TAU) - PI
}

/// Caja que envuelve las cuatro esquinas de una caja ya transformadas.
fn bounds_of([x0, y0, x1, y1]: [f32; 4], f: impl Fn(f32, f32) -> (f32, f32)) -> [f32; 4] {
    let corners = [f(x0, y0), f(x1, y0), f(x0, y1), f(x1, y1)];
    corners.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, p| {
        [a[0].min(p.0), a[1].min(p.1), a[2].max(p.0), a[3].max(p.1)]
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Caja [x0, y0, x1, y1).
type Area = [u32; 4];

fn union(a: Option<Area>, b: Area) -> Area {
    a.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// Pinta sin cambiar la transparencia (alfa bloqueado).
pub(crate) fn paint_locked(base: Rgba, color: [u8; 3], a: u32) -> Rgba {
    let keep = base[3] as u32;
    let mix = |n: usize| (mul255(base[n] as u32, 255 - a) + mul255(mul255(color[n] as u32, keep), a)).min(keep) as u8;
    [mix(0), mix(1), mix(2), base[3]]
}

/// Arrastre de una herramienta que actúa al soltar.
struct Drag {
    mode: Mode,
    points: Vec<(f32, f32)>,
}

struct Stroke {
    /// Forma que se está trazando y su punto inicial.
    shape: Option<(Mode, (f32, f32))>,
    selection: Option<Rc<Vec<u8>>>,
    lock: bool,
    brush: Brush,
    color: [u8; 3],
    layer: usize,
    /// Bloques tal como estaban antes del trazo.
    before: HashMap<usize, Option<Tile>>,
    /// Cobertura acumulada del trazo, 16 bits para que el flujo bajo sume bien.
    mask: HashMap<usize, Vec<u16>>,
    /// Dos filtros en cadena: el segundo sigue al primero y redondea más.
    lead: (f32, f32, f32),
    smooth: (f32, f32, f32),
    /// Alcance del suavizado en píxeles del lienzo; 0 si está apagado.
    reach: f32,
    after: bool,
    /// Recorrido original, solo en el modo "al terminar".
    path: Vec<(f32, f32, f32)>,
    target: (f32, f32, f32),
    last: (f32, f32, f32),
    travelled: f32,
    /// Longitud ya pintada y, al rehacer el trazo, longitud total.
    done: f32,
    total: Option<f32>,
    /// Puntos pintados en vivo, para poder afinar el final.
    drawn: Vec<Point>,
    seed: u32,
    /// Color que arrastra el difuminador, una copia por lado del espejo.
    carry: [Vec<[f32; 4]>; 2],
}

enum Entry {
    Pixels { layer: u32, tiles: Vec<(usize, Option<Tile>)> },
    Layers { layers: Vec<Layer>, active: usize, cost: usize },
}

impl Entry {
    fn bytes(&self) -> usize {
        match self {
            Entry::Pixels { tiles, .. } => tiles.len() * TILE_BYTES,
            Entry::Layers { cost, .. } => *cost,
        }
    }
}

#[derive(Default, Clone)]
struct Cached {
    mips: Vec<Vec<u8>>,
    dirty: Option<Area>,
}

pub struct Engine {
    pub doc: Doc,
    pub brush: Brush,
    pub library: Library,
    /// Pincel elegido dentro de la biblioteca.
    pub selected: usize,
    pub(crate) input: crate::input::Input,
    pub color: [u8; 3],
    pub mirror: bool,
    pub mode: Mode,
    /// Diferencia de color que el relleno y la varita aceptan.
    pub fill_tolerance: u8,
    /// El relleno y la varita miran todas las capas visibles.
    pub fill_all_layers: bool,
    pub(crate) selection: Option<Rc<Vec<u8>>>,
    drag: Option<Drag>,
    /// Fuerza del estabilizador, de 0 a 1, común a todos los pinceles.
    pub stabilizer: f32,
    /// `false` corrige mientras se dibuja; `true`, al levantar el dedo.
    pub stabilize_after: bool,
    pub view: View,
    /// Giro acumulado por los dedos, antes de ajustarlo a los ángulos rectos.
    twist: f32,
    /// Imagen RGBA lista para copiar a la pantalla.
    pub screen: Vec<u8>,
    screen_w: usize,
    screen_h: usize,
    cache: Vec<Cached>,
    /// Zona del lienzo pendiente de redibujar.
    pending: Option<Area>,
    full: bool,
    rendered: Option<View>,
    stroke: Option<Stroke>,
    undo: VecDeque<Entry>,
    redo: Vec<Entry>,
}

impl Engine {
    pub fn new(w: u32, h: u32) -> Engine {
        Engine::with_doc(Doc::new(w, h))
    }

    pub fn with_doc(doc: Doc) -> Engine {
        let cache = vec![Cached::default(); doc.tile_count()];
        let mut e = Engine {
            doc,
            brush: PRESETS[0].brush,
            library: Library::default(),
            selected: 0,
            input: Default::default(),
            color: [26, 26, 30],
            mirror: false,
            mode: Mode::Brush,
            fill_tolerance: 40,
            fill_all_layers: true,
            selection: None,
            drag: None,
            stabilizer: 0.0,
            stabilize_after: false,
            view: View {
                x: 0.0,
                y: 0.0,
                scale: 1.0,
                angle: 0.0,
            },
            twist: 0.0,
            screen: Vec::new(),
            screen_w: 0,
            screen_h: 0,
            cache,
            pending: None,
            full: true,
            rendered: None,
            stroke: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
        };
        e.invalidate_all_tiles();
        e
    }

    /// Cambia de documento conservando pincel, color y pantalla.
    pub fn replace_doc(&mut self, doc: Doc) {
        let mut next = Engine::with_doc(doc);
        next.brush = self.brush;
        next.library = std::mem::take(&mut self.library);
        next.selected = self.selected;
        next.input.slop = self.input.slop;
        next.color = self.color;
        next.mirror = self.mirror;
        next.mode = self.mode;
        next.fill_tolerance = self.fill_tolerance;
        next.fill_all_layers = self.fill_all_layers;
        next.stabilizer = self.stabilizer;
        next.stabilize_after = self.stabilize_after;
        next.set_screen(self.screen_w, self.screen_h);
        next.fit();
        *self = next;
    }

    pub fn select_brush(&mut self, i: usize) {
        if let Some(e) = self.library.entries.get(i) {
            self.brush = e.brush;
            self.selected = i;
        }
    }

    /// Cambia un ajuste del pincel actual y lo conserva en la biblioteca.
    pub fn set_param(&mut self, param: usize, value: f32) {
        self.brush.set(param, value);
        if let Some(e) = self.library.entries.get_mut(self.selected) {
            e.brush = self.brush;
        }
    }

    /// Devuelve un pincel de fábrica a sus valores originales.
    pub fn reset_brush(&mut self) {
        if let Some(p) = PRESETS.get(self.selected) {
            self.brush = p.brush;
            self.library.entries[self.selected].brush = p.brush;
        }
    }

    pub fn duplicate_brush(&mut self, name: &str) -> bool {
        let added = self.library.add(name, self.brush);
        if let Some(i) = added {
            self.selected = i;
        }
        added.is_some()
    }

    /// Crea un pincel propio con los datos de un código QR compartido y lo
    /// elige. Lo que el código no permite identificar queda como la pluma.
    pub fn add_shared_brush(&mut self, payload: &[u8]) -> Result<String, &'static str> {
        let shared = crate::ibis::parse(payload)?;
        let mut brush = PRESETS[0].brush;
        brush.set(0, shared.thickness);
        let i = self.library.add(&shared.name, brush).ok_or("no caben más pinceles")?;
        self.select_brush(i);
        Ok(self.library.name(i).to_string())
    }

    /// Lo mismo, partiendo de la imagen RGBA que contiene el código.
    pub fn import_brush_image(&mut self, rgba: &[u8], width: usize, height: usize) -> Result<String, &'static str> {
        let payload = crate::qr::decode(rgba, width, height)
            .ok_or("no se encontró un código QR legible; usa la imagen original, sin recortar el código")?;
        self.add_shared_brush(&payload)
    }

    pub fn rename_brush(&mut self, name: &str) -> bool {
        self.library.rename(self.selected, name)
    }

    pub fn delete_brush(&mut self) -> bool {
        let removed = self.library.remove(self.selected);
        if removed {
            self.select_brush(0);
        }
        removed
    }

    /// Reemplaza la biblioteca guardada.
    pub fn set_library(&mut self, library: Library) {
        self.library = library;
        self.select_brush(self.selected.min(self.library.entries.len() - 1));
    }

    pub fn set_screen(&mut self, w: usize, h: usize) {
        self.screen_w = w;
        self.screen_h = h;
        self.screen = vec![0; w * h * 4];
        self.full = true;
    }

    pub fn screen_size(&self) -> (usize, usize) {
        (self.screen_w, self.screen_h)
    }

    pub fn fit(&mut self) {
        let (sw, sh) = (self.screen_w as f32, self.screen_h as f32);
        let (w, h) = (self.doc.width as f32, self.doc.height as f32);
        let scale = ((sw / w).min(sh / h) * 0.94).clamp(View::MIN, View::MAX);
        self.view = View {
            x: (sw - w * scale) / 2.0,
            y: (sh - h * scale) / 2.0,
            scale,
            angle: 0.0,
        };
        self.twist = 0.0;
    }

    /// Mueve, acerca y gira la vista siguiendo dos dedos.
    pub fn pinch(&mut self, from: [(f32, f32); 2], to: [(f32, f32); 2]) {
        let mid = |p: [(f32, f32); 2]| ((p[0].0 + p[1].0) / 2.0, (p[0].1 + p[1].1) / 2.0);
        let dist = |p: [(f32, f32); 2]| (p[0].0 - p[1].0).hypot(p[0].1 - p[1].1);
        let scale = (self.view.scale * dist(to) / dist(from).max(1.0)).clamp(View::MIN, View::MAX);
        let line = |p: [(f32, f32); 2]| (p[1].1 - p[0].1).atan2(p[1].0 - p[0].0);
        let m = mid(from);
        let anchor = self.view.to_canvas(m.0, m.1);
        // Si algo más cambió el giro, se parte de lo que se ve.
        if self.view.angle != snap_angle(self.twist) {
            self.twist = self.view.angle;
        }
        // Con los dedos casi juntos la dirección no es fiable.
        if dist(from) > 8.0 && dist(to) > 8.0 {
            self.twist = wrap_angle(self.twist + wrap_angle(line(to) - line(from)));
        }
        let mut view = View {
            x: 0.0,
            y: 0.0,
            scale,
            angle: snap_angle(self.twist),
        };
        let moved = view.to_screen(anchor.0, anchor.1);
        let t = mid(to);
        (view.x, view.y) = (t.0 - moved.0, t.1 - moved.1);
        self.view = view;
    }

    pub fn pick(&self, sx: f32, sy: f32) -> Option<[u8; 3]> {
        let (x, y) = self.view.to_canvas(sx, sy);
        if x < 0.0 || y < 0.0 || x >= self.doc.width as f32 || y >= self.doc.height as f32 {
            return None;
        }
        let p = crate::color::over([255; 4], self.doc.composite_pixel(x as u32, y as u32));
        Some([p[0], p[1], p[2]])
    }

    // ---- Trazos ----

    pub fn pointer_down(&mut self, sx: f32, sy: f32, pressure: f32) {
        self.pointer_up();
        let (x, y) = self.view.to_canvas(sx, sy);
        if self.mode != Mode::Brush && !self.mode.is_shape() {
            self.drag = Some(Drag {
                mode: self.mode,
                points: vec![(x, y)],
            });
            return;
        }
        if !self.doc.layers[self.doc.active].visible {
            return;
        }
        let shape = self.mode.is_shape().then_some((self.mode, (x, y)));
        let p = (x, y, pressure.clamp(0.0, 1.0));
        // Curva de fuerza: la mitad del control ya se nota claramente.
        let reach = self.stabilizer.clamp(0.0, 1.0).powf(1.4) * STABILIZER_REACH / self.view.scale;
        let mut s = Stroke {
            shape,
            selection: self.selection.clone(),
            lock: self.doc.layers[self.doc.active].alpha_lock,
            brush: match shape {
                Some(_) => Brush {
                    taper_start: 0.0,
                    taper_end: 0.0,
                    ..self.brush
                },
                None => self.brush,
            },
            color: self.color,
            layer: self.doc.active,
            before: HashMap::new(),
            mask: HashMap::new(),
            lead: p,
            smooth: p,
            reach,
            after: shape.is_none() && self.stabilize_after && reach > 0.0,
            path: vec![p],
            target: p,
            last: p,
            travelled: 0.0,
            done: 0.0,
            total: None,
            drawn: Vec::new(),
            seed: 0,
            carry: Default::default(),
        };
        if s.shape.is_none() {
            self.stamp(&mut s, p);
        }
        self.stroke = Some(s);
    }

    pub fn pointer_move(&mut self, sx: f32, sy: f32, pressure: f32) {
        let at = self.view.to_canvas(sx, sy);
        if let Some(d) = &mut self.drag {
            if d.points.last() != Some(&at) && d.points.len() < MAX_PATH {
                d.points.push(at);
            } else if let Some(last) = d.points.last_mut() {
                *last = at;
            }
            return;
        }
        let Some(mut s) = self.stroke.take() else { return };
        let (x, y) = at;
        if let Some((mode, start)) = s.shape {
            self.revert(&mut s);
            if (x - start.0).hypot(y - start.1) >= 1.0 {
                let path: Vec<Point> = outline(mode, start, (x, y)).into_iter().map(|p| (p.0, p.1, 1.0)).collect();
                self.replay(&mut s, &path);
            }
            self.stroke = Some(s);
            return;
        }
        let to = (x, y, pressure.clamp(0.0, 1.0));
        let moved = (x - s.target.0).hypot(y - s.target.1);
        s.target = to;
        if s.after {
            if s.path.len() < MAX_PATH {
                s.path.push(to);
            }
            self.segment(&mut s, to);
        } else if s.reach > 0.0 {
            // Se avanza en pasos cortos para que el resultado dependa de la
            // distancia recorrida y no de cuántos eventos mande el teléfono.
            let tau = s.reach / 2.0;
            let steps = (moved / (tau / 4.0).max(0.5)).ceil().clamp(1.0, 64.0);
            let k = 1.0 - (-moved / steps / tau).exp();
            for _ in 0..steps as u32 {
                s.lead = blend(s.lead, to, k);
                s.smooth = blend(s.smooth, s.lead, k);
                let next = s.smooth;
                self.draw_to(&mut s, next);
            }
        } else {
            self.draw_to(&mut s, to);
        }
        self.stroke = Some(s);
    }

    pub fn pointer_up(&mut self) {
        if let Some(d) = self.drag.take() {
            self.finish_drag(d.mode, &d.points);
            return;
        }
        let Some(mut s) = self.stroke.take() else { return };
        if s.after {
            // El último punto debe quedar aunque el recorrido se haya llenado.
            if s.path.last() != Some(&s.target) {
                s.path.push(s.target);
            }
            if s.path.len() > 2 {
                let path = smooth_path(&s.path, s.reach / 2.0);
                self.redraw(&mut s, &path);
            } else if s.brush.taper_end > 0.0 {
                let path = std::mem::take(&mut s.path);
                self.redraw(&mut s, &path);
            }
        } else if s.shape.is_none() {
            if s.reach > 0.0 {
                // El trazo en vivo va retrasado: se completa hasta donde quedó el dedo.
                let end = s.target;
                self.draw_to(&mut s, end);
            }
            if s.brush.taper_end > 0.0 && !s.drawn.is_empty() {
                let path = std::mem::take(&mut s.drawn);
                self.redraw(&mut s, &path);
            }
        }
        if !s.before.is_empty() {
            let layer = self.doc.layers[s.layer].id;
            self.record(Entry::Pixels {
                layer,
                tiles: s.before.into_iter().collect(),
            });
        }
    }

    /// Borra el trazo provisional y lo repite sobre `path`, ya con su largo
    /// total conocido para poder afinar el final.
    fn redraw(&mut self, s: &mut Stroke, path: &[Point]) {
        self.revert(s);
        s.total = Some(path.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum());
        self.replay(s, path);
    }

    /// Avanza un trazo en vivo y recuerda el punto si luego habrá que rehacerlo.
    fn draw_to(&mut self, s: &mut Stroke, to: Point) {
        if s.brush.taper_end > 0.0 && s.shape.is_none() && !s.after && s.drawn.len() < MAX_PATH * 4 {
            if s.drawn.is_empty() {
                s.drawn.push(s.last);
            }
            s.drawn.push(to);
        }
        self.segment(s, to);
    }

    /// Quita lo que el trazo en curso ha pintado hasta ahora.
    fn revert(&mut self, s: &mut Stroke) {
        for (i, tile) in std::mem::take(&mut s.before) {
            self.doc.layers[s.layer].tiles[i] = tile;
            self.mark_tile(i);
        }
        s.mask.clear();
        s.carry = Default::default();
        s.travelled = 0.0;
        s.done = 0.0;
        s.total = None;
        s.seed = 0;
    }

    fn replay(&mut self, s: &mut Stroke, path: &[Point]) {
        s.last = path[0];
        self.stamp(s, path[0]);
        for &point in &path[1..] {
            self.segment(s, point);
        }
    }

    pub fn pointer_cancel(&mut self) {
        self.drag = None;
        let Some(s) = self.stroke.take() else { return };
        for (i, t) in s.before {
            self.doc.layers[s.layer].tiles[i] = t;
            self.mark_tile(i);
        }
    }

    /// Reparte sellos equiespaciados desde el último punto hasta `to`.
    fn segment(&mut self, s: &mut Stroke, to: (f32, f32, f32)) {
        let from = s.last;
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let len = dx.hypot(dy);
        s.last = to;
        if len <= 0.0 || !len.is_finite() {
            return;
        }
        let step = (s.brush.size * s.brush.spacing).max(if s.brush.pixel { 0.5 } else { 1.0 });
        let mut at = step - s.travelled;
        let mut n = 0;
        while at <= len && n < 20_000 {
            let t = (at / len).max(0.0);
            let along = s.done + len * t;
            let point = (from.0 + dx * t, from.1 + dy * t, from.2 + (to.2 - from.2) * t);
            self.stamp_at(s, point, along);
            // En las puntas afinadas los sellos van más juntos para no dejar huecos.
            at += (step * taper_factor(s, along)).max(0.5);
            n += 1;
        }
        // Lo que falta del último paso queda para el tramo siguiente.
        s.travelled = if n == 0 { s.travelled + len } else { (step - (at - len)).max(0.0) };
        s.done += len;
    }

    fn stamp(&mut self, s: &mut Stroke, point: Point) {
        self.stamp_at(s, point, s.done);
    }

    /// `along` es la distancia desde el inicio del trazo.
    fn stamp_at(&mut self, s: &mut Stroke, (mut x, mut y, p): Point, along: f32) {
        let b = s.brush;
        s.seed = s.seed.wrapping_add(1);
        if b.scatter > 0.0 {
            let r = |k: u32| (hash(s.seed, k) & 0xffff) as f32 / 32768.0 - 1.0;
            x += r(1) * b.scatter * b.size;
            y += r(2) * b.scatter * b.size;
        }
        let radius = b.size / 2.0 * (1.0 - b.pressure_size * (1.0 - p)) * taper_factor(s, along);
        let alpha = b.flow * (1.0 - b.pressure_opacity * (1.0 - p));
        let sides = if self.mirror { 2 } else { 1 };
        for side in 0..sides {
            let (cx, angle) = if side == 0 {
                (x, b.angle)
            } else {
                (self.doc.width as f32 - x, 180.0 - b.angle)
            };
            let dab = Dab::new(&b, cx, y, radius, alpha, angle);
            if b.kind == Kind::Smudge {
                self.smudge(s, &dab, side);
            } else {
                self.paint(s, &dab);
            }
        }
    }

    fn clip(&self, [x0, y0, x1, y1]: [i32; 4]) -> Option<Area> {
        let a = [
            x0.max(0) as u32,
            y0.max(0) as u32,
            x1.clamp(0, self.doc.width as i32) as u32,
            y1.clamp(0, self.doc.height as i32) as u32,
        ];
        (a[0] < a[2] && a[1] < a[3]).then_some(a)
    }

    fn paint(&mut self, s: &mut Stroke, dab: &Dab) {
        let Some(area) = self.clip(dab.bounds()) else { return };
        let erase = s.brush.kind == Kind::Erase;
        let opacity = (s.brush.opacity * 65535.0) as u32;
        let marker = s.brush.flow >= 1.0;
        for (i, local) in tiles_in(area, self.doc.cols) {
            let layer = &mut self.doc.layers[s.layer];
            // Borrar donde no hay nada no debe crear bloques.
            if erase && layer.tiles[i].is_none() {
                continue;
            }
            let (ox, oy) = origin(i, self.doc.cols);
            let mask = s.mask.entry(i).or_insert_with(|| vec![0; T * T]);
            let before = &mut s.before;
            let mut data: Option<&mut Vec<u8>> = None;
            let mut slot = Some(&mut layer.tiles[i]);
            for ly in local[1]..local[3] {
                for lx in local[0]..local[2] {
                    let c = dab.coverage(ox + lx, oy + ly);
                    if c <= 0.0 || !allowed(&s.selection, self.doc.width, ox + lx, oy + ly) {
                        continue;
                    }
                    let k = (ly as usize) * T + lx as usize;
                    let m = mask[k] as u32;
                    let c16 = (c * 65535.0) as u32;
                    // Con flujo completo se toma el máximo (bordes limpios);
                    // con flujo parcial la pintura se acumula.
                    let grown = if marker {
                        m.max(c16)
                    } else {
                        m + (((65535 - m) as u64 * c16 as u64) >> 16) as u32
                    };
                    if grown == m {
                        continue;
                    }
                    mask[k] = grown as u16;
                    if data.is_none() {
                        let slot = slot.take().unwrap();
                        before.entry(i).or_insert_with(|| slot.clone());
                        data = Some(Rc::make_mut(slot.get_or_insert_with(new_tile)));
                    }
                    let a = ((grown as u64 * opacity as u64 / 65535) as u32 * 255 + 32767) / 65535;
                    let base: Rgba = match before.get(&i).and_then(|t| t.as_ref()) {
                        Some(t) => [t[k * 4], t[k * 4 + 1], t[k * 4 + 2], t[k * 4 + 3]],
                        None => [0; 4],
                    };
                    let out: Rgba = if s.lock {
                        if erase {
                            base
                        } else {
                            paint_locked(base, s.color, a)
                        }
                    } else if erase {
                        base.map(|v| mul255(v as u32, 255 - a) as u8)
                    } else {
                        let c = s.color;
                        crate::color::over(
                            base,
                            [
                                mul255(c[0] as u32, a) as u8,
                                mul255(c[1] as u32, a) as u8,
                                mul255(c[2] as u32, a) as u8,
                                a as u8,
                            ],
                        )
                    };
                    data.as_mut().unwrap()[k * 4..k * 4 + 4].copy_from_slice(&out);
                }
            }
        }
        self.mark(area);
    }

    /// Arrastra el color: cada sello mezcla lo que lleva con lo que hay debajo.
    fn smudge(&mut self, s: &mut Stroke, dab: &Dab, side: usize) {
        let [x0, y0, x1, y1] = dab.bounds();
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let first = s.carry[side].is_empty();
        if first {
            s.carry[side] = vec![[f32::NAN; 4]; w * h];
        }
        let Some(area) = self.clip([x0, y0, x1, y1]) else { return };
        if s.carry[side].len() != w * h {
            s.carry[side].resize(w * h, [f32::NAN; 4]);
        }
        let strength = s.brush.opacity;
        let cols = self.doc.cols;
        for y in area[1]..area[3] {
            for x in area[0]..area[2] {
                let c = dab.coverage(x, y) * strength;
                if c <= 0.0 || !allowed(&s.selection, self.doc.width, x, y) {
                    continue;
                }
                let k = (y as i32 - y0) as usize * w + (x as i32 - x0) as usize;
                let i = ((y / TILE) * cols + x / TILE) as usize;
                let here = self.doc.layers[s.layer].raw(cols, x, y).map(|v| v as f32);
                let held = s.carry[side][k];
                if held[0].is_nan() {
                    s.carry[side][k] = here;
                    continue;
                }
                let mixed: [f32; 4] = std::array::from_fn(|n| here[n] + (held[n] - here[n]) * c);
                s.carry[side][k] = mixed;
                let mut out = mixed.map(|v| v.round().clamp(0.0, 255.0) as u8);
                if s.lock {
                    let keep = here[3] as u32;
                    out = match out[3] as u32 {
                        0 => continue,
                        a => std::array::from_fn(|n| ((out[n] as u32 * keep + a / 2) / a).min(keep) as u8),
                    };
                }
                if out == here.map(|v| v as u8) {
                    continue;
                }
                let slot = &mut self.doc.layers[s.layer].tiles[i];
                s.before.entry(i).or_insert_with(|| slot.clone());
                let data = Rc::make_mut(slot.get_or_insert_with(new_tile));
                let o = (((y % TILE) * TILE + x % TILE) * 4) as usize;
                data[o..o + 4].copy_from_slice(&out);
            }
        }
        self.mark(area);
    }

    // ---- Capas ----

    pub(crate) fn restructure(&mut self, cost_tiles: usize, f: impl FnOnce(&mut Doc)) {
        self.pointer_up();
        let layers = self.doc.layers.clone();
        let active = self.doc.active;
        f(&mut self.doc);
        self.record(Entry::Layers {
            layers,
            active,
            cost: 1024 + cost_tiles * TILE_BYTES,
        });
        self.invalidate_all_tiles();
    }

    fn tiles_of(&self, i: usize) -> usize {
        self.doc.layers.get(i).map_or(0, |l| l.tiles.iter().flatten().count())
    }

    pub fn layer_add(&mut self) {
        if self.doc.layers.len() < Doc::MAX_LAYERS {
            self.restructure(0, |d| {
                let l = d.blank_layer();
                d.active += 1;
                d.layers.insert(d.active, l);
            });
        }
    }

    pub fn layer_duplicate(&mut self) {
        if self.doc.layers.len() < Doc::MAX_LAYERS {
            self.restructure(0, |d| {
                let mut l = d.layers[d.active].clone();
                l.id = d.next_id;
                d.next_id += 1;
                d.active += 1;
                d.layers.insert(d.active, l);
            });
        }
    }

    pub fn layer_remove(&mut self) {
        if self.doc.layers.len() > 1 {
            self.restructure(self.tiles_of(self.doc.active), |d| {
                d.layers.remove(d.active);
                d.active = d.active.saturating_sub(1);
            });
        }
    }

    pub fn layer_clear(&mut self) {
        let n = self.tiles_of(self.doc.active);
        if n > 0 {
            self.restructure(n, |d| d.layers[d.active].tiles.iter_mut().for_each(|t| *t = None));
        }
    }

    pub fn layer_merge_down(&mut self) {
        let a = self.doc.active;
        if a > 0 {
            self.restructure(self.tiles_of(a) + self.tiles_of(a - 1), |d| d.merge_down(a));
        }
    }

    pub fn layer_move(&mut self, delta: i32) {
        let from = self.doc.active;
        let to = from as i32 + delta;
        if to >= 0 && (to as usize) < self.doc.layers.len() {
            self.restructure(0, |d| {
                d.layers.swap(from, to as usize);
                d.active = to as usize;
            });
        }
    }

    pub fn layer_select(&mut self, i: usize) {
        if i < self.doc.layers.len() {
            self.pointer_up();
            self.doc.active = i;
        }
    }

    /// Visibilidad, opacidad y modo de mezcla no entran en el historial.
    pub fn layer_edit(&mut self, i: usize, f: impl FnOnce(&mut Layer)) {
        self.pointer_up();
        if let Some(l) = self.doc.layers.get_mut(i) {
            f(l);
            self.invalidate_all_tiles();
        }
    }

    // ---- Historial ----

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(crate) fn record_pixels(&mut self, tiles: Vec<(usize, Option<Tile>)>) {
        let layer = self.doc.layers[self.doc.active].id;
        self.record(Entry::Pixels { layer, tiles });
    }

    fn record(&mut self, e: Entry) {
        self.redo.clear();
        self.undo.push_back(e);
        let mut total: usize = self.undo.iter().map(Entry::bytes).sum();
        while total > HISTORY_BYTES && self.undo.len() > 1 {
            total -= self.undo.pop_front().map_or(0, |e| e.bytes());
        }
    }

    /// Aplica una entrada y devuelve la que la revierte.
    fn swap(&mut self, e: Entry) -> Entry {
        match e {
            Entry::Pixels { layer, mut tiles } => {
                if let Some(l) = self.doc.layers.iter().position(|l| l.id == layer) {
                    for (i, t) in tiles.iter_mut() {
                        std::mem::swap(&mut self.doc.layers[l].tiles[*i], t);
                        self.mark_tile(*i);
                    }
                    self.doc.active = l;
                }
                Entry::Pixels { layer, tiles }
            }
            Entry::Layers { layers, active, cost } => {
                let old = std::mem::replace(&mut self.doc.layers, layers);
                let old_active = std::mem::replace(&mut self.doc.active, active);
                self.invalidate_all_tiles();
                Entry::Layers {
                    layers: old,
                    active: old_active,
                    cost,
                }
            }
        }
    }

    pub fn undo(&mut self) {
        self.pointer_up();
        if let Some(e) = self.undo.pop_back() {
            let back = self.swap(e);
            self.redo.push(back);
        }
    }

    pub fn redo(&mut self) {
        self.pointer_up();
        if let Some(e) = self.redo.pop() {
            let back = self.swap(e);
            self.undo.push_back(back);
        }
    }

    // ---- Dibujado ----

    fn mark(&mut self, area: Area) {
        for (i, local) in tiles_in(area, self.doc.cols) {
            let c = &mut self.cache[i];
            c.dirty = Some(union(c.dirty, local));
        }
        self.pending = Some(union(self.pending, area));
    }

    pub(crate) fn mark_tile(&mut self, i: usize) {
        let (x, y) = origin(i, self.doc.cols);
        if let Some(a) = self.clip([x as i32, y as i32, (x + TILE) as i32, (y + TILE) as i32]) {
            self.mark(a);
        }
    }

    fn invalidate_all_tiles(&mut self) {
        for c in &mut self.cache {
            c.dirty = Some([0, 0, TILE, TILE]);
        }
        self.full = true;
    }

    /// Obliga a redibujar toda la pantalla.
    pub fn invalidate(&mut self) {
        self.full = true;
    }

    /// Recompone la parte pendiente de un bloque y sus versiones reducidas.
    fn refresh(&mut self, i: usize) {
        let Some(mut a) = self.cache[i].dirty.take() else { return };
        let has_paint = self.doc.layers.iter().any(|l| l.visible && l.tiles[i].is_some());
        if !has_paint {
            self.cache[i].mips.clear();
            return;
        }
        if self.cache[i].mips.is_empty() {
            self.cache[i].mips = (0..LEVELS).map(|l| vec![0; (T >> l) * (T >> l) * 4]).collect();
            a = [0, 0, TILE, TILE];
        }
        let mips = &mut self.cache[i].mips;
        // Capa por capa: así se leen los bloques de forma continua en memoria.
        for y in a[1] as usize..a[3] as usize {
            let row = (y * T + a[0] as usize) * 4..(y * T + a[2] as usize) * 4;
            mips[0][row.clone()].fill(0);
            let mut base = 0;
            for (n, l) in self.doc.layers.iter().enumerate() {
                if !l.clipping {
                    base = n;
                }
                if !l.visible {
                    continue;
                }
                let Some(t) = &l.tiles[i] else { continue };
                let clip = if base == n { None } else { Some(&self.doc.layers[base]) };
                if clip.is_some_and(|b| !b.visible || b.tiles[i].is_none()) {
                    continue;
                }
                let o = (l.opacity * 255.0).round() as u32;
                let below = clip.and_then(|b| b.tiles[i].as_ref()).map(|t| &t[row.clone()]);
                for (x, (d, s)) in mips[0][row.clone()]
                    .chunks_exact_mut(4)
                    .zip(t[row.clone()].chunks_exact(4))
                    .enumerate()
                {
                    if s[3] == 0 {
                        continue;
                    }
                    let o = below.map_or(o, |b| mul255(o, b[x * 4 + 3] as u32));
                    let src: Rgba = std::array::from_fn(|c| mul255(s[c] as u32, o) as u8);
                    let out = l.blend.apply([d[0], d[1], d[2], d[3]], src);
                    d.copy_from_slice(&out);
                }
            }
        }
        for level in 1..LEVELS {
            a = [a[0] / 2, a[1] / 2, a[2].div_ceil(2), a[3].div_ceil(2)];
            let (low, high) = mips.split_at_mut(level);
            let (src, dst) = (&low[level - 1], &mut high[0]);
            let side = T >> level;
            for y in a[1] as usize..a[3] as usize {
                for x in a[0] as usize..a[2] as usize {
                    let o = (y * 2 * side * 2 + x * 2) * 4;
                    for c in 0..4 {
                        let sum =
                            src[o + c] as u32 + src[o + 4 + c] as u32 + src[o + side * 8 + c] as u32 + src[o + side * 8 + 4 + c] as u32;
                        dst[(y * side + x) * 4 + c] = ((sum + 2) / 4) as u8;
                    }
                }
            }
        }
    }

    /// Redibuja lo que cambió. El coste depende de la pantalla, no del lienzo.
    pub fn render(&mut self) -> Option<Rect> {
        let (sw, sh) = (self.screen_w, self.screen_h);
        let v = self.view;
        let all = self.full || self.rendered != Some(v);
        let pending = self.pending.take();
        let [x0, y0, x1, y1] = if all {
            [0, 0, sw, sh]
        } else {
            let a = pending?;
            // Un margen cubre el promedio de los niveles reducidos.
            let m = 1.0f32.max(16.0 * v.scale);
            let b = bounds_of(a.map(|c| c as f32), |x, y| v.to_screen(x, y));
            [
                (b[0] - m).clamp(0.0, sw as f32).floor() as usize,
                (b[1] - m).clamp(0.0, sh as f32).floor() as usize,
                (b[2] + m).clamp(0.0, sw as f32).ceil() as usize,
                (b[3] + m).clamp(0.0, sh as f32).ceil() as usize,
            ]
        };
        self.full = false;
        self.rendered = Some(v);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let level = if v.scale >= 1.0 {
            0
        } else {
            ((1.0 / v.scale).log2().floor() as usize).min(LEVELS - 1)
        };

        // Solo se recomponen los bloques que se ven.
        let seen = bounds_of([x0, y0, x1, y1].map(|c| c as f32), |x, y| v.to_canvas(x, y));
        let (w, h) = (self.doc.width as f32, self.doc.height as f32);
        if seen[2] > 0.0 && seen[3] > 0.0 && seen[0] < w && seen[1] < h {
            let first = |c: f32| c.max(0.0) as u32 / TILE;
            let last = |c: f32, side: f32| c.min(side - 1.0) as u32 / TILE;
            for r in first(seen[1])..=last(seen[3], h) {
                for c in first(seen[0])..=last(seen[2], w) {
                    self.refresh((r * self.doc.cols + c) as usize);
                }
            }
        }

        // Cuánto avanza el punto del lienzo por cada píxel de pantalla.
        let (sin, cos) = v.angle.sin_cos();
        let (du, dv) = (cos / v.scale, -sin / v.scale);
        let side = T >> level;
        for row in y0..y1 {
            let (u0, v0) = v.to_canvas(0.5, row as f32 + 0.5);
            let start = (row * sw + x0) * 4;
            let out = &mut self.screen[start..start + (x1 - x0) * 4];
            for (column, px) in (x0..x1).zip(out.chunks_exact_mut(4)) {
                // Se calcula desde el borde de la pantalla para que el dibujado
                // parcial dé exactamente los mismos píxeles que el completo.
                let (u, down) = (u0 + du * column as f32, v0 + dv * column as f32);
                if !(u >= 0.0 && down >= 0.0 && u < w && down < h) {
                    px.copy_from_slice(&OUTSIDE);
                    continue;
                }
                let (cx, cy) = (u as u32, down as u32);
                let tile = ((cy / TILE) * self.doc.cols + cx / TILE) as usize;
                match self.cache[tile].mips.get(level) {
                    Some(m) => {
                        let o = (((cy % TILE) as usize >> level) * side + ((cx % TILE) as usize >> level)) * 4;
                        let k = 255 - m[o + 3];
                        // Papel blanco debajo.
                        px.copy_from_slice(&[m[o].saturating_add(k), m[o + 1].saturating_add(k), m[o + 2].saturating_add(k), 255]);
                    }
                    None => px.copy_from_slice(&[255; 4]),
                }
                if !allowed(&self.selection, self.doc.width, cx, cy) {
                    // Lo que queda fuera de la selección se ve atenuado.
                    for (c, tint) in px.iter_mut().zip([96u16, 80, 120]) {
                        *c = ((*c as u16 * 5 + tint * 3) / 8) as u8;
                    }
                }
            }
        }
        Some(Rect {
            x: x0 as u32,
            y: y0 as u32,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        })
    }

    /// Guía en pantalla (x, y, x, y…) de la herramienta que se está usando.
    pub fn overlay(&self) -> Vec<f32> {
        let Some(d) = &self.drag else { return Vec::new() };
        let (Some(&first), Some(&last)) = (d.points.first(), d.points.last()) else {
            return Vec::new();
        };
        let line = match d.mode {
            Mode::SelectRect => outline(Mode::Rect, first, last),
            Mode::SelectLasso | Mode::LassoFill => d.points.clone(),
            Mode::Move => vec![first, last],
            _ => Vec::new(),
        };
        line.iter().flat_map(|p| <[f32; 2]>::from(self.view.to_screen(p.0, p.1))).collect()
    }

    /// Miniatura cuadrada de una capa, en RGBA sin premultiplicar.
    pub fn thumbnail(&self, layer: usize, side: usize) -> Vec<u8> {
        let mut out = vec![0; side * side * 4];
        let Some(l) = self.doc.layers.get(layer) else { return out };
        let long = self.doc.width.max(self.doc.height) as f32;
        let k = long / side as f32;
        let (ox, oy) = ((long - self.doc.width as f32) / 2.0, (long - self.doc.height as f32) / 2.0);
        for y in 0..side {
            for x in 0..side {
                let (cx, cy) = ((x as f32 + 0.5) * k - ox, (y as f32 + 0.5) * k - oy);
                if cx >= 0.0 && cy >= 0.0 && cx < self.doc.width as f32 && cy < self.doc.height as f32 {
                    let p = unpremultiply(l.raw(self.doc.cols, cx as u32, cy as u32));
                    out[(y * side + x) * 4..(y * side + x) * 4 + 4].copy_from_slice(&p);
                }
            }
        }
        out
    }
}

type Point = (f32, f32, f32);

/// Proporción del grosor en un punto del trazo según las puntas afinadas.
fn taper_factor(s: &Stroke, along: f32) -> f32 {
    let ramp = |distance: f32, amount: f32| {
        let length = s.brush.taper_length(amount);
        if length <= 0.0 {
            1.0
        } else {
            (distance / length).clamp(0.08, 1.0)
        }
    };
    let start = ramp(along, s.brush.taper_start);
    let end = s.total.map_or(1.0, |total| ramp(total - along, s.brush.taper_end));
    start.min(end)
}

fn allowed(selection: &Option<Rc<Vec<u8>>>, width: u32, x: u32, y: u32) -> bool {
    selection.as_ref().is_none_or(|m| m[y as usize * width as usize + x as usize] != 0)
}

fn blend(a: Point, b: Point, k: f32) -> Point {
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

/// Suavizado gaussiano a lo largo del recorrido. Los extremos no se mueven.
fn smooth_path(path: &[Point], sigma: f32) -> Vec<Point> {
    let length: f32 = path.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
    if length <= 0.0 || !length.is_finite() {
        return path.to_vec();
    }
    // Puntos equiespaciados, con un tope para trazos larguísimos.
    let step = (sigma / 8.0).max(1.0).max(length / 6000.0);
    let count = (length / step).ceil().max(1.0) as usize;
    let gap = length / count as f32;
    let mut even = vec![path[0]];
    let (mut walked, mut next) = (0.0, gap);
    for w in path.windows(2) {
        let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        while len > 0.0 && next <= walked + len && even.len() < count {
            even.push(blend(w[0], w[1], (next - walked) / len));
            next += gap;
        }
        walked += len;
    }
    even.push(path[path.len() - 1]);

    let n = even.len() as isize;
    let radius = ((3.0 * sigma / gap).ceil() as isize).clamp(1, n - 1);
    let weights: Vec<f32> = (-radius..=radius)
        .map(|k| (-0.5 * (k as f32 * gap / sigma).powi(2)).exp())
        .collect();
    let total: f32 = weights.iter().sum();
    // Fuera de los extremos se refleja el recorrido respecto al punto final.
    let at = |i: isize| {
        let mirrored = |end: Point, p: Point| (2.0 * end.0 - p.0, 2.0 * end.1 - p.1, p.2);
        if i < 0 {
            mirrored(even[0], even[(-i) as usize])
        } else if i >= n {
            mirrored(even[(n - 1) as usize], even[(2 * (n - 1) - i) as usize])
        } else {
            even[i as usize]
        }
    };
    (0..n)
        .map(|i| {
            if i == 0 || i == n - 1 {
                return even[i as usize];
            }
            let mut sum = (0.0, 0.0, 0.0);
            for (k, w) in (-radius..=radius).zip(&weights) {
                let p = at(i + k);
                sum = (sum.0 + p.0 * w, sum.1 + p.1 * w, sum.2 + p.2 * w);
            }
            (sum.0 / total, sum.1 / total, (sum.2 / total).clamp(0.0, 1.0))
        })
        .collect()
}

fn origin(i: usize, cols: u32) -> (u32, u32) {
    ((i as u32 % cols) * TILE, (i as u32 / cols) * TILE)
}

/// Bloques que toca una zona, con la parte local de cada uno.
fn tiles_in(a: Area, cols: u32) -> impl Iterator<Item = (usize, Area)> {
    (a[1] / TILE..=(a[3] - 1) / TILE).flat_map(move |r| {
        (a[0] / TILE..=(a[2] - 1) / TILE).map(move |c| {
            let (ox, oy) = (c * TILE, r * TILE);
            let local = [
                a[0].max(ox) - ox,
                a[1].max(oy) - oy,
                a[2].min(ox + TILE) - ox,
                a[3].min(oy + TILE) - oy,
            ];
            ((r * cols + c) as usize, local)
        })
    })
}
