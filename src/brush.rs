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
    pub stabilizer: f32,
    pub grain: f32,
    /// Dispersión aleatoria, como fracción del tamaño.
    pub scatter: f32,
    /// Ancho de la punta respecto al largo (1 = redonda).
    pub aspect: f32,
    /// Giro de la punta en grados.
    pub angle: f32,
    /// Bordes sin suavizado.
    pub pixel: bool,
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
        stabilizer: 0.0,
        grain: 0.0,
        scatter: 0.0,
        aspect: 1.0,
        angle: 0.0,
        pixel: false,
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
            7 => (&mut self.stabilizer, 0.0, 0.95),
            8 => (&mut self.grain, 0.0, 1.0),
            9 => (&mut self.scatter, 0.0, 4.0),
            10 => (&mut self.aspect, 0.05, 1.0),
            11 => (&mut self.angle, 0.0, 180.0),
            _ => return None,
        })
    }

    pub fn set(&mut self, i: usize, v: f32) {
        if let Some((slot, lo, hi)) = self.slot(i) {
            if v.is_finite() {
                *slot = v.clamp(lo, hi);
            }
        }
    }

    pub fn get(mut self, i: usize) -> f32 {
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
