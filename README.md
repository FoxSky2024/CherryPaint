# RustPaint

App de dibujo gratuita para el móvil, sin anuncios. El motor está escrito en Rust (sin librerías externas), se compila a WebAssembly y se instala en Android como APK. También funciona como app web.

Es un proyecto independiente (el repositorio conserva el nombre CherryPaint). No está afiliado a ibis Paint ni usa sus materiales.

## Qué incluye

- **Pinceles:** pluma, lápiz, marcador, aerógrafo, acuarela (simulada), caligrafía, spray, carboncillo, píxel, difuminar, borrador y borrador suave. Puedes ajustarlos con vista previa y crear, renombrar y eliminar pinceles propios.
- **Pinceles compartidos por QR:** en el panel de pinceles, *Importar pincel desde imagen con QR* lee la imagen guardada en el teléfono (el lector de QR está escrito en Rust y funciona sin internet). El formato no está documentado: por ahora solo se reconocen el **nombre** y el **grosor**; lo demás queda como la pluma y se ajusta a mano. Las texturas no van dentro del código. Es para uso personal; los pinceles son de quienes los crearon.
- **Puntas afinadas:** afinado al inicio y al final del trazo, ajustable en cada pincel (el final se aplica al levantar el dedo).
- **Estabilizador global:** el mismo ajuste de fuerza para todos los pinceles, en dos modos: *en tiempo real* (el trazo sigue al dedo con arrastre) o *al terminar* (se suaviza al levantar el dedo).
- **Herramientas:** relleno (con tolerancia y referencia a todas las capas), relleno de lazo, línea, rectángulo, elipse, gotero y simetría en espejo.
- **Selección:** rectángulo, lazo y varita; seleccionar todo, invertir y quitar.
- **Transformar:** mover, escalar, girar y voltear la capa o la selección.
- **Filtros:** invertir, escala de grises, brillo, contraste, saturación y desenfoque.
- **Capas:** hasta 64, con recorte, alfa bloqueado, opacidad, 8 modos de mezcla, duplicar, ordenar y unir. Se puede importar una imagen como capa nueva.
- **Galería:** crear, importar, abrir, renombrar, duplicar y eliminar lienzos (uno o varios). Se guardan solo en el dispositivo y automáticamente.
- **Gestos:** toque con dos dedos para deshacer; con dos dedos se mueve, acerca y **gira** el lienzo a la vez (se ajusta solo cerca de 0°, 90°, 180° y 270°; el botón de ajustar lo endereza). Rechazo de palma con lápiz.
- **Exportación:** PNG (con o sin fondo), JPG, PSD con capas y proyecto `.rustpaint` editable.

Los cambios de selección no entran en el historial de deshacer.

## Aún no incluye (frente a ibis Paint)

Texto, capas vectoriales, viñetas y tramas de cómic, animación, carpetas y máscaras de capa, reglas de perspectiva, pinceles con textura propia, ni la mayoría de sus pinceles y filtros.

## Rendimiento

- Las capas se dividen en bloques de 256 px que solo ocupan memoria donde hay pintura.
- El historial guarda únicamente los bloques modificados (hasta unos 192 MB).
- Solo se redibuja la zona que cambia, con versiones reducidas para la vista alejada.

Medición en un servidor x86 con código nativo, **no en un móvil ni en WebAssembly**: lienzo 8192×8192, 5 capas con trazos parciales, peor fotograma al pintar de unos 6 ms. Repetir con `cargo run --release --example bench`.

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

1. En el teléfono, abre [la última versión](https://github.com/FoxSky2024/CherryPaint/releases/latest) y descarga `RustPaint.apk`.
2. Ábrelo y, si Android lo pide, permite instalar apps desde ese navegador.

Requiere Android 10 o posterior. La app no pide permisos y funciona sin internet. Las imágenes se guardan en `Imágenes/RustPaint`; los PSD y proyectos, en `Descargas/RustPaint`.

El APK contiene el motor en Rust (WebAssembly) y la interfaz, que se muestran en el componente WebView de Android mediante una pequeña capa en Java (`android/`).

### Si tenías CherryPaint

RustPaint se instala como una app aparte: no reemplaza a CherryPaint ni ve su galería. **No desinstales CherryPaint todavía.** Abre en ella cada lienzo, usa *Exportar → Copia del proyecto* e importa ese archivo `.cherry` desde la galería de RustPaint. Los pinceles propios no se transfieren.

### Firma y actualizaciones

Android solo actualiza una app si la nueva versión tiene **la misma firma**. Sin una firma propia, cada compilación usa una clave temporal distinta: hay que desinstalar la versión anterior, y **eso borra la galería y los pinceles propios**. Antes, abre cada lienzo y usa *Exportar → Copia del proyecto*; después, impórtalos desde la galería.

Para evitarlo, crea una clave una sola vez en tu computador, guárdala en privado y **no la subas al repositorio**:

```sh
keytool -genkeypair -keystore rustpaint.jks -alias rustpaint -keyalg RSA -keysize 4096 -validity 10000
base64 -w0 rustpaint.jks   # en macOS: base64 -i rustpaint.jks
```

En GitHub, **Settings → Secrets and variables → Actions**, crea `KEYSTORE_BASE64` (el texto anterior) y `KEYSTORE_PASSWORD`. Usa la misma contraseña para el almacén y la clave.

## Versión web (opcional)

Activa **Settings → Pages → Source: GitHub Actions** y crea la variable de Actions `PUBLISH_PAGES` con el valor `true`.
