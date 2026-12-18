/**
 * Versión «pantalla» del «Indicador de alvéolos» del llenado por medicamento: manda a la ventana de la mesa de luz
 * (por el canal, sin datos del paciente) la cuadrícula con las celdas del paso encendidas. Ver lib/mesa-luz.ts.
 */
import { spd } from '../api.ts';
import type { TipoBlister } from '../../servicios/api.ts';
import { CANAL_MESA_LUZ, type MensajeMesa } from './mesa-luz.ts';

/** Celda tal como la da el llenado por medicamento (`CeldaLlenado`): sólo se usa lo que necesita la mesa. */
export interface CeldaParaMesa { mapa: number; fila: number; columna: number; cantidad: string }

/** Versión «pantalla» del indicador de alvéolos (misma forma que `IndicadorAlveolos`). */
export interface IndicadorPantalla {
  readonly nombre: string;
  /** Tarjeta (mapa) que está sobre la mesa: sólo se encienden sus celdas. */
  mapa: number;
  iluminar(celdas: readonly CeldaParaMesa[]): Promise<void>;
  apagar(): Promise<void>;
  /** Deja de escuchar el canal. */
  cerrar(): void;
}

export function crearIndicadorPantalla(tipo: TipoBlister, mapaInicial = 0): IndicadorPantalla {
  const canal = new BroadcastChannel(CANAL_MESA_LUZ);
  let ultimo: MensajeMesa = { tipo: 'apagar' };
  const enviar = (m: MensajeMesa) => { ultimo = m; canal.postMessage(m); };
  // Una mesa que se abre (o se recarga) pide lo que hay que enseñar.
  canal.onmessage = (e: MessageEvent<MensajeMesa>) => { if (e.data?.tipo === 'hola') canal.postMessage(ultimo); };
  const ind: IndicadorPantalla = {
    nombre: 'Mesa de luz (pantalla)',
    mapa: mapaInicial,
    async iluminar(celdas) {
      const deEsta = celdas.filter((c) => c.mapa === ind.mapa).map((c) => ({ fila: c.fila, columna: c.columna, cantidad: c.cantidad }));
      const otras = new Set(celdas.filter((c) => c.mapa !== ind.mapa).map((c) => c.mapa + 1));
      const r = await spd.dibujoMesaLuz(tipo, deEsta);
      if (!r.ok) { enviar({ tipo: 'error', texto: r.error }); throw new Error(r.error); }
      enviar({ tipo: 'dibujo', dibujo: r.datos, rotulo: `Tarjeta ${ind.mapa + 1}${otras.size ? ` · también en la tarjeta ${[...otras].sort().join(', ')}` : ''}` });
    },
    // Apagar deja la cuadrícula vacía a la vista (sirve para alinear la cazoleta encima).
    async apagar() {
      const r = await spd.dibujoMesaLuz(tipo, []);
      enviar(r.ok ? { tipo: 'dibujo', dibujo: r.datos, rotulo: `Tarjeta ${ind.mapa + 1}` } : { tipo: 'error', texto: r.error });
    },
    cerrar() { canal.close(); },
  };
  void ind.apagar();
  return ind;
}
