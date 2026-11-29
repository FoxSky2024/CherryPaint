//! Lector de códigos QR (ISO/IEC 18004) sobre una imagen RGBA.
//!
//! Pasos: blanco y negro, búsqueda de las tres marcas de las esquinas,
//! corrección de perspectiva, lectura de módulos, corrección de errores
//! Reed-Solomon e interpretación de los datos.

/// Bytes del primer código QR que se consiga leer.
pub fn decode(rgba: &[u8], width: usize, height: usize) -> Option<Vec<u8>> {
    if width < 21 || height < 21 || width.checked_mul(height)?.checked_mul(4)? != rgba.len() {
        return None;
    }
    let gray: Vec<u8> = rgba
        .chunks_exact(4)
        .map(|p| {
            let g = (p[0] as u32 * 54 + p[1] as u32 * 183 + p[2] as u32 * 19) >> 8;
            // Lo transparente se ve como papel blanco.
            (255 - p[3] as u32 + g * p[3] as u32 / 255) as u8
        })
        .collect();
    // Dos formas de pasar a blanco y negro: según cada zona o con un solo corte.
    [local_threshold(&gray, width, height), global_threshold(&gray)]
        .into_iter()
        .find_map(|dark| read_image(&Bitmap { dark, width, height }))
}

// ---- Blanco y negro ----

fn global_threshold(gray: &[u8]) -> Vec<bool> {
    // Método de Otsu: el corte que mejor separa dos grupos de grises.
    let mut histogram = [0u64; 256];
    for &g in gray {
        histogram[g as usize] += 1;
    }
    let total = gray.len() as f64;
    let sum: f64 = histogram.iter().enumerate().map(|(i, &n)| i as f64 * n as f64).sum();
    let (mut below, mut below_sum, mut best, mut cut) = (0.0, 0.0, 0.0, 127);
    for (i, &n) in histogram.iter().enumerate() {
        below += n as f64;
        below_sum += i as f64 * n as f64;
        let above = total - below;
        if below > 0.0 && above > 0.0 {
            let diff = below_sum / below - (sum - below_sum) / above;
            let score = below * above * diff * diff;
            if score > best {
                (best, cut) = (score, i);
            }
        }
    }
    gray.iter().map(|&g| g as usize <= cut).collect()
}

/// Cada píxel se compara con la media de su entorno; sirve con sombras.
fn local_threshold(gray: &[u8], w: usize, h: usize) -> Vec<bool> {
    let mut sums = vec![0u64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0;
        for x in 0..w {
            row += gray[y * w + x] as u64;
            sums[(y + 1) * (w + 1) + x + 1] = sums[y * (w + 1) + x + 1] + row;
        }
    }
    let reach = (w.max(h) / 16).max(24);
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, y0, x1, y1) = (
                x.saturating_sub(reach),
                y.saturating_sub(reach),
                (x + reach).min(w),
                (y + reach).min(h),
            );
            let at = |x: usize, y: usize| sums[y * (w + 1) + x];
            let area = ((x1 - x0) * (y1 - y0)) as u64;
            let mean = (at(x1, y1) + at(x0, y0) - at(x0, y1) - at(x1, y0)) / area;
            (gray[i] as u64) * 100 < mean * 85
        })
        .collect()
}

struct Bitmap {
    dark: Vec<bool>,
    width: usize,
    height: usize,
}

impl Bitmap {
    fn at(&self, x: f32, y: f32) -> Option<bool> {
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| self.dark[y as usize * self.width + x as usize])
    }

    fn get(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.width + x]
    }
}

// ---- Marcas de las esquinas ----

#[derive(Clone, Copy, Debug)]
struct Mark {
    x: f32,
    y: f32,
    module: f32,
    seen: u32,
}

/// Las marcas cumplen la proporción 1:1:3:1:1 en cualquier dirección.
fn finder_ratio(runs: &[usize; 5]) -> bool {
    let total: usize = runs.iter().sum();
    if total < 7 || runs.contains(&0) {
        return false;
    }
    let unit = total as f32 / 7.0;
    runs.iter()
        .zip([1.0, 1.0, 3.0, 1.0, 1.0])
        .all(|(&r, n)| (r as f32 - n * unit).abs() <= n * unit * 0.5 + 0.5)
}

/// Mide las cinco franjas que pasan por (x, y) en la dirección (dx, dy) y
/// devuelve el centro (desplazamiento respecto al punto) y la longitud total.
fn cross_check(map: &Bitmap, x: usize, y: usize, dx: isize, dy: isize, longest: usize) -> Option<(f32, f32)> {
    let dark = |step: isize| {
        let (px, py) = (x as isize + dx * step, y as isize + dy * step);
        (px >= 0 && py >= 0 && (px as usize) < map.width && (py as usize) < map.height).then(|| map.get(px as usize, py as usize))
    };
    if dark(0) != Some(true) {
        return None;
    }
    let mut runs = [0usize; 5];
    let mut ends = [0isize; 2];
    for (side, direction) in [(0, -1), (1, 1)] {
        let mut step = if side == 0 { 0 } else { 1 };
        for (n, want) in [true, false, true].into_iter().enumerate() {
            let slot = (2 + direction * n as isize) as usize;
            while dark(step * direction) == Some(want) && runs[slot] <= longest {
                runs[slot] += 1;
                step += 1;
            }
        }
        ends[side] = step;
    }
    if !finder_ratio(&runs) {
        return None;
    }
    let total: usize = runs.iter().sum();
    let first = -(ends[0] - 1) as f32;
    let center = first + (runs[0] + runs[1]) as f32 + runs[2] as f32 / 2.0 - 0.5;
    Some((center, total as f32))
}

fn find_marks(map: &Bitmap) -> Vec<Mark> {
    let mut marks: Vec<Mark> = Vec::new();
    let mut runs = Vec::new();
    for y in 0..map.height {
        // Longitud de cada franja de la fila, empezando por una clara.
        runs.clear();
        let (mut current, mut len) = (false, 0usize);
        for x in 0..map.width {
            if map.get(x, y) != current {
                runs.push(len);
                (current, len) = (!current, 0);
            }
            len += 1;
        }
        runs.push(len);
        let mut start = runs.first().copied().unwrap_or(0);
        let mut i = 1;
        while i + 4 < runs.len() {
            let five: [usize; 5] = runs[i..i + 5].try_into().unwrap();
            if finder_ratio(&five) {
                let x = start + five[0] + five[1] + five[2] / 2;
                if let Some(mark) = confirm(map, x, y, five.iter().sum()) {
                    add_mark(&mut marks, mark);
                }
            }
            start += runs[i] + runs[i + 1];
            i += 2;
        }
    }
    marks.sort_by_key(|m| std::cmp::Reverse(m.seen));
    marks
}

fn confirm(map: &Bitmap, x: usize, y: usize, span: usize) -> Option<Mark> {
    let (down, tall) = cross_check(map, x, y, 0, 1, span)?;
    let cy = y as f32 + down;
    let (right, wide) = cross_check(map, x, cy.round() as usize, 1, 0, span)?;
    let cx = x as f32 + right;
    if (tall - wide).abs() > 0.5 * tall.max(wide) {
        return None;
    }
    // La diagonal descarta coincidencias entre los datos.
    cross_check(map, cx.round() as usize, cy.round() as usize, 1, 1, span)?;
    Some(Mark {
        x: cx + 0.5,
        y: cy + 0.5,
        module: (tall + wide) / 14.0,
        seen: 1,
    })
}

fn add_mark(marks: &mut Vec<Mark>, new: Mark) {
    for m in marks.iter_mut() {
        if (m.x - new.x).abs() <= m.module * 2.0 && (m.y - new.y).abs() <= m.module * 2.0 {
            let n = m.seen as f32;
            m.x = (m.x * n + new.x) / (n + 1.0);
            m.y = (m.y * n + new.y) / (n + 1.0);
            m.module = (m.module * n + new.module) / (n + 1.0);
            m.seen += 1;
            return;
        }
    }
    marks.push(new);
}

fn distance(a: &Mark, b: &Mark) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Grupos de tres marcas que forman la esquina de un cuadrado, en el orden
/// arriba-izquierda, arriba-derecha, abajo-izquierda; primero los mejores.
fn corners(marks: &[Mark]) -> Vec<[Mark; 3]> {
    let marks = &marks[..marks.len().min(14)];
    let mut found = Vec::new();
    for a in 0..marks.len() {
        for b in a + 1..marks.len() {
            for c in b + 1..marks.len() {
                let mut t = [marks[a], marks[b], marks[c]];
                let sides = [distance(&t[1], &t[2]), distance(&t[0], &t[2]), distance(&t[0], &t[1])];
                // El vértice opuesto al lado más largo es la esquina.
                let corner = (0..3).max_by(|&i, &j| sides[i].total_cmp(&sides[j])).unwrap();
                t.swap(0, corner);
                let (p, q) = (distance(&t[0], &t[1]), distance(&t[0], &t[2]));
                let diagonal = distance(&t[1], &t[2]);
                let modules: [f32; 3] = t.map(|m| m.module);
                let (small, big) = (
                    modules.iter().copied().fold(f32::MAX, f32::min),
                    modules.iter().copied().fold(0.0, f32::max),
                );
                let error = (p - q).abs() / p.max(q) + (diagonal / (p * p + q * q).sqrt() - 1.0).abs();
                if error > 0.35 || big > small * 1.6 || p.min(q) < big * 10.0 {
                    continue;
                }
                let cross = (t[1].x - t[0].x) * (t[2].y - t[0].y) - (t[1].y - t[0].y) * (t[2].x - t[0].x);
                if cross < 0.0 {
                    t.swap(1, 2);
                }
                found.push((error + (big / small - 1.0), t));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().take(6).map(|f| f.1).collect()
}

fn read_image(map: &Bitmap) -> Option<Vec<u8>> {
    corners(&find_marks(map)).into_iter().find_map(|t| read_symbol(map, &t))
}

/// Tamaño del módulo medido a lo largo de la línea entre dos marcas, que es
/// más preciso que el de las filas cuando el código está girado.
fn module_toward(map: &Bitmap, from: &Mark, to: &Mark) -> Option<f32> {
    let length = distance(from, to);
    let (ux, uy) = ((to.x - from.x) / length, (to.y - from.y) / length);
    let reach = |sign: f32| {
        let mut changes = 0;
        let mut last = true;
        let mut step = 0.0;
        while step < from.module * 12.0 {
            let dark = map.at(from.x + ux * step * sign, from.y + uy * step * sign).unwrap_or(false);
            if dark != last {
                changes += 1;
                last = dark;
                // Centro, anillo claro y anillo oscuro: la marca termina aquí.
                if changes == 3 {
                    return Some(step);
                }
            }
            step += 0.25;
        }
        None
    };
    Some((reach(1.0)? + reach(-1.0)?) / 7.0)
}

fn read_symbol(map: &Bitmap, t: &[Mark; 3]) -> Option<Vec<u8>> {
    let [top_left, top_right, bottom_left] = t;
    let along = [
        module_toward(map, top_left, top_right),
        module_toward(map, top_right, top_left),
        module_toward(map, top_left, bottom_left),
        module_toward(map, bottom_left, top_left),
    ];
    let measured: Vec<f32> = along.into_iter().flatten().collect();
    let rows = (top_left.module + top_right.module + bottom_left.module) / 3.0;
    let module = if measured.is_empty() {
        rows
    } else {
        measured.iter().sum::<f32>() / measured.len() as f32
    };
    let modules_apart = (distance(top_left, top_right) + distance(top_left, bottom_left)) / 2.0 / module;
    let guess = ((modules_apart + 7.0 - 17.0) / 4.0).round() as i32;
    // La medida puede fallar por una versión o dos en códigos grandes.
    [0, -1, 1, -2, 2]
        .into_iter()
        .map(|d| guess + d)
        .filter(|v| (1..=40).contains(v))
        .find_map(|version| read_version(map, t, version as usize))
}

fn read_version(map: &Bitmap, t: &[Mark; 3], version: usize) -> Option<Vec<u8>> {
    let [tl, tr, bl] = t;
    let side = 17 + 4 * version;
    let edge = side as f32 - 3.5;
    let far = (tr.x + bl.x - tl.x, tr.y + bl.y - tl.y);
    let corners = [(3.5, 3.5), (edge, 3.5), (3.5, edge)];
    let seen = [(tl.x, tl.y), (tr.x, tr.y), (bl.x, bl.y)];
    let affine = |fourth_module: (f32, f32), fourth: (f32, f32)| {
        Perspective::fit(
            [corners[0], corners[1], corners[2], fourth_module],
            [seen[0], seen[1], seen[2], fourth],
        )
    };
    // La marca pequeña cercana a la cuarta esquina corrige la perspectiva.
    if version >= 2 {
        let at = side as f32 - 6.5;
        let k = (at - 3.5) / (side as f32 - 7.0);
        let expected = (
            tl.x + (tr.x - tl.x) * k + (bl.x - tl.x) * k,
            tl.y + (tr.y - tl.y) * k + (bl.y - tl.y) * k,
        );
        let step = |m: &Mark| ((m.x - tl.x) / (side as f32 - 7.0), (m.y - tl.y) / (side as f32 - 7.0));
        for found in find_alignment(map, expected, step(tr), step(bl)) {
            let read = affine((at, at), found).and_then(|p| read_grid(map, &p, version));
            if read.is_some() {
                return read;
            }
        }
    }
    affine((edge, edge), far).and_then(|p| read_grid(map, &p, version))
}

/// Posibles centros de la marca pequeña (5×5), de mejor a peor.
fn find_alignment(map: &Bitmap, around: (f32, f32), right: (f32, f32), down: (f32, f32)) -> Vec<(f32, f32)> {
    let module = right.0.hypot(right.1);
    let reach = (module * 6.0).ceil() as i32;
    let step = (module / 4.0).max(0.5);
    let steps = (reach as f32 / step) as i32;
    let mut scored: Vec<(i32, f32, (f32, f32))> = Vec::new();
    for j in -steps..=steps {
        for i in -steps..=steps {
            let c = (around.0 + i as f32 * step, around.1 + j as f32 * step);
            let mut score = 0;
            for v in -2i32..=2 {
                for u in -2i32..=2 {
                    let want = u.abs().max(v.abs()) != 1;
                    let x = c.0 + right.0 * u as f32 + down.0 * v as f32;
                    let y = c.1 + right.1 * u as f32 + down.1 * v as f32;
                    score += (map.at(x, y) == Some(want)) as i32;
                }
            }
            if score >= 22 {
                scored.push((score, (c.0 - around.0).hypot(c.1 - around.1), c));
            }
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    // Los puntos vecinos del mejor se promedian para centrarlo.
    let mut groups: Vec<(i32, (f32, f32), f32)> = Vec::new();
    for (score, _, p) in scored {
        match groups.iter_mut().find(|g| (g.1 .0 - p.0).hypot(g.1 .1 - p.1) < module * 1.5) {
            Some(g) if g.0 == score => {
                g.1 = ((g.1 .0 * g.2 + p.0) / (g.2 + 1.0), (g.1 .1 * g.2 + p.1) / (g.2 + 1.0));
                g.2 += 1.0;
            }
            Some(_) => {}
            None => groups.push((score, p, 1.0)),
        }
    }
    groups.into_iter().take(4).map(|g| g.1).collect()
}

/// Transformación proyectiva de coordenadas de módulos a píxeles.
struct Perspective([f64; 8]);

impl Perspective {
    fn fit(from: [(f32, f32); 4], to: [(f32, f32); 4]) -> Option<Perspective> {
        let mut m = [[0f64; 9]; 8];
        for i in 0..4 {
            let (x, y) = (from[i].0 as f64, from[i].1 as f64);
            let (u, v) = (to[i].0 as f64, to[i].1 as f64);
            m[i * 2] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
            m[i * 2 + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
        }
        // Eliminación de Gauss-Jordan con pivote.
        for col in 0..8 {
            let pivot = (col..8).max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))?;
            if m[pivot][col].abs() < 1e-9 {
                return None;
            }
            m.swap(col, pivot);
            let top = m[col];
            for (row, line) in m.iter_mut().enumerate() {
                if row != col {
                    let k = line[col] / top[col];
                    for (a, b) in line.iter_mut().zip(top) {
                        *a -= k * b;
                    }
                }
            }
        }
        Some(Perspective(std::array::from_fn(|i| m[i][8] / m[i][i])))
    }

    fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        let [a, b, c, d, e, f, g, h] = self.0;
        let (x, y) = (x as f64, y as f64);
        let w = g * x + h * y + 1.0;
        (((a * x + b * y + c) / w) as f32, ((d * x + e * y + f) / w) as f32)
    }
}

fn read_grid(map: &Bitmap, p: &Perspective, version: usize) -> Option<Vec<u8>> {
    let side = 17 + 4 * version;
    let mut grid = vec![false; side * side];
    let mut outside = 0;
    for y in 0..side {
        for x in 0..side {
            let (px, py) = p.apply(x as f32 + 0.5, y as f32 + 0.5);
            match map.at(px, py) {
                Some(dark) => grid[y * side + x] = dark,
                None => outside += 1,
            }
        }
    }
    if outside > side {
        return None;
    }
    decode_grid(&grid, version)
}

// ---- Del cuadro de módulos a los bytes ----

/// Bytes de corrección por bloque y número de bloques, por nivel (L, M, Q, H).
#[rustfmt::skip]
const ECC_PER_BLOCK: [[u8; 40]; 4] = [
    [7,10,15,20,26,18,20,24,30,18,20,24,26,30,22,24,28,30,28,28,28,28,30,30,26,28,30,30,30,30,30,30,30,30,30,30,30,30,30,30],
    [10,16,26,18,24,16,18,22,22,26,30,22,22,24,24,28,28,26,26,26,26,28,28,28,28,28,28,28,28,28,28,28,28,28,28,28,28,28,28,28],
    [13,22,18,26,18,24,18,22,20,24,28,26,24,20,30,24,28,28,26,30,28,30,30,30,30,28,30,30,30,30,30,30,30,30,30,30,30,30,30,30],
    [17,28,22,16,22,28,26,26,24,28,24,28,22,24,24,30,28,28,26,28,30,24,30,30,30,30,30,30,30,30,30,30,30,30,30,30,30,30,30,30],
];
#[rustfmt::skip]
const BLOCKS: [[u8; 40]; 4] = [
    [1,1,1,1,1,2,2,2,2,4,4,4,4,4,6,6,6,6,7,8,8,9,9,10,12,12,12,13,14,15,16,17,18,19,19,20,21,22,24,25],
    [1,1,1,2,2,4,4,4,5,5,5,8,9,9,10,10,11,13,14,16,17,17,18,20,21,23,25,26,28,29,31,33,35,37,38,40,43,45,47,49],
    [1,1,2,2,4,4,6,6,8,8,8,10,12,16,12,17,16,18,21,20,23,23,25,27,29,34,34,35,38,40,43,45,48,51,53,56,59,62,65,68],
    [1,1,2,4,4,4,5,6,8,8,11,11,16,16,18,16,19,21,25,25,25,34,30,32,35,37,40,42,45,48,51,54,57,60,63,66,70,74,77,81],
];

fn alignment_positions(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let count = version / 7 + 2;
    let step = if version == 32 {
        26
    } else {
        (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2
    };
    let mut out = vec![6];
    let last = version * 4 + 10;
    out.extend((0..count - 1).rev().map(|i| last - i * step));
    out
}

/// Módulos que no llevan datos.
fn function_modules(version: usize) -> Vec<bool> {
    let side = 17 + 4 * version;
    let mut used = vec![false; side * side];
    let mut fill = |x: usize, y: usize, w: usize, h: usize| {
        for row in y..y + h {
            used[row * side + x..row * side + x + w].fill(true);
        }
    };
    fill(0, 0, 9, 9);
    fill(side - 8, 0, 8, 9);
    fill(0, side - 8, 9, 8);
    fill(6, 0, 1, side);
    fill(0, 6, side, 1);
    let positions = alignment_positions(version);
    let last = positions.len().saturating_sub(1);
    for (i, &x) in positions.iter().enumerate() {
        for (j, &y) in positions.iter().enumerate() {
            if !((i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0)) {
                fill(x - 2, y - 2, 5, 5);
            }
        }
    }
    if version >= 7 {
        fill(side - 11, 0, 3, 6);
        fill(0, side - 11, 6, 3);
    }
    used
}

/// Nivel de corrección (índice en las tablas) y patrón de máscara.
fn read_format(grid: &[bool], side: usize) -> Option<(usize, u32)> {
    let bit = |x: usize, y: usize| grid[y * side + x] as u32;
    let first = [
        (8, 0),
        (8, 1),
        (8, 2),
        (8, 3),
        (8, 4),
        (8, 5),
        (8, 7),
        (8, 8),
        (7, 8),
        (5, 8),
        (4, 8),
        (3, 8),
        (2, 8),
        (1, 8),
        (0, 8),
    ];
    let second: [(usize, usize); 15] = std::array::from_fn(|i| if i < 8 { (side - 1 - i, 8) } else { (8, side - 15 + i) });
    let read = |places: &[(usize, usize); 15]| places.iter().enumerate().fold(0, |v, (i, &(x, y))| v | bit(x, y) << i);
    let copies = [read(&first), read(&second)];
    let (distance, best) = (0..32u32)
        .map(|data| {
            let mut rest = data << 10;
            for i in (10..15).rev() {
                if rest >> i & 1 == 1 {
                    rest ^= 0x537 << (i - 10);
                }
            }
            let code = (data << 10 | rest) ^ 0x5412;
            ((code ^ copies[0]).count_ones().min((code ^ copies[1]).count_ones()), data)
        })
        .min()?;
    // En el código, 00 es M, 01 es L, 10 es H y 11 es Q.
    (distance <= 3).then(|| ([1, 0, 3, 2][(best >> 3) as usize], best & 7))
}

fn masked(mask: u32, x: usize, y: usize) -> bool {
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => x * y % 2 + x * y % 3,
        6 => (x * y % 2 + x * y % 3) % 2,
        _ => ((x + y) % 2 + x * y % 3) % 2,
    }
}

fn decode_grid(grid: &[bool], version: usize) -> Option<Vec<u8>> {
    let side = 17 + 4 * version;
    let (level, mask) = read_format(grid, side)?;
    let used = function_modules(version);
    let total = (used.iter().filter(|&&u| !u).count()) / 8;
    let mut words = vec![0u8; total];
    let mut n = 0;
    // Columnas de dos en dos desde la derecha, en zigzag.
    let mut right = side as isize - 1;
    let mut upward = true;
    while right > 0 {
        if right == 6 {
            right = 5;
        }
        for step in 0..side {
            let y = if upward { side - 1 - step } else { step };
            for x in [right as usize, right as usize - 1] {
                if !used[y * side + x] && n < total * 8 {
                    let bit = grid[y * side + x] ^ masked(mask, x, y);
                    words[n / 8] |= (bit as u8) << (7 - n % 8);
                    n += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }

    // Los bytes de los bloques vienen intercalados.
    let blocks = BLOCKS[level][version - 1] as usize;
    let ecc = ECC_PER_BLOCK[level][version - 1] as usize;
    let long = total % blocks;
    let short_data = (total / blocks).checked_sub(ecc)?;
    let mut parts: Vec<Vec<u8>> = vec![Vec::new(); blocks];
    let mut next = words.into_iter();
    for i in 0..short_data + 1 {
        for (b, part) in parts.iter_mut().enumerate() {
            if i < short_data || b >= blocks - long {
                part.push(next.next()?);
            }
        }
    }
    for _ in 0..ecc {
        for part in parts.iter_mut() {
            part.push(next.next()?);
        }
    }
    let mut data = Vec::new();
    for mut part in parts {
        correct(&mut part, ecc)?;
        data.extend_from_slice(&part[..part.len() - ecc]);
    }
    read_segments(&data, version)
}

// ---- Reed-Solomon sobre GF(256) ----

struct Field {
    exp: [u8; 512],
    log: [u8; 256],
}

impl Field {
    fn new() -> Field {
        let mut f = Field {
            exp: [0; 512],
            log: [0; 256],
        };
        let mut v = 1u16;
        for i in 0..255 {
            f.exp[i] = v as u8;
            f.exp[i + 255] = v as u8;
            f.log[v as usize] = i as u8;
            v <<= 1;
            if v & 0x100 != 0 {
                v ^= 0x11d;
            }
        }
        f
    }

    fn mul(&self, a: u8, b: u8) -> u8 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + self.log[b as usize] as usize]
        }
    }

    fn div(&self, a: u8, b: u8) -> u8 {
        if a == 0 {
            0
        } else {
            self.exp[self.log[a as usize] as usize + 255 - self.log[b as usize] as usize]
        }
    }

    /// Valor de un polinomio cuyo primer elemento es el término independiente.
    fn eval(&self, poly: &[u8], x: u8) -> u8 {
        poly.iter().rev().fold(0, |v, &c| self.mul(v, x) ^ c)
    }
}

/// Corrige el bloque en su sitio; `None` si hay demasiados errores.
fn correct(block: &mut [u8], ecc: usize) -> Option<()> {
    let f = Field::new();
    let syndromes = |block: &[u8]| -> Vec<u8> { (0..ecc).map(|i| block.iter().fold(0, |v, &c| f.mul(v, f.exp[i]) ^ c)).collect() };
    let s = syndromes(block);
    if s.iter().all(|&v| v == 0) {
        return Some(());
    }
    // Berlekamp-Massey: polinomio localizador de errores.
    let mut locator = vec![1u8];
    let mut previous = vec![1u8];
    let (mut errors, mut shift, mut last) = (0usize, 1usize, 1u8);
    for n in 0..ecc {
        let mut d = s[n];
        for i in 1..=errors.min(locator.len() - 1) {
            d ^= f.mul(locator[i], s[n - i]);
        }
        if d == 0 {
            shift += 1;
            continue;
        }
        let saved = locator.clone();
        let k = f.div(d, last);
        locator.resize(locator.len().max(previous.len() + shift), 0);
        for (i, &c) in previous.iter().enumerate() {
            locator[i + shift] ^= f.mul(k, c);
        }
        if 2 * errors <= n {
            errors = n + 1 - errors;
            previous = saved;
            last = d;
            shift = 1;
        } else {
            shift += 1;
        }
    }
    if errors * 2 > ecc {
        return None;
    }
    // Búsqueda de Chien y fórmula de Forney.
    let mut omega = vec![0u8; ecc];
    for (i, o) in omega.iter_mut().enumerate() {
        for j in 0..=i.min(locator.len() - 1) {
            *o ^= f.mul(locator[j], s[i - j]);
        }
    }
    let derivative: Vec<u8> = (1..locator.len()).map(|i| if i % 2 == 1 { locator[i] } else { 0 }).collect();
    let mut fixed = 0;
    let len = block.len();
    for (position, byte) in block.iter_mut().enumerate() {
        let power = len - 1 - position;
        let inverse = f.exp[(255 - power % 255) % 255];
        if f.eval(&locator, inverse) == 0 {
            let slope = f.eval(&derivative, inverse);
            if slope == 0 {
                return None;
            }
            *byte ^= f.mul(f.exp[power % 255], f.div(f.eval(&omega, inverse), slope));
            fixed += 1;
        }
    }
    (fixed == errors && syndromes(block).iter().all(|&v| v == 0)).then_some(())
}

// ---- Contenido ----

fn read_segments(data: &[u8], version: usize) -> Option<Vec<u8>> {
    let total = data.len() * 8;
    let mut at = 0;
    let mut take = |n: usize| {
        if at + n > total {
            return None;
        }
        let v = (at..at + n).fold(0u32, |v, i| v << 1 | (data[i / 8] >> (7 - i % 8)) as u32 & 1);
        at += n;
        Some(v)
    };
    let size_class = (version + 7) / 17;
    let mut out = Vec::new();
    while let Some(mode) = take(4) {
        match mode {
            0 => break,
            1 => {
                let mut left = take([10, 12, 14][size_class])? as usize;
                while left > 0 {
                    let digits = left.min(3);
                    let v = take([4, 7, 10][digits - 1])?;
                    out.extend(format!("{v:0digits$}").into_bytes());
                    left -= digits;
                }
            }
            2 => {
                const SET: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
                let mut left = take([9, 11, 13][size_class])? as usize;
                while left >= 2 {
                    let v = take(11)? as usize;
                    out.extend([*SET.get(v / 45)?, SET[v % 45]]);
                    left -= 2;
                }
                if left == 1 {
                    out.push(*SET.get(take(6)? as usize)?);
                }
            }
            4 => {
                let count = take([8, 16, 16][size_class])?;
                for _ in 0..count {
                    out.push(take(8)? as u8);
                }
            }
            7 => {
                // Indicador de codificación: se salta.
                let first = take(8)?;
                if first & 0x80 != 0 {
                    take(if first & 0x40 == 0 { 8 } else { 16 })?;
                }
            }
            _ => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}
