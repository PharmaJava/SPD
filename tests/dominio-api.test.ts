/**
 * Grupo «dominio» para Electron y el servidor de desarrollo (src/servicios/dominio-api.ts): sólo envuelve las reglas
 * de src/dominio. Lo que devuelve es lo de la regla, y un error de la regla llega como fallo DOMINIO con su texto
 * (lo mismo que hace el grupo en Rust, comprobado en src-tauri/src/metodos/dominio.rs).
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { crearDominio } from '../src/servicios/dominio-api.ts';
import { GRUPO_DE_METODO } from '../src/servicios/metodos.ts';
import { parsearGS1, normalizarCN, GS } from '../src/dominio/gs1.ts';
import { tomasDelPeriodo, avisosPauta, MAX_UNIDADES_POR_TOMA } from '../src/dominio/calendario-pauta.ts';
import {
  normalizarConfigImpresion, tamanoDeEtiqueta, componerImpresion, hojaDePrueba, validarRejilla, validarPosicionLibre, validarRollo,
  validarAjustable, libresDesde, PLANTILLAS_HOJA, NOMBRE_MODO, MODOS_IMPRESION,
} from '../src/dominio/etiquetas-hoja.ts';
import { bloqueosParaMostrar } from '../src/dominio/preparacion.ts';
import { construirMapas, ordenLlenado } from '../src/dominio/disposicion-blister.ts';
import { sugerirCentros, buscarCentroIgual, ETIQUETA_TIPO_CENTRO, TIPOS_CENTRO } from '../src/dominio/origen-paciente.ts';
import { analizarDescripcion, resumenDescripcion } from '../src/dominio/descripcion-fisica.ts';
import type { Pauta } from '../src/dominio/tipos.ts';

const d = crearDominio();
const datosDe = <T>(r: { ok: true; datos: T } | { ok: false; error: string }): T => { assert.equal(r.ok, true, JSON.stringify(r)); return (r as { datos: T }).datos; };

test('implementa exactamente los métodos del grupo dominio', () => {
  const delGrupo = Object.entries(GRUPO_DE_METODO).filter(([, g]) => g === 'dominio').map(([m]) => m).sort();
  assert.deepEqual(Object.keys(d).sort(), delGrupo);
});

test('constantes: las del dominio', async () => {
  const c = datosDe(await d.constantesDominio());
  assert.equal(c.maxUnidadesPorToma, MAX_UNIDADES_POR_TOMA);
  assert.equal(c.separadorGs, GS);
  assert.deepEqual(c.tiposCentro, [...TIPOS_CENTRO]);
  assert.deepEqual(c.etiquetaTipoCentro, ETIQUETA_TIPO_CENTRO);
  assert.deepEqual(c.modosImpresion, [...MODOS_IMPRESION]);
  assert.deepEqual(c.nombreModo, NOMBRE_MODO);
  assert.deepEqual(c.plantillasHoja, PLANTILLAS_HOJA);
});

const pauta: Pauta = { vigenteDesde: '2026-01-01', patron: 'cada_n_dias', cadaNDias: 2, fechaAncla: '2026-01-01', dosis: [{ momentoId: 1, unidades: 1 }] } as Pauta;

test('cada método devuelve lo mismo que su regla', async () => {
  const dm = `0108470007047513172812311012AB${GS}21SERIE`;
  assert.deepEqual(datosDe(await d.parsearGS1(dm)), parsearGS1(dm, {}));
  assert.deepEqual(datosDe(await d.normalizarCN('704751.3')), normalizarCN('704751.3'));
  assert.deepEqual(datosDe(await d.tomasDelPeriodo(pauta as never, '2026-01-01', '2026-01-07')), tomasDelPeriodo(pauta, '2026-01-01', '2026-01-07'));
  assert.deepEqual(datosDe(await d.avisosPauta(pauta as never, 'metotrexato')), avisosPauta(pauta, 'metotrexato'));
  const c = normalizarConfigImpresion({ modo: 'hoja' });
  assert.deepEqual(datosDe(await d.normalizarConfigImpresion({ modo: 'hoja' })), c);
  assert.deepEqual(datosDe(await d.tamanoDeEtiqueta(c)), tamanoDeEtiqueta(c));
  assert.deepEqual(datosDe(await d.componerImpresion('no es html', c, undefined, 2)), componerImpresion('no es html', c, c.modo, 2));
  assert.deepEqual(datosDe(await d.hojaDePrueba(c, 'rollo')), hojaDePrueba(c, 'rollo'));
  assert.deepEqual(datosDe(await d.validarRejilla({ columnas: 0 })), validarRejilla({ columnas: 0 }));
  assert.deepEqual(datosDe(await d.validarPosicionLibre({ fila: 9, columna: 1 }, c.hoja)), validarPosicionLibre({ fila: 9, columna: 1 }, c.hoja));
  assert.deepEqual(datosDe(await d.validarRollo({ anchoMm: 1 })), validarRollo({ anchoMm: 1 }));
  assert.deepEqual(datosDe(await d.validarAjustable(null)), validarAjustable(null));
  assert.equal(datosDe(await d.libresDesde(c.hoja, { fila: 2, columna: 1 })), libresDesde(c.hoja, { fila: 2, columna: 1 }));
  const b = [{ codigo: 'UNIDADES_INSUFICIENTES', texto: 'Faltan 2.' }, { codigo: 'UNIDADES_NO_CUADRAN', texto: 'No cuadran.' }] as never[];
  const u = { unidadesEsperadas: 10, unidadesAsignadas: 8, faltantes: [{ faltan: 2 }] };
  assert.deepEqual(datosDe(await d.bloqueosParaMostrar(b, u)), bloqueosParaMostrar(b, u));
  const mapa = construirMapas('2026-11-04', 7, [{ id: 1, nombre: 'Desayuno', orden: 1 }, { id: 2, nombre: 'Cena', orden: 2 }])[0]!;
  assert.deepEqual(datosDe(await d.ordenLlenado(mapa, 'derecha')), ordenLlenado(mapa, 'derecha'));
  const centros = [{ id: 1, nombre: 'Residencia San José', tipo: 'residencia_mayores', activo: true }] as never[];
  assert.deepEqual(datosDe(await d.sugerirCentros(centros, 'san')), sugerirCentros(centros, 'san'));
  assert.equal(datosDe(await d.buscarCentroIgual(centros, 'residencia san jose')), buscarCentroIgual(centros, 'residencia san jose'));
  assert.equal(datosDe(await d.buscarCentroIgual(centros, 'otro')), null);
  const p = analizarDescripcion('Comprimido blanco, redondo, ranurado.');
  assert.equal(datosDe(await d.resumenDescripcion(p)), resumenDescripcion(p));
});

test('un error de la regla llega como fallo DOMINIO con el mismo texto', async () => {
  let esperado = '';
  try { tomasDelPeriodo(pauta, '2026-01-05', '2026-01-01'); } catch (e) { esperado = (e as Error).message; }
  assert.ok(esperado);
  assert.deepEqual(await d.tomasDelPeriodo(pauta as never, '2026-01-05', '2026-01-01'), { ok: false, error: esperado, codigo: 'DOMINIO' });
});
