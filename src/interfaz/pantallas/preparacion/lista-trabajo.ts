/**
 * Lista de trabajo de «Preparar»: los blísteres por los que se va pasando cuando se viene de una lista (la cola de
 * revisión). Con ella la cabecera de Preparar enseña «Siguiente paciente (n/N)» con anterior y siguiente.
 * Sólo en memoria (lib/efimero.ts): ni nombres ni datos de salud en el disco; sólo identificadores.
 * (En modo Residencia la lista es la del lote del centro: residencia/lote.ts.)
 */
import { borrarEfimero, guardarEfimero, leerEfimero } from '../../lib/efimero.ts';
import { dejarPaso, ir, rutas } from './util.ts';
import { dejarLote } from '../residencia/lote.ts';

export interface ElementoLista { pacienteId: number; preparacionId?: number }
export interface ListaTrabajo { titulo: string; elementos: ElementoLista[] }
const CLAVE = 'spd.preparar.lista';

export const leerLista = (): ListaTrabajo | null => leerEfimero<ListaTrabajo | null>(CLAVE, null);
export const guardarLista = (l: ListaTrabajo): void => guardarEfimero(CLAVE, l);
export const dejarLista = (): void => borrarEfimero(CLAVE);

/** Posición del blíster (o, si aún no hay blíster, del paciente) en la lista; -1 si no está. */
export function posicion(l: ListaTrabajo, preparacionId?: number, pacienteId?: number): number {
  if (preparacionId !== undefined) {
    const i = l.elementos.findIndex(e => e.preparacionId === preparacionId);
    if (i >= 0) return i;
  }
  return pacienteId === undefined ? -1 : l.elementos.findIndex(e => e.pacienteId === pacienteId && e.preparacionId === undefined);
}

/** Abre un elemento de la lista en Preparar (su blíster si lo tiene). */
export function abrirElemento(e: ElementoLista): void {
  if (e.preparacionId) dejarPaso('spd.abrirPreparacion', String(e.preparacionId));
  ir(rutas.preparar(e.pacienteId));
}

/** Empieza a trabajar con una lista: la guarda y abre el elemento `desde`. */
export function empezarLista(l: ListaTrabajo, desde = 0): void {
  dejarLote();   // se trabaja con ESTA lista, no con la de la residencia
  guardarLista(l);
  const e = l.elementos[desde];
  if (e) abrirElemento(e);
}
