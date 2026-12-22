/**
 * Presentación de «Hoy»: junta los avisos del mismo tipo en una sola línea (20 pacientes sin firmar son UN problema con 20
 * nombres, no 20 tarjetas) y ordena la agenda por centro. Funciones puras. Nada se esconde: el grupo dice siempre cuántos
 * son y se abre con un clic.
 */
import type { FilaAgenda, TareaHoy } from '../../../servicios/api.ts';
import type { AvisoConEstado } from '../../lib/reglas-avisos.ts';

export type AvisoHoy = AvisoConEstado<TareaHoy>;
export interface GrupoAvisos { tipo: string; gravedad: TareaHoy['gravedad']; titulo: string; explicacion: string; avisos: AvisoHoy[] }

/** A partir de cuántos avisos iguales se enseñan juntos y plegados. */
export const MINIMO_GRUPO = 3;

const plural = (n: number, uno: string, varios: string) => `${n} ${n === 1 ? uno : varios}`;
const TITULOS: Record<string, (n: number, g: TareaHoy['gravedad']) => { titulo: string; explicacion: string }> = {
  sin_consentimiento: (n, g) => ({ titulo: plural(n, 'paciente sin el consentimiento registrado', 'pacientes sin el consentimiento registrado'), explicacion: g === 'bloqueo' ? 'Se puede preparar su blíster, pero no validarlo.' : 'La farmacia no lo exige para validar y lo gestiona fuera del programa.' }),
  caja_caducada: n => ({ titulo: plural(n, 'paciente con cajas caducadas', 'pacientes con cajas caducadas'), explicacion: 'Aparta esas cajas: no se pueden usar.' }),
  caja_caduca: n => ({ titulo: plural(n, 'paciente con cajas que caducan pronto', 'pacientes con cajas que caducan pronto'), explicacion: 'Úsalas primero o pide otras.' }),
  alerta_calidad: n => ({ titulo: plural(n, 'paciente con cajas afectadas por una alerta de calidad', 'pacientes con cajas afectadas por una alerta de calidad'), explicacion: 'Aparta esas cajas y revisa los blísteres.' }),
  cobertura_baja: n => ({ titulo: plural(n, 'paciente con cajas para menos de una semana', 'pacientes con cajas para menos de una semana'), explicacion: 'Pide o registra más cajas antes de preparar.' }),
  ficha_incompleta: n => ({ titulo: plural(n, 'medicamento sin el aspecto confirmado', 'medicamentos sin el aspecto confirmado'), explicacion: 'Hace falta para comprobar el blíster y para la etiqueta.' }),
  revision_vencida: n => ({ titulo: plural(n, 'paciente con la revisión del tratamiento vencida', 'pacientes con la revisión del tratamiento vencida'), explicacion: 'Repasa con ellos o con su médico si todo sigue igual.' }),
};

/** Los avisos en su orden, juntando los de un mismo tipo y gravedad si son muchos. Un tipo desconocido nunca se junta. */
export function agruparAvisos(avisos: readonly AvisoHoy[]): (AvisoHoy | GrupoAvisos)[] {
  const clave = (a: AvisoHoy) => `${a.gravedad}:${a.tipo}`;
  const porTipo = new Map<string, AvisoHoy[]>();
  for (const a of avisos) porTipo.set(clave(a), [...(porTipo.get(clave(a)) ?? []), a]);
  const puestos = new Set<string>();
  const salida: (AvisoHoy | GrupoAvisos)[] = [];
  for (const a of avisos) {
    const k = clave(a), l = porTipo.get(k)!, texto = TITULOS[a.tipo];
    if (!texto || l.length < MINIMO_GRUPO) { salida.push(a); continue; }
    if (puestos.has(k)) continue;
    puestos.add(k);
    salida.push({ tipo: a.tipo, gravedad: a.gravedad, ...texto(l.length, a.gravedad), avisos: l });
  }
  return salida;
}
export const esGrupo = (x: AvisoHoy | GrupoAvisos): x is GrupoAvisos => 'avisos' in x;

export type LineaAgenda = { fila: FilaAgenda } | { centroId: number; centro: string; filas: FilaAgenda[] };
/** Los de un mismo centro, juntos (se preparan seguidos), en el puesto del más urgente. Uno o dos sueltos van como los demás. */
export function agruparAgenda(filas: readonly FilaAgenda[]): LineaAgenda[] {
  const porCentro = new Map<number, FilaAgenda[]>();
  for (const f of filas) if (f.centroId != null) porCentro.set(f.centroId, [...(porCentro.get(f.centroId) ?? []), f]);
  const puestos = new Set<number>();
  const salida: LineaAgenda[] = [];
  for (const f of filas) {
    const l = f.centroId != null ? porCentro.get(f.centroId)! : [];
    if (f.centroId == null || l.length < MINIMO_GRUPO) { salida.push({ fila: f }); continue; }
    if (puestos.has(f.centroId)) continue;
    puestos.add(f.centroId);
    salida.push({ centroId: f.centroId, centro: f.centro ?? 'Centro', filas: l });
  }
  return salida;
}
