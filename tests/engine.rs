use cherrypaint::brush::{preset, Kind, PRESETS};
use cherrypaint::color::{hsv_to_rgb, rgb_to_hsv};
use cherrypaint::doc::{Blend, Doc, TILE};
use cherrypaint::engine::Engine;
use cherrypaint::export;

fn engine(w: u32, h: u32) -> Engine {
    let mut e = Engine::new(w, h);
    e.set_screen(w as usize, h as usize);
    e.view.x = 0.0;
    e.view.y = 0.0;
    e.view.scale = 1.0;
    e
}

fn line(e: &mut Engine, a: (f32, f32), b: (f32, f32)) {
    e.pointer_down(a.0, a.1, 1.0);
    e.pointer_move(b.0, b.1, 1.0);
    e.pointer_up();
}

fn alpha(e: &Engine, x: u32, y: u32) -> u8 {
    e.doc.layers[e.doc.active].pixel(&e.doc, x, y)[3]
}

#[test]
fn hsv_ida_y_vuelta() {
    for rgb in [[196, 22, 79], [0, 0, 0], [255, 255, 255], [18, 52, 86]] {
        let (h, s, v) = rgb_to_hsv(rgb);
        assert_eq!(hsv_to_rgb(h, s, v), rgb);
    }
}

#[test]
fn un_trazo_pinta_con_el_color_elegido() {
    let mut e = engine(600, 400);
    e.color = [10, 20, 30];
    line(&mut e, (50.0, 100.0), (500.0, 100.0));
    assert_eq!(e.doc.layers[0].pixel(&e.doc, 300, 100), [10, 20, 30, 255]);
    assert_eq!(alpha(&e, 300, 300), 0);
}

#[test]
fn solo_se_reserva_memoria_donde_se_pinta() {
    let mut e = engine(8192, 8192);
    assert_eq!(e.doc.allocated_tiles(), 0);
    line(&mut e, (10.0, 10.0), (40.0, 10.0));
    assert_eq!(e.doc.allocated_tiles(), 1);
}

#[test]
fn deshacer_y_rehacer_un_trazo_que_cruza_bloques() {
    let mut e = engine(900, 300);
    line(&mut e, (20.0, 50.0), (800.0, 50.0));
    const { assert!(TILE < 800) };
    e.undo();
    assert_eq!(alpha(&e, 700, 50), 0);
    assert_eq!(e.doc.allocated_tiles(), 0);
    e.redo();
    assert_eq!(alpha(&e, 700, 50), 255);
}

#[test]
fn la_opacidad_no_se_acumula_dentro_de_un_mismo_trazo() {
    let mut e = engine(300, 200);
    e.select_brush(preset("Marcador"));
    e.brush.opacity = 0.5;
    e.pointer_down(20.0, 100.0, 1.0);
    for x in [200.0, 20.0, 200.0] {
        e.pointer_move(x, 100.0, 1.0);
    }
    e.pointer_up();
    assert!((alpha(&e, 100, 100) as i32 - 128).abs() <= 2);
}

#[test]
fn todos_los_pinceles_de_pintura_dejan_marca_y_los_borradores_quitan() {
    for (i, p) in PRESETS.iter().enumerate() {
        let mut e = engine(300, 200);
        if p.brush.kind != Kind::Paint {
            line(&mut e, (20.0, 100.0), (150.0, 100.0));
        }
        let probe = |e: &Engine| -> u64 {
            let mut sum = 0;
            for y in 50..150 {
                for x in 0..300 {
                    sum += alpha(e, x, y) as u64;
                }
            }
            sum
        };
        let before = probe(&e);
        e.select_brush(i);
        line(&mut e, (60.0, 100.0), (260.0, 100.0));
        let after = probe(&e);
        match p.brush.kind {
            Kind::Paint => assert!(after > before, "{}", p.name),
            Kind::Erase => assert!(after < before, "{}", p.name),
            Kind::Smudge => assert!(alpha(&e, 165, 100) > 0, "{}", p.name),
        }
    }
}

#[test]
fn la_simetria_pinta_en_espejo() {
    let mut e = engine(400, 200);
    e.mirror = true;
    line(&mut e, (50.0, 100.0), (90.0, 100.0));
    assert_eq!(alpha(&e, 70, 100), 255);
    assert_eq!(alpha(&e, 329, 100), 255);
}

#[test]
fn el_estabilizador_llega_hasta_el_punto_final() {
    let mut e = engine(400, 200);
    e.brush.stabilizer = 0.9;
    line(&mut e, (20.0, 100.0), (350.0, 100.0));
    assert_eq!(alpha(&e, 348, 100), 255);
}

#[test]
fn cancelar_un_trazo_no_deja_rastro() {
    let mut e = engine(300, 200);
    e.pointer_down(20.0, 100.0, 1.0);
    e.pointer_move(200.0, 100.0, 1.0);
    e.pointer_cancel();
    assert_eq!(e.doc.allocated_tiles(), 0);
    assert!(!e.can_undo());
}

#[test]
fn las_operaciones_de_capas_se_pueden_deshacer() {
    let mut e = engine(300, 200);
    line(&mut e, (20.0, 100.0), (200.0, 100.0));
    e.layer_add();
    line(&mut e, (20.0, 50.0), (200.0, 50.0));
    e.layer_merge_down();
    assert_eq!(e.doc.layers.len(), 1);
    assert_eq!((alpha(&e, 100, 100), alpha(&e, 100, 50)), (255, 255));
    e.undo();
    assert_eq!(e.doc.layers.len(), 2);
    assert_eq!(alpha(&e, 100, 100), 0);
    e.layer_duplicate();
    assert_eq!(e.doc.layers.len(), 3);
    e.layer_remove();
    e.layer_remove();
    e.layer_remove();
    assert_eq!(e.doc.layers.len(), 1, "siempre queda una capa");
}

#[test]
fn la_pantalla_muestra_el_lienzo_y_solo_repinta_lo_que_cambia() {
    let mut e = engine(1000, 800);
    e.render();
    assert!(e.render().is_none(), "sin cambios no hay trabajo");
    e.color = [255, 0, 0];
    line(&mut e, (100.0, 100.0), (130.0, 100.0));
    let r = e.render().unwrap();
    assert!(r.w < 200 && r.h < 100, "{r:?}");
    let i = (100 * 1000 + 115) * 4;
    assert_eq!(&e.screen[i..i + 4], &[255, 0, 0, 255]);
}

#[test]
fn alejado_se_sigue_viendo_lo_pintado() {
    let mut e = engine(4096, 4096);
    e.set_screen(256, 256);
    e.brush.size = 200.0;
    line(&mut e, (500.0, 2048.0), (3500.0, 2048.0));
    e.view.scale = 1.0 / 16.0;
    e.color = [0, 0, 0];
    e.invalidate();
    e.render();
    let i = (128 * 256 + 128) * 4;
    assert!(e.screen[i] < 128);
}

#[test]
fn pellizcar_mantiene_el_punto_bajo_los_dedos() {
    let mut e = engine(500, 500);
    let before = e.view.to_canvas(150.0, 100.0);
    e.pinch([(100.0, 100.0), (200.0, 100.0)], [(50.0, 120.0), (250.0, 120.0)]);
    assert_eq!(e.view.scale, 2.0);
    assert_eq!(e.view.to_canvas(150.0, 120.0), before);
}

fn sample() -> Engine {
    let mut e = engine(333, 277);
    e.color = [200, 30, 90];
    e.brush.size = 40.0;
    line(&mut e, (20.0, 100.0), (300.0, 200.0));
    e.layer_add();
    e.select_brush(preset("Aerógrafo"));
    e.color = [20, 90, 200];
    line(&mut e, (50.0, 200.0), (300.0, 40.0));
    e.doc.layers[1].blend = Blend::Multiply;
    e.doc.layers[1].opacity = 0.7;
    e
}

#[test]
fn el_proyecto_se_guarda_y_se_abre_sin_perder_nada() {
    let e = sample();
    let bytes = export::save_project(&e.doc);
    let doc: Doc = export::load_project(&bytes).unwrap();
    assert_eq!(export::flatten(&doc, false), export::flatten(&e.doc, false));
    assert_eq!(doc.layers.len(), 2);
    assert!(doc.layers[1].blend == Blend::Multiply);
}

#[test]
fn un_proyecto_danado_da_error_sin_fallar() {
    let bytes = export::save_project(&sample().doc);
    assert!(export::load_project(b"basura").is_err());
    for cut in [5, 20, bytes.len() / 2, bytes.len() - 1] {
        assert!(export::load_project(&bytes[..cut]).is_err());
    }
}

/// Deja archivos para que un decodificador independiente (Pillow) los revise.
#[test]
fn escribe_las_exportaciones() {
    let e = sample();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let w = |n: &str, d: Vec<u8>| {
        assert!(!d.is_empty());
        std::fs::write(dir.join(n), d).unwrap()
    };
    w("a.png", export::png(&e.doc, true));
    w("a.jpg", export::jpeg(&e.doc, 92));
    w("a.psd", export::psd(&e.doc));
    w("transparente.rgba", export::flatten(&e.doc, true));
    w("blanco.rgba", export::flatten(&e.doc, false));
}

#[test]
fn el_psd_va_comprimido() {
    let mut e = engine(2048, 2048);
    line(&mut e, (10.0, 10.0), (2000.0, 2000.0));
    assert!(export::psd(&e.doc).len() < 2_000_000);
}
