/**
 * El lector de códigos «teclea» como un teclado: una ráfaga de letras muy seguidas y un Intro. Si en ese momento no hay un
 * campo con el foco, esas teclas caen en la pantalla: los números elegirían un medicamento y el Intro daría por puesto un
 * alvéolo (o pulsaría el botón que tuviera el foco) sin que nadie lo haya hecho. Aquí se distingue la ráfaga de una persona
 * y se entrega entera a la pantalla que esté esperando una lectura.
 */

/** Entre dos teclas del lector pasan pocos milisegundos; los más lentos (inalámbricos) no llegan a esto. */
export const PAUSA_LECTOR_MS = 120;
/** Desde esta longitud una ráfaga se toma por una lectura: ningún atajo del programa tiene dos letras seguidas. */
export const MINIMO_LECTURA = 3;

/** Junta teclas seguidas. No conoce el navegador ni el reloj: se le dice la hora, y así se prueba. */
export class Rafaga {
  private texto = ''; private ultima = -Infinity;
  /** Una letra o un número. Devuelve cuántos van seguidos con éste. */
  tecla(letra: string, ahora: number): number {
    this.texto = ahora - this.ultima <= PAUSA_LECTOR_MS ? this.texto + letra : letra;
    this.ultima = ahora;
    return this.texto.length;
  }
  /** Una tecla que no escribe (Mayús, Ctrl+] como separador…) en mitad de la ráfaga no la corta. */
  sigue(ahora: number): void { if (this.texto && ahora - this.ultima <= PAUSA_LECTOR_MS) this.ultima = ahora; }
  /** Intro: devuelve la lectura si lo que venía justo antes era una ráfaga; si no, null (es una persona). */
  intro(ahora: number): string | null {
    const lectura = this.texto.length >= MINIMO_LECTURA && ahora - this.ultima <= PAUSA_LECTOR_MS ? this.texto : null;
    this.texto = '';
    return lectura;
  }
}

type AlLeer = (texto: string) => void;
let destino: AlLeer | null = null;
/** La pantalla que espera una lectura. Devuelve la función para dejar de recibirla. */
export function recibirLecturas(f: AlLeer): () => void {
  destino = f;
  return () => { if (destino === f) destino = null; };
}

const ESCRIBE = 'input,textarea,select,[contenteditable="true"]';
/**
 * Un solo oyente para todo el programa, antes que los demás (captura). `sinDestino` avisa de una lectura que aquí no sirve.
 * Dentro de un campo no se toca nada: la lectura se escribe en él, como siempre.
 */
export function vigilarLector(sinDestino: () => void): () => void {
  const r = new Rafaga();
  let digito: ReturnType<typeof setTimeout> | undefined;
  const alPulsar = (e: KeyboardEvent) => {
    const t = e.target as HTMLElement | null;
    if (!e.isTrusted || t?.closest?.(ESCRIBE)) return;
    const ahora = performance.now();
    if (e.key === 'Enter') {
      const lectura = r.intro(ahora);
      if (lectura === null) return;
      e.preventDefault(); e.stopImmediatePropagation(); clearTimeout(digito);
      if (destino && !document.querySelector('dialog[open]')) destino(lectura); else sinDestino();
      return;
    }
    if (e.key.length !== 1 || e.ctrlKey || e.altKey || e.metaKey) { r.sigue(ahora); return; }
    if (r.tecla(e.key, ahora) > 1) { e.preventDefault(); e.stopImmediatePropagation(); clearTimeout(digito); return; }
    // La primera cifra puede ser un atajo («3» = tercer medicamento) o el principio de una lectura: se espera a saberlo.
    if (/^[0-9]$/.test(e.key) && !e.repeat) {
      e.preventDefault(); e.stopImmediatePropagation(); clearTimeout(digito);
      const tecla = e.key;
      digito = setTimeout(() => window.dispatchEvent(new CustomEvent('spd:cifra', { detail: tecla })), PAUSA_LECTOR_MS + 10);
    }
  };
  window.addEventListener('keydown', alPulsar, true);
  return () => { clearTimeout(digito); window.removeEventListener('keydown', alPulsar, true); };
}
