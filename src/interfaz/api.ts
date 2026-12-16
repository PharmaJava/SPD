/**
 * Acceso de la interfaz al programa. En Tauri `window.spd` lo monta este módulo: cada método del contrato
 * (servicios/api.ts) es una llamada al único comando del backend (`invocar`) con el nombre del método y sus argumentos.
 *
 * Contrato: ningún método rechaza la promesa. Si la llamada no llega al backend, se devuelve un `Resultado` de fallo.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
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

/** Eventos que cuentan como actividad para el bloqueo por inactividad (los mismos que el preload de Electron). */
export const EVENTOS_ACTIVIDAD = ['keydown', 'pointerdown', 'pointermove', 'wheel', 'touchstart'] as const;
/** Como mucho un aviso de actividad por segundo. */
export const INTERVALO_ACTIVIDAD_MS = 1000;

/** Devuelve el avisador limitado: llama a `enviar` como mucho una vez cada `INTERVALO_ACTIVIDAD_MS`. */
export function limitarActividad(enviar: () => void, ahora: () => number = Date.now): () => void {
  let ultima = -Infinity;
  return () => {
    const n = ahora();
    if (n - ultima < INTERVALO_ACTIVIDAD_MS) return;
    ultima = n;
    enviar();
  };
}

if (typeof window !== 'undefined' && !(window as { __spdActividad?: boolean }).__spdActividad) {
  (window as { __spdActividad?: boolean }).__spdActividad = true;
  // Actividad → backend (que es quien bloquea de verdad). Un fallo de envío no debe romper la interfaz.
  const avisar = limitarActividad(() => { void invoke('actividad').catch(() => {}); });
  for (const tipo of EVENTOS_ACTIVIDAD) window.addEventListener(tipo, avisar, { passive: true, capture: true });
  // El backend avisa de que el estado del sistema ha cambiado (p. ej. se ha bloqueado por inactividad): se reenvía
  // como el evento DOM `spd:estado` que ya escucha App.svelte (en Electron lo lanzaba `executeJavaScript`).
  void listen('spd:estado', () => window.dispatchEvent(new CustomEvent('spd:estado'))).catch(() => {});
}

export const spd: ApiSpd = typeof window !== 'undefined' ? window.spd : (undefined as never);

/** Desenvuelve un Resultado: devuelve los datos o lanza Error con el mensaje en español (para `try/catch` en las pantallas). */
export async function datos<T>(p: Promise<Resultado<T>>): Promise<T> {
  const r = await p;
  if (!r.ok) { const e = new Error(r.error) as Error & { codigo?: string }; e.codigo = r.codigo; throw e; }
  return r.datos;
}
