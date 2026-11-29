// Puente mínimo con el navegador: eventos, pantalla y archivos.
// Pintura, capas, historial, color, vista y exportación viven en Rust (src/).

const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];

let rust;
try {
  const result = await WebAssembly.instantiateStreaming(fetch('cherrypaint.wasm'), {});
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

let fitted = false;
new ResizeObserver(() => {
  ratio = Math.min(devicePixelRatio || 1, 2);
  const box = canvas.getBoundingClientRect();
  canvas.width = Math.max(1, Math.round(box.width * ratio));
  canvas.height = Math.max(1, Math.round(box.height * ratio));
  rust.cp_screen(canvas.width, canvas.height);
  if (!fitted) rust.cp_fit();
  fitted = true;
  draw();
}).observe(canvas);

// ---- Dedos y lápiz ----
const fingers = new Map();
let drawing = null; // { id, type, since }
let gesture = false;
let picking = false;
let dirty = false;

const point = (e) => {
  const box = canvas.getBoundingClientRect();
  return { x: ((e.clientX - box.left) * canvas.width) / box.width, y: ((e.clientY - box.top) * canvas.height) / box.height };
};
// Solo el lápiz informa una presión útil; dedo y ratón pintan a presión completa.
const pressure = (e) => (e.pointerType === 'pen' ? e.pressure : 1);

canvas.addEventListener('pointerdown', (e) => {
  e.preventDefault();
  closeSheets();
  if (drawing?.type === 'pen' && e.pointerType === 'touch') return; // rechazo de palma
  canvas.setPointerCapture(e.pointerId);
  const p = point(e);
  fingers.set(e.pointerId, p);
  if (fingers.size > 1) {
    if (drawing) {
      // Un segundo dedo enseguida significa gesto, no trazo.
      rust.cp_pointer(performance.now() - drawing.since < 300 ? 3 : 2, 0, 0, 0);
      drawing = null;
      draw();
      refreshHistory();
    }
    gesture = true;
    return;
  }
  if (gesture) return;
  if (picking) {
    const color = rust.cp_pick(p.x, p.y);
    if (color >= 0) setColor(color);
    setPicking(false);
    return;
  }
  drawing = { id: e.pointerId, type: e.pointerType, since: performance.now() };
  rust.cp_pointer(0, p.x, p.y, pressure(e));
  draw();
});

canvas.addEventListener('pointermove', (e) => {
  if (!fingers.has(e.pointerId)) return;
  const old = [...fingers.values()].slice(0, 2);
  fingers.set(e.pointerId, point(e));
  if (gesture) {
    if (fingers.size >= 2) {
      const [a, b] = old;
      const [c, d] = [...fingers.values()];
      rust.cp_pinch(a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y);
      draw();
    }
    return;
  }
  if (drawing?.id !== e.pointerId) return;
  const events = e.getCoalescedEvents?.() ?? [];
  for (const sample of events.length ? events : [e]) {
    const p = point(sample);
    rust.cp_pointer(1, p.x, p.y, pressure(sample));
  }
  draw();
});

function release(e) {
  if (!fingers.delete(e.pointerId)) return;
  if (drawing?.id === e.pointerId) {
    rust.cp_pointer(e.type === 'pointercancel' ? 3 : 2, 0, 0, 0);
    drawing = null;
    dirty = true;
    draw();
    refreshHistory();
  }
  if (!fingers.size) gesture = false;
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
    dirty = true;
    draw();
    refreshHistory();
    refreshLayers();
  };
}

// ---- Pinceles ----
const PARAMS = [
  ['Dureza', 2, 0, 1], ['Separación', 3, 0.02, 2], ['Flujo', 4, 0.01, 1], ['Presión: tamaño', 5, 0, 1],
  ['Presión: opacidad', 6, 0, 1], ['Estabilizador', 7, 0, 0.95], ['Grano', 8, 0, 1], ['Dispersión', 9, 0, 4],
  ['Punta plana', 10, 1, 0.05], ['Ángulo de punta', 11, 0, 180],
];
const names = Array.from({ length: rust.cp_brush_count() }, (_, i) => {
  rust.cp_brush_name(i);
  return new TextDecoder().decode(bytes());
});
const saved = new Map(); // ajustes de cada pincel
let current = 0;
let lastPaint = 0;
const eraser = names.indexOf('Borrador');

function selectBrush(i) {
  saved.set(current, Array.from({ length: 12 }, (_, p) => rust.cp_brush_get(p)));
  current = i;
  rust.cp_brush_select(i);
  saved.get(i)?.forEach((v, p) => rust.cp_brush_set(p, v));
  if (!names[i].startsWith('Borrador')) lastPaint = i;
  setPicking(false);
  syncBrush();
}

// El tamaño usa escala exponencial para afinar bien los pinceles pequeños.
const toSize = (v) => Math.round(Math.pow(600, v / 1000));
function syncBrush() {
  const size = rust.cp_brush_get(0);
  const opacity = rust.cp_brush_get(1);
  $('#size').value = (1000 * Math.log(size)) / Math.log(600);
  $('#sizeOut').value = Math.round(size);
  $('#opacity').value = opacity * 100;
  $('#opacityOut').value = Math.round(opacity * 100) + '%';
  $('#brushName').textContent = names[current];
  $('#eraser').setAttribute('aria-pressed', names[current].startsWith('Borrador'));
  $$('#brushList button').forEach((b, i) => b.classList.toggle('on', i === current));
  for (const input of $$('#params input')) input.value = rust.cp_brush_get(+input.dataset.param);
}
$('#brushList').append(...names.map((name, i) => {
  const b = document.createElement('button');
  b.textContent = name;
  b.onclick = () => selectBrush(i);
  return b;
}));
for (const [label, param, min, max] of PARAMS) {
  const row = document.createElement('label');
  row.className = 'slider';
  row.innerHTML = `<span>${label}</span><input type="range" step="0.01">`;
  const input = row.querySelector('input');
  input.dataset.param = param;
  // "Punta plana" va al revés: a la derecha, punta más estrecha.
  if (min > max) {
    input.style.direction = 'rtl';
    Object.assign(input, { min: max, max: min });
  } else Object.assign(input, { min, max });
  input.oninput = () => rust.cp_brush_set(param, +input.value);
  $('#params').append(row);
}
$('#size').oninput = (e) => { rust.cp_brush_set(0, toSize(+e.target.value)); $('#sizeOut').value = toSize(+e.target.value); };
$('#opacity').oninput = (e) => { rust.cp_brush_set(1, e.target.value / 100); $('#opacityOut').value = e.target.value + '%'; };
$('#resetBrush').onclick = () => { rust.cp_brush_select(current); syncBrush(); };
$('#eraser').onclick = () => selectBrush(names[current].startsWith('Borrador') ? lastPaint : eraser);
$('#mirror').onclick = (e) => {
  const on = e.currentTarget.getAttribute('aria-pressed') !== 'true';
  e.currentTarget.setAttribute('aria-pressed', on);
  rust.cp_mirror(on);
};
function setPicking(on) {
  picking = on;
  $('#picker').setAttribute('aria-pressed', on);
}
$('#picker').onclick = () => { setPicking(!picking); if (picking) toast('Toca el lienzo para tomar un color'); };
$('#fit').onclick = () => { rust.cp_fit(); draw(); };

// ---- Color ----
let hsv = [0, 0, 0.12];
const recent = [];
function showColor(color) {
  rust.cp_color(color);
  $('#swatch').style.background = hex(color);
  $('#hex').value = hex(color);
  $('#hue').value = hsv[0];
  $('#sv').style.background = `linear-gradient(transparent,#000),linear-gradient(90deg,#fff,hsl(${hsv[0]} 100% 50%))`;
  Object.assign($('#sv i').style, { left: hsv[1] * 100 + '%', top: (1 - hsv[2]) * 100 + '%' });
}
function setColor(color) {
  hsv = [0, 1, 2].map((i) => rust.cp_rgb_to_hsv(color, i));
  showColor(color);
}
function remember() {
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
$('#sv').onpointerup = remember;
$('#hue').oninput = (e) => { hsv[0] = +e.target.value; fromHsv(); };
$('#hex').onchange = (e) => {
  if (/^#?[0-9a-f]{6}$/i.test(e.target.value)) { setColor(parseInt(e.target.value.replace('#', ''), 16)); remember(); }
  else toast('Escribe un color como #c81e55');
};

// ---- Capas ----
function refreshLayers() {
  if ($('#sheet-layers').hidden) return;
  const count = rust.cp_info(2);
  const active = rust.cp_info(3);
  $('#layers').replaceChildren(...Array.from({ length: count }, (_, i) => {
    const li = document.createElement('li');
    const eye = document.createElement('button');
    const visible = rust.cp_layer_get(i, 0) > 0.5;
    eye.textContent = visible ? 'Visible' : 'Oculta';
    eye.onclick = () => { rust.cp_layer_set(i, 0, visible ? 0 : 1); changed(); };
    const pick = document.createElement('button');
    pick.className = 'pick' + (i === active ? ' on' : '');
    const thumb = document.createElement('canvas');
    thumb.width = thumb.height = 64;
    rust.cp_thumbnail(i, 64);
    thumb.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(bytes().slice().buffer), 64, 64), 0, 0);
    pick.append(thumb, `Capa ${i + 1}`);
    pick.onclick = () => { rust.cp_layer_select(i); refreshLayers(); };
    li.append(pick, eye);
    return li;
  }));
  $('#layerOpacity').value = rust.cp_layer_get(active, 1) * 100;
  $('#blend').value = rust.cp_layer_get(active, 2);
}
function changed() {
  dirty = true;
  draw();
  refreshHistory();
  refreshLayers();
}
for (const b of $$('[data-op]')) b.onclick = () => { rust.cp_layer_op(+b.dataset.op); changed(); };
$('#layerOpacity').oninput = (e) => { rust.cp_layer_set(rust.cp_info(3), 1, e.target.value / 100); dirty = true; draw(); };
$('#blend').onchange = (e) => { rust.cp_layer_set(rust.cp_info(3), 2, +e.target.value); changed(); };

// ---- Archivos ----
const FORMATS = [['png', 'image/png'], ['jpg', 'image/jpeg'], ['psd', 'image/vnd.adobe.photoshop'], ['cherry', 'application/octet-stream']];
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
    const name = `cherrypaint-${Date.now()}.${ext}`;
    if (window.AndroidSaver) {
      const folder = type === 'image/png' || type === 'image/jpeg' ? 'Imágenes' : 'Descargas';
      toast(saveOnAndroid(data, name, type) ? `Guardado en ${folder}/CherryPaint` : 'No se pudo guardar. Revisa el espacio libre.', 4000);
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
  const at = rust.cp_input(data.length) >>> 0;
  new Uint8Array(rust.memory.buffer, at, data.length).set(data);
  return Boolean(rust.cp_load());
}
$('#open').onclick = () => $('#openInput').click();
$('#openInput').onchange = async (e) => {
  const file = e.target.files[0];
  e.target.value = '';
  if (!file || (dirty && !confirm('Se reemplazará el dibujo actual. ¿Continuar?'))) return;
  if (load(new Uint8Array(await file.arrayBuffer()))) { closeSheets(); changed(); }
  else toast('Ese archivo no es un proyecto válido de CherryPaint');
};
for (const b of $$('[data-new]')) {
  b.onclick = () => {
    if (!confirm('El dibujo actual se reemplazará. Guarda el proyecto antes si quieres conservarlo. ¿Continuar?')) return;
    rust.cp_new(...b.dataset.new.split('x').map(Number));
    closeSheets();
    changed();
  };
}

// ---- Autoguardado: el móvil puede cerrar la app en segundo plano ----
function store(mode, action) {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('cherrypaint', 1);
    open.onupgradeneeded = () => open.result.createObjectStore('drawing');
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const tx = open.result.transaction('drawing', mode);
      const request = action(tx.objectStore('drawing'));
      tx.oncomplete = () => { open.result.close(); resolve(request.result); };
      tx.onerror = () => reject(tx.error);
    };
  });
}
let ready = false;
async function autosave() {
  if (!ready || !dirty || drawing) return;
  dirty = false;
  try {
    await store('readwrite', (s) => s.put(exportBytes(3), 'last'));
  } catch {
    dirty = true;
    toast('No se pudo autoguardar. Guarda el proyecto desde Archivo.');
  }
}
setInterval(autosave, 20000);
window.cherryAutosave = autosave;
document.addEventListener('visibilitychange', () => { if (document.hidden) autosave(); });

// ---- Paneles ----
function closeSheets() {
  const open = $$('.sheet').filter((s) => !s.hidden);
  if (open.some((s) => s.id === 'sheet-color')) remember();
  open.forEach((s) => (s.hidden = true));
}
for (const b of $$('[data-sheet]')) {
  b.onclick = () => {
    const sheet = $('#sheet-' + b.dataset.sheet);
    const show = sheet.hidden;
    closeSheets();
    sheet.hidden = !show;
    refreshLayers();
  };
}
for (const b of $$('[data-close]')) b.onclick = closeSheets;

setColor(0x1a1a1e);
syncBrush();
refreshHistory();
try {
  const last = await store('readonly', (s) => s.get('last'));
  if (last && load(last)) { draw(); toast('Recuperamos tu último dibujo'); }
} catch { /* sin almacenamiento disponible */ }
ready = true;
console.log('CherryPaint listo');
// El APK ya trae todos los archivos: no necesita service worker.
if (!window.AndroidSaver && 'serviceWorker' in navigator) navigator.serviceWorker.register('sw.js').catch(() => {});
