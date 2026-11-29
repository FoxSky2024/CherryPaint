# CherryPaint 🍒

App de dibujo gratuita para el móvil, sin anuncios. El motor está escrito en Rust (sin librerías externas), se compila a WebAssembly y se instala en Android como APK. También funciona como app web.

Es un proyecto independiente. No está afiliado a ibis Paint ni usa sus materiales.

## Qué incluye

- **Pinceles:** pluma, lápiz, marcador, aerógrafo, acuarela (simulada), caligrafía, spray, carboncillo, píxel, difuminar, borrador y borrador suave.
- **Modificar pinceles:** tamaño, opacidad, estabilizador, dureza, separación, flujo, presión, grano, dispersión, forma y ángulo de la punta y bordes de píxel, con vista previa. Los cambios se guardan, y puedes crear, renombrar y eliminar pinceles propios.
- **Galería:** al entrar puedes crear, importar, abrir, renombrar, duplicar y eliminar lienzos. Se guardan solo en el dispositivo y automáticamente.
- **Gestos:** toque con dos dedos para deshacer y pellizco para mover y acercar. Simetría en espejo.
- **Capas:** hasta 64, con visibilidad, opacidad, 4 modos de mezcla, duplicar, ordenar y unir.
- **Exportación:** PNG (con o sin fondo), JPG, PSD con capas y proyecto `.cherry` editable.
- **Otros:** zoom con dos dedos, deshacer y rehacer, gotero, rechazo de palma con lápiz, uso sin conexión (en la versión web, tras la primera carga).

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

## Instalar en Android

1. En el teléfono, abre [la última versión](https://github.com/FoxSky2024/CherryPaint/releases/latest) y descarga `CherryPaint.apk`.
2. Ábrelo y, si Android lo pide, permite instalar apps desde ese navegador.

Requiere Android 10 o posterior. La app no pide permisos y funciona sin internet. Las imágenes se guardan en `Imágenes/CherryPaint`; los PSD y proyectos, en `Descargas/CherryPaint`.

El APK contiene el motor en Rust (WebAssembly) y la interfaz, que se muestran en el componente WebView de Android mediante una pequeña capa en Java (`android/`).

### Firma y actualizaciones

Android solo actualiza una app si la nueva versión tiene **la misma firma**. Sin una firma propia, cada compilación usa una clave temporal distinta: hay que desinstalar la versión anterior, y **eso borra la galería y los pinceles propios**. Antes, abre cada lienzo y usa *Exportar → Copia del proyecto*; después, impórtalos desde la galería.

Para evitarlo, crea una clave una sola vez en tu computador, guárdala en privado y **no la subas al repositorio**:

```sh
keytool -genkeypair -keystore cherrypaint.jks -alias cherrypaint -keyalg RSA -keysize 4096 -validity 10000
base64 -w0 cherrypaint.jks   # en macOS: base64 -i cherrypaint.jks
```

En GitHub, **Settings → Secrets and variables → Actions**, crea `KEYSTORE_BASE64` (el texto anterior) y `KEYSTORE_PASSWORD`. Usa la misma contraseña para el almacén y la clave.

## Versión web (opcional)

Activa **Settings → Pages → Source: GitHub Actions** y crea la variable de Actions `PUBLISH_PAGES` con el valor `true`.
