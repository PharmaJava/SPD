/** Foco al abrir un diálogo. */

const EDITABLES = 'input:not([type=hidden]):not([type=checkbox]):not([type=radio]):not([type=file]):not([type=button]):not([type=submit]):not([disabled]):not([readonly]), select:not([disabled]), textarea:not([disabled]):not([readonly])';

/**
 * Lleva el foco al primer campo que se pueda escribir del cuerpo y, si no hay ninguno, al propio diálogo. NUNCA a un botón:
 * `showModal()` lo dejaría en el primero (la X, o uno que confirma algo) y un Intro de más —también el que añade el lector de
 * códigos— lo pulsaría.
 */
export function enfocarDialogo(dialogo: HTMLElement, cuerpo: Element | null): void {
  const campo = [...(cuerpo?.querySelectorAll<HTMLElement>(EDITABLES) ?? [])].find(e => e.offsetParent !== null);
  (campo ?? dialogo).focus({ preventScroll: !campo });
}
