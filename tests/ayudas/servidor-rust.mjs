// Arranca el servidor de desarrollo de Rust (src-tauri/dev-servidor) para los recorridos con Chromium.
// Compila el binario con cargo (respeta CARGO_TARGET_DIR) y espera a que /salud responda.
import { spawn, spawnSync } from 'node:child_process';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const RAIZ = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const MANIFIESTO = join(RAIZ, 'src-tauri', 'Cargo.toml');

/** Ruta del binario ya compilado (compila si hace falta). */
export function compilarServidorRust() {
  const r = spawnSync('cargo', ['build', '--quiet', '--manifest-path', MANIFIESTO, '-p', 'spd-dev-servidor', '--bin', 'spd-dev-servidor', '--message-format', 'json'], { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (r.status !== 0) throw new Error('No compila spd-dev-servidor:\n' + r.stderr);
  for (const linea of r.stdout.split('\n').reverse()) {
    try { const m = JSON.parse(linea); if (m.reason === 'compiler-artifact' && m.target?.name === 'spd-dev-servidor' && m.executable) return m.executable; } catch { /* no es JSON */ }
  }
  throw new Error('cargo no dijo dónde está el binario de spd-dev-servidor');
}

/** Arranca el servidor en 127.0.0.1:`puerto` con datos en `datos`. Devuelve { cerrar, salida }. */
export async function arrancarServidorRust({ puerto, datos, sinRed = false }) {
  const bin = compilarServidorRust();
  const env = { ...process.env, SPD_DEV_PUERTO: String(puerto), SPD_DATOS: datos, ...(sinRed ? { SPD_DEV_SIN_RED: '1' } : {}) };
  const hijo = spawn(bin, [], { env, stdio: ['ignore', 'pipe', 'pipe'] });
  let salida = '';
  hijo.stdout.on('data', d => { salida += d; }); hijo.stderr.on('data', d => { salida += d; });
  const limite = Date.now() + 20000;
  for (;;) {
    if (hijo.exitCode !== null) throw new Error('El servidor de Rust terminó al arrancar:\n' + salida);
    try { const r = await fetch(`http://127.0.0.1:${puerto}/salud`); if (r.ok) break; } catch { /* aún no escucha */ }
    if (Date.now() > limite) { hijo.kill(); throw new Error('El servidor de Rust no respondió en 20 s:\n' + salida); }
    await new Promise(r => setTimeout(r, 100));
  }
  return {
    salida: () => salida,
    cerrar: () => new Promise(r => { if (hijo.exitCode !== null) return r(undefined); hijo.once('exit', () => r(undefined)); hijo.kill(); }),
  };
}
