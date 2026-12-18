/**
 * Endurecimiento, lado de la interfaz: ningún dato de paciente se queda en localStorage/sessionStorage; lo que la
 * interfaz recuerda mientras se trabaja vive en memoria (`lib/efimero.ts`) y se vacía al bloquear o cerrar la sesión.
 *
 * El resto de tests/endurecimiento.test.ts (rotación de la clave, copias anteriores, marcha atrás, fichero de estado,
 * copias plantadas, impresión bloqueada, auditoría del listado) está en Rust: ver docs/MIGRACION-TAURI.md.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { guardarEfimero, leerEfimero, limpiarEfimero } from '../src/interfaz/lib/efimero.ts';

// ───── 1: nada de pacientes en localStorage ─────
test('la interfaz no guarda datos de pacientes en localStorage: sólo el aspecto, y todo lo demás se limpia al bloquear', () => {
  const leer = (d: string): string[] => readdirSync(d, { withFileTypes: true }).flatMap(x => x.isDirectory() ? leer(join(d, x.name)) : /\.(ts|svelte)$/.test(x.name) ? [join(d, x.name)] : []);
  for (const f of leer('src/interfaz')) {
    const t = readFileSync(f, 'utf8');
    if (/localStorage/.test(t) && !/efimero\.ts$|componentes[\\/]util\.ts$|preparacion[\\/]util\.ts$|App\.svelte$|lib[\\/]mesa-luz\.ts$/.test(f)) assert.fail('localStorage en ' + f);
  }
  // La mesa de luz sólo guarda la calibración de la pantalla (px/mm, desplazamiento, giro, espejo): nada del paciente.
  const mesa = readFileSync('src/interfaz/lib/mesa-luz.ts', 'utf8');
  assert.match(mesa, /return `spd\.mesaLuz\.\$\{/);
  assert.equal((mesa.match(/localStorage\.setItem\(/g) ?? []).length, 1);
  assert.match(mesa, /localStorage\.setItem\(clave, JSON\.stringify\(c\)\)/);
  const util = readFileSync('src/interfaz/componentes/util.ts', 'utf8');
  assert.match(util, /CLAVE_ASPECTO = 'spd\.aspecto'/);
  assert.doesNotMatch(readFileSync('src/interfaz/pantallas/preparacion/util.ts', 'utf8').replace(/\/\/.*$/gm, ''), /localStorage/);
  const app = readFileSync('src/interfaz/App.svelte', 'utf8');
  assert.match(app, /async function bloquear\(\) \{ limpiarEfimero\(\)/);
  assert.match(app, /if \(estado && !enSesion\) limpiarEfimero\(\)/);
  assert.match(app, /addEventListener\('spd:estado'/);
});

test('efimero: guarda en memoria, se vacía y borra restos heredados de localStorage/sessionStorage', () => {
  const mk = () => { const m = new Map<string, string>(); return Object.assign(m, { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v), removeItem: (k: string) => void m.delete(k) }); };
  const ls = mk(), ss = mk();
  const proxy = (m: Map<string, string>) => new Proxy(m, { ownKeys: () => [...m.keys()], getOwnPropertyDescriptor: (_t, k) => (m.has(String(k)) ? { enumerable: true, configurable: true, value: 1 } : undefined), get: (t, k) => (k in t ? (t as never)[k] : m.get(String(k))) });
  (globalThis as unknown as { window: unknown }).window = { localStorage: proxy(ls), sessionStorage: proxy(ss) };
  try {
    ls.set('spd.cajas.hoy', '[{"paciente":"Ana"}]'); ls.set('spd.aspecto', '{}'); ss.set('spd.abrirPreparacion', '3'); ss.set('otra', 'x');
    guardarEfimero('k', { a: 1 }); assert.deepEqual(leerEfimero('k', null), { a: 1 });
    limpiarEfimero();
    assert.equal(leerEfimero('k', 'defecto'), 'defecto');
    assert.equal(ls.has('spd.cajas.hoy'), false); assert.equal(ls.has('spd.aspecto'), true);
    assert.equal(ss.has('spd.abrirPreparacion'), false); assert.equal(ss.has('otra'), true);
  } finally { delete (globalThis as unknown as { window?: unknown }).window; }
});
