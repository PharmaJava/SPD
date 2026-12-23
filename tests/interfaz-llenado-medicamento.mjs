// Recorrido «llenado por medicamento» con Chromium contra el backend de Rust (src-tauri/dev-servidor):
//   modo de llenado elegible · omitir un medicamento con motivo · escanear la caja (CN, lote y caducidad) y encender
//   TODOS sus alvéolos con la cantidad · «Medicamento completado» y «Deshacer» · prerrevisión con el total por alvéolo ·
//   validar aceptando la omisión · lo registrado son exactamente las tomas de la pauta con ese lote · «Paciente n/N» en
//   la cabecera · dos blísteres lado a lado en 14 días · Blísteres (consulta, cola por validar, buscar por lote) · albarán.
//
//   npm run build:interfaz && node tests/interfaz-llenado-medicamento.mjs
//   SPD_CAPTURAS=capturas/rust/llenado-medicamento (por defecto)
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5197), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5198);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'llenado-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/llenado-medicamento'); mkdirSync(CAP, { recursive: true });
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
const centro = await api('guardarCentro', { nombre: 'Residencia Las Encinas (inventada)', tipo: 'residencia_mayores' });
const med = (cn, nombre, desc) => api('guardarMedicamento', { cn, nombre, unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: desc }, true);
await med('600001', 'Inventadol 500 mg 30 comprimidos', 'Comprimido blanco, redondo, ranurado');
await med('600002', 'Ficticina 10 mg 30 comprimidos', 'Comprimido blanco, oblongo');
await med('600003', 'Simulanol 5 mg 30 comprimidos', 'Comprimido blanco, pequeño');

const tratamiento = async (pac, pa, cn, dosis, lote) => {
  const t = await api('guardarTratamiento', { pacienteId: pac.id, principioActivo: pa, cnPreferente: cn, emblistable: true });
  await api('guardarPauta', t.id, { vigenteDesde: HOY, origen: 'receta', origenDetalle: 'Receta inventada', patron: 'diario', dosis });
  const r = await api('registrarEnvase', { pacienteId: pac.id, tratamientoId: t.id, cn, lote, caducidad: '2028-12-31', unidades: 30 });
  if (!r.ok) throw new Error('caja: ' + JSON.stringify(r.bloqueos));
  return t;
};
const residente = async (p) => {
  const pac = await api('guardarPaciente', { necesitaBraille: false, letraGrande: false, centroId: centro.id, ...p });
  for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: `${p.nombre} ${p.apellido1}`, dniNie: p.dniNie, calidad: 'paciente' });
  return pac;
};
const elena = await residente({ nombre: 'Elena', apellido1: 'Prado', dniNie: '11111111H', planta: '1', habitacion: '101' });
const tA = await tratamiento(elena, 'Inventadol', '600001', [{ momentoId: DES, unidades: 1 }, { momentoId: CEN, unidades: 0.5 }], 'LA1');
const tB = await tratamiento(elena, 'Ficticina', '600002', [{ momentoId: DES, unidades: 1 }], 'LB1');
const tC = await tratamiento(elena, 'Simulanol', '600003', [{ momentoId: CEN, unidades: 1 }], 'LC1');
const andres = await residente({ nombre: 'Andrés', apellido1: 'Lago', dniNie: '22222222J', planta: '1', habitacion: '102' });
await tratamiento(andres, 'Inventadol', '600001', [{ momentoId: DES, unidades: 1 }], 'LA2');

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
  // La caja equivocada: el dominio dice que no es de este blíster (se prueba con cada medicamento pendiente).
  { paso: 'escanear', metodo: 'comprobarCajaLlenado', codigo: 'DOMINIO' },
  { paso: 'completar', metodo: 'comprobarCajaLlenado', codigo: 'DOMINIO' },
  { paso: 'deshacer', metodo: 'comprobarCajaLlenado', codigo: 'DOMINIO' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre, completa = false) => { await pag.waitForTimeout(300); await pag.screenshot({ path: join(CAP, nombre + '.png'), fullPage: completa }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
const escanear = async (codigo) => { await P('escaneo-medicamento').fill(codigo); await P('escaneo-medicamento').press('Enter'); await pag.waitForTimeout(700); };
const cantidades = async () => (await P('cantidad').allInnerTexts()).map(t => t.trim());

try {
  // ───────── 1. Desde la residencia: «Paciente n/N» ─────────
  etapa('residencia');
  await ir('/residencia'); await pag.waitForSelector('[data-prueba="residencia-centro"]');
  await pag.selectOption('[data-prueba="residencia-centro"]', String(centro.id));
  await P('residencia-desde').fill(HOY); await pag.selectOption('[data-prueba="residencia-dias"]', '7');
  await pag.waitForSelector('[data-prueba="fila-lote"]'); await pag.waitForTimeout(500);
  await P('preparar-siguiente').click(); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1200);
  comprobar(/Paciente 1\/2/.test(await P('posicion-lista').innerText().catch(() => '')), 'la cabecera dice «Paciente 1/2» al venir de la residencia');
  comprobar(/Elena/.test(await P('cabecera-preparar').innerText()) && /Las Encinas/.test(await P('cabecera-preparar').innerText()), 'cabecera con paciente y centro');

  // ───────── 2. Modo por medicamento y omisión ─────────
  etapa('modo');
  await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="modo-medicamento"]');
  await P('modo-medicamento').click(); await pag.waitForSelector(`[data-prueba="tarjeta-med-${tA.id}"]`);
  comprobar(/1 × 7/.test(await P(`resumen-${tA.id}`).innerText()) && /0,5 × 7/.test(await P(`resumen-${tA.id}`).innerText()), `tarjeta con el resumen de la pauta (${await P(`resumen-${tA.id}`).innerText()})`);
  comprobar(/CN 600001/.test(await P(`tarjeta-med-${tA.id}`).innerText()), 'tarjeta con el CN');
  comprobar(await P('medicamento-completado').isDisabled(), 'sin escanear, «Medicamento completado» no se puede pulsar');
  comprobar((await P('cantidad').count()) === 0, 'sin escanear no se enciende ningún alvéolo');
  // Omitir y sustituir salen en el medicamento elegido
  await P(`tarjeta-med-${tC.id}`).getByRole('button').first().click(); await P(`omitir-${tC.id}`).click(); await pag.waitForSelector('[data-prueba="motivo-cambio"]');
  await P('aceptar-cambio').click(); await pag.waitForTimeout(300);
  comprobar(await pag.locator('dialog[open]').count() === 1, 'sin motivo no se omite');
  await P('motivo-cambio').fill('Suspendido por el médico hasta la próxima revisión (inventado)');
  await P('aceptar-cambio').click(); await pag.waitForSelector(`[data-prueba="tarjeta-omitida-${tC.id}"]`); await pag.waitForTimeout(800);
  comprobar(/medicamento saltado \(\*\)/.test(await P(`tarjeta-omitida-${tC.id}`).innerText()), 'el omitido sale marcado «medicamento saltado (*)»');
  comprobar(!(await P(`tarjeta-med-${tC.id}`).count()), 'y ya no hay que llenarlo');
  await foto('01-por-medicamento-inicio', true);

  // ───────── 3. Escanear: la caja equivocada no enciende nada; la buena, todos sus alvéolos ─────────
  etapa('escanear');
  await escanear(datamatrix('600001', '2028-12-31', 'ZZ9', 'S1'));
  comprobar(/NO es una de las que se usan/.test(await pag.locator('.tarjeta').filter({ hasText: 'Mapa del blíster' }).innerText()) && (await P('cantidad').count()) === 0, 'una caja con otro lote no enciende nada y lo dice');
  await escanear(datamatrix('600001', '2028-12-31', 'LA1', 'S2'));
  const luz = await cantidades();
  comprobar(luz.length === 14 && luz.filter(x => x === '1').length === 7 && luz.filter(x => x === '½').length === 7, `la caja buena enciende sus 14 alvéolos con la cantidad (${luz.join(' ')})`);
  comprobar(!(await P('medicamento-completado').isDisabled()), '«Medicamento completado» ya se puede pulsar');
  await foto('02-alveolos-encendidos', true);

  // ───────── 4. Completar, deshacer y volver a completar ─────────
  etapa('completar');
  await P('escaneo-medicamento').press('Enter'); await pag.waitForTimeout(500);   // Intro con el campo vacío = «Medicamento completado»
  comprobar(/Completado/.test(await P(`estado-${tA.id}`).innerText()), 'Intro: Inventadol completado');
  comprobar(/En curso/.test(await P(`estado-${tB.id}`).innerText()), 'y pasa al siguiente');
  etapa('deshacer');
  await P('deshacer-medicamento').click(); await pag.waitForTimeout(400);
  comprobar(/En curso/.test(await P(`estado-${tA.id}`).innerText()) && (await P('cantidad').count()) === 0, 'deshacer: vuelve a estar pendiente y hay que escanear otra vez');
  await escanear(datamatrix('600001', '2028-12-31', 'LA1', 'S3'));
  await P('medicamento-completado').click(); await pag.waitForTimeout(400);
  etapa('completar');
  await P('cargar-ultimos').click(); await pag.waitForSelector('dialog[open]');
  comprobar(/No hay ningún blíster anterior/.test(await pag.locator('dialog[open]').innerText()) && await P('usar-ultimos').isDisabled(), '«Cargar últimos datos» sin blíster anterior: no hay nada que usar');
  await pag.keyboard.press('Escape'); await pag.waitForTimeout(300);
  await escanear(datamatrix('600002', '2028-12-31', 'LB1', 'S4'));
  comprobar((await cantidades()).length === 7, 'Ficticina: 7 alvéolos encendidos');
  await P('medicamento-completado').click(); await pag.waitForSelector('[data-prueba="prerrevision"]');

  // ───────── 5. Prerrevisión ─────────
  etapa('prerrevision');
  const totales = await pag.locator('[data-prueba^="total-0-"]').allInnerTexts();
  const llenos = totales.map(t => t.trim()).filter(Boolean);
  comprobar(llenos.length === 14 && llenos.filter(t => t === '2').length === 7 && llenos.filter(t => t === '½').length === 7, `prerrevisión: desayuno 2 (1 + 1) y cena ½ cada día (${llenos.join(' ')})`);
  comprobar(/Simulanol/.test(await pag.locator('#prerrevision-omitidos').innerText()), 'la prerrevisión dice arriba qué medicamento va omitido');
  await foto('03-prerrevision');
  await P('prerrevision-continuar').click(); await pag.waitForTimeout(400);
  comprobar(!(await P('prerrevision').count()) && await P('temperatura').evaluate(e => e === document.activeElement) && await pag.getByText(/Anota la temperatura y la humedad/).isVisible(), 'sin las condiciones de la sala no se continúa: lo dice y lleva al campo');
  await P('temperatura').fill('22'); await P('humedad').fill('50');
  await P('abrir-prerrevision').click(); await pag.waitForSelector('[data-prueba="prerrevision"]');
  await P('prerrevision-continuar').click(); await pag.waitForSelector('[data-prueba="validar"]', { timeout: 10000 });

  // ───────── 6. Validar: la omisión se acepta expresamente ─────────
  etapa('validar');
  comprobar(/Simulanol/.test(await P('omitidos').innerText()), 'validar enseña el medicamento omitido con su motivo');
  await P('he-comparado').check();
  comprobar(await P('validar').isDisabled(), 'sin aceptar la omisión no se puede validar');
  await P('aceptar-omisiones').check();
  await foto('04-validar-omision', true);
  await P('validar').click(); await pag.waitForSelector('#validada');
  const preps = await api('listarPreparaciones', { pacienteId: elena.id, estado: 'todas' });
  const prep = await api('obtenerPreparacion', preps[0].id);
  const lineas = prep.evaluacion.lineasReparto;
  const deA = lineas.filter(l => l.tratamientoId === tA.id), deB = lineas.filter(l => l.tratamientoId === tB.id), deC = lineas.filter(l => l.tratamientoId === tC.id);
  comprobar(deA.length === 14 && deA.every(l => l.lote === 'LA1') && deA.reduce((s, l) => s + l.unidades, 0) === 10.5, 'Inventadol: 14 tomas (7 × 1 + 7 × ½) con el lote LA1');
  comprobar(deB.length === 7 && deB.every(l => l.lote === 'LB1'), 'Ficticina: 7 tomas con el lote LB1');
  comprobar(deC.length === 0 && prep.evaluacion.omitidos?.[0]?.tratamientoId === tC.id, 'Simulanol: ninguna toma; queda como omitido');
  const aud = await api('listarAuditoria', { entidad: 'preparacion', entidadId: String(preps[0].id) });
  comprobar(aud.some(a => a.accion === 'omitir') && aud.filter(a => a.accion === 'comprobar_caja').length >= 2, 'auditoría: la omisión y la comprobación de cada caja escaneada');

  // ───────── 7. Siguiente paciente (2/2) y dos semanas lado a lado ─────────
  etapa('siguiente');
  await P('siguiente-paciente').click(); await pag.waitForTimeout(1500); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  comprobar(/Paciente 2\/2/.test(await P('posicion-lista').innerText().catch(() => '')) && /Andrés/.test(await P('cabecera-preparar').innerText()), '«Siguiente paciente»: Andrés, 2/2');
  await pag.selectOption('[data-prueba="dias"]', '14'); await pag.waitForTimeout(1500);
  await P('empezar-llenar').click(); await pag.waitForSelector('.mapas-lado');
  const cabeceras = await pag.locator('.mapas-lado h3').allInnerTexts();
  comprobar(cabeceras.length === 2 && cabeceras.every(c => /Del \d\d\/\d\d al \d\d\/\d\d/.test(c)), `14 días: dos blísteres lado a lado con su rango (${cabeceras.join(' | ')})`);
  await foto('05-dos-semanas', true);
  // Lo deja preparado (por la API) para la cola de revisión.
  const pa = await api('crearPreparacion', { pacienteId: andres.id, desde: HOY, dias: 7, fechaPreparacion: HOY, temperatura: 22, humedad: 50 });
  await api('marcarPreparada', pa.id);

  // ───────── 8. Blísteres: consulta, por validar y buscar por lote ─────────
  etapa('blisteres');
  await ir('/blisteres/consulta'); await pag.waitForSelector('[data-prueba="tabla-blisteres"]'); await pag.waitForTimeout(500);
  comprobar((await P('fila-blister').count()) === 2, 'consulta: los dos blísteres (sin histórico)');
  await P('orden-paciente').click(); await pag.waitForTimeout(500);
  comprobar(/Andrés/.test(await P('fila-blister').first().innerText()), 'ordenar por paciente');
  await foto('06-consulta');
  await ir('/blisteres/revision'); await pag.waitForSelector('[data-prueba="tarjeta-cola"]');
  comprobar((await P('tarjeta-cola').count()) === 1 && /Andrés/.test(await P('tarjeta-cola').innerText()), 'por validar: Andrés');
  await foto('07-cola');
  await P('ir-a-validar').click(); await pag.waitForSelector('[data-prueba="validar"]');
  comprobar(/1\/1/.test(await P('posicion-lista').innerText().catch(() => '')), 'desde la cola abre Validar con «Siguiente paciente (1/1)»');
  await ir('/blisteres/lote'); await pag.waitForSelector('[data-prueba="buscar-lote"]');
  await P('buscar-lote').fill('la-1'); await P('buscar-lote-boton').click(); await pag.waitForSelector('[data-prueba="resultado-lote"]');
  comprobar(/Elena/.test(await P('tabla-lote').innerText()) && /LA1/.test(await P('resultado-lote').innerText()), 'buscar por lote (escrito de otra forma): el blíster de Elena y su caja');
  await foto('08-buscar-lote');
  const auditLote = await api('listarAuditoria', { entidad: 'lote' });
  comprobar(auditLote.some(a => a.accion === 'buscar'), 'la búsqueda por lote queda auditada');

  // ───────── 9. Albarán de la entrega al centro ─────────
  etapa('albaran');
  await api('entregarLoteResidencia', { centroId: centro.id, desde: HOY, dias: 7, preparacionIds: [preps[0].id], recoge: { nombre: 'Recepción (inventada)', relacion: 'residencia', documento: '00000000T', confirmarNoAutorizado: true } });
  await ir('/residencia'); await pag.waitForSelector('[data-prueba="residencia-centro"]');
  await pag.selectOption('[data-prueba="residencia-centro"]', String(centro.id)); await pag.waitForSelector('[data-prueba="albaranes"]');
  await P('albaranes').getByRole('button', { name: 'Albarán' }).click(); await pag.waitForSelector('iframe[title="Albarán de entrega"]');
  const alb = await pag.locator('iframe[title="Albarán de entrega"]').getAttribute('srcdoc');
  comprobar(/Elena/.test(alb) && /Sello del centro/.test(alb) && /Firma de quien recoge/.test(alb) && !/\bSPD\b/.test(alb.replace(/<style[\s\S]*?<\/style>/g, '')), 'albarán con los blísteres, firma y sello, sin la marca del programa');
  await foto('09-albaran');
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
