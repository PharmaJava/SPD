// Mesa de luz con Chromium: la cuadrícula sale a tamaño real (a una escala de px/mm dada se mide en el DOM), con el
// giro y el espejo de la calibración, encendiendo sólo las celdas del paso. El dibujo lo calcula el dominio
// (`dibujoMesaLuz`, servido por el backend de Rust) y llega a la mesa por el canal, como en el programa.
//
//   npm run build:interfaz && node tests/mesa-luz.mjs
//   SPD_CAPTURAS=capturas/rust/mesa-luz (por defecto; ruta relativa a la raíz del proyecto)
import http from 'node:http';
import { createRequire } from 'node:module';
import { mkdirSync, mkdtempSync, readFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, extname, dirname, isAbsolute } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const RAIZ = join(dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(import.meta.url);
process.env.PLAYWRIGHT_BROWSERS_PATH ??= '/opt/pw-browsers';
const { chromium } = require('/opt/node22/lib/node_modules/playwright');
const { arrancarServidorRust } = await import(pathToFileURL(join(RAIZ, 'tests/ayudas/servidor-rust.mjs')).href);

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5199), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5200);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'mesa-'));
const rutaCap = process.env.SPD_CAPTURAS ?? 'capturas/rust/mesa-luz';
const CAP = isAbsolute(rutaCap) ? rutaCap : join(RAIZ, rutaCap); mkdirSync(CAP, { recursive: true });
const DIST = join(RAIZ, 'dist/interfaz');
if (!existsSync(join(DIST, 'index.html'))) { console.error('Falta la interfaz compilada: npm run build:interfaz'); process.exit(2); }

const srv = await arrancarServidorRust({ puerto: PUERTO_API, datos: DATOS, sinRed: true });
const TIPOS = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' };
const web = http.createServer((req, res) => {
  let f = join(DIST, req.url.split('?')[0] === '/' ? 'index.html' : req.url.split('?')[0]);
  if (!existsSync(f)) f = join(DIST, 'index.html');
  res.writeHead(200, { 'content-type': TIPOS[extname(f)] ?? 'application/octet-stream' }); res.end(readFileSync(f));
}).listen(PUERTO_WEB, '127.0.0.1');
const api = async (m, ...args) => (await (await fetch(`http://127.0.0.1:${PUERTO_API}/api/${m}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ args }) })).json());

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const cerca = (a, b, tol = 0.6) => Math.abs(a - b) <= tol;

const constantes = await api('constantesDominio');
const tipo = constantes.datos.tipoBlisterDePartida;
const caz = tipo.cazoleta;
const celdas = [{ fila: 0, columna: 0, cantidad: '1' }, { fila: 2, columna: 3, cantidad: '½' }, { fila: 6, columna: 1, cantidad: '1½' }];
const dib = await api('dibujoMesaLuz', tipo, celdas);
comprobar(dib.ok && dib.datos.encendidos === 3, 'el dominio dibuja la cuadrícula con 3 celdas encendidas');
const mala = await api('dibujoMesaLuz', tipo, [{ fila: 7, columna: 0, cantidad: '1' }]);
comprobar(!mala.ok, 'una celda que no existe no se dibuja');

const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 2 });
const errores = [];
const K = 4;   // px CSS por mm para la prueba
const calibrar = (c) => ctx.addInitScript((c) => { for (let i = 0; i < localStorage.length; i++) { const k = localStorage.key(i); if (k?.startsWith('spd.mesaLuz.')) localStorage.removeItem(k); } localStorage.setItem(`spd.mesaLuz.${screen.width}x${screen.height}@${Math.round(devicePixelRatio * 100) / 100}`, JSON.stringify(c)); }, c);
await calibrar({ pxPorMm: K, dxPx: 30, dyPx: 40, rotacion: 0, espejo: false });

const mesa = await ctx.newPage();
mesa.on('pageerror', e => errores.push(e.message)); mesa.on('console', m => { if (m.type() === 'error') errores.push(m.text()); });
await mesa.goto(`http://127.0.0.1:${PUERTO_WEB}/#/mesa-luz`);
await mesa.waitForSelector('[data-prueba="mesa-luz"]');
comprobar(await mesa.locator('text=Esperando la cuadrícula').isVisible(), 'sin dibujo, la mesa espera (no inventa nada)');
const emisor = await ctx.newPage();
await emisor.goto(`http://127.0.0.1:${PUERTO_WEB}/#/mesa-luz?emisor`);
const enviar = (m) => emisor.evaluate((m) => { const c = new BroadcastChannel('spd-mesa-luz'); c.postMessage(m); c.close(); }, m);
await enviar({ tipo: 'dibujo', dibujo: dib.datos, rotulo: 'Tarjeta 1' });
await mesa.waitForSelector('[data-prueba="cuadricula"]');
await mesa.waitForTimeout(300);

const caja = (f, c) => mesa.locator(`.alveolo[data-fila="${f}"][data-columna="${c}"]`).boundingBox();
let b = await caja(0, 0);
comprobar(cerca(b.width, caz.anchoAlveoloMm * K) && cerca(b.height, caz.altoAlveoloMm * K), `un alvéolo mide ${caz.anchoAlveoloMm}×${caz.altoAlveoloMm} mm a ${K} px/mm (${b.width}×${b.height} px)`);
comprobar(cerca(b.x, 30) && cerca(b.y, 40), 'el desplazamiento de la calibración se respeta');
b = await caja(2, 3);
const pasoX = caz.anchoAlveoloMm + caz.separacionXMm, pasoY = caz.altoAlveoloMm + caz.separacionYMm;
comprobar(cerca(b.x, 30 + 3 * pasoX * K) && cerca(b.y, 40 + 2 * pasoY * K), 'la celda (fila 3, columna 4) está donde la pone la separación entre alvéolos');
const g = await mesa.locator('[data-prueba="cuadricula"]').boundingBox();
comprobar(cerca(g.width, dib.datos.anchoMm * K) && cerca(g.height, dib.datos.altoMm * K), `la cuadrícula mide ${dib.datos.anchoMm}×${dib.datos.altoMm} mm`);
const encendidas = await mesa.locator('.alveolo.encendido').allInnerTexts();
comprobar(encendidas.length === 3 && encendidas.join('|') === '1|½|1½', 'sólo se encienden las 3 celdas, con su cantidad');
comprobar(await mesa.locator('.alveolo.encendido[data-fila="2"][data-columna="3"]').count() === 1, 'la celda encendida es la del paso');
const cuerpo = await mesa.locator('body').innerText();
comprobar(!/Paciente|Ficticio|DNI|\d{8}[A-Z]/.test(cuerpo), 'en la mesa no hay ningún dato del paciente');
await mesa.screenshot({ path: join(CAP, '01-mesa-encendida.png') });

// Regla de 100 mm del panel de calibración.
await mesa.keyboard.press('c'); await mesa.waitForSelector('[data-prueba="regla-100"]');
const regla = await mesa.locator('[data-prueba="regla-100"]').boundingBox();
comprobar(cerca(regla.width, 100 * K), `la regla de calibración mide 100 mm (${regla.width} px)`);
await mesa.screenshot({ path: join(CAP, '02-calibracion.png') });
await mesa.keyboard.press('c');

// Error: no se enciende nada y se dice.
await enviar({ tipo: 'error', texto: mala.error });
await mesa.waitForTimeout(200);
comprobar(await mesa.locator('.alveolo.encendido').count() === 0 && await mesa.locator('.error').isVisible(), 'con un error no queda nada encendido y la mesa lo dice');

// Espejo y giro.
await mesa.close();
await calibrar({ pxPorMm: K, dxPx: 0, dyPx: 0, rotacion: 0, espejo: true });
const m2 = await ctx.newPage(); await m2.goto(`http://127.0.0.1:${PUERTO_WEB}/#/mesa-luz`); await m2.waitForSelector('[data-prueba="mesa-luz"]');
await enviar({ tipo: 'dibujo', dibujo: dib.datos, rotulo: 'Tarjeta 1' }); await m2.waitForSelector('[data-prueba="cuadricula"]');
b = await m2.locator('.alveolo[data-fila="0"][data-columna="0"]').boundingBox();
comprobar(cerca(b.x, 3 * pasoX * K), 'en espejo, la primera columna queda a la derecha');
await m2.close();
await calibrar({ pxPorMm: K, dxPx: 0, dyPx: 0, rotacion: 90, espejo: false });
const m3 = await ctx.newPage(); await m3.goto(`http://127.0.0.1:${PUERTO_WEB}/#/mesa-luz`); await m3.waitForSelector('[data-prueba="mesa-luz"]');
await enviar({ tipo: 'dibujo', dibujo: dib.datos, rotulo: 'Tarjeta 1' }); await m3.waitForSelector('[data-prueba="cuadricula"]');
const g3 = await m3.locator('[data-prueba="cuadricula"]').boundingBox();
comprobar(cerca(g3.width, dib.datos.altoMm * K) && cerca(g3.height, dib.datos.anchoMm * K) && cerca(g3.x, 0) && cerca(g3.y, 0), 'girada 90°, la cuadrícula cambia de ancho por alto y no se sale de la pantalla');
const c3 = await m3.locator('.alveolo.encendido').first().boundingBox();
comprobar(cerca(c3.width, caz.altoAlveoloMm * K) && cerca(c3.height, caz.anchoAlveoloMm * K), 'girada, cada alvéolo conserva sus medidas');
await m3.screenshot({ path: join(CAP, '03-mesa-girada.png') });

comprobar(errores.length === 0, 'ningún error de consola' + (errores.length ? ': ' + errores.join(' | ') : ''));
console.log(`\n${n - fallos}/${n} comprobaciones correctas`);
await navegador.close(); web.close(); await srv.cerrar();
rmSync(DATOS, { recursive: true, force: true });
process.exit(fallos ? 1 : 0);
