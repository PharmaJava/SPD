/**
 * El lector de códigos fuera de un campo: una ráfaga de teclas con Intro es una lectura, nunca «Ya está puesto».
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Rafaga, PAUSA_LECTOR_MS } from '../src/interfaz/lib/lector.ts';

const teclear = (r: Rafaga, texto: string, desde: number, cada: number) => { let t = desde; for (const c of texto) { r.tecla(c, t); t += cada; } return t - cada; };

test('la ráfaga del lector acaba en una lectura completa', () => {
  const r = new Rafaga();
  const fin = teclear(r, '010847000123456', 1000, 8);
  assert.equal(r.intro(fin + 8), '010847000123456');
});
test('un lector lento también', () => {
  const r = new Rafaga();
  const fin = teclear(r, '654321', 0, 60);
  assert.equal(r.intro(fin + 60), '654321');
});
test('el Intro de una persona no es una lectura: solo, tras un atajo o tras una pausa', () => {
  assert.equal(new Rafaga().intro(5), null);
  const r = new Rafaga(); r.tecla('3', 0);
  assert.equal(r.intro(80), null);
  const q = new Rafaga(); const fin = teclear(q, '010847', 0, 8);
  assert.equal(q.intro(fin + PAUSA_LECTOR_MS + 1), null);
});
test('dos teclas separadas no se juntan, y tras un Intro se empieza de cero', () => {
  const r = new Rafaga();
  assert.equal(r.tecla('1', 0), 1);
  assert.equal(r.tecla('2', PAUSA_LECTOR_MS + 1), 1);
  assert.equal(r.tecla('3', PAUSA_LECTOR_MS + 10), 2);
  r.intro(PAUSA_LECTOR_MS + 11);
  assert.equal(r.tecla('4', PAUSA_LECTOR_MS + 12), 1);
});
test('una tecla que no escribe (Mayús, el separador con Ctrl) no corta la ráfaga', () => {
  const r = new Rafaga();
  r.tecla('A', 0); r.tecla('B', 10); r.sigue(110); 
  assert.equal(r.tecla('C', 200), 3);
  assert.equal(r.intro(210), 'ABC');
});
