/**
 * Nombre de cada tipo de centro tal como se enseña en pantalla (presentación). La LISTA de tipos válidos es del
 * programa (`constantes().tiposCentro`); `Record<TipoCentro, …>` obliga a que aquí haya un texto para cada uno.
 */
import type { TipoCentro } from '../../servicios/api.ts';

export const ETIQUETA_TIPO_CENTRO: Record<TipoCentro, string> = {
  residencia_mayores: 'Residencia de mayores',
  salud_mental: 'Centro psiquiátrico / salud mental',
  infantil_menores: 'Centro infantil / menores',
  discapacidad: 'Centro de discapacidad',
  hospital: 'Hospital',
  sociosanitario: 'Centro sociosanitario',
  penitenciario: 'Centro penitenciario',
  otro: 'Otro centro',
};
