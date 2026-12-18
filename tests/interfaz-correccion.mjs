// Recorrido «corregir un blíster» (2.4) con Chromium contra el backend de Rust (src-tauri/dev-servidor):
//   Blísteres → «Corregir» en un blíster validado: motivo obligatorio · abre la preparación nueva («corrige a …») ·
//   las listas dicen «Sustituido por …» y «Corrige a …» (Blísteres y Hoy) · el nuevo se valida como cualquier otro y su
//   etiqueta lo dice · en Etiqueta y entrega de un blíster ENTREGADO, «Corregir este blíster» pide confirmar la retirada
//   (sus unidades no vuelven a las cajas) · el original anulado no se continúa y enlaza con el que lo sustituye · un
//   técnico no ve el botón.
//
//   npm run build:interfaz && node tests/interfaz-correccion.mjs
//   SPD_CAPTURAS=capturas/rust/correccion (por defecto)
//
// Datos inventados (ningún paciente ni medicamento real).
import http from 'node:http';
import { createRequire } from 'node:module';
import { mkdirSync, mkdtempSync, readFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, extname, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const RAIZ = join(dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(import.meta.url);
process.env.PLAYWRIGHT_BROWSERS_PATH ??= '/opt/pw-browsers';
const { chromium } = require('/opt/node22/lib/node_modules/playwright');
const { arrancarServidorRust } = await import(pathToFileURL(join(RAIZ, 'tests/ayudas/servidor-rust.mjs')).href);

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5211), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5212);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'correccion-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/correccion'); mkdirSync(CAP, { recursive: true });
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
const corto = (idPublico) => 'SPD-' + idPublico.replace(/-/g, '').slice(0, 8).toUpperCase();

// ── datos de partida (por la API) ──
const PIN = '2468', PASS = 'Frase-de-prueba-larga-2026';
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' },
  titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN }, contrasena: PASS,
  momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Cena', hora: '21:00' }] });
await llamarApi('desbloquear', PASS);
const titular = (await api('listarUsuarios'))[0];
await api('iniciarSesion', titular.id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', provincia: 'Ejemplo', telefono: '900 000 000', rgpdContacto: 'datos@farmacia.invalid' });
const tecnico = await api('crearUsuario', { nombre: 'Técnico de Pruebas', iniciales: 'TQ', rol: 'tecnico', pin: '1357' });
const [DES, CEN] = (await api('listarMomentos')).map(m => m.id);
await api('guardarMedicamento', { cn: '600011', nombre: 'Inventadol 500 mg 30 comprimidos', unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo, ranurado' }, true);
const pac = await api('guardarPaciente', { nombre: 'Rosa', apellido1: 'Inventada', dniNie: '11111111H', necesitaBraille: false, letraGrande: false });
for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: 'Rosa Inventada', dniNie: '11111111H', calidad: 'paciente' });
const trat = await api('guardarTratamiento', { pacienteId: pac.id, principioActivo: 'Inventadol', cnPreferente: '600011', emblistable: true });
await api('guardarPauta', trat.id, { vigenteDesde: HOY, origen: 'receta', origenDetalle: 'Receta inventada', patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }, { momentoId: CEN, unidades: 1 }] });
const caja = await api('registrarEnvase', { pacienteId: pac.id, tratamientoId: trat.id, cn: '600011', lote: 'LC1', caducidad: '2028-12-31', unidades: 30 });
if (!caja.ok) throw new Error('caja: ' + JSON.stringify(caja.bloqueos));
const unidadesCaja = async () => (await api('listarEnvases', pac.id)).find(e => e.lote === 'LC1')?.unidadesRestantes;
const validarPorApi = async (id) => { await api('marcarPreparada', id); return api('validarPreparacion', id); };
const original = await api('crearPreparacion', { pacienteId: pac.id, desde: HOY, dias: 7, fechaPreparacion: HOY, temperatura: 22, humedad: 50 });
await validarPorApi(original.id);

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1366, height: 900 }, deviceScaleFactor: 1, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
const pag = await ctx.newPage();
const errores = [];
let paso = 'inicio';
pag.on('pageerror', e => errores.push(`pageerror [${paso}]: ` + e.message));
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push(`console [${paso}]: ` + m.text()); });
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
const foto = async (nombre, completa = false) => { await pag.waitForTimeout(300); await pag.screenshot({ path: join(CAP, nombre + '.png'), fullPage: completa }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
// La fila de un blíster por su código (no por el texto: «Sustituido por …» y «Corrige a …» citan el código de otro).
const filaDe = (idPublico) => P('fila-blister').filter({ has: pag.locator('td.mono', { hasText: corto(idPublico) }) });
const consulta = async () => {
  await ir('/blisteres/consulta'); await pag.waitForSelector('[data-prueba="tabla-blisteres"]');
  if (!(await P('consulta-historico').isChecked())) await P('consulta-historico').check();
  await pag.waitForTimeout(700);
};

try {
  // ───────── 1. Blísteres: «Corregir» un validado ─────────
  etapa('corregir-validado');
  comprobar(await unidadesCaja() === 16, 'al validar el original se descuentan 14 unidades (quedan 16)');
  await consulta();
  comprobar((await P('corregir-fila').count()) === 1, 'el blíster validado ofrece «Corregir»');
  await P('corregir-fila').click(); await pag.waitForSelector('[data-prueba="dialogo-correccion"]');
  const dialogo = await P('dialogo-correccion').innerText();
  comprobar(/nuevo/.test(dialogo) && /anulado/.test(dialogo) && /vuelven a las cajas/.test(dialogo), 'el diálogo explica que se prepara uno nuevo, que éste se anula y que sus unidades vuelven a las cajas');
  comprobar(!(await P('confirmar-retirada').count()), 'sin entregar no pide confirmar la retirada');
  comprobar(await P('confirmar-correccion').isDisabled(), 'sin motivo no se puede corregir');
  await P('motivo-correccion').fill('mal');
  comprobar(await P('confirmar-correccion').isDisabled(), 'con un motivo demasiado corto tampoco');
  await P('motivo-correccion').fill('Alvéolo del jueves con la dosis cambiada (inventado)');
  await foto('01-dialogo-validado');
  await P('confirmar-correccion').click();
  await pag.waitForFunction(() => /corrige a SPD-/.test(document.querySelector('[data-prueba="cabecera-preparar"]')?.textContent ?? ''), null, { timeout: 10000 });
  const lista1 = await api('listarPreparaciones', { pacienteId: pac.id, estado: 'todas' });
  const nueva = lista1.find(p => p.corrigeA === original.id);
  comprobar(!!nueva && nueva.estado === 'borrador', 'se ha creado un borrador que corrige al original');
  comprobar((await P('cabecera-preparar').innerText()).includes(`corrige a ${corto(original.idPublico)}`), 'Preparar abre el nuevo y dice a cuál corrige');
  comprobar(await unidadesCaja() === 30, 'las unidades del original vuelven a la caja');
  const orig = lista1.find(p => p.id === original.id);
  comprobar(orig.estado === 'anulado' && orig.corregidoPor === nueva.id, 'el original queda anulado y enlazado con el nuevo');
  await foto('02-preparar-correccion', true);

  // ───────── 2. Listas: Blísteres y Hoy ─────────
  etapa('listas');
  await consulta();
  const filaOrig = await filaDe(original.idPublico).innerText();
  const filaNueva = await filaDe(nueva.idPublico).innerText();
  comprobar(/Anulado/.test(filaOrig) && filaOrig.includes(`Sustituido por ${corto(nueva.idPublico)}`), 'Blísteres: el original sale «Sustituido por …»');
  comprobar(filaNueva.includes(`Corrige a ${corto(original.idPublico)}`), 'Blísteres: el nuevo sale «Corrige a …»');
  comprobar((await P('corregir-fila').count()) === 0, 'ni el anulado ni el borrador ofrecen «Corregir»');
  await foto('03-blisteres-listas');
  await ir('/hoy'); await pag.waitForSelector('[data-prueba="tablero-hoy"]'); await pag.waitForTimeout(500);
  comprobar((await P('hoy-corrige-a').allInnerTexts()).some(t => t.includes(`Corrige a ${corto(original.idPublico)}`)), 'Hoy: el nuevo sale «Corrige a …» en el tablero');
  await foto('04-hoy');

  // ───────── 3. El nuevo se valida como cualquier otro y su etiqueta lo dice ─────────
  etapa('validar-nuevo');
  await validarPorApi(nueva.id);
  comprobar(await unidadesCaja() === 16, 'al validar el nuevo se descuentan sus unidades');
  const etq = await api('vistaEtiqueta', nueva.id);
  comprobar(etq.imprimible && etq.html.includes(`Corrige al blíster ${corto(original.idPublico)}`), 'la etiqueta del nuevo es imprimible y dice «Corrige al blíster …»');
  const etqOrig = await api('vistaEtiqueta', original.id);
  comprobar(!etqOrig.imprimible && /SUSTITUIDA/.test(etqOrig.html), 'la del original sale anulada y sustituida, y no se imprime');
  await api('registrarEntrega', nueva.id, { entregadoA: 'Rosa Inventada', relacion: 'paciente', documento: '11111111H' });

  // ───────── 4. Etiqueta y entrega de un blíster ENTREGADO: corregir pide la retirada ─────────
  etapa('corregir-entregado');
  await consulta();
  await filaDe(nueva.idPublico).click();
  await pag.waitForSelector('#entregada');
  comprobar((await P('corrige-a').innerText()).includes(corto(original.idPublico)), 'Etiqueta y entrega: dice a qué blíster corrige');
  await P('corregir-blister').click(); await pag.waitForSelector('[data-prueba="dialogo-correccion"]'); await pag.waitForTimeout(400);
  const d2 = await P('dialogo-correccion').innerText();
  comprobar(/ya se entregó/.test(d2) && /Rosa Inventada/.test(d2) && /no se devuelven/.test(d2), 'el diálogo dice que ya se entregó, a quién, y que sus unidades no vuelven');
  await P('motivo-correccion').fill('Lote mal anotado en la caja (inventado)');
  comprobar(await P('confirmar-correccion').isDisabled(), 'sin confirmar la retirada no se puede corregir');
  await P('confirmar-retirada').check();
  await foto('05-dialogo-entregado');
  await P('confirmar-correccion').click();
  await pag.waitForFunction((c) => (document.querySelector('[data-prueba="cabecera-preparar"]')?.textContent ?? '').includes(`corrige a ${c}`), corto(nueva.idPublico), { timeout: 10000 });
  const lista2 = await api('listarPreparaciones', { pacienteId: pac.id, estado: 'todas' });
  const tercera = lista2.find(p => p.corrigeA === nueva.id);
  comprobar(!!tercera && tercera.estado === 'borrador', 'se abre el blíster que corrige al entregado');
  comprobar(lista2.find(p => p.id === nueva.id).estado === 'anulado', 'el entregado queda anulado');
  comprobar(await unidadesCaja() === 16, 'lo entregado no vuelve a la caja (las unidades no se devuelven)');
  const aud = await api('listarAuditoria', { entidad: 'preparacion', entidadId: String(nueva.id) });
  comprobar(aud.some(a => a.accion === 'corregir'), 'la corrección queda en la auditoría del blíster');

  // ───────── 5. El original anulado no se continúa: enlaza con el que lo sustituye ─────────
  etapa('abrir-anulado');
  await consulta();
  await filaDe(original.idPublico).click();
  await pag.waitForSelector('#error-carga');
  comprobar((await pag.locator('#error-carga').innerText()).includes(`lo sustituye el blíster ${corto(nueva.idPublico)}`), 'abrir el original dice quién lo sustituye');
  await P('abrir-sustituto').click();
  await pag.waitForFunction((c) => (document.querySelector('#error-carga')?.textContent ?? '').includes(`lo sustituye el blíster ${c}`), corto(tercera.idPublico), { timeout: 10000 });
  comprobar(true, '«Abrir …» lleva al que lo sustituye, que a su vez está corregido: la cadena se sigue');
  await P('abrir-sustituto').click();
  await pag.waitForFunction((c) => (document.querySelector('[data-prueba="cabecera-preparar"]')?.textContent ?? '').includes(`corrige a ${c}`), corto(nueva.idPublico), { timeout: 10000 });
  comprobar(!(await pag.locator('#error-carga').count()), 'y al final se abre el blíster vigente, sin aviso de anulado');
  await foto('06-original-sustituido');

  // ───────── 6. Un técnico no ve «Corregir» ─────────
  etapa('tecnico');
  await api('validarPreparacion', (await api('marcarPreparada', tercera.id)).id);
  await api('iniciarSesion', tecnico.id, '1357');
  await consulta();
  comprobar((await P('fila-blister').count()) >= 3 && (await P('corregir-fila').count()) === 0, 'con la sesión de un técnico no se ofrece «Corregir»');
  const r = await llamarApi('corregirPreparacion', tercera.id, { motivo: 'Intento de un técnico' });
  comprobar(!r.ok && r.codigo === 'PERMISO', 'y el programa lo rechaza aunque se pida directamente');
} catch (e) {
  fallos++; console.error(`FALLO en «${paso}»:`, e.message.split('\n').slice(0, 4).join(' ')); await pag.screenshot({ path: join(CAP, 'zz-fallo.png'), fullPage: true }).catch(() => {});
}

await pag.waitForTimeout(300);
const inesperados = fallosApi.filter(f => !esperado(f));
if (fallosApi.length) console.log('Respuestas {ok:false}:\n' + fallosApi.map(f => `  ${esperado(f) ? '·' : '✗'} [${f.paso}] ${f.metodo}: ${f.codigo} ${f.error}`).join('\n'));
if (errores.length) console.error('Errores de consola:\n  ' + [...new Set(errores)].join('\n  '));
comprobar(!inesperados.length, 'ninguna respuesta {ok:false} inesperada');
comprobar(!errores.length, 'ningún error de consola');
await navegador.close(); web.close(); await srv.cerrar();
if (!process.env.SPD_CONSERVAR_DATOS) rmSync(DATOS, { recursive: true, force: true });
console.log(`\n${n - fallos}/${n} comprobaciones correctas`);
process.exit(fallos ? 1 : 0);
