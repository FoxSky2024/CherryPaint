use cherrypaint::ffi::*;

fn out() -> Vec<u8> {
    unsafe { std::slice::from_raw_parts(cp_out_ptr(), cp_out_len()).to_vec() }
}

#[test]
fn el_navegador_puede_pintar_exportar_y_reabrir() {
    cp_new(300, 200);
    cp_screen(300, 200);
    cp_fit();
    assert!(cp_brush_count() >= 10);
    cp_brush_name(0);
    assert_eq!(out(), "Pluma".as_bytes());
    cp_touch(0, 1, false, 100.0, 100.0, 1.0, 0.0);
    cp_touch(1, 1, false, 200.0, 100.0, 1.0, 100.0);
    assert_eq!(cp_touch(2, 1, false, 200.0, 100.0, 1.0, 200.0), 1);
    cp_doc_thumbnail(64);
    assert_eq!(out().len(), 4 + 64 * 42 * 4);
    let name = "Propio".as_bytes();
    unsafe { std::ptr::copy_nonoverlapping(name.as_ptr(), cp_input(name.len()), name.len()) };
    assert!(cp_brush_duplicate());
    cp_library_save();
    let library = out();
    assert!(cp_brush_delete());
    unsafe { std::ptr::copy_nonoverlapping(library.as_ptr(), cp_input(library.len()), library.len()) };
    assert!(cp_library_load());
    cp_brush_name(cp_brush_count() - 1);
    assert_eq!(out(), name);
    assert!(cp_render());
    assert!(cp_rect(2) > 0 && cp_can(0));
    for format in 0..4 {
        cp_export(format, false);
        assert!(!out().is_empty());
    }
    let project = out();
    cp_new(10, 10);
    let p = cp_input(project.len());
    unsafe { std::ptr::copy_nonoverlapping(project.as_ptr(), p, project.len()) };
    assert!(cp_load());
    assert_eq!((cp_info(0), cp_info(1)), (300, 200));
    cp_input(3);
    assert!(!cp_load(), "un archivo inválido no reemplaza el dibujo");
    assert_eq!(cp_info(0), 300);
}
