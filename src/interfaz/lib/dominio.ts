/**
 * Acceso de la interfaz a las reglas del dominio (grupo `ApiDominio` del contrato). Las reglas viven UNA sola vez, en
 * el programa: aquí sólo se piden. Las constantes de regla se cargan una vez al arrancar (App.svelte no enseña las
 * pantallas hasta tenerlas); si no llegan, el programa bloquea y lo dice, no inventa un valor.
 *
 * Una regla pedida mientras se teclea tarda un momento en volver. Mientras tanto NO hay resultado (`null`): la pantalla
 * enseña que está calculando y no deja seguir. Un resultado sólo vale para las entradas con que se pidió (`vigente`):
 * si la persona cambia algo, el anterior deja de valer aunque ya haya llegado.
 */
import { spd } from '../api.ts';
import type { Bloqueo, ConstantesDominio, Resultado, ResultadoPreparacion } from '../../servicios/api.ts';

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

/** Respuesta de una regla junto con la clave de las entradas con que se pidió. */
export interface Pedido<T> { clave: string; r: Resultado<T> }

/** Clave de unas entradas: su JSON (lo mismo que viaja al programa). */
export const claveDe = (entradas: readonly unknown[]): string => JSON.stringify(entradas);

/**
 * Devuelve una función que pide la regla para unas entradas y entrega la respuesta con `poner` sólo si sigue siendo
 * la ÚLTIMA pedida (una respuesta lenta de antes no pisa a la de ahora). Las entradas viajan como copia JSON: la misma
 * de la clave, y sin proxies de Svelte. Si la llamada rechazase (no debería), se entrega como fallo, nunca se calla.
 */
export function pedidor<A extends unknown[], T>(llamada: (...a: A) => Promise<Resultado<T>>, poner: (p: Pedido<T>) => void): (entradas: A) => void {
  let ultimo = 0;
  return (entradas) => {
    const clave = claveDe(entradas);
    const mio = ++ultimo;
    llamada(...(JSON.parse(clave) as A))
      .catch((e: unknown): Resultado<T> => ({ ok: false, error: e instanceof Error ? e.message : String(e) }))
      .then((r) => { if (mio === ultimo) poner({ clave, r }); });
  };
}

/** La respuesta si es la de estas entradas; `null` si aún no ha llegado (o es de otras entradas). */
export function vigente<T>(p: Pedido<T> | null, entradas: readonly unknown[] | null): Resultado<T> | null {
  return p && entradas && p.clave === claveDe(entradas) ? p.r : null;
}


/** Entradas de `bloqueosParaMostrar` para una evaluación: sus bloqueos y sólo las unidades que la regla mira. */
export function entradasBloqueos(ev: ResultadoPreparacion): [Bloqueo[], { unidadesEsperadas: number; unidadesAsignadas: number; faltantes: { faltan: number }[] }] {
  return [ev.bloqueos, { unidadesEsperadas: ev.unidadesEsperadas, unidadesAsignadas: ev.unidadesAsignadas, faltantes: ev.faltantes.map((f) => ({ faltan: f.faltan })) }];
}
