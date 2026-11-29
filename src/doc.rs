//! Documento: capas divididas en bloques que solo existen donde hay pintura.
//! Los bloques se comparten con `Rc`, así que copiar una capa o guardar el
//! historial no duplica píxeles hasta que se modifican.

use crate::color::{mul255, over, Rgba};
use std::rc::Rc;

pub const TILE: u32 = 256;
pub const TILE_BYTES: usize = (TILE * TILE * 4) as usize;
pub type Tile = Rc<Vec<u8>>;

pub fn new_tile() -> Tile {
    Rc::new(vec![0; TILE_BYTES])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blend {
    Normal,
    Multiply,
    Screen,
    Add,
    Overlay,
    SoftLight,
    Darken,
    Lighten,
}

impl Blend {
    /// El orden es parte del formato de archivo: solo se añade al final.
    pub const ALL: [Blend; 8] = [
        Blend::Normal,
        Blend::Multiply,
        Blend::Screen,
        Blend::Add,
        Blend::Overlay,
        Blend::SoftLight,
        Blend::Darken,
        Blend::Lighten,
    ];

    /// Mezcla `src` (ya con la opacidad de la capa) sobre `dst`.
    #[inline]
    pub fn apply(self, dst: Rgba, src: Rgba) -> Rgba {
        if self == Blend::Normal {
            return over(dst, src);
        }
        if matches!(self, Blend::Overlay | Blend::SoftLight | Blend::Darken | Blend::Lighten) {
            return self.separable(dst, src);
        }
        let (sa, da) = (src[3] as u32, dst[3] as u32);
        let mut out = [0u8; 4];
        for i in 0..3 {
            let (s, d) = (src[i] as u32, dst[i] as u32);
            let v = match self {
                Blend::Multiply => mul255(s, d) + mul255(s, 255 - da) + mul255(d, 255 - sa),
                Blend::Screen => s + d - mul255(s, d),
                _ => s + d,
            };
            out[i] = v.min(255) as u8;
        }
        out[3] = (sa + da - mul255(sa, da)).min(255) as u8;
        // Premultiplicado: ningún canal puede superar al alfa.
        for i in 0..3 {
            out[i] = out[i].min(out[3]);
        }
        out
    }
}

impl Blend {
    fn separable(self, dst: Rgba, src: Rgba) -> Rgba {
        if src[3] == 0 {
            return dst;
        }
        if dst[3] == 0 {
            return src;
        }
        let (sa, da) = (src[3] as f32 / 255.0, dst[3] as f32 / 255.0);
        let alpha = sa + da - sa * da;
        let mut out = [0u8; 4];
        out[3] = (alpha * 255.0).round() as u8;
        for i in 0..3 {
            let (s, d) = (src[i] as f32 / 255.0, dst[i] as f32 / 255.0);
            let (cs, cb) = ((s / sa).min(1.0), (d / da).min(1.0));
            let mixed = match self {
                Blend::Darken => cs.min(cb),
                Blend::Lighten => cs.max(cb),
                Blend::Overlay if cb <= 0.5 => 2.0 * cs * cb,
                Blend::Overlay => 1.0 - 2.0 * (1.0 - cs) * (1.0 - cb),
                _ => (1.0 - 2.0 * cs) * cb * cb + 2.0 * cs * cb,
            };
            let v = s * (1.0 - da) + d * (1.0 - sa) + sa * da * mixed;
            out[i] = ((v * 255.0).round() as u8).min(out[3]);
        }
        out
    }
}

#[derive(Clone)]
pub struct Layer {
    pub id: u32,
    pub visible: bool,
    /// Pintar no cambia la transparencia.
    pub alpha_lock: bool,
    /// Solo se ve donde tiene pintura la capa normal de debajo.
    pub clipping: bool,
    pub opacity: f32,
    pub blend: Blend,
    pub tiles: Vec<Option<Tile>>,
}

impl Layer {
    /// Píxel sin premultiplicar.
    pub fn pixel(&self, doc: &Doc, x: u32, y: u32) -> Rgba {
        crate::color::unpremultiply(self.raw(doc.cols, x, y))
    }

    #[inline]
    pub fn raw(&self, cols: u32, x: u32, y: u32) -> Rgba {
        match &self.tiles[((y / TILE) * cols + x / TILE) as usize] {
            Some(t) => {
                let i = (((y % TILE) * TILE + x % TILE) * 4) as usize;
                [t[i], t[i + 1], t[i + 2], t[i + 3]]
            }
            None => [0; 4],
        }
    }
}

#[derive(Clone)]
pub struct Doc {
    pub width: u32,
    pub height: u32,
    pub cols: u32,
    pub rows: u32,
    pub layers: Vec<Layer>,
    pub active: usize,
    pub next_id: u32,
}

impl Doc {
    pub const MAX_SIDE: u32 = 8192;
    pub const MAX_LAYERS: usize = 64;

    pub fn new(width: u32, height: u32) -> Doc {
        let (width, height) = (width.clamp(1, Self::MAX_SIDE), height.clamp(1, Self::MAX_SIDE));
        let mut d = Doc {
            width,
            height,
            cols: width.div_ceil(TILE),
            rows: height.div_ceil(TILE),
            layers: Vec::new(),
            active: 0,
            next_id: 1,
        };
        let first = d.blank_layer();
        d.layers.push(first);
        d
    }

    pub fn tile_count(&self) -> usize {
        (self.cols * self.rows) as usize
    }

    pub fn blank_layer(&mut self) -> Layer {
        let id = self.next_id;
        self.next_id += 1;
        Layer {
            id,
            visible: true,
            alpha_lock: false,
            clipping: false,
            opacity: 1.0,
            blend: Blend::Normal,
            tiles: vec![None; self.tile_count()],
        }
    }

    pub fn allocated_tiles(&self) -> usize {
        self.layers.iter().map(|l| l.tiles.iter().flatten().count()).sum()
    }

    /// Color de las capas visibles en un punto, premultiplicado.
    #[inline]
    pub fn composite_pixel(&self, x: u32, y: u32) -> Rgba {
        let mut out = [0u8; 4];
        let mut base = 0;
        for (n, l) in self.layers.iter().enumerate() {
            if !l.clipping {
                base = n;
            }
            if !l.visible {
                continue;
            }
            let p = l.raw(self.cols, x, y);
            if p[3] == 0 {
                continue;
            }
            let mut o = (l.opacity * 255.0).round() as u32;
            if base != n {
                let below = &self.layers[base];
                o = if below.visible {
                    mul255(o, below.raw(self.cols, x, y)[3] as u32)
                } else {
                    0
                };
            }
            out = l.blend.apply(out, p.map(|c| mul255(c as u32, o) as u8));
        }
        out
    }

    /// Une la capa `top` sobre la de abajo y la elimina.
    pub fn merge_down(&mut self, top: usize) {
        if top == 0 || top >= self.layers.len() {
            return;
        }
        let upper = self.layers.remove(top);
        // Al unir un recorte con su base, el recorte se aplica de forma definitiva.
        let clip_to_lower = upper.clipping && !self.layers[top - 1].clipping;
        let lower = &mut self.layers[top - 1];
        let lo = if lower.visible { (lower.opacity * 255.0).round() as u32 } else { 0 };
        let uo = if upper.visible { (upper.opacity * 255.0).round() as u32 } else { 0 };
        for (i, slot) in lower.tiles.iter_mut().enumerate() {
            let up = upper.tiles[i].as_ref();
            if up.is_none() && (slot.is_none() || lo == 255) {
                continue;
            }
            let data = Rc::make_mut(slot.get_or_insert_with(new_tile));
            for (k, px) in data.chunks_exact_mut(4).enumerate() {
                let mask = if clip_to_lower { px[3] as u32 } else { 255 };
                let mut d: Rgba = std::array::from_fn(|c| mul255(px[c] as u32, lo) as u8);
                if let Some(u) = up {
                    let s: Rgba = std::array::from_fn(|c| mul255(u[k * 4 + c] as u32, mul255(uo, mask)) as u8);
                    if s[3] > 0 {
                        d = upper.blend.apply(d, s);
                    }
                }
                px.copy_from_slice(&d);
            }
        }
        lower.opacity = 1.0;
        lower.visible = true;
        self.active = top - 1;
    }
}
