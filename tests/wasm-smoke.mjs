// Comprueba el WebAssembly real: que carga sin importaciones, pinta y exporta.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

const { instance } = await WebAssembly.instantiate(await readFile(process.argv[2]), {});
const rust = instance.exports;
const out = () => new Uint8Array(rust.memory.buffer, rust.cp_out_ptr() >>> 0, rust.cp_out_len() >>> 0).slice();

for (const side of [1080, 4096]) {
  rust.cp_new(side, side);
  rust.cp_screen(780, 1500);
  rust.cp_fit();
  rust.cp_touch(0, 1, 0, 100, 700, 1, 0);
  rust.cp_touch(1, 1, 0, 600, 800, 1, 100);
  assert.equal(rust.cp_touch(2, 1, 0, 600, 800, 1, 200), 1);
  rust.cp_brush_preview(0, 160, 48);
  assert.equal(out().length, 160 * 48 * 4);
  assert.ok(rust.cp_render());
  assert.ok(rust.cp_can(0));
  const signatures = [[0x89, 0x50], [0xff, 0xd8], [0x38, 0x42], [0x43, 0x48]];
  signatures.forEach((signature, format) => {
    rust.cp_export(format, false);
    assert.deepEqual([...out().slice(0, 2)], signature);
  });
  const project = out();
  const at = rust.cp_input(project.length) >>> 0;
  new Uint8Array(rust.memory.buffer, at, project.length).set(project);
  assert.ok(rust.cp_load());
  console.log(`${side}px: correcto`);
}
