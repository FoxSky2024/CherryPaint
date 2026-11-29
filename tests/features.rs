use rustpaint::brush::{preset, Library, PRESETS};
use rustpaint::engine::Engine;
use rustpaint::input::{Action, Phase, Tool, Touch};

fn engine() -> Engine {
    let mut e = Engine::new(600, 400);
    e.set_screen(600, 400);
    e.view.x = 0.0;
    e.view.y = 0.0;
    e.view.scale = 1.0;
    e
}

/// Altura media y variación de lo pintado en un tramo horizontal.
fn wobble(e: &Engine, from: u32, to: u32) -> (f32, f32) {
    let ys: Vec<f32> = (from..to)
        .filter_map(|x| {
            let on: Vec<u32> = (0..400).filter(|&y| e.doc.layers[0].pixel(&e.doc, x, y)[3] > 128).collect();
            (!on.is_empty()).then(|| on.iter().sum::<u32>() as f32 / on.len() as f32)
        })
        .collect();
    let mean = ys.iter().sum::<f32>() / ys.len() as f32;
    (mean, ys.iter().fold(0.0f32, |m, y| m.max((y - mean).abs())))
}

fn zigzag(stabilizer: f32) -> Engine {
    let mut e = engine();
    e.brush.size = 3.0;
    e.stabilizer = stabilizer;
    e.pointer_down(20.0, 200.0, 1.0);
    for i in 1..=100 {
        e.pointer_move(20.0 + i as f32 * 5.0, if i % 2 == 0 { 208.0 } else { 192.0 }, 1.0);
    }
    e.pointer_up();
    e
}

#[test]
fn el_estabilizador_quita_el_temblor() {
    assert!(wobble(&zigzag(0.0), 100, 400).1 > 1.0);
    let steady = zigzag(0.8);
    assert!(wobble(&steady, 200, 400).1 < 2.5);
}

#[test]
fn el_estabilizador_no_depende_de_cuantos_eventos_manda_el_telefono() {
    let run = |steps: u32| {
        let mut e = engine();
        e.brush.size = 3.0;
        e.stabilizer = 0.8;
        e.pointer_down(20.0, 100.0, 1.0);
        for i in 1..=steps {
            e.pointer_move(20.0 + 300.0 * i as f32 / steps as f32, 100.0, 1.0);
        }
        for i in 1..=steps {
            e.pointer_move(320.0, 100.0 + 200.0 * i as f32 / steps as f32, 1.0);
        }
        e.pointer_up();
        e
    };
    // La curva redondeada pasa casi por el mismo sitio.
    let corner = |e: &Engine| (100..300).find(|&y| e.doc.layers[0].pixel(&e.doc, 300, y)[3] > 128).unwrap_or(0) as i32;
    assert!((corner(&run(30)) - corner(&run(300))).abs() <= 6);
}

fn touch(e: &mut Engine, phase: Phase, id: i32, x: f32, y: f32, ms: f64) -> Action {
    e.touch(Touch {
        phase,
        id,
        tool: Tool::Finger,
        x,
        y,
        pressure: 1.0,
        ms,
    })
}

fn drawn(e: &mut Engine, y: f32) {
    touch(e, Phase::Down, 1, 20.0, y, 0.0);
    touch(e, Phase::Move, 1, 300.0, y, 200.0);
    assert_eq!(touch(e, Phase::Up, 1, 300.0, y, 400.0), Action::Painted);
}

#[test]
fn tocar_con_dos_dedos_deshace_sin_dejar_marcas_ni_mover_la_vista() {
    let mut e = engine();
    drawn(&mut e, 100.0);
    let view = e.view;
    touch(&mut e, Phase::Down, 1, 200.0, 300.0, 1000.0);
    touch(&mut e, Phase::Down, 2, 260.0, 300.0, 1030.0);
    touch(&mut e, Phase::Move, 1, 203.0, 302.0, 1060.0);
    assert_eq!(touch(&mut e, Phase::Up, 1, 203.0, 302.0, 1120.0), Action::None);
    assert_eq!(touch(&mut e, Phase::Up, 2, 260.0, 300.0, 1140.0), Action::Undone);
    assert_eq!(e.doc.allocated_tiles(), 0);
    assert_eq!(e.view, view);
    assert!(e.can_redo());
}

#[test]
fn pellizcar_o_mantener_dos_dedos_no_deshace() {
    let mut e = engine();
    drawn(&mut e, 100.0);
    touch(&mut e, Phase::Down, 1, 200.0, 300.0, 1000.0);
    touch(&mut e, Phase::Down, 2, 260.0, 300.0, 1010.0);
    touch(&mut e, Phase::Move, 2, 360.0, 300.0, 1060.0);
    touch(&mut e, Phase::Up, 1, 200.0, 300.0, 1100.0);
    assert_eq!(touch(&mut e, Phase::Up, 2, 360.0, 300.0, 1110.0), Action::None);
    assert!(e.view.scale > 1.5);
    touch(&mut e, Phase::Down, 1, 200.0, 300.0, 2000.0);
    touch(&mut e, Phase::Down, 2, 260.0, 300.0, 2010.0);
    touch(&mut e, Phase::Up, 1, 200.0, 300.0, 2900.0);
    assert_eq!(touch(&mut e, Phase::Up, 2, 260.0, 300.0, 2900.0), Action::None);
    assert!(e.doc.allocated_tiles() > 0);
}

#[test]
fn tres_dedos_o_un_gesto_cancelado_no_deshacen() {
    let mut e = engine();
    drawn(&mut e, 100.0);
    for id in 1..=3 {
        touch(&mut e, Phase::Down, id, 100.0 * id as f32, 300.0, 1000.0);
    }
    for id in 1..=3 {
        assert_eq!(touch(&mut e, Phase::Up, id, 100.0 * id as f32, 300.0, 1100.0), Action::None);
    }
    touch(&mut e, Phase::Down, 1, 200.0, 300.0, 2000.0);
    touch(&mut e, Phase::Down, 2, 260.0, 300.0, 2010.0);
    touch(&mut e, Phase::Cancel, 1, 200.0, 300.0, 2050.0);
    assert_eq!(touch(&mut e, Phase::Up, 2, 260.0, 300.0, 2060.0), Action::None);
    assert!(e.doc.allocated_tiles() > 0);
}

#[test]
fn con_el_lapiz_apoyado_se_ignora_la_mano() {
    let mut e = engine();
    let pen = |phase, x, ms| Touch {
        phase,
        id: 9,
        tool: Tool::Pen,
        x,
        y: 100.0,
        pressure: 1.0,
        ms,
    };
    e.touch(pen(Phase::Down, 20.0, 0.0));
    touch(&mut e, Phase::Down, 2, 500.0, 350.0, 10.0);
    touch(&mut e, Phase::Up, 2, 500.0, 350.0, 60.0);
    e.touch(pen(Phase::Move, 300.0, 100.0));
    assert_eq!(e.touch(pen(Phase::Up, 300.0, 120.0)), Action::Painted);
    assert_eq!(e.doc.layers[0].pixel(&e.doc, 200, 100)[3], 255);
}

#[test]
fn los_cambios_de_un_pincel_se_conservan_al_cambiar_y_se_guardan() {
    let mut e = engine();
    e.select_brush(preset("Lápiz"));
    e.set_param(0, 33.0);
    e.select_brush(preset("Pluma"));
    e.select_brush(preset("Lápiz"));
    assert_eq!(e.brush.size, 33.0);
    let bytes = e.library.save();
    let mut other = engine();
    other.library = Library::load(&bytes).unwrap();
    other.select_brush(preset("Lápiz"));
    assert_eq!(other.brush.size, 33.0);
    other.reset_brush();
    assert_eq!(other.brush, PRESETS[preset("Lápiz")].brush);
}

#[test]
fn se_pueden_crear_renombrar_y_borrar_pinceles_propios() {
    let mut e = engine();
    e.select_brush(preset("Acuarela"));
    assert!(e.duplicate_brush("  Mi acuarela  "));
    e.set_param(0, 111.0);
    let mine = e.selected;
    assert_eq!(mine, PRESETS.len());
    assert!(e.rename_brush("Nubes ☁"));
    let library = Library::load(&e.library.save()).unwrap();
    assert_eq!(library.name(mine), "Nubes ☁");
    assert_eq!(library.entries.len(), PRESETS.len() + 1);
    e.select_brush(preset("Acuarela"));
    assert_ne!(e.brush.size, 111.0, "el original no cambia");
    assert!(!e.delete_brush(), "los de fábrica no se borran");
    assert!(!e.rename_brush("otro"));
    e.select_brush(mine);
    assert!(e.delete_brush());
    assert_eq!(e.library.entries.len(), PRESETS.len());
    assert!(!e.duplicate_brush("   "));
}

#[test]
fn una_biblioteca_danada_se_rechaza() {
    let mut e = engine();
    e.duplicate_brush("x");
    let bytes = e.library.save();
    assert!(Library::load(b"nada").is_err());
    for cut in 0..bytes.len() {
        assert!(Library::load(&bytes[..cut]).is_err(), "{cut}");
    }
}

#[test]
fn el_pincel_elegido_y_la_biblioteca_sobreviven_al_cambiar_de_lienzo() {
    let mut e = engine();
    e.duplicate_brush("Mío");
    e.replace_doc(rustpaint::doc::Doc::new(100, 100));
    assert_eq!(e.library.name(e.selected), "Mío");
}

#[test]
fn hay_vista_previa_para_todos_los_pinceles_sin_tocar_el_dibujo() {
    let e = engine();
    for i in 0..e.library.entries.len() {
        let p = e.library.preview(i, 160, 48);
        assert_eq!(p.len(), 160 * 48 * 4);
        assert!(p.chunks(4).any(|c| c[3] > 0), "{}", e.library.name(i));
    }
    assert_eq!(e.doc.allocated_tiles(), 0);
}

#[test]
fn la_miniatura_de_galeria_conserva_las_lineas_finas() {
    let mut e = Engine::new(2048, 1024);
    e.set_screen(2048, 1024);
    e.brush.size = 3.0;
    e.color = [0, 0, 0];
    e.pointer_down(0.0, 500.0, 1.0);
    e.pointer_move(2000.0, 500.0, 1.0);
    e.pointer_up();
    let (w, h, px) = rustpaint::export::thumbnail(&e.doc, 256);
    assert_eq!((w, h), (256, 128));
    assert!(px.chunks(4).any(|c| c[0] < 235), "la línea debe verse");
    assert_eq!(&px[..4], &[255, 255, 255, 255]);
}

#[test]
fn el_estabilizador_es_global() {
    let mut e = engine();
    e.stabilizer = 0.6;
    e.stabilize_after = true;
    for i in 0..e.library.entries.len() {
        e.select_brush(i);
        assert_eq!((e.stabilizer, e.stabilize_after), (0.6, true));
    }
    e.replace_doc(rustpaint::doc::Doc::new(50, 50));
    assert_eq!((e.stabilizer, e.stabilize_after), (0.6, true));
}

#[test]
fn al_maximo_el_estabilizador_se_nota_mucho() {
    assert!(wobble(&zigzag(0.5), 200, 400).1 <= 1.5, "a la mitad ya casi no tiembla");
    // Una esquina en ángulo recto queda claramente redondeada.
    let mut e = engine();
    e.brush.size = 3.0;
    e.stabilizer = 1.0;
    e.pointer_down(50.0, 80.0, 1.0);
    for i in 1..=50 {
        e.pointer_move(50.0 + i as f32 * 5.0, 80.0, 1.0);
    }
    for i in 1..=50 {
        e.pointer_move(300.0, 80.0 + i as f32 * 5.0, 1.0);
    }
    e.pointer_up();
    let near_corner = (272..=303).any(|x| {
        (77..=108).any(|y| (x - 300i32).abs() < 20 && (y - 80i32).abs() < 20 && e.doc.layers[0].pixel(&e.doc, x as u32, y as u32)[3] > 128)
    });
    assert!(!near_corner);
}

/// Zigzag en modo "al terminar", sin levantar todavía el dedo.
fn pending_zigzag(e: &mut Engine) {
    e.brush.size = 3.0;
    e.stabilizer = 0.6;
    e.stabilize_after = true;
    e.pointer_down(20.0, 200.0, 1.0);
    for i in 1..=100 {
        e.pointer_move(20.0 + i as f32 * 5.0, if i % 2 == 0 { 208.0 } else { 192.0 }, 1.0);
    }
}

#[test]
fn al_terminar_se_ve_el_trazo_real_y_se_corrige_al_soltar() {
    let mut e = engine();
    pending_zigzag(&mut e);
    assert!(wobble(&e, 200, 400).1 > 4.0, "mientras se dibuja no hay retraso ni correccion");
    assert_eq!(e.doc.layers[0].pixel(&e.doc, 519, 207)[3], 255);
    e.pointer_up();
    assert!(wobble(&e, 200, 400).1 < 2.0);
    // Conserva el principio y el final exactos.
    assert_eq!(e.doc.layers[0].pixel(&e.doc, 20, 200)[3], 255);
    assert_eq!(e.doc.layers[0].pixel(&e.doc, 519, 208)[3], 255);
    // Cuenta como un solo trazo.
    e.undo();
    assert_eq!(e.doc.allocated_tiles(), 0);
    assert!(!e.can_undo());
    e.redo();
    assert!(wobble(&e, 200, 400).1 < 2.0);
}

#[test]
fn al_terminar_funciona_con_espejo_borrador_y_cancelar() {
    let mut e = engine();
    e.mirror = true;
    pending_zigzag(&mut e);
    e.pointer_cancel();
    assert_eq!(e.doc.allocated_tiles(), 0);
    pending_zigzag(&mut e);
    e.pointer_up();
    let painted = e.doc.layers[0].pixel(&e.doc, 300, 200)[3];
    assert_eq!(painted, 255);
    e.select_brush(preset("Borrador"));
    pending_zigzag(&mut e);
    e.brush.size = 3.0;
    e.pointer_up();
    e.undo();
    assert_eq!(e.doc.layers[0].pixel(&e.doc, 300, 200)[3], 255);
}

#[test]
fn al_terminar_un_toque_sin_movimiento_deja_un_punto() {
    let mut e = engine();
    e.stabilizer = 1.0;
    e.stabilize_after = true;
    e.pointer_down(100.0, 100.0, 1.0);
    e.pointer_up();
    assert_eq!(e.doc.layers[0].pixel(&e.doc, 100, 100)[3], 255);
}
