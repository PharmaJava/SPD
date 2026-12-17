/**
 * Nombre que la interfaz sugiere al guardar un PDF. Que el PDF respete el tamaño pedido (y caiga a A4) lo decide el
 * programa: src-tauri/src/metodos/externa/escritorio/pruebas_impresion.rs.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { nombrePdfSugerido } from '../src/interfaz/pantallas/preparacion/util.ts';

const f = new Date(2026, 10, 4);

test('nombre sugerido del PDF: apellidos y fecha, sin nombre de pila ni DNI', () => {
  assert.equal(nombrePdfSugerido('etiqueta', 'Ana García López', f), 'etiqueta-garcia-lopez-2026-11-04.pdf');
  assert.equal(nombrePdfSugerido('hoja-paciente', 'Pérez Ruiz, José', f), 'hoja-paciente-perez-ruiz-2026-11-04.pdf');
  assert.equal(nombrePdfSugerido('etiqueta', 'Cher', f), 'etiqueta-cher-2026-11-04.pdf');
  assert.equal(nombrePdfSugerido('hoja-de-trabajo', undefined, f), 'hoja-de-trabajo-2026-11-04.pdf');
});
