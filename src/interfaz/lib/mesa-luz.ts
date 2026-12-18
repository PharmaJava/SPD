/**
 * Mesa de luz con pantalla: una tableta o un monitor plano tumbado bajo la cazoleta transparente del blíster dibuja la
 * cuadrícula a tamaño real y enciende los alvéolos del medicamento que se está llenando, con su cantidad.
 *
 * Cómo se conecta:
 *  - La ventana de la mesa (`#/mesa-luz`, que el programa abre aparte con `abrirMesaLuz`) NO tiene acceso al programa:
 *    no puede pedir datos. Sólo escucha el canal `CANAL_MESA_LUZ` (BroadcastChannel, mismo origen) y dibuja lo que le
 *    llega: la cuadrícula y las cantidades. Ningún dato del paciente viaja por el canal (la pantalla la ve cualquiera).
 *  - La ventana principal usa `crearIndicadorPantalla(tipo)` (lib/indicador-pantalla.ts), que cumple la interfaz «Indicador de alvéolos» del
 *    llenado por medicamento (`iluminar(celdas)` / `apagar()`, celdas con mapa, fila, columna y cantidad). Para
 *    activarla: `usarIndicador(crearIndicadorPantalla(ajustes.tipoBlister))` (lib/indicador-alveolos.ts).
 *  - El dibujo (posiciones en mm, celdas que existen, cantidades) lo calcula el dominio (`dibujoMesaLuz`). Si una
 *    celda no existe o está repetida, no se enciende NADA y la mesa lo dice; la pantalla de llenado sigue mandando.
 *  - La calibración (píxeles por mm, desplazamiento, giro y espejo) es de cada PANTALLA y se guarda en este equipo.
 */
import type { DibujoMesa } from '../../servicios/api.ts';

export const CANAL_MESA_LUZ = 'spd-mesa-luz';

/** Lo que viaja por el canal. Nunca datos del paciente: sólo la cuadrícula, cantidades y un rótulo genérico. */
export type MensajeMesa =
  | { tipo: 'dibujo'; dibujo: DibujoMesa; rotulo: string }
  | { tipo: 'error'; texto: string }
  | { tipo: 'apagar' }
  | { tipo: 'hola' };

export type Rotacion = 0 | 90 | 180 | 270;
export interface CalibracionPantalla { pxPorMm: number; dxPx: number; dyPx: number; rotacion: Rotacion; espejo: boolean }

/** Píxeles CSS por mm «de fábrica» (96 ppp): casi nunca es exacto; hay que calibrar con una regla. */
export const PX_POR_MM_NOMINAL = 96 / 25.4;
export const PX_POR_MM_MIN = 1, PX_POR_MM_MAX = 30;
export const calibracionPorDefecto = (): CalibracionPantalla => ({ pxPorMm: PX_POR_MM_NOMINAL, dxPx: 20, dyPx: 20, rotacion: 0, espejo: false });

/** Clave de la calibración de ESTA pantalla (tamaño y densidad: otra pantalla, otra calibración). */
export function clavePantalla(s: { width: number; height: number } = screen, dpr = devicePixelRatio): string {
  return `spd.mesaLuz.${s.width}x${s.height}@${Math.round(dpr * 100) / 100}`;
}

/** Calibración válida o `null` (lo dañado no se usa). */
export function calibracionValida(v: unknown): CalibracionPantalla | null {
  if (!v || typeof v !== 'object') return null;
  const c = v as Record<string, unknown>;
  const num = (x: unknown) => typeof x === 'number' && Number.isFinite(x);
  if (!num(c.pxPorMm) || (c.pxPorMm as number) < PX_POR_MM_MIN || (c.pxPorMm as number) > PX_POR_MM_MAX) return null;
  if (!num(c.dxPx) || !num(c.dyPx) || Math.abs(c.dxPx as number) > 5000 || Math.abs(c.dyPx as number) > 5000) return null;
  if (![0, 90, 180, 270].includes(c.rotacion as number) || typeof c.espejo !== 'boolean') return null;
  return { pxPorMm: c.pxPorMm as number, dxPx: c.dxPx as number, dyPx: c.dyPx as number, rotacion: c.rotacion as Rotacion, espejo: c.espejo };
}

export function leerCalibracion(clave = clavePantalla()): CalibracionPantalla | null {
  try { return calibracionValida(JSON.parse(localStorage.getItem(clave) ?? 'null')); } catch { return null; }
}
export function guardarCalibracion(c: CalibracionPantalla, clave = clavePantalla()): boolean {
  if (!calibracionValida(c)) return false;
  try { localStorage.setItem(clave, JSON.stringify(c)); return true; } catch { return false; }
}

/**
 * Tamaño en píxeles de la cuadrícula y la transformación CSS (origen arriba a la izquierda) que la coloca con el
 * desplazamiento y el giro de la calibración sin que se salga por arriba ni por la izquierda.
 */
export function transformacion(c: CalibracionPantalla, anchoMm: number, altoMm: number): { anchoPx: number; altoPx: number; css: string } {
  const w = anchoMm * c.pxPorMm, h = altoMm * c.pxPorMm;
  const t = { 0: [0, 0], 90: [h, 0], 180: [w, h], 270: [0, w] }[c.rotacion];
  return { anchoPx: w, altoPx: h, css: `translate(${c.dxPx + t[0]!}px, ${c.dyPx + t[1]!}px) rotate(${c.rotacion}deg)` };
}
