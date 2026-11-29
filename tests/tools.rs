use rustpaint::doc::{Blend, Doc};
use rustpaint::engine::Engine;
use rustpaint::export;
use rustpaint::input::{Phase, Tool, Touch};
use rustpaint::tools::{Filter, Mode};

fn engine() -> Engine {
    let mut e = Engine::new(300, 300);
    e.set_screen(300, 300);
    e.view.x = 0.0;
    e.view.y = 0.0;
    e.view.scale = 1.0;
    e.color = [200, 0, 0];
    e.brush.size = 6.0;
    e
}

fn drag(e: &mut Engine, points: &[(f32, f32)]) {
    e.pointer_down(points[0].0, points[0].1, 1.0);
    for p in &points[1..] {
        e.pointer_move(p.0, p.1, 1.0);
    }
    e.pointer_up();
}

fn px(e: &Engine, x: u32, y: u32) -> [u8; 4] {
    e.doc.layers[e.doc.active].pixel(&e.doc, x, y)
}

/// Cuadrado de líneas entre 50 y 150.
fn square(e: &mut Engine) {
    e.mode = Mode::Rect;
    drag(e, &[(50.0, 50.0), (150.0, 150.0)]);
    e.mode = Mode::Brush;
}

#[test]
fn las_formas_dibujan_el_contorno_y_la_vista_previa_no_deja_restos() {
    let mut e = engine();
    e.mode = Mode::Rect;
    drag(&mut e, &[(50.0, 50.0), (250.0, 250.0), (150.0, 150.0)]);
    assert_eq!(px(&e, 100, 50)[3], 255);
    assert_eq!(px(&e, 150, 100)[3], 255);
    assert_eq!(px(&e, 100, 100)[3], 0);
    assert_eq!(px(&e, 200, 250)[3], 0, "la forma provisional debe desaparecer");
    e.undo();
    assert_eq!(e.doc.allocated_tiles(), 0);
    e.mode = Mode::Line;
    drag(&mut e, &[(10.0, 200.0), (200.0, 200.0)]);
    assert_eq!(px(&e, 100, 200)[3], 255);
    e.mode = Mode::Ellipse;
    drag(&mut e, &[(50.0, 20.0), (250.0, 120.0)]);
    assert_eq!(px(&e, 150, 20)[3], 255);
    assert_eq!(px(&e, 150, 70)[3], 0);
}

#[test]
fn el_relleno_respeta_los_bordes_y_se_deshace() {
    let mut e = engine();
    square(&mut e);
    e.color = [0, 0, 200];
    e.mode = Mode::Fill;
    drag(&mut e, &[(100.0, 100.0)]);
    assert_eq!(px(&e, 100, 100), [0, 0, 200, 255]);
    assert_eq!(px(&e, 20, 20)[3], 0);
    assert_eq!(px(&e, 100, 50), [200, 0, 0, 255], "la línea se conserva");
    e.undo();
    assert_eq!(px(&e, 100, 100)[3], 0);
}

#[test]
fn el_relleno_puede_usar_las_lineas_de_otra_capa() {
    let mut e = engine();
    square(&mut e);
    e.layer_add();
    e.mode = Mode::Fill;
    e.fill_all_layers = true;
    drag(&mut e, &[(100.0, 100.0)]);
    assert_eq!(px(&e, 100, 100)[3], 255);
    assert_eq!(px(&e, 20, 20)[3], 0);
    e.undo();
    e.fill_all_layers = false;
    drag(&mut e, &[(100.0, 100.0)]);
    assert_eq!(px(&e, 20, 20)[3], 255, "sin referencia, la capa vacía se llena entera");
}

#[test]
fn tocar_con_dos_dedos_en_modo_relleno_no_rellena() {
    let mut e = engine();
    square(&mut e);
    e.mode = Mode::Fill;
    let t = |e: &mut Engine, phase, id, ms| {
        e.touch(Touch {
            phase,
            id,
            tool: Tool::Finger,
            x: 100.0 + id as f32 * 20.0,
            y: 100.0,
            pressure: 1.0,
            ms,
        })
    };
    t(&mut e, Phase::Down, 1, 0.0);
    t(&mut e, Phase::Down, 2, 20.0);
    t(&mut e, Phase::Up, 1, 90.0);
    t(&mut e, Phase::Up, 2, 100.0);
    // El gesto solo deshace el cuadrado.
    assert_eq!(e.doc.allocated_tiles(), 0);
}

#[test]
fn con_seleccion_solo_se_pinta_dentro() {
    let mut e = engine();
    e.mode = Mode::SelectRect;
    drag(&mut e, &[(100.0, 0.0), (200.0, 300.0)]);
    assert!(e.has_selection());
    assert_eq!(e.doc.allocated_tiles(), 0, "seleccionar no pinta");
    e.mode = Mode::Brush;
    drag(&mut e, &[(10.0, 150.0), (290.0, 150.0)]);
    assert_eq!(px(&e, 150, 150)[3], 255);
    assert_eq!((px(&e, 50, 150)[3], px(&e, 250, 150)[3]), (0, 0));
    e.invert_selection();
    drag(&mut e, &[(10.0, 100.0), (290.0, 100.0)]);
    assert_eq!((px(&e, 150, 100)[3], px(&e, 50, 100)[3]), (0, 255));
    e.deselect();
    assert!(!e.has_selection());
}

#[test]
fn lazo_y_varita_seleccionan_la_zona_correcta() {
    let mut e = engine();
    e.mode = Mode::SelectLasso;
    drag(&mut e, &[(20.0, 20.0), (200.0, 20.0), (20.0, 200.0)]);
    assert!(e.selected_at(50, 50) && !e.selected_at(180, 180));
    e.deselect();
    square(&mut e);
    e.mode = Mode::Wand;
    drag(&mut e, &[(100.0, 100.0)]);
    assert!(e.selected_at(100, 100) && !e.selected_at(20, 20));
}

#[test]
fn el_relleno_de_lazo_pinta_el_poligono() {
    let mut e = engine();
    e.mode = Mode::LassoFill;
    drag(&mut e, &[(20.0, 20.0), (200.0, 20.0), (20.0, 200.0)]);
    assert_eq!(px(&e, 50, 50), [200, 0, 0, 255]);
    assert_eq!(px(&e, 180, 180)[3], 0);
    assert!(e.overlay().is_empty());
}

#[test]
fn mover_voltear_y_escalar_la_capa() {
    let mut e = engine();
    e.brush.size = 20.0;
    drag(&mut e, &[(40.0, 60.0)]);
    e.mode = Mode::Move;
    drag(&mut e, &[(0.0, 0.0), (100.0, 30.0)]);
    assert_eq!((px(&e, 40, 60)[3], px(&e, 140, 90)[3]), (0, 255));
    e.undo();
    assert_eq!(px(&e, 40, 60)[3], 255);
    e.flip(true);
    assert_eq!((px(&e, 40, 60)[3], px(&e, 259, 60)[3]), (0, 255));
    e.undo();
    e.transform(2.0, 0.0);
    assert_eq!(px(&e, 55, 60)[3], 255, "al doble de tamaño llega más lejos");
    e.undo();
    drag(&mut e, &[(0.0, 0.0), (0.0, 0.0)]);
    assert_eq!(px(&e, 40, 60)[3], 255);
}

#[test]
fn los_filtros_cambian_la_capa_y_respetan_la_seleccion() {
    let mut e = engine();
    e.brush.size = 40.0;
    drag(&mut e, &[(50.0, 150.0), (250.0, 150.0)]);
    e.mode = Mode::SelectRect;
    drag(&mut e, &[(0.0, 0.0), (150.0, 300.0)]);
    e.filter(Filter::Invert, 1.0);
    assert_eq!(px(&e, 100, 150), [55, 255, 255, 255]);
    assert_eq!(px(&e, 200, 150), [200, 0, 0, 255]);
    e.deselect();
    e.filter(Filter::Grayscale, 1.0);
    let g = px(&e, 200, 150);
    assert!(g[0] == g[1] && g[1] == g[2]);
    e.filter(Filter::Blur, 8.0);
    let edge = px(&e, 200, 171)[3];
    assert!(edge > 10 && edge < 245, "{edge}");
    e.undo();
    assert_eq!(px(&e, 200, 175)[3], 0);
    e.filter(Filter::Brightness, 1.0);
    assert_eq!(px(&e, 200, 150), [255, 255, 255, 255]);
}

#[test]
fn bloquear_alfa_solo_repinta_lo_que_ya_existe() {
    let mut e = engine();
    e.brush.size = 20.0;
    drag(&mut e, &[(50.0, 100.0), (150.0, 100.0)]);
    e.layer_edit(0, |l| l.alpha_lock = true);
    e.color = [0, 200, 0];
    drag(&mut e, &[(100.0, 20.0), (100.0, 250.0)]);
    assert_eq!(px(&e, 100, 100), [0, 200, 0, 255]);
    assert_eq!(px(&e, 100, 200)[3], 0);
}

#[test]
fn la_capa_de_recorte_solo_se_ve_sobre_la_de_abajo() {
    let mut e = engine();
    e.brush.size = 20.0;
    drag(&mut e, &[(50.0, 100.0), (150.0, 100.0)]);
    e.layer_add();
    e.color = [0, 200, 0];
    drag(&mut e, &[(100.0, 20.0), (100.0, 250.0)]);
    e.layer_edit(1, |l| l.clipping = true);
    assert_eq!(e.doc.composite_pixel(100, 100), [0, 200, 0, 255]);
    assert_eq!(e.doc.composite_pixel(100, 200)[3], 0);
    e.view.x = 0.0;
    e.invalidate();
    e.render();
    let at = |x: usize, y: usize| &e.screen[(y * 300 + x) * 4..(y * 300 + x) * 4 + 3];
    assert_eq!((at(100, 100), at(100, 200)), (&[0u8, 200, 0][..], &[255u8, 255, 255][..]));
    e.layer_merge_down();
    assert_eq!(e.doc.composite_pixel(100, 200)[3], 0);
}

#[test]
fn los_modos_de_mezcla_nuevos_y_los_ajustes_de_capa_se_guardan() {
    let mut e = engine();
    drag(&mut e, &[(50.0, 100.0), (150.0, 100.0)]);
    e.layer_add();
    drag(&mut e, &[(50.0, 100.0), (150.0, 100.0)]);
    for blend in Blend::ALL {
        let out = blend.apply([100, 100, 100, 255], [200, 50, 128, 255]);
        assert_eq!(out[3], 255, "{blend:?}");
    }
    assert_eq!(Blend::Darken.apply([100, 100, 100, 255], [200, 50, 128, 255]), [100, 50, 100, 255]);
    assert_eq!(
        Blend::Lighten.apply([100, 100, 100, 255], [200, 50, 128, 255]),
        [200, 100, 128, 255]
    );
    e.doc.layers[1].blend = Blend::SoftLight;
    e.doc.layers[1].clipping = true;
    e.doc.layers[0].alpha_lock = true;
    let doc: Doc = export::load_project(&export::save_project(&e.doc)).unwrap();
    assert!(doc.layers[1].clipping && doc.layers[0].alpha_lock && doc.layers[1].visible);
    assert_eq!(doc.layers[1].blend, Blend::SoftLight);
}

#[test]
fn importar_una_imagen_crea_una_capa_centrada() {
    let mut e = engine();
    let image: Vec<u8> = [10u8, 20, 30, 255].repeat(100 * 50);
    assert!(e.import_image(100, 50, &image));
    assert_eq!(e.doc.layers.len(), 2);
    assert_eq!(px(&e, 150, 150), [10, 20, 30, 255]);
    assert_eq!(px(&e, 20, 20)[3], 0);
    assert!(!e.import_image(100, 50, &image[1..]));
    e.undo();
    assert_eq!(e.doc.layers.len(), 1);
}
