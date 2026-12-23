import type { OmisionEntrada, SustitucionEntrada } from '../../../servicios/api.ts';
export interface EntradaPreparar {
  paciente: { id: number; nombre: string } | null;
  /** 'seguido' = el día después del último blíster del paciente. */
  modoInicio: 'seguido' | 'lunes' | 'hoy' | 'otra';
  desde: string; dias: 7 | 14 | 28; validez: number; justificacion: string;
  /** Medicamentos que no van en este blíster (con su motivo) y sustituciones: viajan en la evaluación y se guardan con el blíster. */
  omisiones?: OmisionEntrada[];
  sustituciones?: SustitucionEntrada[];
}
/** Bloqueos que no impiden PREPARAR: sólo impiden validar (lo hará otra persona o más tarde). */
export const SOLO_PARA_VALIDAR = ['ROL_NO_PUEDE_VALIDAR', 'CONSENTIMIENTO_NO_VIGENTE', 'ALERGIA_SIN_CONFIRMAR', 'OMISION_SIN_ACEPTAR'];

/** Quién recoge el SPD (formulario de entrega, de una en una o por lotes). */
export interface DatosRecoge {
  /** El propio paciente, un contacto autorizado (su id) u otra persona. En la entrega por lotes, siempre 'otra'. */
  quien: 'paciente' | 'otra' | number;
  nombre: string;
  /** '' = la que diga la ficha del contacto. */
  relacion: '' | 'paciente' | 'familiar' | 'cuidador' | 'residencia' | 'otra';
  documento: string;
  extranjero: boolean;
  firma: string | null;
}
export const RELACIONES_RECOGE: { valor: Exclude<DatosRecoge['relacion'], '' | 'paciente'>; texto: string }[] = [
  { valor: 'familiar', texto: 'Familiar' },
  { valor: 'cuidador', texto: 'Cuidador/a' },
  { valor: 'residencia', texto: 'Personal del centro o residencia' },
  { valor: 'otra', texto: 'Otra persona' },
];
/** Códigos del servicio que señalan el campo del documento. */
export const ERRORES_DOCUMENTO = ['RECOGE_SIN_DOCUMENTO', 'DOCUMENTO_LETRA_INCORRECTA', 'DOCUMENTO_FORMATO_INCORRECTO', 'DOCUMENTO_NO_COINCIDE', 'DOCUMENTO_EXTRANJERO_NO_ADMITIDO'];
