//! Tiempos en lienzos grandes: `cargo run --release --example bench`
use rustpaint::{brush::preset, engine::Engine, export};
use std::time::Instant;

fn main() {
    for side in [2048u32, 4096, 8192] {
        println!("== {side}x{side}, 5 capas, pantalla 780x1500");
        let mut e = Engine::new(side, side);
        e.set_screen(780, 1500);
        e.fit();
        for layer in 0..5 {
            if layer > 0 {
                e.layer_add();
            }
            e.brush.size = 40.0;
            for i in 0..8 {
                let y = 100.0 + i as f32 * 150.0;
                e.pointer_down(40.0, y, 1.0);
                e.pointer_move(740.0, y + 100.0, 1.0);
                e.pointer_up();
            }
        }
        let t = Instant::now();
        e.invalidate();
        e.render();
        println!("primer dibujado completo: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);

        for (name, zoom) in [("Pluma", false), ("Aerógrafo", false), ("Difuminar", false), ("Pluma", true)] {
            if zoom {
                e.view.scale = 1.0;
                e.view.x = 0.0;
                e.view.y = 0.0;
            } else {
                e.fit();
            }
            e.render();
            e.select_brush(preset(name));
            let mut times = Vec::new();
            e.pointer_down(100.0, 700.0, 0.8);
            for i in 1..=60 {
                let t = Instant::now();
                e.pointer_move(100.0 + i as f32 * 9.0, 700.0 + (i as f32 / 6.0).sin() * 60.0, 0.8);
                e.render();
                times.push(t.elapsed().as_secs_f64() * 1e3);
            }
            e.pointer_up();
            times.sort_by(f64::total_cmp);
            println!(
                "{name:<10} {}: mediana {:.2} ms, peor {:.2} ms",
                if zoom { "al 100%" } else { "ajustado" },
                times[30],
                times[59]
            );
        }
        let t = Instant::now();
        e.view.x += 3.0;
        e.render();
        println!("mover la vista: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        let t = Instant::now();
        e.view.angle = 0.6;
        e.render();
        println!("girar la vista: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        e.view.angle = 0.0;
        for (n, f) in [("PNG", 0), ("JPG", 1), ("PSD", 2), ("proyecto", 3)] {
            let t = Instant::now();
            let len = match f {
                0 => export::png(&e.doc, false).len(),
                1 => export::jpeg(&e.doc, 92).len(),
                2 => export::psd(&e.doc).len(),
                _ => export::save_project(&e.doc).len(),
            };
            println!("exportar {n}: {:.2} s, {:.1} MB", t.elapsed().as_secs_f64(), len as f64 / 1e6);
        }
    }
}
