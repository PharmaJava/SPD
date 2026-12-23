/** «Hoy»: los avisos iguales se juntan sin esconder ninguno, y la agenda junta a los de un mismo centro. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { agruparAgenda, agruparAvisos, esGrupo, type AvisoHoy } from '../src/interfaz/pantallas/hoy/grupos.ts';
import type { FilaAgenda } from '../src/servicios/api.ts';

let n = 0;
const aviso = (tipo: string, gravedad = 'atencion') => ({ tipo, gravedad, texto: `${tipo} ${++n}`, clave: `k${n}`, visto: false, protegido: false }) as unknown as AvisoHoy;
const fila = (id: number, centroId: number | null) => ({ pacienteId: id, paciente: 'P' + id, centroId, centro: centroId ? 'Centro ' + centroId : null }) as unknown as FilaAgenda;

test('tres avisos del mismo tipo son una línea que dice cuántos y los lleva todos dentro', () => {
  const l = [aviso('sin_consentimiento', 'bloqueo'), aviso('caja_caduca'), aviso('sin_consentimiento', 'bloqueo'), aviso('sin_consentimiento', 'bloqueo')];
  const r = agruparAvisos(l);
  assert.equal(r.length, 2);
  const g = r[0]; assert.ok(esGrupo(g));
  assert.match(g.titulo, /^3 pacientes sin el consentimiento/);
  assert.deepEqual(g.avisos, [l[0], l[2], l[3]]);
  assert.equal(r[1], l[1]);
});
test('dos no se juntan, y los de distinta gravedad tampoco: un bloqueo no se pierde entre avisos', () => {
  assert.equal(agruparAvisos([aviso('caja_caduca'), aviso('caja_caduca')]).length, 2);
  const r = agruparAvisos([aviso('sin_consentimiento', 'bloqueo'), aviso('sin_consentimiento', 'info'), aviso('sin_consentimiento', 'info'), aviso('sin_consentimiento', 'info')]);
  assert.equal(r.length, 2); assert.ok(!esGrupo(r[0])); assert.ok(esGrupo(r[1]));
  assert.match((r[1] as { explicacion: string }).explicacion, /no lo exige/);
});
test('un tipo que no se conoce nunca se junta (no se sabría qué decir de él)', () => {
  assert.equal(agruparAvisos([aviso('nuevo'), aviso('nuevo'), aviso('nuevo'), aviso('nuevo')]).length, 4);
});
test('no se pierde ni se repite ningún aviso', () => {
  const l = Array.from({ length: 30 }, (_, i) => aviso(['sin_consentimiento', 'cobertura_baja', 'raro', 'ficha_incompleta'][i % 4]!, i % 3 ? 'atencion' : 'bloqueo'));
  const planos = agruparAvisos(l).flatMap(x => (esGrupo(x) ? x.avisos : [x]));
  assert.equal(planos.length, 30); assert.equal(new Set(planos).size, 30);
});
test('la agenda junta a los residentes de un centro en el puesto del más urgente', () => {
  const r = agruparAgenda([fila(1, null), fila(2, 7), fila(3, null), fila(4, 7), fila(5, 7), fila(6, 8)]);
  assert.deepEqual(r.map(x => ('fila' in x ? x.fila.pacienteId : x.filas.map(f => f.pacienteId))), [1, [2, 4, 5], 3, 6]);
});
