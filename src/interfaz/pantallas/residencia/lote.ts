/**
 * Modo Residencia: el centro y el periodo con los que se trabaja, para pasar de un paciente al siguiente sin volver a buscar.
 * Sólo en memoria (lib/efimero.ts): ni nombres ni datos de salud en el disco.
 */
import { spd, datos } from '../../api.ts';
import type { EstadoBlisterLote, FilaLote } from '../../../servicios/api.ts';
import { borrarEfimero, guardarEfimero, leerEfimero } from '../../lib/efimero.ts';
import { dejarPaso, ir, rutas } from '../preparacion/util.ts';

export interface LoteEnCurso { centroId: number; centro: string; desde: string; dias: 7 | 14 | 28 }
const CLAVE = 'spd.residencia.lote';

export const leerLote = (): LoteEnCurso | null => leerEfimero<LoteEnCurso | null>(CLAVE, null);
export const guardarLote = (l: LoteEnCurso): void => guardarEfimero(CLAVE, l);
export const dejarLote = (): void => borrarEfimero(CLAVE);

/** Color (clase de etiqueta), icono y texto de cada estado: nunca sólo color. */
export const ESTADO_LOTE: Record<EstadoBlisterLote, { clase: string; icono: string; texto: string }> = {
  sin_empezar: { clase: '', icono: 'reloj', texto: 'Sin empezar' },
  bloqueado: { clase: 'bloqueo', icono: 'bloqueo', texto: 'Bloqueado' },
  por_llenar: { clase: 'info', icono: 'preparar', texto: 'Por llenar' },
  por_validar: { clase: 'atencion', icono: 'check', texto: 'Por validar' },
  listo: { clase: 'ok', icono: 'ok', texto: 'Listo para entregar' },
  entregado: { clase: '', icono: 'entrega', texto: 'Entregado' },
};

/** Abre la fila en «Preparar»: su blíster del periodo si ya existe; si no, uno nuevo con las fechas del lote. */
export function abrirEnPreparar(f: Pick<FilaLote, 'pacienteId' | 'preparacionId'>, lote: LoteEnCurso): void {
  borrarEfimero('spd.preparar.lista');   // se trabaja con el lote de la residencia, no con otra lista
  guardarLote(lote);
  if (f.preparacionId) dejarPaso('spd.abrirPreparacion', String(f.preparacionId));
  ir(rutas.preparar(f.pacienteId));
}

/** Siguiente paciente con trabajo pendiente después de `actual` (o `null` si no queda nadie). */
export async function siguiente(lote: LoteEnCurso, actual?: number): Promise<FilaLote | null> {
  const l = await datos(spd.loteResidencia({ centroId: lote.centroId, desde: lote.desde, dias: lote.dias, actualPacienteId: actual }));
  if (l.siguientePacienteId == null) return null;
  for (const g of l.grupos) for (const f of g.filas) if (f.pacienteId === l.siguientePacienteId) return f;
  return null;
}

export const rutaResidencia = '#/residencia';
