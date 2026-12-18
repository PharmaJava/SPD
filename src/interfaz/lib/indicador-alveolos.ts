/**
 * «Indicador de alvéolos»: capa para que, en el futuro, un aparato bajo la bandeja encienda una luz en cada alvéolo
 * donde va el medicamento que se está llenando (llenado por medicamento).
 *
 * Hoy sólo existe la implementación NULA: el programa no habla con ningún aparato ni conoce ningún protocolo. Quien
 * conecte uno implementará esta interfaz (y su gemela del dominio, `spd_dominio::llenado::IndicadorAlveolos`) sin
 * tocar la pantalla de llenado.
 *
 * Reglas para cualquier implementación:
 *  - Sólo SEÑALA dónde va cada cosa. La pantalla es la referencia: si el aparato falla, se avisa y se sigue con la
 *    pantalla; nunca se da nada por puesto porque el aparato lo diga.
 *  - Recibe, por paso, la lista de celdas (blíster, fila, columna) con la cantidad que va en cada una.
 *  - No recibe ni guarda datos del paciente: sólo posiciones y cantidades.
 */
import type { CeldaLlenado } from '../../servicios/api.ts';

export interface IndicadorAlveolos {
  /** Nombre para enseñar en pantalla («Sin indicador» en la implementación nula). */
  readonly nombre: string;
  /** Enciende estas celdas (y apaga las demás). */
  iluminar(celdas: readonly CeldaLlenado[]): Promise<void>;
  /** Apaga todo. */
  apagar(): Promise<void>;
}

/** Implementación nula: no hace nada y nunca falla. */
export const indicadorNulo: IndicadorAlveolos = {
  nombre: 'Sin indicador',
  async iluminar() { /* nada */ },
  async apagar() { /* nada */ },
};

let actual: IndicadorAlveolos = indicadorNulo;
export const indicadorAlveolos = (): IndicadorAlveolos => actual;
/** Para conectar un indicador real (o uno de prueba). */
export function usarIndicador(i: IndicadorAlveolos | null): void { actual = i ?? indicadorNulo; }
