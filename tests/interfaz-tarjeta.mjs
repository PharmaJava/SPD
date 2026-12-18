// Recorrido de la TARJETA SEMANAL con Chromium contra el backend de Rust (src-tauri/dev-servidor) y la interfaz
// compilada: logo de la farmacia · tipo de tarjeta con días impresos (la regla bloquea «empieza en el primer día») ·
// calibración por impresora con su hoja · etiquetas de la tarjeta (cabecera, contenido y contenido en A4), sobre la
// tarjeta y como etiqueta adhesiva.
//
//   npm run build:interfaz && node tests/interfaz-tarjeta.mjs
//   SPD_CAPTURAS=capturas/rust/tarjeta (por defecto; ruta relativa a la raíz del proyecto)
//
// Datos inventados (ningún paciente real). Los datos de partida se crean por la API; lo que se comprueba, por pantalla.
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5197), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5198);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'tarjeta-'));
const rutaCap = process.env.SPD_CAPTURAS ?? 'capturas/rust/tarjeta';
const CAP = isAbsolute(rutaCap) ? rutaCap : join(RAIZ, rutaCap); mkdirSync(CAP, { recursive: true });
const DIST = join(RAIZ, 'dist/interfaz');
if (!existsSync(join(DIST, 'index.html'))) { console.error('Falta la interfaz compilada: npm run build:interfaz'); process.exit(2); }

const srv = await arrancarServidorRust({ puerto: PUERTO_API, datos: DATOS, sinRed: true });
const TIPOS = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.map': 'application/json' };
const web = http.createServer((req, res) => {
  if (req.url.startsWith('/api/')) {
    const h = { ...req.headers }; delete h.origin; delete h.referer; h.host = `127.0.0.1:${PUERTO_API}`;
    const p = http.request({ host: '127.0.0.1', port: PUERTO_API, path: req.url, method: req.method, headers: h }, r => { res.writeHead(r.statusCode, r.headers); r.pipe(res); });
    p.on('error', () => { res.writeHead(502); res.end(); }); req.pipe(p); return;
  }
  let f = join(DIST, req.url.split('?')[0] === '/' ? 'index.html' : req.url.split('?')[0]);
  if (!existsSync(f)) f = join(DIST, 'index.html');
  res.writeHead(200, { 'content-type': TIPOS[extname(f)] ?? 'application/octet-stream' }); res.end(readFileSync(f));
}).listen(PUERTO_WEB, '127.0.0.1');

const llamarApi = async (m, ...args) => (await (await fetch(`http://127.0.0.1:${PUERTO_API}/api/${m}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ args }) })).json());
const api = async (m, ...args) => { const j = await llamarApi(m, ...args); if (!j.ok) throw new Error(`${m}: ${j.error}`); return j.datos; };
process.on('uncaughtException', async (e) => { console.error('FALLO al preparar los datos:', e.message); web.close(); await srv.cerrar(); process.exit(1); });

const HOY = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Madrid' }).format(new Date());
const mas = (d, n) => new Date(Date.parse(d + 'T00:00:00Z') + n * 864e5).toISOString().slice(0, 10);

// ── datos de partida (por la API) ──
const PIN = '2468', PASS = 'Frase-de-prueba-larga-2026';
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' },
  titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN }, contrasena: PASS,
  momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Comida', hora: '14:00' }, { nombre: 'Cena', hora: '21:00' }, { nombre: 'Acostarse', hora: '23:00' }] });
await llamarApi('desbloquear', PASS);
const titular = (await api('listarUsuarios'))[0];
await api('iniciarSesion', titular.id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', telefono: '900 000 000', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', provincia: 'Ejemplo', rgpdContacto: 'datos@farmacia.invalid' });
const [DES, , CEN] = (await api('listarMomentos')).map(m => m.id);
await api('guardarMedicamento', { cn: '600001', nombre: 'Metformina Ejemplo 850 mg 30 comprimidos', unidadesEnvase: 30, color: 'blanco', forma: 'oblongo', descripcionFisica: 'Comprimido blanco, oblongo' }, true);
await api('guardarMedicamento', { cn: '600002', nombre: 'Enalapril Ejemplo 10 mg 30 comprimidos', unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo', ranurado: true }, true);
const pac = await api('guardarPaciente', { nombre: 'Uno', apellido1: 'Paciente', apellido2: 'Ficticio', dniNie: '12345678Z', cipAutonomico: 'ZZZZ000000000000', necesitaBraille: false, letraGrande: false });
for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: 'Uno Paciente', dniNie: '12345678Z', calidad: 'paciente' });
const trat = async (pa, cn, dosis) => { const t = await api('guardarTratamiento', { pacienteId: pac.id, principioActivo: pa, cnPreferente: cn, emblistable: true }); await api('guardarPauta', t.id, { vigenteDesde: mas(HOY, -30), origen: 'receta', origenDetalle: 'Receta inventada', patron: 'diario', dosis }); return t; };
const tMet = await trat('Metformina', '600001', [{ momentoId: DES, unidades: 1 }, { momentoId: CEN, unidades: 0.5 }]);
const tEna = await trat('Enalapril', '600002', [{ momentoId: DES, unidades: 1 }]);
for (const [t, cn, lote] of [[tMet, '600001', 'MET-INV-1'], [tEna, '600002', 'ENA-INV-1']]) {
  const r = await api('registrarEnvase', { pacienteId: pac.id, tratamientoId: t.id, cn, lote, caducidad: '2028-05-31', unidades: 30 });
  if (!r.ok) throw new Error(`caja ${cn}: ${JSON.stringify(r.bloqueos)}`);
}

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 1, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
const pag = await ctx.newPage();
const errores = [];
pag.on('pageerror', e => errores.push('pageerror: ' + e.message));
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push('console: ' + m.text()); });
let paso = 'inicio';
const fallosApi = [];
pag.on('response', async r => {
  const m = /\/api\/(\w+)$/.exec(r.url()); if (!m) return;
  try { const j = await r.json(); if (!j.ok) fallosApi.push({ paso, metodo: m[1], codigo: j.codigo ?? '', error: j.error }); } catch { fallosApi.push({ paso, metodo: m[1], codigo: 'HTTP ' + r.status(), error: 'respuesta sin JSON' }); }
});
const ESPERADOS = [
  { metodo: 'listarImpresoras', codigo: 'NO_IMPLEMENTADO' },
  { metodo: 'estadoActualizaciones', codigo: 'NO_IMPLEMENTADO' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre) => {
  await pag.evaluate(() => document.querySelector('.contenido')?.scrollTo(0, 0));
  const alto = await pag.evaluate(() => Math.min(4000, (document.querySelector('.contenido')?.scrollHeight ?? 900) + 80));
  await pag.setViewportSize({ width: 1280, height: Math.max(900, alto) });
  await pag.waitForTimeout(500); await pag.screenshot({ path: join(CAP, nombre + '.png') });
  await pag.setViewportSize({ width: 1280, height: 900 });
};
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
const textoVista = async () => (await pag.frameLocator('iframe').first().locator('body').innerText().catch(() => ''));

try {
  etapa('entrar');
  await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/`);
  await pag.getByRole('button', { name: /Titular de Pruebas/ }).first().click().catch(() => {});
  const pin = pag.getByLabel(/PIN/).first();
  if (await pin.isVisible().catch(() => false)) { await pin.fill(PIN); await pag.keyboard.press('Enter'); }
  await pag.waitForTimeout(800);

  // ───────── logo ─────────
  etapa('logo');
  await ir('/ajustes/farmacia'); await P('logo-farmacia').waitFor();
  await P('logo-fichero').setInputFiles(join(RAIZ, 'tests/ayudas/logo-farmacia-pruebas.png'));
  await P('logo-vista').waitFor({ timeout: 5000 }).catch(() => {});
  comprobar(await P('logo-vista').isVisible(), 'el logo subido se ve en Ajustes → Farmacia');
  await foto('01-logo');

  // ───────── tipo de tarjeta y regla de los días impresos ─────────
  etapa('tipo');
  await ir('/ajustes/blister'); await P('configurar-tipo').click();
  await P('editor-tipo-blister').waitFor();
  comprobar(await P('dias-impresos').isChecked(), 'la tarjeta de partida trae los días impresos');
  await pag.getByLabel('Filas del blíster').selectOption('cronologico');
  await pag.waitForTimeout(300);
  comprobar(await pag.getByText('La disposición no encaja con la tarjeta').isVisible(), 'con días impresos y «primer día» se explica por qué no');
  comprobar(await P('guardar-blister').isDisabled(), '… y no se puede guardar');
  await foto('02-tipo-bloqueado');
  await pag.getByLabel('Filas del blíster').selectOption('convencional');
  await pag.getByLabel('Lote del material de la tarjeta en uso').fill('TB-INVENTADO-01');
  await pag.waitForTimeout(400);
  comprobar(await P('guardar-blister').isEnabled(), 'con «días fijos de la semana» se puede guardar');
  await P('guardar-blister').click(); await pag.waitForTimeout(600);
  const aj = await api('obtenerAjustes');
  comprobar(aj.tipoBlister?.loteMaterial === 'TB-INVENTADO-01' && aj.inicioDia === 'convencional', 'tipo y disposición guardados juntos');
  const salto = await llamarApi('guardarAjustes', { inicioDia: 'cronologico' });
  comprobar(!salto.ok && salto.codigo === 'DISPOSICION_TARJETA', 'el programa también lo rechaza sin pasar por la pantalla');
  await foto('03-tipo-guardado');

  // ───────── calibración ─────────
  etapa('calibracion');
  await ir('/ajustes/impresoras'); await P('calibracion-tarjeta').waitFor();
  await pag.getByLabel('Mover a la derecha (mm)').fill('1.5');
  await pag.getByLabel('Mover hacia abajo (mm)').fill('-0.5');
  await P('ver-hoja-calibracion').click();
  await pag.waitForFunction(() => !!document.querySelector('iframe'), null, { timeout: 8000 });
  await pag.waitForTimeout(800);
  comprobar((await textoVista()).includes('Escala 100'), 'la hoja de calibración trae sus instrucciones');
  await P('guardar-calibracion').click(); await pag.waitForTimeout(500);
  comprobar((await api('obtenerAjustes')).calibracionTarjeta?.['']?.dxMm === 1.5, 'calibración guardada para la impresora predeterminada');
  await foto('04-calibracion');

  // ───────── preparación validada ─────────
  etapa('preparacion');
  const prep = await api('crearPreparacion', { pacienteId: pac.id, desde: HOY, dias: 7, fechaPreparacion: HOY });
  await api('marcarPreparada', prep.id); await api('validarPreparacion', prep.id, {});
  await pag.evaluate((id) => sessionStorage.setItem('spd.abrirPreparacion', String(id)), prep.id);
  await ir(`/preparar/${pac.id}`);
  await P('plantilla-etiqueta').waitFor({ timeout: 15000 });

  etapa('cabecera');
  await P('plantilla-etiqueta').selectOption('tarjeta_cabecera');
  await P('impresion-tarjeta').waitFor();
  await pag.waitForTimeout(1500);
  let t = await textoVista();
  comprobar(t.includes('Paciente Ficticio, Uno'), 'la cabecera lleva «Apellidos, Nombre»');
  comprobar(t.includes('ZZZZ000000000000') && t.includes('900 000 000') && t.includes('TB-INVENTADO-01'), 'tarjeta sanitaria, teléfono y lote de la tarjeta');
  comprobar(!t.includes('12345678Z'), 'el DNI no sale en la cabecera');
  comprobar(await pag.locator('[data-prueba="resumen-tarjeta"]').innerText().then(s => s.includes('210×297')), 'sobre la tarjeta: papel A4');
  await foto('05-cabecera-sobre-tarjeta');
  await P('adhesiva').check(); await pag.waitForTimeout(1200);
  comprobar(await pag.locator('[data-prueba="resumen-tarjeta"]').innerText().then(s => /papel 190×88/.test(s)), 'adhesiva: papel del tamaño de la zona');
  await foto('06-cabecera-adhesiva');

  etapa('contenido');
  await P('plantilla-etiqueta').selectOption('tarjeta_contenido');
  await pag.waitForTimeout(1500);
  t = await textoVista();
  comprobar(t.includes('MET-INV-1') && t.includes('ENA-INV-1'), 'el contenido lleva los lotes');
  comprobar(t.includes('1-0-0,5-0') && t.includes('05/28'), 'posología con medias y caducidad MM/AA');
  await foto('07-contenido');
  await P('plantilla-etiqueta').selectOption('contenido_a4');
  await pag.waitForTimeout(1500);
  comprobar((await textoVista()).includes('MET-INV-1'), 'la tabla de contenido también en A4');
  await foto('08-contenido-a4');
  await P('plantilla-etiqueta').selectOption('estandar');
  await P('impresion-etiqueta').waitFor();
  comprobar(true, 'se vuelve a la etiqueta de siempre');
} catch (e) {
  fallos++; console.error('  ✗ el recorrido se interrumpió en', paso + ':', e.message);
  await pag.screenshot({ path: join(CAP, 'error.png') }).catch(() => {});
}

const inesperados = fallosApi.filter(f => !esperado(f));
for (const f of inesperados) console.log('  · ', `[${f.paso}] ${f.metodo}: ${f.codigo} ${f.error}`);
comprobar(inesperados.length === 0, 'ninguna respuesta {ok:false} inesperada');
for (const e of errores) console.log('  · ', e);
comprobar(errores.length === 0, 'ningún error de consola');
console.log(`\n${n - fallos}/${n} comprobaciones correctas`);
await navegador.close(); web.close(); await srv.cerrar();
rmSync(DATOS, { recursive: true, force: true });
process.exit(fallos ? 1 : 0);
