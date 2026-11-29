//! Exportación sin dependencias: PNG, JPEG, PSD con capas y proyecto propio.

use crate::color::{over, unpremultiply};
use crate::doc::{new_tile, Blend, Doc, TILE, TILE_BYTES};
use std::rc::Rc;

fn flat_row(doc: &Doc, y: u32, transparent: bool, row: &mut Vec<u8>) {
    row.clear();
    for x in 0..doc.width {
        let p = doc.composite_pixel(x, y);
        let p = if transparent { unpremultiply(p) } else { over([255; 4], p) };
        row.extend_from_slice(&p);
    }
}

/// Imagen final en RGBA.
pub fn flatten(doc: &Doc, transparent: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((doc.width * doc.height * 4) as usize);
    let mut row = Vec::new();
    for y in 0..doc.height {
        flat_row(doc, y, transparent, &mut row);
        out.extend_from_slice(&row);
    }
    out
}

/// Imagen reducida para la galería, sobre papel blanco. Cada píxel promedia
/// varias muestras para que las líneas finas no desaparezcan.
pub fn thumbnail(doc: &Doc, max_side: u32) -> (u32, u32, Vec<u8>) {
    let long = doc.width.max(doc.height);
    let side = max_side.clamp(1, long);
    let w = (doc.width * side / long).max(1);
    let h = (doc.height * side / long).max(1);
    let step = long as f32 / side as f32;
    let n = (step.ceil() as u32).clamp(1, 4);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for j in 0..n {
                for i in 0..n {
                    let cx = ((x as f32 + (i as f32 + 0.5) / n as f32) * step) as u32;
                    let cy = ((y as f32 + (j as f32 + 0.5) / n as f32) * step) as u32;
                    let p = over([255; 4], doc.composite_pixel(cx.min(doc.width - 1), cy.min(doc.height - 1)));
                    (0..4).for_each(|c| sum[c] += p[c] as u32);
                }
            }
            out.extend(sum.map(|v| ((v + n * n / 2) / (n * n)) as u8));
        }
    }
    (w, h, out)
}

// ---- PNG ----

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    #[inline]
    fn put(&mut self, v: u32, len: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += len;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    /// Los códigos Huffman van con el bit más significativo primero.
    #[inline]
    fn code(&mut self, v: u32, len: u32) {
        self.put(v.reverse_bits() >> (32 - len), len);
    }
    fn symbol(&mut self, s: u32) {
        match s {
            0..=143 => self.code(0x30 + s, 8),
            144..=255 => self.code(0x190 + s - 144, 9),
            256..=279 => self.code(s - 256, 7),
            _ => self.code(0xC0 + s - 280, 8),
        }
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385,
    24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];

/// Compresor zlib rápido: LZ77 con un candidato y Huffman fijo.
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut b = Bits {
        out: vec![0x78, 0x01],
        acc: 0,
        n: 0,
    };
    b.put(1, 1);
    b.put(1, 2);
    let mut head = vec![usize::MAX; 1 << 15];
    let hash = |i: usize| {
        let v = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], 0]);
        (v.wrapping_mul(0x9E37_79B1) >> 17) as usize
    };
    let mut i = 0;
    while i < data.len() {
        let mut len = 0;
        let mut dist = 0;
        if i + 3 <= data.len() {
            let h = hash(i);
            let j = head[h];
            head[h] = i;
            // Se prueba también la repetición inmediata, común en zonas lisas.
            for c in [j, i.wrapping_sub(1)] {
                if c < i && i - c <= 32768 {
                    let max = (data.len() - i).min(258);
                    let n = (0..max).take_while(|&k| data[c + k] == data[i + k]).count();
                    if n > len {
                        len = n;
                        dist = i - c;
                    }
                }
            }
        }
        if len >= 3 {
            let l = LEN_BASE.iter().rposition(|&x| x as usize <= len).unwrap();
            b.symbol(257 + l as u32);
            b.put((len - LEN_BASE[l] as usize) as u32, LEN_EXTRA[l] as u32);
            let d = DIST_BASE.iter().rposition(|&x| x as usize <= dist).unwrap();
            b.code(d as u32, 5);
            b.put((dist - DIST_BASE[d] as usize) as u32, DIST_EXTRA[d] as u32);
            i += len;
        } else {
            b.symbol(data[i] as u32);
            i += 1;
        }
    }
    b.symbol(256);
    b.put(0, 7);
    let (mut a, mut s) = (1u32, 0u32);
    for block in data.chunks(5552) {
        for &x in block {
            a += x as u32;
            s += a;
        }
        a %= 65521;
        s %= 65521;
    }
    b.out.extend_from_slice(&((s << 16) | a).to_be_bytes());
    b.out
}

fn crc32(data: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|n| (0..8).fold(n as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }));
    !data.iter().fold(!0u32, |c, &b| table[((c ^ b as u32) & 255) as usize] ^ (c >> 8))
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

pub fn png(doc: &Doc, transparent: bool) -> Vec<u8> {
    let stride = doc.width as usize * 4;
    let mut raw = Vec::with_capacity((stride + 1) * doc.height as usize);
    let (mut row, mut prev) = (Vec::new(), vec![0u8; stride]);
    for y in 0..doc.height {
        flat_row(doc, y, transparent, &mut row);
        raw.push(2); // filtro "arriba"
        raw.extend(row.iter().zip(&prev).map(|(a, b)| a.wrapping_sub(*b)));
        std::mem::swap(&mut row, &mut prev);
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&doc.width.to_be_bytes());
    ihdr.extend_from_slice(&doc.height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

// ---- JPEG (línea base, sin submuestreo) ----

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56,
    57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
const Q_LUMA: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22,
    37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const Q_CHROMA: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

/// Tabla Huffman propia y válida: 12 símbolos DC de 4 bits; para AC, códigos de 8 y 9 bits.
fn ac_symbols() -> Vec<u8> {
    let mut v = vec![0x00u8, 0xF0];
    for run in 0..16u8 {
        for size in 1..=10u8 {
            v.push(run << 4 | size);
        }
    }
    v
}

struct JpegBits {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl JpegBits {
    fn put(&mut self, v: u32, len: u32) {
        for i in (0..len).rev() {
            self.acc = (self.acc << 1) | ((v >> i) & 1);
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.acc as u8);
                if self.acc == 0xFF {
                    self.out.push(0);
                }
                self.acc = 0;
                self.n = 0;
            }
        }
    }
}

/// Cantidad de bits de un coeficiente y los bits que lo representan.
fn magnitude(v: i32) -> (u32, u32) {
    let size = 32 - v.unsigned_abs().leading_zeros();
    let bits = if v < 0 { v - 1 } else { v } as u32 & ((1u32 << size) - 1);
    (size, bits)
}

pub fn jpeg(doc: &Doc, quality: u8) -> Vec<u8> {
    let q = quality.clamp(1, 100) as u32;
    let scale = if q < 50 { 5000 / q } else { 200 - q * 2 };
    let table = |base: &[u8; 64]| -> [u8; 64] { std::array::from_fn(|i| ((base[i] as u32 * scale + 50) / 100).clamp(1, 255) as u8) };
    let quant = [table(&Q_LUMA), table(&Q_CHROMA)];
    let ac = ac_symbols();
    // Los 162 símbolos AC: 94 con 8 bits y 68 con 9 bits.
    const SHORT: usize = 94;
    let mut codes = [(0u32, 0u32); 256];
    for (i, &s) in ac.iter().enumerate() {
        codes[s as usize] = if i < SHORT {
            (i as u32, 8)
        } else {
            (((SHORT as u32) << 1) + (i - SHORT) as u32, 9)
        };
    }

    let mut out = vec![0xFF, 0xD8];
    let seg = |out: &mut Vec<u8>, marker: u8, data: &[u8]| {
        out.extend_from_slice(&[0xFF, marker]);
        out.extend_from_slice(&(data.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(data);
    };
    seg(&mut out, 0xE0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    for (id, t) in quant.iter().enumerate() {
        let mut d = vec![id as u8];
        d.extend(ZIGZAG.iter().map(|&z| t[z]));
        seg(&mut out, 0xDB, &d);
    }
    let mut sof = vec![8];
    sof.extend_from_slice(&(doc.height as u16).to_be_bytes());
    sof.extend_from_slice(&(doc.width as u16).to_be_bytes());
    sof.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    seg(&mut out, 0xC0, &sof);
    let mut dht = vec![0x00];
    let mut counts = [0u8; 16];
    counts[3] = 12;
    dht.extend_from_slice(&counts);
    dht.extend(0..12u8);
    seg(&mut out, 0xC4, &dht);
    let mut dht = vec![0x10];
    let mut counts = [0u8; 16];
    counts[7] = SHORT as u8;
    counts[8] = (ac.len() - SHORT) as u8;
    dht.extend_from_slice(&counts);
    dht.extend_from_slice(&ac);
    seg(&mut out, 0xC4, &dht);
    seg(&mut out, 0xDA, &[3, 1, 0, 2, 0, 3, 0, 0, 63, 0]);

    let cos: [[f32; 8]; 8] = std::array::from_fn(|u| {
        let c = if u == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
        std::array::from_fn(|x| 0.5 * c * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos())
    });
    let mut bits = JpegBits { out, acc: 0, n: 0 };
    let mut dc = [0i32; 3];
    let mut band: Vec<Vec<u8>> = vec![Vec::new(); 8];
    for by in (0..doc.height).step_by(8) {
        for (i, row) in band.iter_mut().enumerate() {
            flat_row(doc, (by + i as u32).min(doc.height - 1), false, row);
        }
        for bx in (0..doc.width).step_by(8) {
            let mut planes = [[0f32; 64]; 3];
            for (y, line) in band.iter().enumerate() {
                for x in 0..8 {
                    let o = ((bx + x as u32).min(doc.width - 1) * 4) as usize;
                    let (r, g, b) = (line[o] as f32, line[o + 1] as f32, line[o + 2] as f32);
                    planes[0][y * 8 + x] = 0.299 * r + 0.587 * g + 0.114 * b - 128.0;
                    planes[1][y * 8 + x] = -0.168736 * r - 0.331264 * g + 0.5 * b;
                    planes[2][y * 8 + x] = 0.5 * r - 0.418688 * g - 0.081312 * b;
                }
            }
            for (n, plane) in planes.iter().enumerate() {
                // DCT en dos pasadas: filas y luego columnas.
                let mut tmp = [0f32; 64];
                for y in 0..8 {
                    for u in 0..8 {
                        tmp[y * 8 + u] = (0..8).map(|x| plane[y * 8 + x] * cos[u][x]).sum();
                    }
                }
                let t = &quant[(n > 0) as usize];
                let mut coef = [0i32; 64];
                for (k, &z) in ZIGZAG.iter().enumerate() {
                    let (u, v) = (z % 8, z / 8);
                    let f: f32 = (0..8).map(|y| tmp[y * 8 + u] * cos[v][y]).sum();
                    coef[k] = ((f / t[z] as f32).round() as i32).clamp(-1023, 1023);
                }
                let (size, v) = magnitude(coef[0] - dc[n]);
                dc[n] = coef[0];
                bits.put(size, 4);
                bits.put(v, size);
                let mut run = 0;
                for &c in &coef[1..] {
                    if c == 0 {
                        run += 1;
                        continue;
                    }
                    while run > 15 {
                        let (code, len) = codes[0xF0];
                        bits.put(code, len);
                        run -= 16;
                    }
                    let (size, v) = magnitude(c);
                    let (code, len) = codes[(run << 4 | size) as usize];
                    bits.put(code, len);
                    bits.put(v, size);
                    run = 0;
                }
                if run > 0 {
                    let (code, len) = codes[0];
                    bits.put(code, len);
                }
            }
        }
    }
    let rest = (8 - bits.n) % 8;
    bits.put((1 << rest) - 1, rest);
    let mut out = bits.out;
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

// ---- PSD ----

/// Compresión PackBits de una fila.
fn packbits(row: &[u8], out: &mut Vec<u8>) {
    let run_at = |i: usize| row[i..].iter().take(128).take_while(|&&b| b == row[i]).count();
    let mut i = 0;
    while i < row.len() {
        let n = run_at(i);
        if n >= 3 {
            out.extend_from_slice(&[(257 - n) as u8, row[i]]);
            i += n;
        } else {
            let start = i;
            while i < row.len() && i - start < 128 && run_at(i) < 3 {
                i += 1;
            }
            out.push((i - start - 1) as u8);
            out.extend_from_slice(&row[start..i]);
        }
    }
}

/// Tabla de longitudes y filas comprimidas de un canal.
fn rle_plane<'a>(rows: impl Iterator<Item = &'a [u8]>, lengths: &mut Vec<u8>, data: &mut Vec<u8>) {
    for row in rows {
        let before = data.len();
        packbits(row, data);
        lengths.extend_from_slice(&((data.len() - before) as u16).to_be_bytes());
    }
}

/// Photoshop (RGB de 8 bits) con las capas por separado.
pub fn psd(doc: &Doc) -> Vec<u8> {
    let (w, h) = (doc.width, doc.height);
    let be32 = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_be_bytes());
    let be16 = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_be_bytes());

    // Cada capa se recorta a los bloques que usa.
    let boxes: Vec<[u32; 4]> = doc
        .layers
        .iter()
        .map(|l| {
            let mut b: Option<[u32; 4]> = None;
            for (i, _) in l.tiles.iter().enumerate().filter(|(_, t)| t.is_some()) {
                let (x, y) = ((i as u32 % doc.cols) * TILE, (i as u32 / doc.cols) * TILE);
                let n = [x, y, (x + TILE).min(w), (y + TILE).min(h)];
                b = Some(b.map_or(n, |a| [a[0].min(n[0]), a[1].min(n[1]), a[2].max(n[2]), a[3].max(n[3])]));
            }
            b.unwrap_or([0, 0, 1, 1])
        })
        .collect();

    let mut records = Vec::new();
    let mut pixels = Vec::new();
    for (n, (l, b)) in doc.layers.iter().zip(&boxes).enumerate() {
        for v in [b[1], b[0], b[3], b[2]] {
            be32(&mut records, v);
        }
        be16(&mut records, 4);
        let (bw, bh) = ((b[2] - b[0]) as usize, (b[3] - b[1]) as usize);
        let mut planes: [(Vec<u8>, Vec<u8>); 4] = Default::default();
        let mut split = vec![0u8; bw * 4];
        for y in b[1]..b[1] + bh as u32 {
            for x in 0..bw {
                let p = unpremultiply(l.raw(doc.cols, b[0] + x as u32, y));
                for c in 0..4 {
                    split[c * bw + x] = p[c];
                }
            }
            for (c, (lengths, data)) in planes.iter_mut().enumerate() {
                rle_plane(std::iter::once(&split[c * bw..(c + 1) * bw]), lengths, data);
            }
        }
        for (id, (lengths, data)) in [0i16, 1, 2, -1].iter().zip(planes) {
            records.extend_from_slice(&id.to_be_bytes());
            be32(&mut records, (2 + lengths.len() + data.len()) as u32);
            be16(&mut pixels, 1);
            pixels.extend(lengths);
            pixels.extend(data);
        }
        records.extend_from_slice(b"8BIM");
        records.extend_from_slice(match l.blend {
            Blend::Normal => b"norm",
            Blend::Multiply => b"mul ",
            Blend::Screen => b"scrn",
            Blend::Add => b"lddg",
            Blend::Overlay => b"over",
            Blend::SoftLight => b"sLit",
            Blend::Darken => b"dark",
            Blend::Lighten => b"lite",
        });
        let flags = (if l.visible { 0 } else { 2 }) | l.alpha_lock as u8;
        records.extend_from_slice(&[(l.opacity * 255.0).round() as u8, l.clipping as u8, flags, 0]);
        let name = format!("Capa {}", n + 1);
        let mut pascal = vec![name.len() as u8];
        pascal.extend_from_slice(name.as_bytes());
        while pascal.len() % 4 != 0 {
            pascal.push(0);
        }
        be32(&mut records, 8 + pascal.len() as u32);
        be32(&mut records, 0);
        be32(&mut records, 0);
        records.extend_from_slice(&pascal);
    }

    let mut info = Vec::new();
    be16(&mut info, doc.layers.len() as u16);
    info.extend(records);
    info.extend(pixels);
    if info.len() % 2 != 0 {
        info.push(0);
    }

    let mut out = b"8BPS".to_vec();
    be16(&mut out, 1);
    out.extend_from_slice(&[0; 6]);
    be16(&mut out, 3);
    be32(&mut out, h);
    be32(&mut out, w);
    be16(&mut out, 8);
    be16(&mut out, 3);
    be32(&mut out, 0);
    be32(&mut out, 0);
    be32(&mut out, info.len() as u32 + 8);
    be32(&mut out, info.len() as u32);
    out.extend(info);
    be32(&mut out, 0);
    // Imagen aplanada, para los programas que no leen capas.
    be16(&mut out, 1);
    let mut planes: [(Vec<u8>, Vec<u8>); 3] = Default::default();
    let mut row = Vec::new();
    let mut channel = Vec::new();
    for y in 0..h {
        flat_row(doc, y, false, &mut row);
        for (c, (lengths, data)) in planes.iter_mut().enumerate() {
            channel.clear();
            channel.extend(row.chunks_exact(4).map(|p| p[c]));
            rle_plane(std::iter::once(&channel[..]), lengths, data);
        }
    }
    for (lengths, _) in &planes {
        out.extend_from_slice(lengths);
    }
    for (_, data) in planes {
        out.extend(data);
    }
    out
}

// ---- Proyecto .rustpaint ----

// La firma interna se mantiene para abrir proyectos de versiones anteriores.
const MAGIC: &[u8; 8] = b"CHERRY01";

/// Guarda capas y ajustes. Los bloques van comprimidos por repeticiones (RLE).
pub fn save_project(doc: &Doc) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let put = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_le_bytes());
    for n in [doc.width, doc.height, doc.layers.len() as u32, doc.active as u32] {
        put(&mut out, n);
    }
    for l in &doc.layers {
        let flags = l.visible as u8 | (l.alpha_lock as u8) << 1 | (l.clipping as u8) << 2;
        out.extend_from_slice(&[flags, Blend::ALL.iter().position(|&b| b == l.blend).unwrap() as u8]);
        out.extend_from_slice(&l.opacity.to_le_bytes());
        put(&mut out, l.tiles.iter().flatten().count() as u32);
        for (i, t) in l.tiles.iter().enumerate() {
            let Some(t) = t else { continue };
            put(&mut out, i as u32);
            let mut px = t.chunks_exact(4).peekable();
            while let Some(p) = px.next() {
                let mut n = 1u32;
                while px.peek() == Some(&p) {
                    px.next();
                    n += 1;
                }
                // Un bloque tiene 65536 píxeles: se guarda n - 1 en 16 bits.
                out.extend_from_slice(&((n - 1) as u16).to_le_bytes());
                out.extend_from_slice(p);
            }
        }
    }
    out
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], &'static str> {
        if self.0.len() < n {
            return Err("el archivo está incompleto");
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], &'static str> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn u32(&mut self) -> Result<u32, &'static str> {
        Ok(u32::from_le_bytes(self.array()?))
    }
}

pub fn load_project(data: &[u8]) -> Result<Doc, &'static str> {
    let mut r = Reader(data);
    if r.take(8)? != MAGIC {
        return Err("no es un proyecto de RustPaint");
    }
    let (w, h, count, active) = (r.u32()?, r.u32()?, r.u32()? as usize, r.u32()? as usize);
    let side = 1..=Doc::MAX_SIDE;
    if !side.contains(&w) || !side.contains(&h) || count == 0 || count > Doc::MAX_LAYERS || active >= count {
        return Err("los datos del proyecto no son válidos");
    }
    let mut doc = Doc::new(w, h);
    doc.layers.clear();
    doc.next_id = 1;
    // Tope de memoria para un archivo dañado o malintencionado.
    let mut budget = (1usize << 30) / TILE_BYTES;
    for _ in 0..count {
        let mut l = doc.blank_layer();
        let [flags, blend] = r.array()?;
        l.visible = flags & 1 != 0;
        l.alpha_lock = flags & 2 != 0;
        l.clipping = flags & 4 != 0;
        l.blend = *Blend::ALL.get(blend as usize).ok_or("modo de mezcla desconocido")?;
        let opacity = f32::from_le_bytes(r.array()?);
        l.opacity = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
        for _ in 0..r.u32()? {
            let i = r.u32()? as usize;
            if i >= l.tiles.len() || budget == 0 {
                return Err("el proyecto es demasiado grande o está dañado");
            }
            budget -= 1;
            let mut t = new_tile();
            let buf = Rc::make_mut(&mut t);
            let mut at = 0;
            while at < TILE_BYTES {
                let n = u16::from_le_bytes(r.array()?) as usize + 1;
                let p: [u8; 4] = r.array()?;
                if at + n * 4 > TILE_BYTES || p[..3].iter().any(|&c| c > p[3]) {
                    return Err("un bloque de píxeles está dañado");
                }
                buf[at..at + n * 4].chunks_exact_mut(4).for_each(|d| d.copy_from_slice(&p));
                at += n * 4;
            }
            l.tiles[i] = Some(t);
        }
        doc.layers.push(l);
    }
    doc.active = active;
    Ok(doc)
}
