// La hoja de trabajo (la que se lleva a la mesa quien llena) tiene que decir la nota del farmacéutico, las
// instrucciones de la toma y lo que va aparte, y todo escapado: es texto que escribe una persona.
import test from 'node:test';
import assert from 'node:assert/strict';
import { hojaTrabajoHtml } from '../src/interfaz/pantallas/preparacion/hoja.ts';
import type { EvaluacionPreparacion } from '../src/servicios/api.ts';

const ev = {
  paciente: { nombreCompleto: 'Ana <López>' }, finPeriodo: '2027-01-10', mapas: [], alveolos: [], lineasReparto: [],
  leyenda: [
    { tratamientoId: 1, letra: 'A', nombre: 'Metformina 850 mg', descripcion: 'Blanco', instrucciones: ['Con la comida\n<b>sin partir</b>'], nota: 'Llamar a la hija & avisar' },
    { tratamientoId: 2, letra: 'B', nombre: 'Macrogol', descripcion: null, instrucciones: [], nota: null },
    { tratamientoId: 3, letra: 'C', nombre: 'Paracetamol 1 g', descripcion: null, instrucciones: [], nota: null },
  ],
  aparte: [
    { tratamientoId: 2, nombre: 'Macrogol', texto: 'Macrogol: 1 cena, a diario — <sobres>', ademanda: false },
    { tratamientoId: 3, nombre: 'Paracetamol 1 g', texto: 'Paracetamol 1 g: si precisa', ademanda: true },
  ],
} as unknown as EvaluacionPreparacion;
const html = hojaTrabajoHtml(ev, { desde: '2027-01-04', dias: 7 });
const lineas = html.split('<li').slice(1);

test('la nota y las instrucciones salen junto a su medicamento', () => {
  const met = lineas.find(l => l.includes('Metformina')) ?? '';
  assert.match(met, /Instrucciones: Con la comida\n&lt;b&gt;sin partir&lt;\/b&gt;/);
  assert.match(met, /<b>Nota del farmacéutico: Llamar a la hija &amp; avisar<\/b>/);
});

test('lo que va aparte dice cómo se toma, y no se repite como si fuera al blíster', () => {
  assert.ok(html.includes('Macrogol: 1 cena, a diario — &lt;sobres&gt;'));
  assert.equal(html.split('Macrogol').length - 1, 1);
  assert.ok(html.includes('Paracetamol 1 g: si precisa'));
});

test('nada de lo que se escribe llega sin escapar', () => {
  assert.ok(html.includes('Ana &lt;López&gt;'));
  assert.ok(!html.includes('<sobres>') && !html.includes('<López>') && !html.includes('<b>sin partir'));
});
