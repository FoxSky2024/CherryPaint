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
}

impl Blend {
    pub const ALL: [Blend; 4] = [Blend::Normal, Blend::Multiply, Blend::Screen, Blend::Add];

    /// Mezcla `src` (ya con la opacidad de la capa) sobre `dst`.
    #[inline]
    pub fn apply(self, dst: Rgba, src: Rgba) -> Rgba {
        if self == Blend::Normal {
            return over(dst, src);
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

#[derive(Clone)]
pub struct Layer {
    pub id: u32,
    pub visible: bool,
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
        for l in &self.layers {
            if !l.visible {
                continue;
            }
            let p = l.raw(self.cols, x, y);
            if p[3] == 0 {
                continue;
            }
            let o = (l.opacity * 255.0).round() as u32;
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
                let mut d: Rgba = std::array::from_fn(|c| mul255(px[c] as u32, lo) as u8);
                if let Some(u) = up {
                    let s: Rgba = std::array::from_fn(|c| mul255(u[k * 4 + c] as u32, uo) as u8);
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
