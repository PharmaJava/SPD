/**
 * Acceso de la interfaz al programa. En Tauri `window.spd` lo monta este módulo: cada método del contrato
 * (servicios/api.ts) es una llamada al único comando del backend (`invocar`) con el nombre del método y sus argumentos.
 *
 * Contrato: ningún método rechaza la promesa. Si la llamada no llega al backend, se devuelve un `Resultado` de fallo.
 */
import { invoke } from '@tauri-apps/api/core';
import type { ApiSpd, Resultado } from '../servicios/api.ts';

if (typeof window !== 'undefined' && !window.spd) {
  window.spd = new Proxy({}, {
    get: (_o, metodo) => (...args: unknown[]) =>
      invoke<Resultado<unknown>>('invocar', { metodo: String(metodo), args })
        .catch((e: unknown): Resultado<never> => ({
          ok: false,
          error: `No se pudo contactar con el programa: ${e instanceof Error ? e.message : String(e)}`,
          codigo: 'SIN_CONEXION',
        })),
  }) as ApiSpd;
}

export const spd: ApiSpd = typeof window !== 'undefined' ? window.spd : (undefined as never);

/** Desenvuelve un Resultado: devuelve los datos o lanza Error con el mensaje en español (para `try/catch` en las pantallas). */
export async function datos<T>(p: Promise<Resultado<T>>): Promise<T> {
  const r = await p;
  if (!r.ok) { const e = new Error(r.error) as Error & { codigo?: string }; e.codigo = r.codigo; throw e; }
  return r.datos;
}
