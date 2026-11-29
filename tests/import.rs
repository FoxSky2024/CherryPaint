use rustpaint::brush::{Brush, Library, PRESETS};
use rustpaint::engine::{Engine, View};
use rustpaint::{ibis, inflate, qr};

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

struct Code {
    label: String,
    data: Vec<u8>,
    modules: Vec<Vec<bool>>,
}

fn codes() -> Vec<Code> {
    let mut lines = include_str!("data/qr.txt").lines();
    let mut out = Vec::new();
    while let Some(head) = lines.next() {
        let mut parts = head.split(' ');
        let (level, data, side) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
        let side: usize = side.parse().unwrap();
        let modules = (0..side)
            .map(|_| lines.next().unwrap().bytes().map(|b| b == b'#').collect())
            .collect();
        out.push(Code {
            label: format!("{level} de {side} módulos"),
            data: unhex(data),
            modules,
        });
    }
    out
}

/// Foto simulada: el código ocupa el cuadrilátero que da `map` (de módulos a
/// píxeles, invertido), sobre fondo blanco y junto a unos trazos negros.
struct Shot {
    scale: f32,
    degrees: f32,
    tilt: f32,
}

fn photo(code: &Code, shot: &Shot) -> (Vec<u8>, usize, usize) {
    let side = code.modules.len() as f32;
    let size = ((side + 8.0) * shot.scale * 1.5) as usize;
    let (w, h) = (size + 200, size + 60);
    let mut out = vec![255u8; w * h * 4];
    let (sin, cos) = shot.degrees.to_radians().sin_cos();
    for y in 0..h {
        for x in 0..w {
            let mut dark = 0;
            for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let dx = (x as f32 + ox - size as f32 / 2.0) / shot.scale;
                let dy = (y as f32 + oy - size as f32 / 2.0) / shot.scale;
                let (u, v) = (dx * cos + dy * sin, dy * cos - dx * sin);
                // Proyección real: lo que está "más lejos" se ve más junto.
                let k = 1.0 / (1.0 + shot.tilt * v / side);
                let (u, v) = (u * k + side / 2.0, v * k + side / 2.0);
                if u >= 0.0 && v >= 0.0 && u < side && v < side && code.modules[v as usize][u as usize] {
                    dark += 1;
                }
            }
            // Trazos de adorno fuera del código, como en las imágenes compartidas.
            if x > size + 20 && x < w - 20 && (y % 70) < 6 {
                dark = 4;
            }
            let gray = 245 - dark * 55;
            out[(y * w + x) * 4..(y * w + x) * 4 + 3].fill(gray as u8);
        }
    }
    (out, w, h)
}

fn check(shot: Shot) {
    // Con perspectiva solo se exigen tamaños como los de un pincel compartido:
    // el mínimo (21 módulos) no tiene marca para corregirla, y los enormes
    // necesitarían usar varias marcas a la vez.
    for code in codes()
        .into_iter()
        .filter(|c| shot.tilt == 0.0 || (22..=65).contains(&c.modules.len()))
    {
        let (rgba, w, h) = photo(&code, &shot);
        let got = qr::decode(&rgba, w, h);
        assert_eq!(got.as_deref(), Some(&code.data[..]), "no se leyó el código {}", code.label);
    }
}

#[test]
fn lee_codigos_rectos() {
    check(Shot {
        scale: 5.0,
        degrees: 0.0,
        tilt: 0.0,
    });
}

#[test]
fn lee_codigos_pequenos_como_en_una_captura_reducida() {
    check(Shot {
        scale: 2.7,
        degrees: 0.0,
        tilt: 0.0,
    });
}

#[test]
fn lee_codigos_girados() {
    for degrees in [7.0, 31.0, 90.0, 180.0, 262.0] {
        check(Shot {
            scale: 4.3,
            degrees,
            tilt: 0.0,
        });
    }
}

#[test]
fn lee_codigos_fotografiados_con_un_poco_de_perspectiva() {
    check(Shot {
        scale: 6.0,
        degrees: 12.0,
        tilt: 0.07,
    });
}

#[test]
fn corrige_un_codigo_con_manchas() {
    // Nivel H: soporta una mancha sobre parte de los datos.
    let code = codes().into_iter().find(|c| c.label.starts_with('H')).unwrap();
    let (mut rgba, w, h) = photo(
        &code,
        &Shot {
            scale: 5.0,
            degrees: 0.0,
            tilt: 0.0,
        },
    );
    let size = ((code.modules.len() + 8) as f32 * 5.0 * 1.5) as usize;
    let from = size / 2 + 10;
    for y in from..from + 45 {
        for x in from..from + 45 {
            rgba[(y * w + x) * 4..(y * w + x) * 4 + 3].fill(0);
        }
    }
    assert_eq!(qr::decode(&rgba, w, h), Some(code.data));
}

#[test]
fn sin_codigo_no_inventa_nada() {
    let mut noise = vec![255u8; 300 * 300 * 4];
    for (i, px) in noise.chunks_exact_mut(4).enumerate() {
        px[..3].fill(if rustpaint::brush::hash(i as u32 / 7, 3) & 1 == 0 { 0 } else { 255 });
    }
    assert_eq!(qr::decode(&noise, 300, 300), None);
    assert_eq!(qr::decode(&[255; 400], 10, 10), None);
    assert_eq!(qr::decode(&[], 0, 0), None);
    assert_eq!(qr::decode(&[0; 12], 100, 100), None, "tamaño que no coincide");
}

#[test]
fn descomprime_deflate() {
    for line in include_str!("data/inflate.txt").lines() {
        let (plain, packed) = line.split_once(' ').unwrap();
        let packed = unhex(packed);
        assert_eq!(inflate::inflate(&packed, 1 << 20), Some((unhex(plain), packed.len())));
        assert_eq!(inflate::inflate(&packed[..packed.len() / 2], 1 << 20), None);
        assert_eq!(inflate::inflate(&packed, 100), None, "respeta el tope");
    }
    for junk in [&[][..], &[0xff; 40], &[0x07, 0, 0]] {
        assert_eq!(inflate::inflate(junk, 1000), None);
    }
}

/// Pincel inventado con la misma disposición que los compartidos por QR.
fn shared_brush(name: &str, thickness: f32) -> Vec<u8> {
    let mut body = vec![0, 2, 0, 0, 0, 0, 0x27, 0x94, 0, 0, 0, 4];
    body.extend(thickness.to_be_bytes());
    body.extend(250f32.to_be_bytes());
    body.extend([0; 40]);
    for id in [1u8, 2] {
        body.extend(16u32.to_be_bytes());
        body.extend([id; 16]);
    }
    body.extend((name.len() as u16).to_be_bytes());
    body.extend(name.as_bytes());
    body.extend([0; 60]);
    let mut plain = vec![1, 0, 2, 2];
    plain.extend((body.len() as u32).to_be_bytes());
    plain.extend(&body);
    plain.extend((-(body.len() as i32 + 8)).to_be_bytes());
    // Un bloque deflate sin comprimir basta.
    let mut out = b"IPBZ\x00\x02\x00\x00\x01".to_vec();
    out.extend((plain.len() as u16).to_le_bytes());
    out.extend((!(plain.len() as u16)).to_le_bytes());
    out.extend(plain);
    out
}

#[test]
fn reconoce_nombre_y_grosor_de_un_pincel_compartido() {
    let b = ibis::parse(&shared_brush("Tinta ñandú", 8.3)).unwrap();
    assert_eq!((b.name.as_str(), b.thickness), ("Tinta ñandú", 8.3));
}

#[test]
fn rechaza_lo_que_no_es_un_pincel_o_esta_danado() {
    assert!(ibis::parse(b"https://ejemplo.com").is_err());
    assert!(ibis::parse(b"IPBZ").is_err());
    let good = shared_brush("x", 5.0);
    assert!(ibis::parse(&good[..good.len() - 9]).is_err());
    assert!(ibis::parse(&shared_brush("x", f32::NAN)).is_err());
    assert!(ibis::parse(&shared_brush("x", -3.0)).is_err());
    for cut in 0..good.len() {
        let _ = ibis::parse(&good[..cut]);
    }
}

#[test]
fn el_pincel_importado_queda_guardado_y_elegido() {
    let mut e = Engine::new(100, 100);
    e.select_brush(rustpaint::brush::preset("Borrador"));
    let name = e.add_shared_brush(&shared_brush("Mi tinta", 8.3)).unwrap();
    assert_eq!(name, "Mi tinta");
    assert_eq!(e.library.name(e.selected), "Mi tinta");
    assert_eq!(e.brush.size, 8.3);
    assert_eq!(
        e.brush,
        Brush {
            size: 8.3,
            ..PRESETS[0].brush
        }
    );
    let loaded = Library::load(&e.library.save()).unwrap();
    assert_eq!(loaded, e.library);
}

#[test]
fn importar_una_imagen_sin_codigo_explica_el_problema() {
    let mut e = Engine::new(100, 100);
    let before = e.library.clone();
    let err = e.import_brush_image(&[255; 40_000], 100, 100).unwrap_err();
    assert!(err.contains("QR"), "{err}");
    assert_eq!(e.library, before);
}

// ---- Afinado de las puntas ----

fn canvas() -> Engine {
    let mut e = Engine::new(500, 100);
    e.set_screen(500, 100);
    e.view = View {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        angle: 0.0,
    };
    e.brush = Brush {
        size: 20.0,
        pressure_size: 0.0,
        ..Brush::BASE
    };
    e
}

/// Grosor pintado en una columna.
fn width_at(e: &Engine, x: u32) -> usize {
    (0..100).filter(|&y| e.doc.layers[0].pixel(&e.doc, x, y)[3] > 127).count()
}

fn line(e: &mut Engine) {
    e.pointer_down(50.0, 50.0, 1.0);
    for x in 1..=40 {
        e.pointer_move(50.0 + x as f32 * 10.0, 50.0, 1.0);
    }
}

#[test]
fn el_afinado_inicial_adelgaza_el_arranque() {
    let mut e = canvas();
    e.brush.set(Brush::TAPER_START, 0.5);
    line(&mut e);
    e.pointer_up();
    assert!(width_at(&e, 55) <= 6, "{}", width_at(&e, 55));
    assert!((18..=21).contains(&width_at(&e, 300)));
    assert!((18..=21).contains(&width_at(&e, 445)), "el final no cambia");
}

#[test]
fn el_afinado_final_se_aplica_al_levantar_y_se_deshace_de_una_vez() {
    for after in [false, true] {
        let mut e = canvas();
        e.stabilizer = 0.2;
        e.stabilize_after = after;
        e.brush.set(Brush::TAPER_END, 0.5);
        line(&mut e);
        assert!(width_at(&e, 380) >= 18, "mientras se dibuja no se sabe dónde termina");
        e.pointer_up();
        assert!(width_at(&e, 445) <= 6, "{}", width_at(&e, 445));
        assert!(width_at(&e, 380) < width_at(&e, 200));
        assert!((18..=21).contains(&width_at(&e, 200)));
        assert!((18..=21).contains(&width_at(&e, 55)));
        e.undo();
        assert_eq!(e.doc.allocated_tiles(), 0);
        assert!(!e.can_undo());
    }
}

#[test]
fn el_afinado_no_afecta_a_las_formas() {
    let mut e = canvas();
    e.brush.set(Brush::TAPER_START, 1.0);
    e.brush.set(Brush::TAPER_END, 1.0);
    e.mode = rustpaint::tools::Mode::Line;
    e.pointer_down(50.0, 50.0, 1.0);
    e.pointer_move(450.0, 50.0, 1.0);
    e.pointer_up();
    assert!((18..=21).contains(&width_at(&e, 55)) && (18..=21).contains(&width_at(&e, 445)));
}

#[test]
fn la_biblioteca_guarda_el_afinado_y_lee_la_version_anterior() {
    let mut lib = Library::default();
    lib.entries[0].brush.set(Brush::TAPER_START, 0.25);
    lib.entries[0].brush.set(Brush::TAPER_END, 0.75);
    assert_eq!(Library::load(&lib.save()).unwrap(), lib);
    // Formato anterior: sin los dos valores de afinado.
    let mut old = b"CPB1".to_vec();
    old.extend(1u16.to_le_bytes());
    old.push(3);
    old.extend(b"Mio");
    old.extend([0, 0]);
    for p in 0..12 {
        old.extend(Brush::BASE.get(p).to_le_bytes());
    }
    let loaded = Library::load(&old).unwrap();
    assert_eq!(loaded.entries.last().unwrap().brush, Brush::BASE);
}
