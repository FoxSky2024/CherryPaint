//! Interfaz con el navegador mediante funciones C, sin wasm-bindgen.
//! WebAssembly usa un solo hilo, así que el motor vive en una variable local.

use crate::brush::PRESETS;
use crate::color::{hsv_to_rgb, rgb_to_hsv};
use crate::doc::{Blend, Doc};
use crate::engine::{Engine, Rect};
use crate::export;
use std::cell::RefCell;

struct State {
    engine: Engine,
    /// Resultado de la última función que devuelve datos.
    out: Vec<u8>,
    input: Vec<u8>,
    rect: Rect,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        engine: Engine::new(1080, 1440),
        out: Vec::new(),
        input: Vec::new(),
        rect: Rect { x: 0, y: 0, w: 0, h: 0 },
    });
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn packed([r, g, b]: [u8; 3]) -> u32 {
    (r as u32) << 16 | (g as u32) << 8 | b as u32
}

#[no_mangle]
pub extern "C" fn cp_new(w: u32, h: u32) {
    with(|s| s.engine.replace_doc(Doc::new(w, h)))
}

/// 0 ancho, 1 alto, 2 número de capas, 3 capa activa.
#[no_mangle]
pub extern "C" fn cp_info(what: u32) -> u32 {
    with(|s| {
        let d = &s.engine.doc;
        match what {
            0 => d.width,
            1 => d.height,
            2 => d.layers.len() as u32,
            _ => d.active as u32,
        }
    })
}

#[no_mangle]
pub extern "C" fn cp_screen(w: u32, h: u32) {
    with(|s| s.engine.set_screen(w.min(4096) as usize, h.min(4096) as usize))
}

#[no_mangle]
pub extern "C" fn cp_screen_ptr() -> *const u8 {
    with(|s| s.engine.screen.as_ptr())
}

#[no_mangle]
pub extern "C" fn cp_render() -> bool {
    with(|s| match s.engine.render() {
        Some(r) => {
            s.rect = r;
            true
        }
        None => false,
    })
}

#[no_mangle]
pub extern "C" fn cp_rect(i: u32) -> u32 {
    with(|s| [s.rect.x, s.rect.y, s.rect.w, s.rect.h][(i % 4) as usize])
}

#[no_mangle]
pub extern "C" fn cp_fit() {
    with(|s| s.engine.fit())
}

#[no_mangle]
pub extern "C" fn cp_zoom() -> f32 {
    with(|s| s.engine.view.scale)
}

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn cp_pinch(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32, dx: f32, dy: f32) {
    with(|s| s.engine.pinch([(ax, ay), (bx, by)], [(cx, cy), (dx, dy)]))
}

/// 0 apoyar, 1 mover, 2 levantar, 3 cancelar.
#[no_mangle]
pub extern "C" fn cp_pointer(kind: u32, x: f32, y: f32, pressure: f32) {
    with(|s| match kind {
        0 => s.engine.pointer_down(x, y, pressure),
        1 => s.engine.pointer_move(x, y, pressure),
        2 => s.engine.pointer_up(),
        _ => s.engine.pointer_cancel(),
    })
}

#[no_mangle]
pub extern "C" fn cp_brush_count() -> u32 {
    PRESETS.len() as u32
}

#[no_mangle]
pub extern "C" fn cp_brush_name(i: u32) {
    with(|s| s.out = PRESETS.get(i as usize).map_or(Vec::new(), |p| p.name.as_bytes().to_vec()))
}

#[no_mangle]
pub extern "C" fn cp_brush_select(i: u32) {
    with(|s| s.engine.select_brush(i as usize))
}

#[no_mangle]
pub extern "C" fn cp_brush_set(param: u32, value: f32) {
    with(|s| s.engine.brush.set(param as usize, value))
}

#[no_mangle]
pub extern "C" fn cp_brush_get(param: u32) -> f32 {
    with(|s| s.engine.brush.get(param as usize))
}

#[no_mangle]
pub extern "C" fn cp_color(v: u32) {
    with(|s| s.engine.color = rgb(v))
}

#[no_mangle]
pub extern "C" fn cp_hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    packed(hsv_to_rgb(h, s, v))
}

/// 0 tono, 1 saturación, 2 valor.
#[no_mangle]
pub extern "C" fn cp_rgb_to_hsv(color: u32, what: u32) -> f32 {
    let (h, s, v) = rgb_to_hsv(rgb(color));
    [h, s, v][(what % 3) as usize]
}

/// Color bajo un punto de la pantalla, o -1 fuera del lienzo.
#[no_mangle]
pub extern "C" fn cp_pick(x: f32, y: f32) -> i32 {
    with(|s| s.engine.pick(x, y).map_or(-1, |c| packed(c) as i32))
}

#[no_mangle]
pub extern "C" fn cp_mirror(on: bool) {
    with(|s| s.engine.mirror = on)
}

/// 0 deshacer, 1 rehacer.
#[no_mangle]
pub extern "C" fn cp_history(op: u32) {
    with(|s| if op == 0 { s.engine.undo() } else { s.engine.redo() })
}

#[no_mangle]
pub extern "C" fn cp_can(op: u32) -> bool {
    with(|s| if op == 0 { s.engine.can_undo() } else { s.engine.can_redo() })
}

/// 0 añadir, 1 duplicar, 2 borrar, 3 vaciar, 4 unir abajo, 5 subir, 6 bajar.
#[no_mangle]
pub extern "C" fn cp_layer_op(op: u32) {
    with(|s| match op {
        0 => s.engine.layer_add(),
        1 => s.engine.layer_duplicate(),
        2 => s.engine.layer_remove(),
        3 => s.engine.layer_clear(),
        4 => s.engine.layer_merge_down(),
        5 => s.engine.layer_move(1),
        6 => s.engine.layer_move(-1),
        _ => {}
    })
}

#[no_mangle]
pub extern "C" fn cp_layer_select(i: u32) {
    with(|s| s.engine.layer_select(i as usize))
}

/// Campo 0 visible, 1 opacidad, 2 modo de mezcla.
#[no_mangle]
pub extern "C" fn cp_layer_set(i: u32, field: u32, value: f32) {
    with(|s| {
        s.engine.layer_edit(i as usize, |l| match field {
            0 => l.visible = value > 0.5,
            1 => l.opacity = value.clamp(0.0, 1.0),
            _ => l.blend = Blend::ALL[(value as usize).min(3)],
        })
    })
}

#[no_mangle]
pub extern "C" fn cp_layer_get(i: u32, field: u32) -> f32 {
    with(|s| {
        s.engine.doc.layers.get(i as usize).map_or(0.0, |l| match field {
            0 => l.visible as u8 as f32,
            1 => l.opacity,
            _ => Blend::ALL.iter().position(|&b| b == l.blend).unwrap_or(0) as f32,
        })
    })
}

#[no_mangle]
pub extern "C" fn cp_thumbnail(layer: u32, side: u32) {
    with(|s| s.out = s.engine.thumbnail(layer as usize, side.min(256) as usize))
}

/// 0 PNG, 1 JPG, 2 PSD, 3 proyecto.
#[no_mangle]
pub extern "C" fn cp_export(format: u32, transparent: bool) {
    with(|s| {
        s.engine.pointer_up();
        let d = &s.engine.doc;
        s.out = match format {
            0 => export::png(d, transparent),
            1 => export::jpeg(d, 92),
            2 => export::psd(d),
            _ => export::save_project(d),
        };
    })
}

#[no_mangle]
pub extern "C" fn cp_out_ptr() -> *const u8 {
    with(|s| s.out.as_ptr())
}

#[no_mangle]
pub extern "C" fn cp_out_len() -> usize {
    with(|s| s.out.len())
}

/// Reserva espacio para que el navegador copie un archivo.
#[no_mangle]
pub extern "C" fn cp_input(len: usize) -> *mut u8 {
    with(|s| {
        s.input = vec![0; len];
        s.input.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn cp_load() -> bool {
    with(|s| {
        let data = std::mem::take(&mut s.input);
        match export::load_project(&data) {
            Ok(doc) => {
                s.engine.replace_doc(doc);
                true
            }
            Err(_) => false,
        }
    })
}
