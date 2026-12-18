// Recorrido «Añadir otra caja durante la preparación» (2.4) con Chromium contra el backend de Rust (src-tauri/dev-servidor):
//   Revisar: faltan unidades → «Añadir otra caja» (texto con paréntesis) sin salir de la preparación → reparto con los dos
//   lotes · Llenar alvéolo a alvéolo: «Se ha acabado la caja» → recuento real con motivo (auditado) → caja nueva por
//   DataMatrix → lo marcado que cambia de lote vuelve a pendiente y se avisa; lo demás se conserva · el mapa numera las cajas
//   · etiqueta y hoja con los dos lotes · ya preparado: bloqueado y explicado · Llenar por medicamento: tras añadir la caja
//   se escanea cada una y sólo se encienden sus alvéolos.
//
//   npm run build:interfaz && node tests/interfaz-otra-caja.mjs
//   SPD_CAPTURAS=capturas/rust/otra-caja (por defecto)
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
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'otra-caja-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/otra-caja'); mkdirSync(CAP, { recursive: true });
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
const dcGS1 = (d) => { let s = 0; [...d].reverse().forEach((c, i) => { s += Number(c) * (i % 2 === 0 ? 3 : 1); }); return (10 - (s % 10)) % 10; };
const GS = '\x1d';
const gtin = (cn) => { const b = '0847000' + cn; return b + dcGS1(b); };
const aammdd = (iso) => iso.slice(2, 4) + iso.slice(5, 7) + iso.slice(8, 10);
const datamatrix = (cn, cad, lote, serie) => `01${gtin(cn)}17${aammdd(cad)}10${lote}${GS}21${serie}`;
const legible = (cn, cad, lote, serie) => `(01)${gtin(cn)}(17)${aammdd(cad)}(10)${lote}(21)${serie}`;
const CAD = '2028-12-31';

// ── datos de partida (por la API) ──
const PIN = '2468', PASS = 'Frase-de-prueba-larga-2026';
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' },
  titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN }, contrasena: PASS,
  momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Cena', hora: '21:00' }] });
await llamarApi('desbloquear', PASS);
const titular = (await api('listarUsuarios'))[0];
await api('iniciarSesion', titular.id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', provincia: 'Ejemplo', rgpdContacto: 'datos@farmacia.invalid' });
const [DES, CEN] = (await api('listarMomentos')).map(m => m.id);
const med = (cn, nombre, desc) => api('guardarMedicamento', { cn, nombre, unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: desc }, true);
await med('600001', 'Inventadol 500 mg 30 comprimidos', 'Comprimido blanco, redondo, ranurado');
await med('600002', 'Ficticina 10 mg 30 comprimidos', 'Comprimido blanco, oblongo');

const tratamiento = async (pac, pa, cn, dosis, lote, unidades = 30) => {
  const t = await api('guardarTratamiento', { pacienteId: pac.id, principioActivo: pa, cnPreferente: cn, emblistable: true });
  await api('guardarPauta', t.id, { vigenteDesde: HOY, origen: 'receta', origenDetalle: 'Receta inventada', patron: 'diario', dosis });
  const r = await api('registrarEnvase', { pacienteId: pac.id, tratamientoId: t.id, cn, lote, caducidad: CAD, unidades });
  if (!r.ok) throw new Error('caja: ' + JSON.stringify(r.bloqueos));
  return { ...t, envaseId: r.envaseId };
};
const paciente = async (p) => {
  const pac = await api('guardarPaciente', { necesitaBraille: false, letraGrande: false, ...p });
  for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: `${p.nombre} ${p.apellido1}`, dniNie: p.dniNie, calidad: 'paciente' });
  return pac;
};
// Elena: la caja de Inventadol sólo tiene 3 (faltan 4 para la semana).
const elena = await paciente({ nombre: 'Elena', apellido1: 'Prado', dniNie: '11111111H' });
const eA = await tratamiento(elena, 'Inventadol', '600001', [{ momentoId: DES, unidades: 1 }], 'LA1', 3);
await tratamiento(elena, 'Ficticina', '600002', [{ momentoId: CEN, unidades: 1 }], 'LB1');
// Andrés: el programa cree que su caja tiene 30, pero de verdad tenía 3.
const andres = await paciente({ nombre: 'Andrés', apellido1: 'Lago', dniNie: '22222222J' });
const aA = await tratamiento(andres, 'Inventadol', '600001', [{ momentoId: DES, unidades: 1 }], 'LA3');
await tratamiento(andres, 'Ficticina', '600002', [{ momentoId: CEN, unidades: 1 }], 'LB3');
// Berta: lo mismo, llenando por medicamento.
const berta = await paciente({ nombre: 'Berta', apellido1: 'Ríos', dniNie: '33333333P' });
const bA = await tratamiento(berta, 'Inventadol', '600001', [{ momentoId: DES, unidades: 1 }], 'LA5');
await tratamiento(berta, 'Ficticina', '600002', [{ momentoId: CEN, unidades: 1 }], 'LB5');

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
  // Al escanear por medicamento se prueba la caja con cada medicamento pendiente: el que no es, dice que no.
  { paso: 'por-medicamento', metodo: 'comprobarCajaLlenado', codigo: 'DOMINIO' },
  // El recuento que sube lo rechaza el programa (sólo se corrige a la baja).
  { paso: 'alveolo', metodo: 'ajustarUnidadesEnvase', codigo: 'VALIDACION' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre, completa = false) => { await pag.waitForTimeout(300); await pag.screenshot({ path: join(CAP, nombre + '.png'), fullPage: completa }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
const dialogo = () => pag.locator('dialog[open]');
const texto = async (s) => (await P(s).innerText().catch(() => '')).replace(/\s+/g, ' ');
const cantidades = async () => (await P('cantidad').allInnerTexts()).map(t => t.trim());
const escanearMed = async (codigo) => { await P('escaneo-medicamento').fill(codigo); await P('escaneo-medicamento').press('Enter'); await pag.waitForTimeout(800); };
/** Rellena la caja nueva en el diálogo (lector o texto con paréntesis) y la guarda. */
const cajaNueva = async (codigo, unidades = '30') => {
  await P('otra-caja-escaneo').fill(codigo); await P('otra-caja-escaneo').press('Enter'); await pag.waitForTimeout(500);
  await P('otra-caja-unidades').fill(unidades); await pag.waitForTimeout(900);
  await P('otra-caja-guardar').click();
  await pag.waitForSelector('[data-prueba="aviso-otra-caja"]', { timeout: 10000 }); await pag.waitForTimeout(800);
};
const recuento = async (reales, motivo) => {
  await pag.waitForSelector('[data-prueba="recuento-no-coincide"]');
  await P('recuento-no-coincide').check(); await P('unidades-reales').fill(reales); await P('motivo-recuento').fill(motivo);
  await P('seguir-recuento').click(); await pag.waitForSelector('[data-prueba="otra-caja-escaneo"]');
};
const auditoriaEnvase = async (id) => api('listarAuditoria', { entidad: 'envase', entidadId: String(id) });

try {
  // ───────── 1. Revisar: faltan unidades → añadir otra caja sin salir ─────────
  etapa('revisar');
  await ir(`/preparar/${elena.id}`); await pag.waitForSelector('[data-prueba="veredicto-revisar"]'); await pag.waitForTimeout(800);
  comprobar(/no se puede preparar/i.test(await texto('veredicto-revisar')), 'con la caja corta no se puede preparar');
  comprobar(await P(`otra-caja-revisar-${eA.id}`).count() === 1, 'junto a «faltan unidades» sale «Añadir otra caja»');
  await P(`otra-caja-revisar-${eA.id}`).click(); await pag.waitForSelector('[data-prueba="otra-caja-escaneo"]');
  comprobar(/Añadir otra caja de Inventadol/.test(await dialogo().innerText()), 'el diálogo es de ese medicamento (y no pide recuento en Revisar)');
  // Lote y caducidad obligatorios: sin lote no se guarda.
  await P('otra-caja-cn').fill('600001'); await P('otra-caja-caducidad').fill('12/2028'); await P('otra-caja-unidades').fill('30'); await pag.waitForTimeout(600);
  comprobar(await P('otra-caja-guardar').isDisabled(), 'sin lote no se puede guardar la caja');
  await foto('01-revisar-otra-caja');
  await cajaNueva(legible('600001', CAD, 'LA2', 'S-E2'));
  comprobar(/se puede preparar/i.test(await texto('veredicto-revisar')) && !/no se puede/i.test(await texto('veredicto-revisar')), 'con la caja nueva ya se puede preparar');
  const mapaE = await texto('cajas-mapa');
  comprobar(/Inventadol/.test(mapaE) && /LA1/.test(mapaE) && /LA2/.test(mapaE), `el mapa numera las dos cajas de Inventadol (${mapaE})`);
  comprobar(await P('caja-n').count() >= 7, 'cada alvéolo de Inventadol dice con qué caja va');
  const cajasE = await api('listarEnvases', elena.id);
  const nuevaE = cajasE.find(c => c.lote === 'LA2');
  comprobar(nuevaE?.tratamientoId === eA.id && nuevaE?.origenLectura === 'datamatrix', 'la caja nueva queda en ese tratamiento, leída del código');
  await foto('02-revisar-dos-lotes', true);

  // ───────── 2. Llenar alvéolo a alvéolo: se acaba la caja a mitad ─────────
  etapa('alveolo');
  await ir(`/preparar/${andres.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1000);
  await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="modo-alveolo"]');
  await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="marcar-siguiente"]');
  await P(`leyenda-${aA.id}`).click(); await pag.waitForTimeout(300);
  for (let i = 0; i < 4; i++) { await P('marcar-siguiente').click(); await pag.waitForTimeout(350); }
  comprobar(/^4 de 14/.test(await texto('total-avance')), `marcados 4 desayunos de Inventadol (${await texto('total-avance')})`);
  await P('otra-caja').click(); await pag.waitForSelector('[data-prueba="recuento-programa"]');
  comprobar((await texto('recuento-programa')) === '30', 'el diálogo enseña lo que cuenta el programa (30)');
  // Sólo baja: más de lo que cuenta el programa se rechaza (lo dice el programa).
  await P('recuento-no-coincide').check(); await P('unidades-reales').fill('31'); await P('motivo-recuento').fill('Recuento al llenar');
  await P('seguir-recuento').click(); await pag.waitForTimeout(600);
  comprobar(/no puede tener|a la baja/.test(await dialogo().innerText()), 'el recuento no puede subir');
  await foto('03-recuento');
  await P('unidades-reales').fill('3'); await P('motivo-recuento').fill('Al llenar sólo quedaban 3 comprimidos en la caja');
  await P('seguir-recuento').click(); await pag.waitForSelector('[data-prueba="otra-caja-escaneo"]');
  await cajaNueva(datamatrix('600001', CAD, 'LA4', 'S-A4'));
  const reab = await texto('reabiertos');
  comprobar(/1/.test(reab) && /ahora va con otra caja/.test(reab) && /lote LA4/.test(reab), `el alvéolo que cambia de lote vuelve a pendiente y se dice con qué caja va (${reab.slice(0, 160)})`);
  comprobar(/^3 de 14/.test(await texto('total-avance')), `los 3 que siguen con la caja LA3 se conservan (${await texto('total-avance')})`);
  comprobar(await pag.locator('.alveolo.revisar').count() === 1, 'el mapa marca el alvéolo que hay que comprobar');
  comprobar(/LA3/.test(await texto('cajas-mapa')) && /LA4/.test(await texto('cajas-mapa')), 'el mapa enseña las dos cajas de Inventadol');
  comprobar(/lote <?LA4|lote LA4/.test(await texto('siguiente')), `el siguiente alvéolo va con la caja nueva (${await texto('siguiente')})`);
  const audA = await auditoriaEnvase(aA.envaseId);
  const ajuste = audA.find(a => a.accion === 'modificar');
  // (El antes/después exacto lo comprueban las pruebas del servicio; aquí, que está y con su motivo.)
  comprobar(!!ajuste && /recuento real/i.test(ajuste.motivo ?? '') && /sólo quedaban 3/.test(ajuste.motivo ?? ''), `el recuento queda auditado con su motivo (${ajuste?.motivo})`);
  await foto('04-alveolo-reabierto', true);

  // Se termina (por la API se comprueba el reparto) y se marca como preparado.
  await P('reabiertos-entendido').click();
  await P('temperatura').fill('22'); await P('humedad').fill('50');
  await P('marcar-preparado').click(); await pag.waitForSelector('[data-prueba="confirmar-completo"]');
  await P('confirmar-completo').click(); await pag.waitForSelector('[data-prueba="paso-validar"]'); await pag.waitForTimeout(1500);
  const prepA = (await api('listarPreparaciones', { pacienteId: andres.id, estado: 'todas' }))[0];
  const evA = (await api('obtenerPreparacion', prepA.id)).evaluacion;
  const lotesA = evA.lineasReparto.filter(l => l.tratamientoId === aA.id);
  comprobar(lotesA.filter(l => l.lote === 'LA3').length === 3 && lotesA.filter(l => l.lote === 'LA4').length === 4, 'reparto guardado: 3 tomas de LA3 y 4 de LA4');
  const et = await api('vistaEtiqueta', prepA.id);
  const hoja = await api('vistaHojaPaciente', prepA.id);
  comprobar(/LA3/.test(et.html) && /LA4/.test(et.html), 'la etiqueta lleva los dos lotes');
  comprobar(/LA3/.test(hoja.html) && /LA4/.test(hoja.html), 'la hoja del paciente lleva los dos lotes');

  // Ya preparado: el reparto está congelado.
  etapa('preparado');
  await P('paso-llenar').click(); await pag.waitForSelector('[data-prueba="otra-caja"]'); await pag.waitForTimeout(500);
  await P('otra-caja').click(); await pag.waitForTimeout(400);
  comprobar(/congelado/.test(await texto('aviso-otra-caja')) && await dialogo().count() === 0, 'con el blíster ya preparado no se añade otra caja: se explica por qué');
  await foto('05-preparado-bloqueado');

  // ───────── 3. Llenar por medicamento: tras añadir la caja se escanea cada una ─────────
  etapa('por-medicamento');
  await ir(`/preparar/${berta.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1000);
  await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="modo-medicamento"]');
  await P('modo-medicamento').click(); await pag.waitForSelector(`[data-prueba="tarjeta-med-${bA.id}"]`);
  await escanearMed(datamatrix('600001', CAD, 'LA5', 'S-B5'));
  comprobar((await cantidades()).length === 7, 'la caja LA5 enciende los 7 desayunos');
  await P('otra-caja').click(); await recuento('3', 'Sólo quedaban 3 al repartir');
  await cajaNueva(datamatrix('600001', CAD, 'LA6', 'S-B6'));
  comprobar((await cantidades()).length === 0, 'tras añadir la caja no hay nada encendido: hay que escanear');
  comprobar(/2 cajas/.test(await texto(`tarjeta-med-${bA.id}`)) && /LA5/.test(await texto(`tarjeta-med-${bA.id}`)) && /LA6/.test(await texto(`tarjeta-med-${bA.id}`)), 'la tarjeta del medicamento dice sus dos cajas');
  await escanearMed(datamatrix('600001', CAD, 'LA5', 'S-B5'));
  comprobar((await cantidades()).length === 3, 'la caja anterior enciende sólo sus 3 alvéolos');
  await foto('06-por-medicamento-caja-anterior', true);
  await P('medicamento-completado').click(); await pag.waitForTimeout(500);
  await escanearMed(datamatrix('600001', CAD, 'LA6', 'S-B6'));
  comprobar((await cantidades()).length === 4, 'la caja nueva enciende sólo los otros 4');
  await P('medicamento-completado').click(); await pag.waitForTimeout(500);
  comprobar(/Completado/.test(await texto(`estado-${bA.id}`)), 'Inventadol completado con las dos cajas');
  await foto('07-por-medicamento-completado', true);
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
