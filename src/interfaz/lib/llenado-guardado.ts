/**
 * Guarda por dónde va el llenado de un blíster en la base cifrada (`guardarLlenado`), mientras se marca.
 *
 * Se marca un alvéolo por segundo: el primero se guarda al momento y lo que venga seguido se agrupa (una llamada cada
 * `ESPERA_MS` como mucho, y nunca dos a la vez). `vaciar()` guarda lo que falte: al salir del paso y antes de bloquear, cerrar
 * la sesión o cambiar de usuario. Aquí no se decide nada: si lo marcado ya no vale, lo dice el programa.
 */
import { antesDeCambiarSesion, spd } from '../api.ts';
import type { GuardarLlenadoParams, LlenadoEnCurso, Resultado } from '../../servicios/api.ts';

export const ESPERA_MS = 400;
/** Al bloquear no se espera más que esto: un guardado atascado no puede dejar la pantalla abierta. */
const TOPE_SALIDA_MS = 2000;

export type DatosLlenado = Omit<GuardarLlenadoParams, 'llenadoId'>;
export interface FalloLlenado { codigo: string; texto: string }
type Trabajo = { clave: string; datos: DatosLlenado };

export class GuardaLlenado {
  /** Llenado abierto de cada blíster que ESTA sesión conoce (lo empezó o lo ha recuperado). */
  private ids = new Map<string, number>();
  /** Lo último guardado de cada blíster: lo mismo no se vuelve a mandar. */
  private guardado = new Map<string, string>();
  private pendiente: Trabajo | null = null;
  private fallido: Trabajo | null = null;
  private enVuelo: Promise<void> | null = null;
  private reloj: ReturnType<typeof setTimeout> | undefined;
  private ultimo = -Infinity;
  /** Cambia con la sesión: la respuesta de un guardado de la anterior ya no cuenta. */
  private epoca = 0;
  private error: FalloLlenado | null = null;
  /** Se llama cada vez que cambia el resultado (null: guardado). */
  alCambiar: (error: FalloLlenado | null) => void = () => {};
  private readonly enviar: (p: GuardarLlenadoParams) => Promise<Resultado<LlenadoEnCurso | null>>;

  constructor(enviar: (p: GuardarLlenadoParams) => Promise<Resultado<LlenadoEnCurso | null>>) { this.enviar = enviar; }

  /** Id del llenado abierto de este blíster en esta sesión. */
  conoce(clave: string): number | undefined { return this.ids.get(clave); }
  /** Recuperado y comprobado: a partir de ahora se guarda encima de él. */
  adoptar(clave: string, id: number, datos: DatosLlenado): void {
    this.ids.set(clave, id); this.guardado.set(clave, JSON.stringify(datos)); this.fallo(null);
  }
  /** Ya no hay nada de este blíster (descartado, anulado…). */
  olvidar(clave: string): void {
    this.ids.delete(clave); this.guardado.delete(clave);
    if (this.pendiente?.clave === clave) this.pendiente = null;
    if (this.fallido?.clave === clave) { this.fallido = null; this.fallo(null); }
  }
  /** Lo que hay marcado ahora. */
  anotar(clave: string, datos: DatosLlenado): void {
    const ultimo = this.pendiente?.clave === clave ? JSON.stringify(this.pendiente.datos) : this.guardado.get(clave);
    if (!this.fallido && ultimo === JSON.stringify(datos)) return;
    this.pendiente = { clave, datos }; this.fallido = null;
    this.programar();
  }
  private programar(): void {
    if (this.enVuelo || this.reloj !== undefined || !this.pendiente) return;
    const falta = ESPERA_MS - (Date.now() - this.ultimo);
    if (falta <= 0) { void this.lanzar(); return; }
    this.reloj = setTimeout(() => { this.reloj = undefined; void this.lanzar(); }, falta);
  }
  private lanzar(): Promise<void> {
    if (this.enVuelo) return this.enVuelo;
    const t = this.pendiente; if (!t) return Promise.resolve();
    this.pendiente = null; this.ultimo = Date.now();
    const epoca = this.epoca; const id = this.ids.get(t.clave);
    this.enVuelo = this.enviar({ ...t.datos, ...(id === undefined ? {} : { llenadoId: id }) }).then(r => {
      this.enVuelo = null;
      if (epoca !== this.epoca) return;
      if (r.ok) { if (r.datos) this.ids.set(t.clave, r.datos.id); this.guardado.set(t.clave, JSON.stringify(t.datos)); this.fallo(null); }
      else { if (!this.pendiente) this.fallido = t; this.fallo({ codigo: r.codigo ?? '', texto: r.error }); }
      this.programar();
    });
    return this.enVuelo;
  }
  private fallo(e: FalloLlenado | null): void { this.error = e; this.alCambiar(e); }

  /** Guarda ya lo que falte (y reintenta lo que falló). Devuelve por qué no se ha podido, o null. */
  async vaciar(): Promise<FalloLlenado | null> {
    clearTimeout(this.reloj); this.reloj = undefined;
    await this.enVuelo;
    if (!this.pendiente && this.fallido) { this.pendiente = this.fallido; this.fallido = null; }
    while (this.pendiente) { clearTimeout(this.reloj); this.reloj = undefined; await this.lanzar(); }
    return this.error;
  }
  /** Fin de la sesión: se guarda lo pendiente y se olvida todo (al volver hay que recuperarlo y comprobarlo). */
  async terminar(): Promise<void> {
    await Promise.race([this.vaciar(), new Promise(r => setTimeout(r, TOPE_SALIDA_MS))]);
    this.epoca++; clearTimeout(this.reloj); this.reloj = undefined;
    this.ids.clear(); this.guardado.clear(); this.pendiente = null; this.fallido = null; this.error = null;
  }
}

export const guardaLlenado = new GuardaLlenado(p => spd.guardarLlenado(p));
antesDeCambiarSesion(() => guardaLlenado.terminar());
// Al cerrar la ventana no se puede esperar, pero sí mandar lo último.
if (typeof window !== 'undefined') window.addEventListener?.('pagehide', () => { void guardaLlenado.vaciar(); });
