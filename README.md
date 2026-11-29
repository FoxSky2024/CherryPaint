# CherryPaint 🍒

App de dibujo gratuita para el móvil, sin anuncios. El motor está escrito en Rust (sin librerías externas), se compila a WebAssembly y se instala como app web (PWA) en Android y iPhone.

Es un proyecto independiente. No está afiliado a ibis Paint ni usa sus materiales.

## Qué incluye

- **Pinceles:** pluma, lápiz, marcador, aerógrafo, acuarela (simulada), caligrafía, spray, carboncillo, píxel, difuminar, borrador y borrador suave.
- **Ajustes:** tamaño, opacidad, dureza, separación, flujo, presión (tamaño y opacidad), estabilizador, grano, dispersión, punta plana y ángulo. Simetría en espejo.
- **Capas:** hasta 64, con visibilidad, opacidad, 4 modos de mezcla, duplicar, ordenar y unir.
- **Exportación:** PNG (con o sin fondo), JPG, PSD con capas y proyecto `.cherry` editable.
- **Otros:** zoom con dos dedos, deshacer y rehacer, gotero, rechazo de palma con lápiz, autoguardado y uso sin conexión tras la primera carga.

## Aún no incluye (frente a ibis Paint)

Filtros, selección y transformación, relleno, texto, formas y reglas, máscaras de capa, tramas y herramientas de cómic, animación, importar imágenes ni pinceles personalizados con textura.

## Rendimiento

- Las capas se dividen en bloques de 256 px que solo ocupan memoria donde hay pintura.
- El historial guarda únicamente los bloques modificados (hasta unos 192 MB).
- Solo se redibuja la zona que cambia, con versiones reducidas para la vista alejada.

Medición en un servidor x86 con código nativo, **no en un móvil ni en WebAssembly**: lienzo 8192×8192, 5 capas con trazos parciales, peor fotograma al pintar por debajo de 6 ms. Repetir con `cargo run --release --example bench`.

Límites: un lienzo grande con muchas capas llenas puede agotar la memoria del teléfono (cada capa 4096×4096 totalmente pintada ocupa 64 MB). Exportar a tamaños muy grandes tarda varios segundos y la pantalla no responde mientras tanto.

## Desarrollo

```sh
cargo test                                   # pruebas del motor
rustup target add wasm32-unknown-unknown     # una sola vez
./build.sh                                   # genera dist/
python3 -m http.server -d dist 8080
```

- `src/`: motor en Rust (pinceles, capas, historial, vista, color y exportación).
- `web/`: interfaz (HTML y CSS) y un puente en JavaScript para toques, pantalla y archivos, que el navegador no permite manejar solo con WebAssembly sin librerías adicionales.

## Publicar

En GitHub: **Settings → Pages → Source: GitHub Actions**. Cada cambio en `main` prueba, compila y publica la app. Luego, en el móvil, abre la dirección y elige **Añadir a pantalla de inicio**.
