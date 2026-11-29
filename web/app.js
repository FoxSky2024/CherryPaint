// Puente mínimo con el navegador: eventos, pantalla y archivos.
// Pintura, gestos, pinceles, capas, historial, color y exportación viven en Rust (src/).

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
  react(send(0, e));
});

canvas.addEventListener('pointermove', (e) => {
  if (!pointers.has(e.pointerId)) return;
  const events = e.getCoalescedEvents?.() ?? [];
  for (const sample of events.length ? events : [e]) send(1, e, sample);
  draw();
});

function release(e) {
  if (!pointers.delete(e.pointerId)) return;
  react(send(e.type === 'pointercancel' ? 3 : 2, e));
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
  ['Tamaño', 0, 1, 600], ['Opacidad', 1, 0.01, 1], ['Estabilizador', 7, 0, 0.95], ['Dureza', 2, 0, 1],
  ['Separación', 3, 0.02, 2], ['Flujo', 4, 0.01, 1], ['Presión: tamaño', 5, 0, 1], ['Presión: opacidad', 6, 0, 1],
  ['Grano', 8, 0, 1], ['Dispersión', 9, 0, 4], ['Ancho de punta', 10, 0.05, 1], ['Ángulo de punta', 11, 0, 180],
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

const thumbs = [];
function buildBrushList() {
  thumbs.length = 0;
  $('#brushList').replaceChildren(...Array.from({ length: rust.cp_brush_count() }, (_, i) => {
    const b = document.createElement('button');
    const sample = Object.assign(document.createElement('canvas'), { width: 160, height: 44 });
    thumbs.push(sample);
    b.append(sample, brushName(i));
    b.onclick = () => selectBrush(i);
    return b;
  }));
  thumbs.forEach(paintPreview);
}

let previewTimer;
function refreshPreview() {
  clearTimeout(previewTimer);
  previewTimer = setTimeout(() => {
    const i = rust.cp_brush_selected();
    paintPreview($('#preview'), i);
    if (thumbs[i]) paintPreview(thumbs[i], i);
  }, 60);
}

function selectBrush(i) {
  rust.cp_brush_select(i);
  if (!rust.cp_brush_erases(i)) lastPaint = i;
  setPicking(false);
  syncBrush();
}

// El tamaño usa escala exponencial para afinar bien los pinceles pequeños.
const toSize = (v) => Math.round(Math.pow(600, v / 1000));
function syncBrush() {
  const current = rust.cp_brush_selected();
  const size = rust.cp_brush_get(0);
  const opacity = rust.cp_brush_get(1);
  const stabilizer = Math.round(rust.cp_brush_get(7) * 100);
  $('#size').value = (1000 * Math.log(size)) / Math.log(600);
  $('#sizeOut').value = Math.round(size);
  $('#opacity').value = opacity * 100;
  $('#opacityOut').value = Math.round(opacity * 100) + '%';
  $('#stabilizer').value = stabilizer;
  $('#stabilizerOut').value = stabilizer + '%';
  $('#brushName').textContent = brushName(current);
  $('#eraser').setAttribute('aria-pressed', Boolean(rust.cp_brush_erases(current)));
  $$('#brushList button').forEach((b, i) => b.classList.toggle('on', i === current));
  for (const input of $$('#params input')) input.value = rust.cp_brush_get(+input.dataset.param);
  $('#pixelEdge').checked = rust.cp_brush_get(PIXEL_PARAM) > 0.5;
  const custom = Boolean(rust.cp_brush_custom(current));
  $('#renameBrush').hidden = $('#deleteBrush').hidden = !custom;
  $('#resetBrush').hidden = custom;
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
  row.innerHTML = `<span>${label}</span><input type="range">`;
  const input = row.querySelector('input');
  input.dataset.param = param;
  Object.assign(input, { min, max, step: param === 0 ? 1 : 0.01 });
  input.oninput = () => setParam(param, +input.value);
  $('#params').append(row);
}
$('#size').oninput = (e) => setParam(0, toSize(+e.target.value));
$('#opacity').oninput = (e) => setParam(1, e.target.value / 100);
$('#stabilizer').oninput = (e) => setParam(7, e.target.value / 100);
$('#pixelEdge').onchange = (e) => setParam(PIXEL_PARAM, e.target.checked ? 1 : 0);

function sendInput(data) {
  const at = rust.cp_input(data.length) >>> 0;
  new Uint8Array(rust.memory.buffer, at, data.length).set(data);
}
function brushesChanged() {
  buildBrushList();
  syncBrush();
  saveLibrarySoon();
}
$('#copyBrush').onclick = () => {
  const name = prompt('Nombre del pincel nuevo', `${brushName(rust.cp_brush_selected())} (copia)`);
  if (name === null) return;
  sendInput(new TextEncoder().encode(name));
  if (rust.cp_brush_duplicate()) brushesChanged();
  else toast('Escribe un nombre. El máximo es de 200 pinceles.');
};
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
  brushesChanged();
};
$('#resetBrush').onclick = () => { rust.cp_brush_reset(); brushesChanged(); };
$('#eraser').onclick = () => {
  if (rust.cp_brush_erases(rust.cp_brush_selected())) return selectBrush(lastPaint);
  const count = rust.cp_brush_count();
  for (let i = 0; i < count; i++) if (rust.cp_brush_erases(i)) return selectBrush(i);
};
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
  markChanged();
  draw();
  refreshHistory();
  refreshLayers();
}
for (const b of $$('[data-op]')) b.onclick = () => { rust.cp_layer_op(+b.dataset.op); changed(); };
$('#layerOpacity').oninput = (e) => { rust.cp_layer_set(rust.cp_info(3), 1, e.target.value / 100); markChanged(); draw(); };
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
  sendInput(data);
  return Boolean(rust.cp_load());
}

// ---- Almacenamiento local ----
// "works" guarda la ficha de cada lienzo; "data", sus capas.
const database = new Promise((resolve, reject) => {
  const open = indexedDB.open('cherrypaint', 2);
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
window.cherryAutosave = () => {
  if (libraryTimer) saveLibrary();
  save();
};
document.addEventListener('visibilitychange', () => { if (document.hidden) window.cherryAutosave(); });

// ---- Galería ----
const newId = () => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
const copyName = (name) => `${name} (copia)`.slice(0, 40);
let works = [];

async function refreshGallery() {
  try {
    works = (await transaction(['works'], 'readonly', (store) => store('works').getAll())).sort((a, b) => b.updated - a.updated);
  } catch {
    works = [];
    toast('No se puede acceder al almacenamiento de este dispositivo', 5000);
  }
  $('#empty').hidden = works.length > 0;
  $('#works').replaceChildren(...works.map(card));
}

function button(label, action) {
  const b = document.createElement('button');
  b.textContent = label;
  b.onclick = async () => {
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
  };
  return b;
}

function card(meta) {
  const li = document.createElement('li');
  const open = button('', () => openWork(meta));
  open.className = 'open';
  open.setAttribute('aria-label', `Abrir ${meta.name}`);
  const image = document.createElement('canvas');
  const { width, height, pixels } = meta.thumb;
  Object.assign(image, { width, height });
  image.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(pixels), width, height), 0, 0);
  open.append(image);
  const title = Object.assign(document.createElement('b'), { textContent: meta.name });
  const info = Object.assign(document.createElement('small'), {
    textContent: `${meta.width} × ${meta.height}, ${new Date(meta.updated).toLocaleDateString('es')}`,
  });
  const tools = document.createElement('div');
  tools.className = 'tools';
  tools.append(
    button('Renombrar', async () => {
      const name = prompt('Nuevo nombre', meta.name)?.trim().slice(0, 40);
      if (!name) return;
      await transaction(['works'], 'readwrite', (store) => { store('works').put({ ...meta, name }); });
      await refreshGallery();
    }),
    button('Duplicar', async () => {
      const data = await transaction(['data'], 'readonly', (store) => store('data').get(meta.id));
      await putWork({ ...meta, id: newId(), name: copyName(meta.name), updated: Date.now() }, data);
      await refreshGallery();
    }),
    button('Eliminar', async () => {
      if (!confirm(`¿Eliminar "${meta.name}"? No se puede deshacer.`)) return;
      await transaction(['works', 'data'], 'readwrite', (store) => {
        store('works').delete(meta.id);
        store('data').delete(meta.id);
      });
      await refreshGallery();
    }),
  );
  li.append(open, title, info, tools);
  return li;
}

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
  draw();
  refreshHistory();
  syncBrush();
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
window.cherryBack = () => {
  if ($$('.sheet').some((s) => !s.hidden)) closeSheets();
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
    if (load(new Uint8Array(await file.arrayBuffer()))) await adopt(file.name.replace(/\.cherry$/i, '').slice(0, 40) || 'Importado');
    else toast('Ese archivo no es un proyecto válido de CherryPaint');
  } finally {
    busy = false;
  }
};

/** La versión anterior guardaba un único dibujo: pasa a la galería. */
async function migrate() {
  const db = await database;
  if (!db.objectStoreNames.contains('drawing')) return;
  const last = await transaction(['drawing'], 'readonly', (store) => store('drawing').get('last'));
  if (!last || !load(last)) return;
  const meta = { id: newId(), name: 'Dibujo recuperado', updated: Date.now(), width: rust.cp_info(0), height: rust.cp_info(1), thumb: thumbnail() };
  await putWork(meta, last);
  await transaction(['drawing'], 'readwrite', (store) => { store('drawing').delete('last'); });
}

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
try {
  const brushes = await transaction(['settings'], 'readonly', (store) => store('settings').get('brushes'));
  if (brushes) {
    sendInput(brushes);
    if (!rust.cp_library_load()) toast('No se pudieron recuperar los pinceles guardados');
  }
  await migrate();
  await transaction(['settings'], 'readwrite', (store) => { store('settings').put(Date.now(), 'check'); });
  console.log('CherryPaint almacenamiento correcto');
} catch (error) {
  console.error(error);
}
buildBrushList();
syncBrush();
await refreshGallery();
// Pide al sistema que no borre la galería para liberar espacio.
navigator.storage?.persist?.().catch(() => {});
console.log('CherryPaint listo');
// El APK ya trae todos los archivos: no necesita service worker.
if (!window.AndroidSaver && 'serviceWorker' in navigator) navigator.serviceWorker.register('sw.js').catch(() => {});
