/** Guardado del llenado a medias (lib/llenado-guardado.ts): agrupa, no manda dos a la vez y no pierde lo último al salir. */
import { test, mock } from 'node:test';
import assert from 'node:assert/strict';
import type { GuardarLlenadoParams, LlenadoEnCurso, Resultado } from '../src/servicios/api.ts';
import { ESPERA_MS, GuardaLlenado, type DatosLlenado } from '../src/interfaz/lib/llenado-guardado.ts';
import { cuandoSeGuardo } from '../src/interfaz/pantallas/preparacion/util.ts';

const datos = (...hechos: string[]): DatosLlenado => ({ preparacionId: 1, huella: 'v1:a', avance: { hechos, lineasHechas: [], pila: [], verificaciones: [] } });
type R = Resultado<LlenadoEnCurso | null>;
/** Backend de mentira: cada llamada espera a que se le responda. */
function servicio() {
  const llamadas: { p: GuardarLlenadoParams; responder: (r: R) => void }[] = [];
  const guarda = new GuardaLlenado(p => new Promise<R>(responder => { llamadas.push({ p, responder }); }));
  const bien = (id = 7): R => ({ ok: true, datos: { id } as LlenadoEnCurso });
  return { guarda, llamadas, bien };
}
const respirar = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };

test('lo primero se guarda al momento; lo que viene seguido se agrupa y nunca hay dos llamadas a la vez', async () => {
  mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 1_000_000 });
  try {
    const { guarda, llamadas, bien } = servicio();
    guarda.anotar('k', datos('a'));
    assert.equal(llamadas.length, 1);
    guarda.anotar('k', datos('a', 'b')); guarda.anotar('k', datos('a', 'b', 'c'));
    mock.timers.tick(ESPERA_MS * 2);
    assert.equal(llamadas.length, 1, 'con una en marcha no sale otra');
    llamadas[0].responder(bien()); await respirar(); mock.timers.tick(ESPERA_MS); await respirar();
    assert.equal(llamadas.length, 2);
    assert.deepEqual(llamadas[1].p.avance.hechos, ['a', 'b', 'c'], 'sólo lo último');
    assert.equal(llamadas[1].p.llenadoId, 7, 'ya sobre el llenado que devolvió la primera');
    llamadas[1].responder(bien()); await respirar();
    guarda.anotar('k', datos('a', 'b', 'c')); mock.timers.tick(ESPERA_MS * 2); await respirar();
    assert.equal(llamadas.length, 2, 'lo mismo no se vuelve a mandar');
    // Pasada la espera, otra vez al momento; y justo después, a esperar su turno aunque la anterior ya haya terminado.
    guarda.anotar('k', datos('a')); assert.equal(llamadas.length, 3);
    llamadas[2].responder(bien()); await respirar();
    guarda.anotar('k', datos()); await respirar(); assert.equal(llamadas.length, 3);
    mock.timers.tick(ESPERA_MS); assert.equal(llamadas.length, 4);
  } finally { mock.timers.reset(); }
});

test('vaciar guarda lo pendiente sin esperar y dice si no se ha podido; lo que falla se reintenta', async () => {
  const { guarda, llamadas, bien } = servicio();
  const errores: (string | null)[] = []; guarda.alCambiar = e => errores.push(e?.codigo ?? null);
  guarda.anotar('k', datos('a')); guarda.anotar('k', datos('a', 'b'));
  const v = guarda.vaciar();
  llamadas[0].responder(bien()); await respirar();
  assert.equal(llamadas.length, 2, 'lo que esperaba turno sale ya');
  llamadas[1].responder({ ok: false, codigo: 'REPARTO_CAMBIADO', error: 'Ya no es el reparto' });
  assert.deepEqual(await v, { codigo: 'REPARTO_CAMBIADO', texto: 'Ya no es el reparto' });
  const otra = guarda.vaciar(); await respirar();
  assert.equal(llamadas.length, 3, 'se reintenta lo que falló');
  assert.deepEqual(llamadas[2].p.avance.hechos, ['a', 'b']);
  llamadas[2].responder(bien());
  assert.equal(await otra, null);
  assert.deepEqual(errores, [null, 'REPARTO_CAMBIADO', null]);
});

test('al terminar la sesión se guarda lo último y se olvida todo: hay que volver a recuperarlo y comprobarlo', async () => {
  const { guarda, llamadas, bien } = servicio();
  guarda.anotar('k', datos('a')); guarda.anotar('k', datos('a', 'b'));
  const fin = guarda.terminar();
  llamadas[0].responder(bien()); await respirar(); llamadas[1].responder(bien()); await fin;
  assert.deepEqual(llamadas[1].p.avance.hechos, ['a', 'b']);
  assert.equal(guarda.conoce('k'), undefined);
  // Un guardado atascado no retiene el bloqueo, y si responde después ya no cuenta.
  mock.timers.enable({ apis: ['setTimeout', 'Date'], now: Date.now() + 5000 });
  try {
    guarda.anotar('k', datos('x')); const t = guarda.terminar(); await respirar(); mock.timers.tick(2000); await t;
    llamadas[2].responder(bien(99)); await respirar();
    assert.equal(guarda.conoce('k'), undefined);
  } finally { mock.timers.reset(); }
});

test('se dice la hora y, si no es de hoy, el día', () => {
  const d = new Date(2026, 10, 2, 11, 42);
  assert.equal(cuandoSeGuardo(d.toISOString(), new Date(2026, 10, 2, 18, 0)), 'a las 11:42');
  assert.equal(cuandoSeGuardo(d.toISOString(), new Date(2026, 10, 3, 8, 0)), 'el 02/11/2026 a las 11:42');
});

test('todo lo que cambia quién está delante espera antes a que se guarde el llenado', async () => {
  const { readFileSync } = await import('node:fs');
  const t = readFileSync('src/interfaz/api.ts', 'utf8');
  for (const m of ['bloquear', 'cerrarSesion', 'iniciarSesion', 'desbloquear', 'desbloquearConSistema']) assert.match(t, new RegExp(`CAMBIAN_SESION = new Set\\(\\[[^\\]]*'${m}'`), m);
  assert.match(t, /CAMBIAN_SESION\.has\(String\(metodo\)\)\s*\?\s*alCambiarSesion\(\)\.catch\(\(\) => \{\}\)\.then\(\(\) => llamar\(/);
});
