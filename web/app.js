// Puente mínimo con el navegador: eventos, pantalla y archivos.
// Pintura, gestos, pinceles, capas, historial, color y exportación viven en Rust (src/).

const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];

let rust;
try {
  const result = await WebAssembly.instantiateStreaming(fetch('rustpaint.wasm'), {});
  rust = result.instance.exports;
} catch (error) {
  toast('No se pudo cargar el motor. Recarga la página.', 60000);
  throw error;
}

const bytes = () => new Uint8Array(rust.memory.buffer, rust.cp_out_ptr() >>> 0, rust.cp_out_len() >>> 0);
const hex = (n) => '#' + n.toString(16).padStart(6, '0');

let toastTimer;
function toast(text, ms = 2500) {
  const el = $('#toast');
  el.textContent = text;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (el.hidden = true), ms);
}

// ---- Pantalla ----
const canvas = $('#view');
const editor = $('#editor');
const ctx = canvas.getContext('2d', { alpha: false });
let ratio = 1;
let scheduled = false;

function draw() {
  if (scheduled) return;
  scheduled = true;
  requestAnimationFrame(() => {
    scheduled = false;
    if (!rust.cp_render()) return;
    // La memoria de Wasm puede crecer: la vista se crea en cada fotograma.
    const data = new Uint8ClampedArray(rust.memory.buffer, rust.cp_screen_ptr() >>> 0, canvas.width * canvas.height * 4);
    const [x, y, w, h] = [0, 1, 2, 3].map((i) => rust.cp_rect(i));
    ctx.putImageData(new ImageData(data, canvas.width, canvas.height), 0, 0, x, y, w, h);
  });
}

// Guía de las herramientas (selección, lazo, desplazamiento).
const guide = $('#guide');
const guideCtx = guide.getContext('2d');
function drawGuide() {
  if (guide.width !== canvas.width || guide.height !== canvas.height) Object.assign(guide, { width: canvas.width, height: canvas.height });
  guideCtx.clearRect(0, 0, guide.width, guide.height);
  rust.cp_overlay();
  const raw = bytes().slice();
  if (raw.length < 16) return;
  const p = new Float32Array(raw.buffer);
  guideCtx.beginPath();
  guideCtx.moveTo(p[0], p[1]);
  for (let i = 2; i < p.length; i += 2) guideCtx.lineTo(p[i], p[i + 1]);
  guideCtx.lineWidth = 2 * ratio;
  guideCtx.strokeStyle = '#fff';
  guideCtx.setLineDash([]);
  guideCtx.stroke();
  guideCtx.strokeStyle = '#111';
  guideCtx.setLineDash([6 * ratio, 6 * ratio]);
  guideCtx.stroke();
}

let fitted = false;
new ResizeObserver(() => {
  ratio = Math.min(devicePixelRatio || 1, 2);
  const box = canvas.getBoundingClientRect();
  canvas.width = Math.max(1, Math.round(box.width * ratio));
  canvas.height = Math.max(1, Math.round(box.height * ratio));
  if (editor.hidden) return;
  rust.cp_screen(canvas.width, canvas.height);
  rust.cp_touch_slop(12 * ratio);
  if (!fitted) rust.cp_fit();
  fitted = true;
  draw();
}).observe(canvas);

// ---- Dedos y lápiz: Rust decide si pintan, mueven la vista o deshacen ----
const pointers = new Set();
let picking = false;

const point = (e) => {
  const box = canvas.getBoundingClientRect();
  return { x: ((e.clientX - box.left) * canvas.width) / box.width, y: ((e.clientY - box.top) * canvas.height) / box.height };
};
// Solo el lápiz informa una presión útil; dedo y ratón pintan a presión completa.
const send = (phase, e, sample = e) => {
  const p = point(sample);
  const pen = e.pointerType === 'pen';
  return rust.cp_touch(phase, e.pointerId, pen, p.x, p.y, pen ? sample.pressure : 1, sample.timeStamp);
};
function react(action) {
  draw();
  if (action === 0) return;
  if (action === 2) toast('Deshacer', 700);
  markChanged();
  refreshHistory();
}

canvas.addEventListener('pointerdown', (e) => {
  e.preventDefault();
  if (busy) return;
  closeSheets();
  if (picking) {
    const p = point(e);
    const color = rust.cp_pick(p.x, p.y);
    if (color >= 0) setColor(color);
    setPicking(false);
    return;
  }
  canvas.setPointerCapture(e.pointerId);
  pointers.add(e.pointerId);
  rememberColor();
  react(send(0, e));
});

canvas.addEventListener('pointermove', (e) => {
  if (!pointers.has(e.pointerId)) return;
  const events = e.getCoalescedEvents?.() ?? [];
  for (const sample of events.length ? events : [e]) send(1, e, sample);
  draw();
  if (mode) drawGuide();
});

function release(e) {
  if (!pointers.delete(e.pointerId)) return;
  const action = send(e.type === 'pointercancel' ? 3 : 2, e);
  // Elegir una selección no modifica el dibujo.
  if (action === 1 && SELECT_MODES.includes(mode)) draw();
  else react(action);
  if (mode) drawGuide();
}
canvas.addEventListener('pointerup', release);
canvas.addEventListener('pointercancel', release);

function refreshHistory() {
  $('#undo').disabled = !rust.cp_can(0);
  $('#redo').disabled = !rust.cp_can(1);
}
for (const [id, op] of [['#undo', 0], ['#redo', 1]]) {
  $(id).onclick = () => {
    rust.cp_history(op);
    markChanged();
    draw();
    refreshHistory();
    refreshLayers();
  };
}

// ---- Pinceles ----
// [nombre, parámetro, mínimo, máximo]
const PARAMS = [
  ['Tamaño', 0, 1, 600], ['Opacidad', 1, 0.01, 1], ['Dureza', 2, 0, 1],
  ['Separación', 3, 0.02, 2], ['Flujo', 4, 0.01, 1], ['Presión: tamaño', 5, 0, 1], ['Presión: opacidad', 6, 0, 1],
  ['Grano', 8, 0, 1], ['Dispersión', 9, 0, 4], ['Ancho de punta', 10, 0.05, 1], ['Ángulo de punta', 11, 0, 180],
  ['Afinado al inicio', 13, 0, 1], ['Afinado al final', 14, 0, 1],
];
const PIXEL_PARAM = 12;
const text = () => new TextDecoder().decode(bytes());
const brushName = (i) => { rust.cp_brush_name(i); return text(); };
let lastPaint = 0;

function paintPreview(target, i) {
  rust.cp_brush_preview(i, target.width, target.height);
  const pixels = new Uint8ClampedArray(bytes().slice().buffer);
  target.getContext('2d').putImageData(new ImageData(pixels, target.width, target.height), 0, 0);
}

const ICON = (name) => `<svg class="i" aria-hidden="true"><use href="#i-${name}"/></svg>`;
const thumbs = new Map(); // pincel -> sus miniaturas en la lista
let tab = 0; // 0 básico, 1 personalizado

function iconButton(icon, label, action) {
  const b = document.createElement('button');
  b.innerHTML = ICON(icon);
  b.setAttribute('aria-label', label);
  b.onclick = action;
  return b;
}

function brushRow(i) {
  const row = document.createElement('div');
  row.className = 'brushRow';
  row.dataset.brush = i;
  const pick = document.createElement('button');
  pick.className = 'pick';
  pick.dataset.name = brushName(i);
  const sample = Object.assign(document.createElement('canvas'), { width: 240, height: 40 });
  const label = Object.assign(document.createElement('span'), { textContent: brushName(i) });
  const size = Object.assign(document.createElement('small'), { textContent: Math.round(brushSizeOf(i)) });
  pick.append(sample, label, size);
  pick.onclick = () => { selectBrush(i); buildBrushList(); };
  thumbs.set(i, [...(thumbs.get(i) ?? []), sample]);
  row.append(
    pick,
    iconButton('plus', `Duplicar ${brushName(i)}`, () => { selectBrush(i, false); duplicateBrush(); }),
    iconButton('edit', `Modificar ${brushName(i)}`, () => { selectBrush(i); showBrushEditor(true); }),
  );
  return row;
}

/** Tamaño de un pincel sin cambiar cuál está elegido. */
function brushSizeOf(i) {
  const current = rust.cp_brush_selected();
  rust.cp_brush_select(i);
  const size = rust.cp_brush_get(0);
  rust.cp_brush_select(current);
  return size;
}

function buildBrushList() {
  thumbs.clear();
  const all = Array.from({ length: rust.cp_brush_count() }, (_, i) => i);
  const names = new Map(all.map((i) => [brushName(i), i]));
  const section = (title, items) => items.length
    ? [Object.assign(document.createElement('h3'), { textContent: title }), ...items.map(brushRow)]
    : [];
  const recent = prefs.recents.map((n) => names.get(n)).filter((i) => i !== undefined);
  const listed = all.filter((i) => Boolean(rust.cp_brush_custom(i)) === (tab === 1));
  const empty = Object.assign(document.createElement('p'), {
    className: 'note', textContent: 'Toca + en cualquier pincel para crear uno propio.',
  });
  $('#brushList').replaceChildren(...section('Recientes', recent), ...section(tab ? 'Mis pinceles' : 'De fábrica', listed), ...(listed.length ? [] : [empty]));
  $('#brushTitle').textContent = `Pinceles (${all.length})`;
  $$('[data-tab]').forEach((b) => b.classList.toggle('on', Number(b.dataset.tab) === tab));
  for (const [i, targets] of thumbs) targets.forEach((target) => paintPreview(target, i));
  const current = rust.cp_brush_selected();
  $$('.brushRow').forEach((row) => row.classList.toggle('on', Number(row.dataset.brush) === current));
}
for (const b of $$('[data-tab]')) b.onclick = () => { tab = Number(b.dataset.tab); buildBrushList(); };

function showBrushEditor(show) {
  $('#brushBrowse').hidden = show;
  $('#brushEditor').hidden = !show;
  if (!show) buildBrushList();
  else refreshPreview();
}
$('#editorDone').onclick = () => showBrushEditor(false);

let previewTimer;
function refreshPreview() {
  clearTimeout(previewTimer);
  previewTimer = setTimeout(() => {
    const i = rust.cp_brush_selected();
    paintPreview($('#preview'), i);
    paintPreview($('#currentPreview'), i);
  }, 60);
}

// Preferencias: estabilizador global y pinceles usados hace poco (por nombre).
const prefs = { stabilizer: 0.3, after: false, recents: [] };
let prefsTimer = null;
function savePrefs() {
  clearTimeout(prefsTimer);
  prefsTimer = null;
  return transaction(['settings'], 'readwrite', (store) => { store('settings').put({ ...prefs }, 'prefs'); })
    .catch(() => toast('No se pudieron guardar las preferencias'));
}
function savePrefsSoon() {
  clearTimeout(prefsTimer);
  prefsTimer = setTimeout(savePrefs, 500);
}

function syncStabilizer() {
  rust.cp_stabilizer(prefs.stabilizer, prefs.after);
  const percent = Math.round(prefs.stabilizer * 100);
  $('#stabilizer').value = percent;
  $('#stabilizerOut').value = percent + '%';
  $$('[data-after]').forEach((b) => b.classList.toggle('on', Number(b.dataset.after) === Number(prefs.after)));
  $('#stabilizerHelp').textContent = prefs.after
    ? 'El trazo sigue al dedo sin retraso y se suaviza al levantarlo.'
    : 'El trazo se suaviza mientras dibujas. Con más fuerza va más atrás del dedo.';
  $('#stabilizerButton').classList.toggle('on', percent > 0);
}
$('#stabilizer').oninput = (e) => { prefs.stabilizer = e.target.value / 100; syncStabilizer(); savePrefsSoon(); };
for (const b of $$('[data-after]')) {
  b.onclick = () => { prefs.after = b.dataset.after === '1'; syncStabilizer(); savePrefsSoon(); };
}

let lastErase = -1;
let lastSmudge = -1;
function findKind(kind) {
  const count = rust.cp_brush_count();
  for (let i = 0; i < count; i++) if (rust.cp_brush_kind(i) === kind) return i;
  return 0;
}
function selectBrush(i, record = true) {
  rust.cp_brush_select(i);
  const kind = rust.cp_brush_kind(i);
  if (kind === 0) lastPaint = i;
  if (kind === 1) lastErase = i;
  if (kind === 2) lastSmudge = i;
  if (record) {
    const name = brushName(i);
    prefs.recents = [name, ...prefs.recents.filter((n) => n !== name)].slice(0, 3);
    savePrefsSoon();
  }
  setPicking(false);
  syncBrush();
}
/** Elige el último pincel usado de un tipo y vuelve al modo de dibujo. */
function useKind(kind) {
  const last = [lastPaint, lastErase, lastSmudge][kind];
  setMode(0);
  selectBrush(last >= 0 && last < rust.cp_brush_count() && rust.cp_brush_kind(last) === kind ? last : findKind(kind), false);
}

// El tamaño usa escala exponencial para afinar bien los pinceles pequeños.
const toSize = (v) => Math.round(Math.pow(600, v / 1000));
function syncBrush() {
  const current = rust.cp_brush_selected();
  const size = rust.cp_brush_get(0);
  const opacity = rust.cp_brush_get(1);
  $('#size').value = (1000 * Math.log(size)) / Math.log(600);
  $('#sizeOut').value = Math.round(size);
  $('#opacity').value = opacity * 100;
  $('#opacityOut').value = Math.round(opacity * 100) + '%';
  $('#brushSize').textContent = Math.round(size);
  $('#brushButton').setAttribute('aria-label', `Pinceles. Actual: ${brushName(current)}`);
  $('#eraser').setAttribute('aria-pressed', rust.cp_brush_kind(current) === 1);
  $$('.brushRow').forEach((row) => {
    const i = Number(row.dataset.brush);
    row.classList.toggle('on', i === current);
  });
  for (const input of $$('#params input')) input.value = rust.cp_brush_get(+input.dataset.param);
  $('#pixelEdge').checked = rust.cp_brush_get(PIXEL_PARAM) > 0.5;
  const custom = Boolean(rust.cp_brush_custom(current));
  $('#renameBrush').hidden = $('#deleteBrush').hidden = !custom;
  $('#resetBrush').hidden = custom;
  syncToolIcon();
  refreshPreview();
}

function setParam(param, value) {
  rust.cp_brush_set(param, value);
  syncBrush();
  saveLibrarySoon();
}
for (const [label, param, min, max] of PARAMS) {
  const row = document.createElement('label');
  row.className = 'slider';
  row.innerHTML = `<span style="width:10em">${label}</span><input type="range">`;
  const input = row.querySelector('input');
  input.dataset.param = param;
  Object.assign(input, { min, max, step: param === 0 ? 0.1 : 0.01 });
  input.oninput = () => setParam(param, +input.value);
  $('#params').append(row);
}
$('#size').oninput = (e) => setParam(0, toSize(+e.target.value));
$('#opacity').oninput = (e) => setParam(1, e.target.value / 100);
$('#pixelEdge').onchange = (e) => setParam(PIXEL_PARAM, e.target.checked ? 1 : 0);
for (const b of $$('[data-step]')) {
  b.onclick = () => {
    const by = Number(b.dataset.by);
    if (b.dataset.step === 'size') {
      const now = Math.round(rust.cp_brush_get(0));
      setParam(0, now + by * Math.max(1, Math.round(now / 20)));
    } else setParam(1, rust.cp_brush_get(1) + by / 100);
  };
}

function sendInput(data) {
  const at = rust.cp_input(data.length) >>> 0;
  new Uint8Array(rust.memory.buffer, at, data.length).set(data);
}
function brushesChanged() {
  buildBrushList();
  syncBrush();
  saveLibrarySoon();
}
function duplicateBrush() {
  const name = prompt('Nombre del pincel nuevo', `${brushName(rust.cp_brush_selected())} (copia)`);
  if (name === null) return;
  sendInput(new TextEncoder().encode(name));
  if (!rust.cp_brush_duplicate()) return toast('Escribe un nombre. El máximo es de 200 pinceles.');
  tab = 1;
  brushesChanged();
}
$('#copyBrush').onclick = duplicateBrush;
$('#renameBrush').onclick = () => {
  const name = prompt('Nuevo nombre', brushName(rust.cp_brush_selected()));
  if (name === null) return;
  sendInput(new TextEncoder().encode(name));
  if (rust.cp_brush_rename()) brushesChanged();
  else toast('Escribe un nombre');
};
$('#deleteBrush').onclick = () => {
  if (!confirm(`¿Eliminar el pincel "${brushName(rust.cp_brush_selected())}"?`)) return;
  rust.cp_brush_delete();
  lastPaint = 0;
  lastErase = lastSmudge = -1;
  brushesChanged();
  showBrushEditor(false);
};
$('#resetBrush').onclick = () => { rust.cp_brush_reset(); brushesChanged(); };
$('#eraser').onclick = () => useKind(rust.cp_brush_kind(rust.cp_brush_selected()) === 1 ? 0 : 1);
$('#mirror').onclick = (e) => {
  const on = e.currentTarget.getAttribute('aria-pressed') !== 'true';
  e.currentTarget.setAttribute('aria-pressed', on);
  rust.cp_mirror(on);
  toast(on ? 'Espejo activado' : 'Espejo desactivado', 900);
};
$('#fit').onclick = () => { rust.cp_fit(); draw(); };
$('#hide').onclick = (e) => {
  const bare = editor.classList.toggle('bare');
  e.currentTarget.setAttribute('aria-pressed', bare);
  e.currentTarget.innerHTML = ICON(bare ? 'up' : 'down');
  closeSheets();
};

// ---- Herramientas (el número es la posición en Mode::ALL de Rust) ----
const MODES = [
  ['Pincel', 'brush'], ['Línea', 'line'], ['Rectángulo', 'rect'], ['Elipse', 'ellipse'], ['Relleno', 'fill'],
  ['Relleno de lazo', 'lassofill'], ['Selección rectangular', 'select'], ['Selección con lazo', 'lasso'],
  ['Varita mágica', 'wand'], ['Transformar', 'move'],
];
const SELECT_MODES = [6, 7, 8];
let mode = 0;

function currentTool() {
  if (picking) return 'picker';
  if (mode) return MODES[mode][1];
  return ['brush', 'eraser', 'smudge'][rust.cp_brush_kind(rust.cp_brush_selected())];
}
function syncToolIcon() {
  const tool = currentTool();
  $('#toolButton').innerHTML = ICON(tool);
  $$('.tools button').forEach((b) => {
    const mine = b.dataset.tool ?? MODES[b.dataset.mode]?.[1];
    b.classList.toggle('on', mine === tool);
  });
}
function setMode(next) {
  mode = next;
  picking = false;
  rust.cp_mode(next);
  $('#options').hidden = next === 0;
  $('#modeName').textContent = MODES[next][0];
  $('[data-for=fill]').hidden = next !== 4 && next !== 8;
  $('[data-for=move]').hidden = next !== 9;
  resetTransform();
  drawGuide();
  syncToolIcon();
}
function setPicking(on) {
  picking = on;
  syncToolIcon();
}
for (const b of $$('.tools button')) {
  b.addEventListener('click', () => {
    const { tool } = b.dataset;
    if (tool === 'brush') useKind(0);
    if (tool === 'eraser') useKind(1);
    if (tool === 'smudge') useKind(2);
    if (tool === 'picker') { setMode(0); setPicking(true); toast('Toca el lienzo para tomar un color'); }
    if (b.dataset.mode) setMode(Number(b.dataset.mode));
    if (b.dataset.sheet !== 'filters') closeSheets();
  });
}
$('#leaveMode').onclick = () => setMode(0);
const fillOptions = () => rust.cp_fill_options(Number($('#tolerance').value), $('#allLayers').checked);
$('#tolerance').oninput = fillOptions;
$('#allLayers').onchange = fillOptions;

function resetTransform() {
  $('#scale').value = 100;
  $('#angle').value = 0;
  $('#scaleOut').value = '100%';
  $('#angleOut').value = '0°';
}
$('#scale').oninput = (e) => ($('#scaleOut').value = e.target.value + '%');
$('#angle').oninput = (e) => ($('#angleOut').value = e.target.value + '°');
/** Operación que puede tardar: avisa antes de bloquear la pantalla. */
async function heavy(action) {
  if (busy) return;
  busy = true;
  toast('Procesando…', 60000);
  await new Promise((r) => setTimeout(r, 30));
  try {
    action();
    $('#toast').hidden = true;
    changed();
  } catch (error) {
    console.error(error);
    toast('No se pudo completar. El lienzo puede ser demasiado grande.', 5000);
  } finally {
    busy = false;
  }
}
$('#applyTransform').onclick = () => heavy(() => {
  rust.cp_transform($('#scale').value / 100, Number($('#angle').value));
  resetTransform();
});
for (const b of $$('[data-flip]')) b.onclick = () => heavy(() => rust.cp_flip(b.dataset.flip === '1'));
for (const b of $$('[data-selection]')) {
  b.onclick = () => { rust.cp_selection(Number(b.dataset.selection)); draw(); closeSheets(); };
}

// Filtros: [mínimo, máximo, valor inicial, divisor] según el número de Filter::ALL.
const FILTERS = { 5: [1, 60, 6, 1], 2: [-100, 100, 20, 100], 3: [-100, 100, 20, 100], 4: [-100, 100, -30, 100] };
function syncFilter() {
  const range = FILTERS[$('#filterKind').value];
  $('#filterRow').hidden = !range;
  if (!range) return;
  const input = $('#filterAmount');
  [input.min, input.max, input.value] = range;
  $('#filterOut').value = input.value;
}
$('#filterKind').onchange = syncFilter;
$('#filterAmount').oninput = (e) => ($('#filterOut').value = e.target.value);
$('#applyFilter').onclick = () => heavy(() => {
  const kind = Number($('#filterKind').value);
  const range = FILTERS[kind];
  rust.cp_filter(kind, range ? $('#filterAmount').value / range[3] : 1);
});
$('#filterUndo').onclick = () => $('#undo').click();
syncFilter();

// Importar una imagen como capa nueva, reducida si no cabe en el lienzo.
$('#importImage').addEventListener('click', () => $('#imageInput').click());
$('#imageInput').onchange = async (e) => {
  const file = e.target.files[0];
  e.target.value = '';
  if (!file) return;
  try {
    const image = await createImageBitmap(file);
    const fit = Math.min(1, rust.cp_info(0) / image.width, rust.cp_info(1) / image.height);
    const width = Math.max(1, Math.round(image.width * fit));
    const height = Math.max(1, Math.round(image.height * fit));
    const surface = Object.assign(document.createElement('canvas'), { width, height });
    const context = surface.getContext('2d', { willReadFrequently: true });
    context.drawImage(image, 0, 0, width, height);
    sendInput(new Uint8Array(context.getImageData(0, 0, width, height).data.buffer));
    if (!rust.cp_import(width, height)) return toast('No hay espacio para otra capa');
    changed();
    setMode(9);
    toast('Imagen añadida en una capa nueva');
  } catch (error) {
    console.error(error);
    toast('No se pudo leer esa imagen');
  }
};

// Importar un pincel compartido: una imagen con su código QR.
$('#importBrush').onclick = () => $('#qrInput').click();
$('#qrInput').onchange = async (e) => {
  const file = e.target.files[0];
  e.target.value = '';
  if (!file || busy) return;
  busy = true;
  toast('Leyendo el código…', 60000);
  try {
    const image = await createImageBitmap(file);
    await new Promise((r) => setTimeout(r, 30));
    let found = false;
    let message = '';
    // Primero reducida (más rápido); si no se lee, con más detalle.
    let last = 0;
    for (const side of [1600, 3200]) {
      const fit = Math.min(1, side / Math.max(image.width, image.height));
      if (fit === last) break;
      last = fit;
      const width = Math.max(1, Math.round(image.width * fit));
      const height = Math.max(1, Math.round(image.height * fit));
      const surface = Object.assign(document.createElement('canvas'), { width, height });
      const context = surface.getContext('2d', { willReadFrequently: true });
      context.drawImage(image, 0, 0, width, height);
      sendInput(new Uint8Array(context.getImageData(0, 0, width, height).data.buffer));
      found = Boolean(rust.cp_brush_import(width, height));
      message = text();
      if (found) break;
    }
    if (!found) return toast(`No se pudo importar: ${message}`, 6000);
    const added = rust.cp_brush_selected();
    selectBrush(added, false);
    tab = 1;
    brushesChanged();
    toast(`"${message}" importado con grosor ${+rust.cp_brush_get(0).toFixed(1)}. El código solo permite reconocer nombre y grosor: ajusta lo demás con la flecha.`, 7000);
  } catch (error) {
    console.error(error);
    toast('No se pudo leer esa imagen');
  } finally {
    busy = false;
  }
};

// ---- Color ----
let hsv = [0, 0, 0.12];
const recent = [];
function showColor(color) {
  rust.cp_color(color);
  $('#swatch i').style.background = hex(color);
  $('#hex').value = hex(color);
  $('#hue').value = hsv[0];
  $('#sv').style.background = `linear-gradient(transparent,#000),linear-gradient(90deg,#fff,hsl(${hsv[0]} 100% 50%))`;
  Object.assign($('#sv i').style, { left: hsv[1] * 100 + '%', top: (1 - hsv[2]) * 100 + '%' });
}
function setColor(color) {
  hsv = [0, 1, 2].map((i) => rust.cp_rgb_to_hsv(color, i));
  showColor(color);
}
function rememberColor() {
  const value = $('#hex').value;
  if (recent.includes(value)) return;
  recent.unshift(value);
  recent.length = Math.min(recent.length, 10);
  $('#recent').replaceChildren(...recent.map((c) => {
    const b = document.createElement('button');
    b.style.background = c;
    b.setAttribute('aria-label', c);
    b.onclick = () => setColor(parseInt(c.slice(1), 16));
    return b;
  }));
}
const fromHsv = () => showColor(rust.cp_hsv_to_rgb(...hsv));
function pickSv(e) {
  const box = $('#sv').getBoundingClientRect();
  const clamp = (v) => Math.min(1, Math.max(0, v));
  hsv[1] = clamp((e.clientX - box.left) / box.width);
  hsv[2] = 1 - clamp((e.clientY - box.top) / box.height);
  fromHsv();
}
$('#sv').onpointerdown = (e) => { e.currentTarget.setPointerCapture(e.pointerId); pickSv(e); };
$('#sv').onpointermove = (e) => { if (e.currentTarget.hasPointerCapture(e.pointerId)) pickSv(e); };
$('#sv').onpointerup = rememberColor;
$('#hue').oninput = (e) => { hsv[0] = +e.target.value; fromHsv(); };
$('#hex').onchange = (e) => {
  if (/^#?[0-9a-f]{6}$/i.test(e.target.value)) { setColor(parseInt(e.target.value.replace('#', ''), 16)); rememberColor(); }
  else toast('Escribe un color como #c81e55');
};

// ---- Capas ----
const BLEND_NAMES = $$('#blend option').map((o) => o.textContent);
function refreshLayers() {
  $('#layerCount').textContent = rust.cp_info(2);
  if ($('#sheet-layers').hidden) return;
  const count = rust.cp_info(2);
  const active = rust.cp_info(3);
  $('#layers').replaceChildren(...Array.from({ length: count }, (_, i) => {
    const li = document.createElement('li');
    const visible = rust.cp_layer_get(i, 0) > 0.5;
    li.className = [i === active ? 'on' : '', visible ? '' : 'off', rust.cp_layer_get(i, 4) > 0.5 ? 'clip' : ''].join(' ');
    const pick = document.createElement('button');
    pick.className = 'pick';
    const thumb = Object.assign(document.createElement('canvas'), { width: 64, height: 64 });
    rust.cp_thumbnail(i, 64);
    thumb.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(bytes().slice().buffer), 64, 64), 0, 0);
    const info = document.createElement('div');
    const marks = rust.cp_layer_get(i, 3) > 0.5 ? ', alfa bloqueado' : '';
    info.innerHTML = `<b>${i + 1}</b><span>${Math.round(rust.cp_layer_get(i, 1) * 100)}% ${BLEND_NAMES[rust.cp_layer_get(i, 2)]}${marks}</span>`;
    pick.append(thumb, info);
    pick.onclick = () => { rust.cp_layer_select(i); refreshLayers(); };
    const eye = iconButton('eye', visible ? `Ocultar capa ${i + 1}` : `Mostrar capa ${i + 1}`, () => {
      rust.cp_layer_set(i, 0, visible ? 0 : 1);
      changed();
    });
    eye.className = 'eye';
    li.append(pick, eye);
    return li;
  }));
  const opacity = Math.round(rust.cp_layer_get(active, 1) * 100);
  $('#layerOpacity').value = opacity;
  $('#layerOpacityOut').value = opacity + '%';
  $('#blend').value = rust.cp_layer_get(active, 2);
  $('#alphaLock').setAttribute('aria-pressed', rust.cp_layer_get(active, 3) > 0.5);
  $('#clipping').setAttribute('aria-pressed', rust.cp_layer_get(active, 4) > 0.5);
}
function changed() {
  markChanged();
  draw();
  refreshHistory();
  refreshLayers();
}
for (const b of $$('[data-op]')) b.onclick = () => { rust.cp_layer_op(+b.dataset.op); changed(); };
$('#layerOpacity').oninput = (e) => {
  rust.cp_layer_set(rust.cp_info(3), 1, e.target.value / 100);
  $('#layerOpacityOut').value = e.target.value + '%';
  markChanged();
  draw();
};
$('#layerOpacity').onchange = refreshLayers;
$('#blend').onchange = (e) => { rust.cp_layer_set(rust.cp_info(3), 2, +e.target.value); changed(); };
for (const [id, field] of [['#alphaLock', 3], ['#clipping', 4]]) {
  $(id).onclick = () => {
    const i = rust.cp_info(3);
    rust.cp_layer_set(i, field, rust.cp_layer_get(i, field) > 0.5 ? 0 : 1);
    changed();
  };
}

// ---- Archivos ----
const FORMATS = [['png', 'image/png'], ['jpg', 'image/jpeg'], ['psd', 'image/vnd.adobe.photoshop'], ['rustpaint', 'application/octet-stream']];
function exportBytes(format, transparent = false) {
  rust.cp_export(format, transparent);
  return bytes().slice();
}
// En el APK las descargas del navegador no funcionan: Android guarda el archivo.
function saveOnAndroid(data, name, type) {
  const android = window.AndroidSaver;
  if (!android.begin(name, type)) return false;
  const PART = 0x60000;
  for (let i = 0; i < data.length; i += PART) {
    const part = data.subarray(i, i + PART);
    let text = '';
    for (let j = 0; j < part.length; j += 0x8000) text += String.fromCharCode(...part.subarray(j, j + 0x8000));
    if (!android.append(btoa(text))) return false;
  }
  return android.finish();
}

for (const b of $$('[data-export]')) {
  b.onclick = async () => {
    toast('Preparando el archivo…', 60000);
    await new Promise((r) => setTimeout(r, 30)); // deja que el aviso se vea
    const [ext, type] = FORMATS[+b.dataset.export];
    const data = exportBytes(+b.dataset.export, b.hasAttribute('data-transparent'));
    const name = `rustpaint-${Date.now()}.${ext}`;
    if (window.AndroidSaver) {
      const folder = type === 'image/png' || type === 'image/jpeg' ? 'Imágenes' : 'Descargas';
      toast(saveOnAndroid(data, name, type) ? `Guardado en ${folder}/RustPaint` : 'No se pudo guardar. Revisa el espacio libre.', 4000);
      return;
    }
    const url = URL.createObjectURL(new Blob([data], { type }));
    const link = Object.assign(document.createElement('a'), { href: url, download: name });
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    toast(`Archivo ${ext.toUpperCase()} descargado`);
  };
}

function load(data) {
  sendInput(data);
  return Boolean(rust.cp_load());
}

// ---- Almacenamiento local ----
// "works" guarda la ficha de cada lienzo; "data", sus capas.
const database = new Promise((resolve, reject) => {
  const open = indexedDB.open('rustpaint', 1);
  open.onupgradeneeded = () => {
    const db = open.result;
    if (!db.objectStoreNames.contains('works')) db.createObjectStore('works', { keyPath: 'id' });
    if (!db.objectStoreNames.contains('data')) db.createObjectStore('data');
    if (!db.objectStoreNames.contains('settings')) db.createObjectStore('settings');
  };
  open.onsuccess = () => resolve(open.result);
  open.onerror = () => reject(open.error);
});
async function transaction(stores, mode, action) {
  const db = await database;
  return new Promise((resolve, reject) => {
    const tx = db.transaction(stores, mode);
    const request = action((name) => tx.objectStore(name));
    tx.oncomplete = () => resolve(request?.result);
    tx.onabort = tx.onerror = () => reject(tx.error);
  });
}
const putWork = (meta, data) => transaction(['works', 'data'], 'readwrite', (store) => {
  store('works').put(meta);
  store('data').put(data, meta.id);
});

let libraryTimer = null;
function saveLibrary() {
  clearTimeout(libraryTimer);
  libraryTimer = null;
  rust.cp_library_save();
  const data = bytes().slice();
  return transaction(['settings'], 'readwrite', (store) => { store('settings').put(data, 'brushes'); })
    .catch(() => toast('No se pudieron guardar los pinceles'));
}
function saveLibrarySoon() {
  clearTimeout(libraryTimer);
  libraryTimer = setTimeout(saveLibrary, 500);
}

// ---- Guardado del lienzo abierto ----
let work = null; // ficha del lienzo abierto
let revision = 0;
let savedRevision = 0;
let saveTimer;
let saving = Promise.resolve(true);
let busy = false; // cambiando de pantalla

function markChanged() {
  revision++;
  scheduleSave(1500);
}
function scheduleSave(ms) {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    // No se interrumpe un trazo para guardar.
    if (rust.cp_touching()) scheduleSave(1000);
    else save();
  }, ms);
}
function thumbnail() {
  rust.cp_doc_thumbnail(256);
  const data = bytes().slice();
  return { width: data[0] | (data[1] << 8), height: data[2] | (data[3] << 8), pixels: data.slice(4) };
}
/** Guarda en cola; devuelve false si no se pudo. */
function save() {
  saving = saving.then(async () => {
    if (!work || revision === savedRevision) return true;
    const target = revision;
    try {
      const data = exportBytes(3);
      const meta = { ...work, updated: Date.now(), width: rust.cp_info(0), height: rust.cp_info(1), thumb: thumbnail() };
      await putWork(meta, data);
      work = meta;
      savedRevision = target;
      return true;
    } catch (error) {
      console.error(error);
      toast('No se pudo guardar. Libera espacio o exporta una copia del proyecto.', 5000);
      return false;
    }
  });
  return saving;
}
window.appAutosave = () => {
  if (libraryTimer) saveLibrary();
  if (prefsTimer) savePrefs();
  save();
};
document.addEventListener('visibilitychange', () => { if (document.hidden) window.appAutosave(); });

// ---- Galería ----
const newId = () => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
const copyName = (name) => `${name} (copia)`.slice(0, 40);
let works = [];

const chosen = new Set(); // lienzos marcados en modo selección
let selecting = false;

async function refreshGallery() {
  try {
    works = (await transaction(['works'], 'readonly', (store) => store('works').getAll())).sort((a, b) => b.updated - a.updated);
  } catch {
    works = [];
    toast('No se puede acceder al almacenamiento de este dispositivo', 5000);
  }
  for (const id of chosen) if (!works.some((w) => w.id === id)) chosen.delete(id);
  $('#galleryTitle').textContent = `Mi galería (${works.length})`;
  $('#empty').hidden = works.length > 0;
  $('#works').replaceChildren(...works.map(card));
  syncSelection();
}

function syncSelection() {
  $('#selecting').textContent = selecting ? 'Listo' : 'Seleccionar';
  $('#renameWork').disabled = $('#copyWork').disabled = chosen.size !== 1;
  $('#deleteWork').disabled = chosen.size === 0;
}

/** Ejecuta una acción de galería sin permitir que se solapen. */
async function guarded(action) {
  if (busy) return;
  busy = true;
  try {
    await action();
  } catch (error) {
    console.error(error);
    toast('No se pudo completar la acción');
  } finally {
    busy = false;
  }
}

function card(meta) {
  const li = document.createElement('li');
  const open = document.createElement('button');
  open.setAttribute('aria-label', `${selecting ? 'Marcar' : 'Abrir'} ${meta.name}`);
  if (selecting) open.setAttribute('aria-pressed', chosen.has(meta.id));
  const frame = document.createElement('div');
  frame.className = 'frame';
  const image = document.createElement('canvas');
  const { width, height, pixels } = meta.thumb;
  Object.assign(image, { width, height });
  image.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(pixels), width, height), 0, 0);
  frame.append(image);
  const title = Object.assign(document.createElement('b'), { textContent: meta.name });
  const info = Object.assign(document.createElement('small'), { textContent: `${meta.width} × ${meta.height}` });
  open.append(frame, title, info);
  open.onclick = () => {
    if (!selecting) return guarded(() => openWork(meta));
    if (!chosen.delete(meta.id)) chosen.add(meta.id);
    open.setAttribute('aria-pressed', chosen.has(meta.id));
    syncSelection();
  };
  li.append(open);
  return li;
}

$('#selecting').onclick = () => {
  selecting = !selecting;
  chosen.clear();
  refreshGallery();
};
const onlyChosen = () => works.find((w) => chosen.has(w.id));
$('#renameWork').onclick = () => guarded(async () => {
  const meta = onlyChosen();
  const name = prompt('Nuevo nombre', meta.name)?.trim().slice(0, 40);
  if (!name) return;
  await transaction(['works'], 'readwrite', (store) => { store('works').put({ ...meta, name }); });
  await refreshGallery();
});
$('#copyWork').onclick = () => guarded(async () => {
  const meta = onlyChosen();
  const data = await transaction(['data'], 'readonly', (store) => store('data').get(meta.id));
  await putWork({ ...meta, id: newId(), name: copyName(meta.name), updated: Date.now() }, data);
  chosen.clear();
  await refreshGallery();
});
$('#deleteWork').onclick = () => guarded(async () => {
  const what = chosen.size === 1 ? `"${onlyChosen().name}"` : `${chosen.size} lienzos`;
  if (!confirm(`¿Eliminar ${what}? No se puede deshacer.`)) return;
  const ids = [...chosen];
  await transaction(['works', 'data'], 'readwrite', (store) => {
    for (const id of ids) {
      store('works').delete(id);
      store('data').delete(id);
    }
  });
  chosen.clear();
  selecting = false;
  await refreshGallery();
});

function showEditor() {
  closeSheets();
  $('#gallery').hidden = true;
  editor.hidden = false;
  fitted = false;
  // Con el editor visible ya se conoce el tamaño del lienzo en pantalla.
  const box = canvas.getBoundingClientRect();
  canvas.width = Math.max(1, Math.round(box.width * ratio));
  canvas.height = Math.max(1, Math.round(box.height * ratio));
  rust.cp_screen(canvas.width, canvas.height);
  rust.cp_touch_slop(12 * ratio);
  rust.cp_fit();
  fitted = true;
  selecting = false;
  chosen.clear();
  setMode(0);
  draw();
  refreshHistory();
  syncBrush();
  refreshLayers();
}

async function openWork(meta) {
  const data = await transaction(['data'], 'readonly', (store) => store('data').get(meta.id));
  if (!data || !load(data)) return toast('No se pudo abrir este lienzo');
  work = meta;
  revision = savedRevision = 0;
  showEditor();
}

/** Crea una ficha para el lienzo que está en el motor y lo abre. */
async function adopt(name) {
  work = { id: newId(), name, updated: Date.now() };
  revision = 1;
  savedRevision = 0;
  showEditor();
  await save();
}

async function goGallery() {
  if (busy || !work) return;
  busy = true;
  try {
    rust.cp_touch_reset();
    pointers.clear();
    clearTimeout(saveTimer);
    // Si no se puede guardar, solo se sale con confirmación.
    if (!(await save()) && !confirm('No se pudo guardar. Si sales, perderás los últimos cambios. ¿Salir?')) return;
    work = null;
    closeSheets();
    editor.hidden = true;
    $('#gallery').hidden = false;
    await refreshGallery();
  } finally {
    busy = false;
  }
}
$('#back').onclick = goGallery;
/** Botón atrás de Android: devuelve false para cerrar la app. */
window.appBack = () => {
  if ($$('.sheet').some((s) => !s.hidden)) closeSheets();
  else if (!work && selecting) $('#selecting').click();
  else if (work) goGallery();
  else return false;
  return true;
};

$('#newWork').onclick = () => {
  closeSheets();
  $('#newName').value = `Lienzo ${works.length + 1}`;
  $('#sheet-new').hidden = false;
};
for (const b of $$('[data-new]')) {
  b.onclick = async () => {
    if (busy) return;
    busy = true;
    try {
      rust.cp_new(...b.dataset.new.split('x').map(Number));
      await adopt($('#newName').value.trim() || 'Sin nombre');
    } finally {
      busy = false;
    }
  };
}
$('#import').onclick = () => $('#importInput').click();
$('#importInput').onchange = async (e) => {
  const file = e.target.files[0];
  e.target.value = '';
  if (!file || busy) return;
  busy = true;
  try {
    if (load(new Uint8Array(await file.arrayBuffer()))) await adopt(file.name.replace(/\.(rustpaint|cherry)$/i, '').slice(0, 40) || 'Importado');
    else toast('Ese archivo no es un proyecto válido de RustPaint');
  } finally {
    busy = false;
  }
};

// ---- Paneles ----
function closeSheets() {
  const open = $$('.sheet').filter((s) => !s.hidden);
  if (open.some((s) => s.id === 'sheet-color')) rememberColor();
  open.forEach((s) => (s.hidden = true));
  $$('#bar [data-sheet]').forEach((b) => b.classList.remove('open'));
}
for (const b of $$('[data-sheet]')) {
  b.onclick = () => {
    const sheet = $('#sheet-' + b.dataset.sheet);
    const show = sheet.hidden;
    closeSheets();
    sheet.hidden = !show;
    b.classList.toggle('open', show && b.closest('#bar') !== null);
    if (show && b.dataset.sheet === 'brushes') showBrushEditor(false);
    refreshLayers();
  };
}
for (const b of $$('[data-close]')) b.onclick = closeSheets;

setColor(0x1a1a1e);
try {
  const read = (key) => transaction(['settings'], 'readonly', (store) => store('settings').get(key));
  const brushes = await read('brushes');
  if (brushes) {
    sendInput(brushes);
    if (!rust.cp_library_load()) toast('No se pudieron recuperar los pinceles guardados');
  }
  Object.assign(prefs, await read('prefs'));
  await transaction(['settings'], 'readwrite', (store) => { store('settings').put(Date.now(), 'check'); });
  console.log('RustPaint almacenamiento correcto');
} catch (error) {
  console.error(error);
}
syncStabilizer();
syncBrush();
await refreshGallery();
// Pide al sistema que no borre la galería para liberar espacio.
navigator.storage?.persist?.().catch(() => {});
console.log('RustPaint listo');
// El APK ya trae todos los archivos: no necesita service worker.
if (!window.AndroidSaver && 'serviceWorker' in navigator) navigator.serviceWorker.register('sw.js').catch(() => {});
