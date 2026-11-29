//! Interfaz con el navegador mediante funciones C, sin wasm-bindgen.
//! WebAssembly usa un solo hilo, así que el motor vive en una variable local.

use crate::brush::{Kind, Library};
use crate::color::{hsv_to_rgb, rgb_to_hsv};
use crate::doc::{Blend, Doc};
use crate::engine::{Engine, Rect};
use crate::export;
use crate::input::{Action, Phase, Tool, Touch};
use crate::tools::{Filter, Mode};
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

/// Fase: 0 apoyar, 1 mover, 2 levantar, 3 cancelar.
/// Devuelve 0 nada, 1 terminó un trazo, 2 se deshizo con dos dedos.
#[no_mangle]
pub extern "C" fn cp_touch(phase: u32, id: i32, pen: bool, x: f32, y: f32, pressure: f32, ms: f64) -> u32 {
    let phase = match phase {
        0 => Phase::Down,
        1 => Phase::Move,
        2 => Phase::Up,
        _ => Phase::Cancel,
    };
    let tool = if pen { Tool::Pen } else { Tool::Finger };
    with(|s| {
        match s.engine.touch(Touch {
            phase,
            id,
            tool,
            x,
            y,
            pressure,
            ms,
        }) {
            Action::None => 0,
            Action::Painted => 1,
            Action::Undone => 2,
        }
    })
}

#[no_mangle]
pub extern "C" fn cp_touch_slop(pixels: f32) {
    with(|s| s.engine.set_touch_slop(pixels))
}

#[no_mangle]
pub extern "C" fn cp_touch_reset() {
    with(|s| s.engine.reset_touches())
}

#[no_mangle]
pub extern "C" fn cp_touching() -> bool {
    with(|s| s.engine.is_touching())
}

// ---- Pinceles ----

#[no_mangle]
pub extern "C" fn cp_brush_count() -> u32 {
    with(|s| s.engine.library.entries.len() as u32)
}

#[no_mangle]
pub extern "C" fn cp_brush_name(i: u32) {
    with(|s| s.out = s.engine.library.name(i as usize).as_bytes().to_vec())
}

#[no_mangle]
pub extern "C" fn cp_brush_selected() -> u32 {
    with(|s| s.engine.selected as u32)
}

#[no_mangle]
pub extern "C" fn cp_brush_custom(i: u32) -> bool {
    with(|s| s.engine.library.is_custom(i as usize))
}

/// 0 pinta, 1 borra, 2 difumina.
#[no_mangle]
pub extern "C" fn cp_brush_kind(i: u32) -> u32 {
    with(|s| match s.engine.library.entries.get(i as usize).map(|e| e.brush.kind) {
        Some(Kind::Erase) => 1,
        Some(Kind::Smudge) => 2,
        _ => 0,
    })
}

#[no_mangle]
pub extern "C" fn cp_brush_select(i: u32) {
    with(|s| s.engine.select_brush(i as usize))
}

#[no_mangle]
pub extern "C" fn cp_brush_set(param: u32, value: f32) {
    with(|s| s.engine.set_param(param as usize, value))
}

#[no_mangle]
pub extern "C" fn cp_brush_get(param: u32) -> f32 {
    with(|s| s.engine.brush.get(param as usize))
}

/// Texto que el navegador dejó en el espacio de `cp_input`.
fn take_text(s: &mut State) -> String {
    String::from_utf8_lossy(&std::mem::take(&mut s.input)).into_owned()
}

#[no_mangle]
pub extern "C" fn cp_brush_duplicate() -> bool {
    with(|s| {
        let name = take_text(s);
        s.engine.duplicate_brush(&name)
    })
}

#[no_mangle]
pub extern "C" fn cp_brush_rename() -> bool {
    with(|s| {
        let name = take_text(s);
        s.engine.rename_brush(&name)
    })
}

#[no_mangle]
pub extern "C" fn cp_brush_delete() -> bool {
    with(|s| s.engine.delete_brush())
}

#[no_mangle]
pub extern "C" fn cp_brush_reset() {
    with(|s| s.engine.reset_brush())
}

#[no_mangle]
pub extern "C" fn cp_brush_preview(i: u32, width: u32, height: u32) {
    with(|s| s.out = s.engine.library.preview(i as usize, width.clamp(16, 640), height.clamp(16, 200)))
}

#[no_mangle]
pub extern "C" fn cp_library_save() {
    with(|s| s.out = s.engine.library.save())
}

#[no_mangle]
pub extern "C" fn cp_library_load() -> bool {
    with(|s| {
        let data = std::mem::take(&mut s.input);
        match Library::load(&data) {
            Ok(library) => {
                s.engine.set_library(library);
                true
            }
            Err(_) => false,
        }
    })
}

/// Miniatura del lienzo: ancho y alto (2 bytes cada uno) seguidos del RGBA.
#[no_mangle]
pub extern "C" fn cp_doc_thumbnail(side: u32) {
    with(|s| {
        let (w, h, pixels) = export::thumbnail(&s.engine.doc, side.min(512));
        s.out = [(w as u16).to_le_bytes(), (h as u16).to_le_bytes()].concat();
        s.out.extend(pixels);
    })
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
pub extern "C" fn cp_stabilizer(amount: f32, after: bool) {
    with(|s| {
        s.engine.stabilizer = if amount.is_finite() { amount.clamp(0.0, 1.0) } else { 0.0 };
        s.engine.stabilize_after = after;
    })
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

/// Campo 0 visible, 1 opacidad, 2 modo de mezcla, 3 alfa bloqueado, 4 recorte.
#[no_mangle]
pub extern "C" fn cp_layer_set(i: u32, field: u32, value: f32) {
    with(|s| {
        s.engine.layer_edit(i as usize, |l| match field {
            0 => l.visible = value > 0.5,
            1 => l.opacity = value.clamp(0.0, 1.0),
            2 => l.blend = Blend::ALL[(value as usize).min(Blend::ALL.len() - 1)],
            3 => l.alpha_lock = value > 0.5,
            _ => l.clipping = value > 0.5,
        })
    })
}

#[no_mangle]
pub extern "C" fn cp_layer_get(i: u32, field: u32) -> f32 {
    with(|s| {
        s.engine.doc.layers.get(i as usize).map_or(0.0, |l| match field {
            0 => l.visible as u8 as f32,
            1 => l.opacity,
            2 => Blend::ALL.iter().position(|&b| b == l.blend).unwrap_or(0) as f32,
            3 => l.alpha_lock as u8 as f32,
            _ => l.clipping as u8 as f32,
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

// ---- Herramientas ----

/// El orden es el de `Mode::ALL`.
#[no_mangle]
pub extern "C" fn cp_mode(i: u32) {
    with(|s| {
        s.engine.reset_touches();
        s.engine.mode = Mode::ALL.get(i as usize).copied().unwrap_or_default();
    })
}

#[no_mangle]
pub extern "C" fn cp_fill_options(tolerance: u32, all_layers: bool) {
    with(|s| {
        s.engine.fill_tolerance = tolerance.min(255) as u8;
        s.engine.fill_all_layers = all_layers;
    })
}

/// 0 todo, 1 quitar, 2 invertir.
#[no_mangle]
pub extern "C" fn cp_selection(op: u32) {
    with(|s| match op {
        0 => s.engine.select_all(),
        1 => s.engine.deselect(),
        _ => s.engine.invert_selection(),
    })
}

#[no_mangle]
pub extern "C" fn cp_has_selection() -> bool {
    with(|s| s.engine.has_selection())
}

/// Guía de la herramienta en curso: pares x, y como `f32`.
#[no_mangle]
pub extern "C" fn cp_overlay() {
    with(|s| s.out = s.engine.overlay().iter().flat_map(|v| v.to_le_bytes()).collect())
}

#[no_mangle]
pub extern "C" fn cp_transform(scale: f32, degrees: f32) {
    with(|s| s.engine.transform(scale, degrees))
}

#[no_mangle]
pub extern "C" fn cp_flip(horizontal: bool) {
    with(|s| s.engine.flip(horizontal))
}

/// El orden es el de `Filter::ALL`.
#[no_mangle]
pub extern "C" fn cp_filter(kind: u32, amount: f32) {
    with(|s| {
        if let Some(&f) = Filter::ALL.get(kind as usize) {
            s.engine.filter(f, amount);
        }
    })
}

/// Importa el RGBA que el navegador dejó en el espacio de `cp_input`.
#[no_mangle]
pub extern "C" fn cp_import(width: u32, height: u32) -> bool {
    with(|s| {
        let data = std::mem::take(&mut s.input);
        s.engine.import_image(width, height, &data)
    })
}

/// Importa un pincel desde la imagen RGBA con código QR dejada en `cp_input`.
/// Deja en la salida el nombre del pincel o el motivo del fallo.
#[no_mangle]
pub extern "C" fn cp_brush_import(width: u32, height: u32) -> bool {
    with(|s| {
        let data = std::mem::take(&mut s.input);
        let result = s.engine.import_brush_image(&data, width as usize, height as usize);
        let ok = result.is_ok();
        s.out = result.map_or_else(|e| e.as_bytes().to_vec(), String::into_bytes);
        ok
    })
}

/// Giro de la vista, en grados.
#[no_mangle]
pub extern "C" fn cp_angle() -> f32 {
    with(|s| s.engine.view.angle.to_degrees())
}
