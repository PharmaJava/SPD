/**
 * Regla 5 vigilada: la interfaz (src/interfaz) NO importa código de src/dominio. Las reglas viven una sola vez (en
 * Tauri, en spd_dominio) y la interfaz las pide con `spd.<metodo>` del grupo «dominio». Sólo se admite `import type`
 * (los tipos desaparecen al compilar), y aun así lo normal es tomarlos de servicios/api.ts.
 *
 * Se mira cada `import … from`, `export … from`, `import '…'` e `import(…)` de los .ts y .svelte de src/interfaz, se
 * resuelve la ruta y se rechaza la que cae en src/dominio y no es `import type` / `export type`.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const RAIZ = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const INTERFAZ = join(RAIZ, 'src', 'interfaz');
const DOMINIO = join(RAIZ, 'src', 'dominio');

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

const caeEnDominio = (desde: string, ruta: string): boolean => {
  if (!ruta.startsWith('.')) return false;
  const destino = resolve(dirname(desde), ruta);
  return destino === DOMINIO || destino.startsWith(DOMINIO + sep);
};

test('ningún fichero de src/interfaz importa código de src/dominio (sólo `import type`)', () => {
  const lista = ficheros(INTERFAZ);
  assert.ok(lista.length > 30, 'no se han encontrado los ficheros de la interfaz');
  const malos: string[] = [];
  for (const f of lista) {
    for (const i of importsDe(readFileSync(f, 'utf8'))) {
      if (!i.soloTipos && caeEnDominio(f, i.ruta)) malos.push(`${relative(RAIZ, f)}: ${i.texto.replace(/\s+/g, ' ')}`);
    }
  }
  assert.deepEqual(malos, [], 'La interfaz debe pedir las reglas al programa (spd.<metodo> del grupo dominio), no importarlas de src/dominio');
});

test('el detector reconoce cada forma de importar (y deja pasar `import type`)', () => {
  const f = join(INTERFAZ, 'pantallas', 'X.svelte');
  const malos = (codigo: string) => importsDe(codigo).filter((i) => !i.soloTipos && caeEnDominio(f, i.ruta)).length;
  assert.equal(malos(`import { parsearGS1 } from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`import {\n  a,\n  b,\n} from "../../dominio/etiquetas-hoja.ts";`), 1);
  assert.equal(malos(`import * as d from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`import def, { type T } from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`export { GS } from '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`import '../../dominio/gs1.ts';`), 1);
  assert.equal(malos(`const m = await import('../../dominio/gs1.ts');`), 1);
  assert.equal(malos(`import type { LecturaGS1 } from '../../dominio/gs1.ts';`), 0);
  assert.equal(malos(`export type { LecturaGS1 } from '../../dominio/gs1.ts';`), 0);
  assert.equal(malos(`import { spd } from '../api.ts';`), 0);
  assert.equal(malos(`import { x } from '../lib/dominio.ts';`), 0);   // la interfaz tiene su propio lib/dominio.ts
});
