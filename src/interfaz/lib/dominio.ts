/**
 * Acceso de la interfaz a las reglas del dominio (grupo `ApiDominio` del contrato). Las reglas viven UNA sola vez, en
 * el programa: aquí sólo se piden. Las constantes de regla se cargan una vez al arrancar (App.svelte no enseña las
 * pantallas hasta tenerlas); si no llegan, el programa bloquea y lo dice, no inventa un valor.
 */
import { spd } from '../api.ts';
import type { ConstantesDominio, Resultado } from '../../servicios/api.ts';

let cargadas: ConstantesDominio | null = null;

/** Pide las constantes al programa. App.svelte la llama al arrancar y no sigue sin ellas. */
export async function cargarConstantes(): Promise<Resultado<ConstantesDominio>> {
  const r = await spd.constantesDominio();
  if (r.ok) cargadas = r.datos;
  return r;
}

/** Constantes ya cargadas. Lanza si se usan antes de cargarlas (error de programación: App no lo permite). */
export function constantes(): ConstantesDominio {
  if (!cargadas) throw new Error('Las constantes del programa todavía no se han cargado.');
  return cargadas;
}

/**
 * Para los `$effect` que piden una regla mientras se teclea: sólo la ÚLTIMA petición escribe su resultado (una
 * respuesta lenta de antes no pisa a la de ahora). Devuelve `vigente(n)` para comprobarlo tras el `await`.
 */
export function turnos(): { nuevo(): number; vigente(n: number): boolean } {
  let actual = 0;
  return { nuevo: () => ++actual, vigente: (n) => n === actual };
}
