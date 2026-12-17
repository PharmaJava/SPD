/**
 * Regla 5 vigilada: la interfaz (src/interfaz) NO lleva reglas del dominio. Las reglas viven una sola vez, en Rust
 * (src-tauri/dominio, crate spd-dominio), y la interfaz las pide con `spd.<metodo>` del grupo «dominio».
 *
 * Desde que src/dominio desapareció (limpieza de Electron), la regla se vigila al revés y más estricta: un fichero de
 * src/interfaz sólo puede importar
 *  - paquetes (`svelte`, `@tauri-apps/api`…), y otros ficheros de src/interfaz;
 *  - el contrato (src/servicios/api.ts o src/servicios/tipos-dominio.ts), y sólo con `import type` / `export type`
 *    (los tipos desaparecen al compilar: no hay código de fuera en la interfaz).
 *
 * Se mira cada `import … from`, `export … from`, `import '…'` e `import(…)` de los .ts, .svelte, .js y .mjs de
 * src/interfaz y se resuelve la ruta.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const RAIZ = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const INTERFAZ = join(RAIZ, 'src', 'interfaz');
const CONTRATO = [join(RAIZ, 'src', 'servicios', 'api.ts'), join(RAIZ, 'src', 'servicios', 'tipos-dominio.ts')];

function ficheros(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    if (e.isDirectory()) return ficheros(p);
    return /\.(ts|svelte|js|mjs)$/.test(e.name) ? [p] : [];
  });
}

/** Lo que importa un fichero: ruta pedida y si es sólo de tipos. */
function importsDe(codigo: string): { ruta: string; soloTipos: boolean; texto: string }[] {
  const out: { ruta: string; soloTipos: boolean; texto: string }[] = [];
  // import … from '…' / export … from '…' (también en varias líneas)
  const conFrom = /\b(import|export)\s+([^'";]*?)\s+from\s*['"]([^'"]+)['"]/gs;
  for (const m of codigo.matchAll(conFrom)) {
    const clausula = m[2]!.trim();
    out.push({ ruta: m[3]!, soloTipos: /^type\b/.test(clausula), texto: m[0] });
  }
  // import '…' (sólo efectos) e import('…') dinámico
  for (const m of codigo.matchAll(/\bimport\s*\(?\s*['"]([^'"]+)['"]/g)) out.push({ ruta: m[1]!, soloTipos: false, texto: m[0] });
  return out;
}

/** Motivo por el que un import no vale (null si vale). */
function problema(desde: string, i: { ruta: string; soloTipos: boolean }): string | null {
  if (!i.ruta.startsWith('.') && !i.ruta.startsWith('/')) return null;   // paquete
  const destino = resolve(dirname(desde), i.ruta);
  if (destino === INTERFAZ || destino.startsWith(INTERFAZ + sep)) return null;
  if (CONTRATO.includes(destino)) return i.soloTipos ? null : 'del contrato sólo se importan tipos';
  return 'fuera de src/interfaz';
}

test('src/dominio ya no existe: las reglas sólo están en Rust', () => {
  assert.equal(existsSync(join(RAIZ, 'src', 'dominio')), false);
  assert.ok(existsSync(join(RAIZ, 'src-tauri', 'dominio', 'src', 'lib.rs')), 'falta el crate spd-dominio');
});

test('ningún fichero de src/interfaz importa código de fuera (sólo paquetes, la interfaz y `import type` del contrato)', () => {
  const lista = ficheros(INTERFAZ);
  assert.ok(lista.length > 30, 'no se han encontrado los ficheros de la interfaz');
  const malos: string[] = [];
  let delContrato = 0;
  for (const f of lista) {
    for (const i of importsDe(readFileSync(f, 'utf8'))) {
      const p = problema(f, i);
      if (p) malos.push(`${relative(RAIZ, f)}: ${i.texto.replace(/\s+/g, ' ')} (${p})`);
      else if (i.ruta.includes('servicios/')) delContrato++;
    }
  }
  assert.deepEqual(malos, [], 'La interfaz debe pedir las reglas al programa (spd.<metodo> del grupo dominio), no importarlas');
  assert.ok(delContrato > 10, 'el detector no ha visto los `import type` del contrato: ¿ha cambiado la forma de importar?');
});

test('el detector reconoce cada forma de importar (y deja pasar `import type` del contrato)', () => {
  const f = join(INTERFAZ, 'pantallas', 'X.svelte');
  const malos = (codigo: string) => importsDe(codigo).filter((i) => problema(f, i) !== null).length;
  assert.equal(malos(`import { parsearGS1 } from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`import {\n  a,\n  b,\n} from "../../dominio/etiquetas-hoja.ts";`), 1);
  assert.equal(malos(`import * as d from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`import def, { type T } from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`export { GS } from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`import '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`const m = await import('../../dominio/gs1.ts');`), 1);
  assert.equal(malos(`import type { LecturaGS1 } from '../../dominio/gs1.ts';`), 1, 'ni siquiera tipos de fuera del contrato');
  assert.equal(malos(`import { GRUPO_DE_METODO } from '../../servicios/metodos.ts';`), 1);
  assert.equal(malos(`import { algo } from '../../servicios/api.ts';`), 1, 'del contrato, sólo tipos');
  assert.equal(malos(`import type { LecturaGS1 } from '../../servicios/api.ts';`), 0);
  assert.equal(malos(`export type { LecturaGS1 } from '../../servicios/tipos-dominio.ts';`), 0);
  assert.equal(malos(`import { spd } from '../api.ts';`), 0);
  assert.equal(malos(`import { x } from '../lib/dominio.ts';`), 0);   // la interfaz tiene su propio lib/dominio.ts
  assert.equal(malos(`import { writable } from 'svelte/store';`), 0);
});
