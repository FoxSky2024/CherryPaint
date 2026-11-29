//! Pinceles: parámetros, ajustes de fábrica y forma de cada sello.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Paint,
    Erase,
    Smudge,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Brush {
    pub kind: Kind,
    /// Diámetro en píxeles del lienzo.
    pub size: f32,
    /// Opacidad máxima de un trazo completo.
    pub opacity: f32,
    pub hardness: f32,
    /// Separación entre sellos, como fracción del tamaño.
    pub spacing: f32,
    /// Cuánta pintura deja cada sello.
    pub flow: f32,
    pub pressure_size: f32,
    pub pressure_opacity: f32,
    pub grain: f32,
    /// Dispersión aleatoria, como fracción del tamaño.
    pub scatter: f32,
    /// Ancho de la punta respecto al largo (1 = redonda).
    pub aspect: f32,
    /// Giro de la punta en grados.
    pub angle: f32,
    /// Bordes sin suavizado.
    pub pixel: bool,
    /// Largo de la punta afinada al empezar y al terminar el trazo (0 a 1).
    pub taper_start: f32,
    pub taper_end: f32,
}

impl Brush {
    pub const BASE: Brush = Brush {
        kind: Kind::Paint,
        size: 12.0,
        opacity: 1.0,
        hardness: 0.9,
        spacing: 0.08,
        flow: 1.0,
        pressure_size: 0.6,
        pressure_opacity: 0.0,
        grain: 0.0,
        scatter: 0.0,
        aspect: 1.0,
        angle: 0.0,
        pixel: false,
        taper_start: 0.0,
        taper_end: 0.0,
    };

    pub const PARAMS: usize = 12;

    /// (valor, mínimo, máximo) de cada parámetro ajustable desde la interfaz.
    fn slot(&mut self, i: usize) -> Option<(&mut f32, f32, f32)> {
        Some(match i {
            0 => (&mut self.size, 1.0, 600.0),
            1 => (&mut self.opacity, 0.01, 1.0),
            2 => (&mut self.hardness, 0.0, 1.0),
            3 => (&mut self.spacing, 0.02, 2.0),
            4 => (&mut self.flow, 0.01, 1.0),
            5 => (&mut self.pressure_size, 0.0, 1.0),
            6 => (&mut self.pressure_opacity, 0.0, 1.0),
            8 => (&mut self.grain, 0.0, 1.0),
            9 => (&mut self.scatter, 0.0, 4.0),
            10 => (&mut self.aspect, 0.05, 1.0),
            11 => (&mut self.angle, 0.0, 180.0),
            _ => return None,
        })
    }

    /// El 7 quedó libre (el estabilizador es global); se conserva para no
    /// cambiar el formato guardado. El parámetro 12 activa los bordes de píxel.
    pub const PIXEL: usize = 12;
    pub const TAPER_START: usize = 13;
    pub const TAPER_END: usize = 14;

    /// Largo en píxeles de una punta afinada con el ajuste `amount`.
    pub fn taper_length(&self, amount: f32) -> f32 {
        amount * self.size * 15.0
    }

    pub fn set(&mut self, i: usize, v: f32) {
        if i == Self::PIXEL {
            self.pixel = v > 0.5;
            return;
        }
        if i == Self::TAPER_START || i == Self::TAPER_END {
            if v.is_finite() {
                let slot = if i == Self::TAPER_START {
                    &mut self.taper_start
                } else {
                    &mut self.taper_end
                };
                *slot = v.clamp(0.0, 1.0);
            }
            return;
        }
        if let Some((slot, lo, hi)) = self.slot(i) {
            if v.is_finite() {
                *slot = v.clamp(lo, hi);
            }
        }
    }

    pub fn get(mut self, i: usize) -> f32 {
        match i {
            Self::PIXEL => return self.pixel as u8 as f32,
            Self::TAPER_START => return self.taper_start,
            Self::TAPER_END => return self.taper_end,
            _ => {}
        }
        self.slot(i).map_or(0.0, |s| *s.0)
    }
}

pub struct Preset {
    pub name: &'static str,
    pub brush: Brush,
}

const B: Brush = Brush::BASE;

pub const PRESETS: &[Preset] = &[
    Preset { name: "Pluma", brush: B },
    Preset {
        name: "Lápiz",
        brush: Brush {
            size: 8.0,
            hardness: 0.7,
            flow: 0.8,
            grain: 0.7,
            pressure_size: 0.2,
            pressure_opacity: 0.8,
            ..B
        },
    },
    Preset {
        name: "Marcador",
        brush: Brush {
            size: 36.0,
            opacity: 0.6,
            pressure_size: 0.0,
            ..B
        },
    },
    Preset {
        name: "Aerógrafo",
        brush: Brush {
            size: 90.0,
            hardness: 0.0,
            flow: 0.12,
            pressure_size: 0.0,
            pressure_opacity: 0.8,
            ..B
        },
    },
    Preset {
        name: "Acuarela",
        brush: Brush {
            size: 60.0,
            opacity: 0.7,
            hardness: 0.35,
            flow: 0.18,
            grain: 0.25,
            pressure_opacity: 0.6,
            ..B
        },
    },
    Preset {
        name: "Caligrafía",
        brush: Brush {
            size: 30.0,
            aspect: 0.2,
            angle: 45.0,
            spacing: 0.03,
            pressure_size: 0.3,
            ..B
        },
    },
    Preset {
        name: "Spray",
        brush: Brush {
            size: 10.0,
            scatter: 3.0,
            spacing: 0.15,
            flow: 0.8,
            hardness: 0.6,
            pressure_size: 0.0,
            ..B
        },
    },
    Preset {
        name: "Carboncillo",
        brush: Brush {
            size: 40.0,
            hardness: 0.4,
            flow: 0.55,
            grain: 1.0,
            scatter: 0.08,
            aspect: 0.6,
            angle: 20.0,
            pressure_opacity: 0.7,
            ..B
        },
    },
    Preset {
        name: "Píxel",
        brush: Brush {
            size: 4.0,
            hardness: 1.0,
            spacing: 0.1,
            pressure_size: 0.0,
            pixel: true,
            ..B
        },
    },
    Preset {
        name: "Difuminar",
        brush: Brush {
            kind: Kind::Smudge,
            size: 40.0,
            hardness: 0.3,
            flow: 0.7,
            spacing: 0.06,
            pressure_size: 0.0,
            ..B
        },
    },
    Preset {
        name: "Borrador",
        brush: Brush {
            kind: Kind::Erase,
            size: 30.0,
            ..B
        },
    },
    Preset {
        name: "Borrador suave",
        brush: Brush {
            kind: Kind::Erase,
            size: 80.0,
            hardness: 0.0,
            flow: 0.3,
            pressure_size: 0.0,
            ..B
        },
    },
];

/// Índice de un pincel por nombre; el primero si no existe.
pub fn preset(name: &str) -> usize {
    PRESETS.iter().position(|p| p.name == name).unwrap_or(0)
}

#[inline]
pub fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 13)
}

/// Un sello concreto, listo para consultar su cobertura píxel a píxel.
#[derive(Clone, Copy)]
pub struct Dab {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub alpha: f32,
    sin: f32,
    cos: f32,
    aspect: f32,
    hardness: f32,
    grain: f32,
    pixel: bool,
}

impl Dab {
    pub fn new(b: &Brush, x: f32, y: f32, radius: f32, alpha: f32, angle: f32) -> Dab {
        let (sin, cos) = angle.to_radians().sin_cos();
        let (x, y) = if b.pixel { (x.floor() + 0.5, y.floor() + 0.5) } else { (x, y) };
        Dab {
            x,
            y,
            radius: radius.max(0.5),
            alpha,
            sin,
            cos,
            aspect: b.aspect,
            hardness: b.hardness,
            grain: b.grain,
            pixel: b.pixel,
        }
    }

    /// Rectángulo [x0, y0, x1, y1) que puede tocar.
    pub fn bounds(&self) -> [i32; 4] {
        let r = self.radius + 1.0;
        [
            (self.x - r).floor() as i32,
            (self.y - r).floor() as i32,
            (self.x + r).ceil() as i32,
            (self.y + r).ceil() as i32,
        ]
    }

    #[inline]
    pub fn coverage(&self, px: u32, py: u32) -> f32 {
        let dx = px as f32 + 0.5 - self.x;
        let dy = py as f32 + 0.5 - self.y;
        let u = dx * self.cos + dy * self.sin;
        let v = (dy * self.cos - dx * self.sin) / self.aspect;
        let d2 = u * u + v * v;
        let outer = self.radius + 0.5;
        if d2 >= outer * outer {
            return 0.0;
        }
        let d = d2.sqrt();
        if self.pixel {
            return if d <= self.radius { self.alpha } else { 0.0 };
        }
        // Borde suavizado de un píxel más la caída según la dureza.
        let mut c = (outer - d).min(1.0);
        let inner = self.radius * self.hardness;
        if d > inner {
            let t = ((self.radius - d) / (self.radius - inner).max(1.0)).clamp(0.0, 1.0);
            let soft = t * t * (3.0 - 2.0 * t);
            c *= if self.hardness >= 0.99 { 1.0 } else { soft };
        }
        if self.grain > 0.0 {
            let noise = (hash(px, py) & 255) as f32 / 255.0;
            c *= 1.0 - self.grain * noise;
        }
        c * self.alpha
    }
}

// ---- Biblioteca: los pinceles de fábrica, con sus cambios, y los propios ----

const LIBRARY_MAGIC: &[u8; 4] = b"CPB2";
/// Formato anterior, sin el afinado de las puntas.
const LIBRARY_V1: &[u8; 4] = b"CPB1";

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    /// Vacío en los de fábrica: su nombre sale de `PRESETS`.
    custom_name: String,
    pub brush: Brush,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Library {
    /// Primero los de fábrica, en el orden de `PRESETS`; después los propios.
    pub entries: Vec<Entry>,
}

impl Default for Library {
    fn default() -> Library {
        Library {
            entries: PRESETS
                .iter()
                .map(|p| Entry {
                    custom_name: String::new(),
                    brush: p.brush,
                })
                .collect(),
        }
    }
}

fn clean_name(name: &str) -> Option<String> {
    let n: String = name.trim().chars().take(40).collect();
    (!n.is_empty()).then_some(n)
}

impl Library {
    pub const MAX: usize = 200;

    pub fn is_custom(&self, i: usize) -> bool {
        i >= PRESETS.len() && i < self.entries.len()
    }

    pub fn name(&self, i: usize) -> &str {
        match PRESETS.get(i) {
            Some(p) => p.name,
            None => self.entries.get(i).map_or("", |e| &e.custom_name),
        }
    }

    /// Añade una copia como pincel propio y devuelve su posición.
    pub fn add(&mut self, name: &str, brush: Brush) -> Option<usize> {
        if self.entries.len() >= Self::MAX {
            return None;
        }
        self.entries.push(Entry {
            custom_name: clean_name(name)?,
            brush,
        });
        Some(self.entries.len() - 1)
    }

    pub fn rename(&mut self, i: usize, name: &str) -> bool {
        match clean_name(name) {
            Some(n) if self.is_custom(i) => {
                self.entries[i].custom_name = n;
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, i: usize) -> bool {
        let ok = self.is_custom(i);
        if ok {
            self.entries.remove(i);
        }
        ok
    }

    pub fn save(&self) -> Vec<u8> {
        let mut out = LIBRARY_MAGIC.to_vec();
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        for (i, e) in self.entries.iter().enumerate() {
            let name = self.name(i).as_bytes();
            out.push(name.len() as u8);
            out.extend_from_slice(name);
            let kind = match e.brush.kind {
                Kind::Paint => 0,
                Kind::Erase => 1,
                Kind::Smudge => 2,
            };
            out.extend_from_slice(&[kind, e.brush.pixel as u8]);
            for p in 0..Brush::PARAMS {
                out.extend_from_slice(&e.brush.get(p).to_le_bytes());
            }
            for amount in [e.brush.taper_start, e.brush.taper_end] {
                out.extend_from_slice(&amount.to_le_bytes());
            }
        }
        out
    }

    /// Los de fábrica se reconocen por nombre, para que añadir pinceles en
    /// versiones futuras no mezcle los ajustes guardados.
    pub fn load(data: &[u8]) -> Result<Library, &'static str> {
        const BAD: &str = "la biblioteca de pinceles está dañada";
        let mut at = 0;
        let mut take = |n: usize| {
            let part = data.get(at..at + n).ok_or(BAD)?;
            at += n;
            Ok::<_, &str>(part)
        };
        let magic = take(4)?;
        let tapers = magic == LIBRARY_MAGIC;
        if !tapers && magic != LIBRARY_V1 {
            return Err(BAD);
        }
        let count = u16::from_le_bytes(take(2)?.try_into().unwrap()) as usize;
        if count > Self::MAX {
            return Err(BAD);
        }
        let mut library = Library::default();
        for _ in 0..count {
            let len = take(1)?[0] as usize;
            let name = std::str::from_utf8(take(len)?).map_err(|_| BAD)?;
            let head = take(2)?;
            let kind = match head[0] {
                0 => Kind::Paint,
                1 => Kind::Erase,
                2 => Kind::Smudge,
                _ => return Err(BAD),
            };
            let mut brush = Brush {
                kind,
                pixel: head[1] != 0,
                ..Brush::BASE
            };
            for p in 0..Brush::PARAMS {
                brush.set(p, f32::from_le_bytes(take(4)?.try_into().unwrap()));
            }
            if tapers {
                for p in [Brush::TAPER_START, Brush::TAPER_END] {
                    brush.set(p, f32::from_le_bytes(take(4)?.try_into().unwrap()));
                }
            }
            match PRESETS.iter().position(|p| p.name == name) {
                Some(i) => library.entries[i].brush = brush,
                None => {
                    library.add(name, brush).ok_or(BAD)?;
                }
            }
        }
        Ok(library)
    }

    /// Muestra de un trazo en forma de S, en RGBA sin premultiplicar.
    pub fn preview(&self, i: usize, width: u32, height: u32) -> Vec<u8> {
        let mut e = crate::engine::Engine::new(width, height);
        let (w, h) = (width as f32, height as f32);
        let Some(entry) = self.entries.get(i) else {
            return vec![0; (width * height * 4) as usize];
        };
        e.color = [242, 242, 244];
        if entry.brush.kind != Kind::Paint {
            // Borrar y difuminar necesitan algo debajo.
            e.brush = Brush {
                size: h * 0.6,
                pressure_size: 0.0,
                ..Brush::BASE
            };
            e.pointer_down(w * 0.12, h * 0.5, 1.0);
            e.pointer_move(w * 0.5, h * 0.5, 1.0);
            e.pointer_up();
            e.color = [200, 30, 85];
            e.pointer_down(w * 0.5, h * 0.5, 1.0);
            e.pointer_move(w * 0.88, h * 0.5, 1.0);
            e.pointer_up();
        }
        e.brush = entry.brush;
        // Una punta dispersa necesita ser más pequeña para caber.
        e.brush.size = entry.brush.size.min(h * 0.4 / (1.0 + entry.brush.scatter));
        const STEPS: u32 = 40;
        for s in 0..=STEPS {
            let t = s as f32 / STEPS as f32;
            let x = w * (0.1 + 0.8 * t);
            let y = h * (0.5 - 0.22 * (t * std::f32::consts::TAU).sin());
            let pressure = 0.25 + 0.75 * (t * std::f32::consts::PI).sin();
            if s == 0 {
                e.pointer_down(x, y, pressure);
            } else {
                e.pointer_move(x, y, pressure);
            }
        }
        e.pointer_up();
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                out.extend_from_slice(&e.doc.layers[0].pixel(&e.doc, x, y));
            }
        }
        out
    }
}
