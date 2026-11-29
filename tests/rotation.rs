use rustpaint::engine::{Engine, View};
use rustpaint::input::{Phase, Tool, Touch};

fn engine() -> Engine {
    let mut e = Engine::new(400, 400);
    e.set_screen(400, 400);
    e.view = View {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        angle: 0.0,
    };
    e
}

fn near(a: (f32, f32), b: (f32, f32)) {
    assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{a:?} != {b:?}");
}

/// Dos dedos centrados en `c`, separados `d`, con la línea girada `deg` grados.
fn pair(c: (f32, f32), d: f32, deg: f32) -> [(f32, f32); 2] {
    let (s, k) = deg.to_radians().sin_cos();
    [(c.0 - k * d / 2.0, c.1 - s * d / 2.0), (c.0 + k * d / 2.0, c.1 + s * d / 2.0)]
}

#[test]
fn un_gesto_mueve_acerca_y_gira_a_la_vez() {
    let mut e = engine();
    let from = pair((200.0, 200.0), 100.0, 0.0);
    let to = pair((230.0, 180.0), 200.0, 30.0);
    let anchors = [e.view.to_canvas(from[0].0, from[0].1), e.view.to_canvas(from[1].0, from[1].1)];
    e.pinch(from, to);
    assert!((e.view.scale - 2.0).abs() < 0.001);
    assert!((e.view.angle.to_degrees() - 30.0).abs() < 0.01);
    // Cada punto del dibujo sigue debajo de su dedo.
    for i in 0..2 {
        near(e.view.to_screen(anchors[i].0, anchors[i].1), to[i]);
    }
}

#[test]
fn el_giro_se_ajusta_cerca_de_los_rectos_sin_quedarse_pegado() {
    let mut e = engine();
    let c = (200.0, 200.0);
    for step in 0..3 {
        e.pinch(pair(c, 100.0, step as f32), pair(c, 100.0, step as f32 + 1.0));
        assert_eq!(e.view.angle, 0.0, "3 grados todavía es recto");
    }
    for step in 3..12 {
        e.pinch(pair(c, 100.0, step as f32), pair(c, 100.0, step as f32 + 1.0));
    }
    assert!((e.view.angle.to_degrees() - 12.0).abs() < 0.01, "los pasos pequeños se acumulan");
    e.pinch(pair(c, 100.0, 0.0), pair(c, 100.0, 76.0));
    assert!((e.view.angle.to_degrees() - 90.0).abs() < 0.01);
}

#[test]
fn cruzar_media_vuelta_no_da_saltos_y_ajustar_endereza() {
    let mut e = engine();
    let c = (200.0, 200.0);
    e.pinch(pair(c, 100.0, 170.0), pair(c, 100.0, 215.0));
    assert!((e.view.angle.to_degrees() - 45.0).abs() < 0.01);
    e.fit();
    assert_eq!(e.view.angle, 0.0);
    e.pinch(pair(c, 100.0, 0.0), pair(c, 100.0, 20.0));
    assert!(
        (e.view.angle.to_degrees() - 20.0).abs() < 0.01,
        "ajustar reinicia el giro acumulado"
    );
}

#[test]
fn con_la_vista_girada_se_pinta_y_se_ve_donde_esta_el_dedo() {
    let mut e = engine();
    e.pinch(pair((200.0, 200.0), 100.0, 0.0), pair((200.0, 200.0), 100.0, 37.0));
    e.brush.size = 10.0;
    e.color = [255, 0, 0];
    e.pointer_down(300.0, 150.0, 1.0);
    e.pointer_up();
    let (cx, cy) = e.view.to_canvas(300.0, 150.0);
    assert!(e.doc.layers[0].pixel(&e.doc, cx as u32, cy as u32)[0] > 200);
    e.render();
    let px = &e.screen[(150 * 400 + 300) * 4..][..3];
    assert_eq!(px, [255, 0, 0]);
    // La esquina de la pantalla queda fuera del lienzo girado.
    assert_ne!(&e.screen[..3], [255, 255, 255]);
}

#[test]
fn el_dibujado_parcial_girado_coincide_con_el_completo() {
    let mut e = engine();
    e.pinch(pair((200.0, 200.0), 100.0, 0.0), pair((190.0, 215.0), 160.0, -53.0));
    e.render();
    e.color = [0, 80, 200];
    e.brush.size = 18.0;
    e.pointer_down(120.0, 130.0, 1.0);
    e.pointer_move(260.0, 240.0, 1.0);
    e.pointer_up();
    e.render();
    let partial = e.screen.clone();
    e.set_screen(400, 400);
    e.render();
    assert_eq!(partial, e.screen);
}

#[test]
fn dos_dedos_girando_no_pintan_ni_deshacen() {
    let mut e = engine();
    let touch = |e: &mut Engine, phase, id, p: (f32, f32), ms| {
        e.touch(Touch {
            phase,
            id,
            tool: Tool::Finger,
            x: p.0,
            y: p.1,
            pressure: 1.0,
            ms,
        })
    };
    let a = pair((200.0, 200.0), 150.0, 0.0);
    touch(&mut e, Phase::Down, 1, a[0], 0.0);
    touch(&mut e, Phase::Down, 2, a[1], 20.0);
    for step in 1..=10 {
        let b = pair((200.0, 200.0), 150.0, step as f32 * 4.0);
        touch(&mut e, Phase::Move, 1, b[0], 20.0 + step as f64 * 10.0);
        touch(&mut e, Phase::Move, 2, b[1], 20.0 + step as f64 * 10.0);
    }
    touch(&mut e, Phase::Up, 1, a[0], 200.0);
    touch(&mut e, Phase::Up, 2, a[1], 210.0);
    // Lo que se mueve antes de superar el margen no cuenta.
    assert!(e.view.angle.to_degrees() > 15.0);
    assert!(!e.can_undo());
    assert_eq!(e.doc.allocated_tiles(), 0);
}
