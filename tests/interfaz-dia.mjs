// Recorrido «Un día de trabajo» con Chromium contra el backend de Rust (src-tauri/dev-servidor):
//   Hoy dice a quién le toca · «Preparar» propone el día siguiente al último blíster · el lector sin el foco en un campo no
//   marca alvéolos, no pulsa botones y se comprueba igual · cinco cajas seguidas entran sin tocar el teclado · una caja que no
//   es de sus tratamientos no se guarda sola y la siguiente no la pisa · la medida de la sala se recuerda y se dice de qué hora
//   es · un blíster validado ya no se reabre al ir a «Preparar» · el buscador abre el lote y el medicamento.
//
//   npm run build:interfaz && node tests/interfaz-dia.mjs
//   SPD_CAPTURAS=capturas/rust/dia (por defecto)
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5221), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5222);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'dia-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/dia'); mkdirSync(CAP, { recursive: true });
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
const masDias = (iso, n) => new Date(Date.parse(iso + 'T00:00:00Z') + n * 86400000).toISOString().slice(0, 10);
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' },
  titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN }, contrasena: PASS,
  momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Cena', hora: '21:00' }] });
await llamarApi('desbloquear', PASS);
await api('iniciarSesion', (await api('listarUsuarios'))[0].id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', provincia: 'Ejemplo', rgpdContacto: 'datos@farmacia.invalid' });
const [DES, CEN] = (await api('listarMomentos')).map(m => m.id);
const CNS = ['600001', '600002', '600003', '600004', '600005'];
for (const [i, cn] of [...CNS, '600009'].entries())
  await api('guardarMedicamento', { cn, nombre: `${i === 5 ? 'Ajenol' : 'Pruebina' + 'ABCDE'[i]} 10 mg 30 comprimidos`, principiosActivos: i === 5 ? 'Ajenol' : 'Pruebina' + 'ABCDE'[i], unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo', spdAptitud: 'apto', spdMotivo: 'Prueba' }, true);
const alta = async (nombre, apellido1, dniNie, cns, conCajas) => {
  const p = await api('guardarPaciente', { nombre, apellido1, dniNie, necesitaBraille: false, letraGrande: false });
  for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, p.id, { nombre: `${nombre} ${apellido1}`, dniNie, calidad: 'paciente' });
  for (const cn of cns) {
    const t = await api('guardarTratamiento', { pacienteId: p.id, principioActivo: 'Pruebina' + 'ABCDE'[CNS.indexOf(cn)], cnPreferente: cn, emblistable: true });
    await api('guardarPauta', t.id, { vigenteDesde: HOY, origen: 'receta', origenDetalle: 'Receta inventada', patron: 'diario', dosis: [{ momentoId: cn === '600002' ? CEN : DES, unidades: 1 }] });
    if (conCajas) await api('registrarEnvase', { pacienteId: p.id, tratamientoId: t.id, cn, lote: 'L' + cn.slice(-1) + p.id, caducidad: CAD, unidades: 30 });
  }
  return p;
};
const ana = await alta('Ana', 'Prado', '11111111H', ['600001', '600002'], true);
await api('guardarSalud', { pacienteId: ana.id, tipo: 'alergia', descripcion: 'Penicilina inventada', vigente: true });
const luis = await alta('Luis', 'Campo', '22222222J', ['600001', '600002'], true);
const eva = await alta('Eva', 'Ríos', '33333333P', CNS, false);
// El blíster de Ana, de hoy y siete días, ya está hecho y validado.
const hecho = await api('crearPreparacion', { pacienteId: ana.id, desde: HOY, dias: 7, fechaPreparacion: HOY, temperatura: 21, humedad: 45 });
await api('marcarPreparada', hecho.id); await api('validarPreparacion', hecho.id, {});
await api('guardarAjustes', { lector: { modo: 'teclado', separadorGs: '~' } });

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
  { metodo: 'comprobarCajaLlenado', codigo: 'DOMINIO' },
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
/** El lector: teclas muy seguidas y un Intro, caigan donde caigan. */
const escanear = async (t) => { for (const c of t) await pag.keyboard.press(c === GS ? '~' : c); await pag.keyboard.press('Enter'); };
const sinFoco = () => pag.evaluate(() => document.activeElement?.blur());
const cajasDe = async (id) => (await api('listarEnvases', id)).length;

try {
  await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/`); await pag.waitForSelector('.lateral');

  etapa('Hoy: a quién le toca');
  await pag.waitForSelector('[data-prueba="agenda"]');
  comprobar(/Ana Prado/.test(await texto('agenda')), 'Ana sale en la agenda: su blíster acaba esta semana');
  comprobar(/Sin entregar/.test(await texto('agenda')), 'y dice que está sin entregar, no que le quedan días de algo que aún no tiene');
  await foto('01-hoy');

  etapa('fecha: el día siguiente al último blíster');
  await ir(`/preparar/${ana.id}`); await pag.waitForSelector('[data-prueba="inicio-seguido"]');
  const [, mm, dd] = masDias(HOY, 7).split('-');
  comprobar(await P('inicio-seguido').getAttribute('aria-pressed') === 'true' && new RegExp(`\\b${Number(dd)} `).test(await P('inicio-seguido').innerText()), `propone empezar el ${dd}/${mm}, al acabar el anterior`);
  comprobar(!(await pag.getByRole('button', { name: /^Hoy ·/ }).count()), 'y no ofrece «Hoy», que se solaparía');
  comprobar(/Penicilina inventada/.test(await texto('alergias-preparar')), 'con las alergias junto al nombre');
  await ir(`/preparar/${luis.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar-arriba"]');
  comprobar(!(await P('alergias-preparar').count()), 'quien no tiene alergias no hereda las del anterior');

  etapa('lector: sin el foco en un campo');
  await P('empezar-llenar-arriba').click(); await pag.waitForSelector('[data-prueba="medicamento-en-curso"]');
  await sinFoco(); await escanear(datamatrix('600001', CAD, 'L1' + luis.id, 'S1')); await pag.waitForTimeout(700);
  comprobar(/Caja comprobada/.test(await texto('medicamento-en-curso')), 'por medicamento: la caja se comprueba aunque el campo no tenga el foco');
  comprobar(/^0 de 2/.test(await texto('avance-medicamentos')), 'y el Intro del lector no da el medicamento por completado');
  await foto('02-por-medicamento');
  await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="marcar-siguiente"]');
  await sinFoco(); await escanear(datamatrix('600009', CAD, 'AJENA', 'S2')); await pag.waitForTimeout(500);
  comprobar(/^0 de 14/.test(await texto('total-avance')), 'alvéolo a alvéolo: escanear una caja ajena no marca nada');
  comprobar(await pag.getByText(/NO es una de las que se usan/).isVisible(), 'y avisa de que no es de este blíster');
  await P('marcar-siguiente').click(); await pag.waitForTimeout(350);
  await escanear(datamatrix('600009', CAD, 'AJENA', 'S2')); await pag.waitForTimeout(500);
  comprobar(/^1 de 14/.test(await texto('total-avance')), 'con el foco en «Ya está puesto», el lector no lo pulsa');
  await sinFoco(); await pag.keyboard.press('2'); await pag.waitForTimeout(300);
  comprobar(/PruebinaB|Pruebina B/i.test((await texto('siguiente')).replace(/\s/g, '')), 'la tecla 2 de una persona sigue eligiendo el segundo medicamento');
  await pag.keyboard.press('Enter'); await pag.waitForTimeout(350);
  comprobar(/^2 de 14/.test(await texto('total-avance')), 'y su Intro sigue marcando');

  etapa('sala: se recuerda la medida');
  let v = 0; while (await P('siguiente').count() && v++ < 40) { await P('marcar-siguiente').click(); await pag.waitForTimeout(280); }
  await P('marcar-preparado').click(); await pag.waitForTimeout(300);
  comprobar(await P('temperatura').evaluate(e => e === document.activeElement), 'sin la medida no sigue, y lleva al campo de la temperatura');
  await P('temperatura').fill('22,5'); await P('humedad').fill('48');
  await P('marcar-preparado').click(); await pag.waitForSelector('[data-prueba="validar"]');
  comprobar(await pag.evaluate(() => document.querySelector('.contenido').scrollTop) < 5, 'Validar empieza por arriba');

  etapa('cajas: una tras otra');
  await ir(`/cajas/${eva.id}`); await pag.waitForSelector('[data-prueba="escaneo"]'); await pag.waitForTimeout(400);
  for (const [i, cn] of CNS.entries()) await escanear(datamatrix(cn, CAD, 'NUEVO' + i, 'N' + i));
  for (let i = 0; i < 40 && await cajasDe(eva.id) < 5; i++) await pag.waitForTimeout(200);
  const cajas = await api('listarEnvases', eva.id);
  comprobar(cajas.length === 5 && cajas.every(c => c.tratamientoId), `cinco cajas escaneadas seguidas: ${cajas.length} guardadas, cada una en su tratamiento`);
  await pag.waitForTimeout(500); await foto('03-cinco-cajas');
  await escanear(datamatrix('600009', CAD, 'AJENA', 'S3')); await pag.waitForTimeout(1300);
  comprobar(await cajasDe(eva.id) === 5 && await P('lote').inputValue() === 'AJENA', 'una caja que no es de sus tratamientos no se guarda sola');
  await escanear(datamatrix('600001', CAD, 'OTRA', 'S4')); await pag.waitForTimeout(500);
  comprobar(await P('lote').inputValue() === 'AJENA' && await pag.getByText(/está sin guardar/).isVisible(), 'y la siguiente no la pisa sin decirlo');
  await P('descartar-caja').click(); await escanear(datamatrix('600001', CAD, 'OTRA', 'S4'));
  for (let i = 0; i < 25 && await cajasDe(eva.id) < 6; i++) await pag.waitForTimeout(200);
  comprobar(await cajasDe(eva.id) === 6, 'descartada, la siguiente entra');

  etapa('la medida de la sala en el siguiente blíster');
  await ir(`/preparar/${eva.id}`); await P('empezar-llenar-arriba').click(); await pag.waitForSelector('[data-prueba="temperatura"]');
  comprobar(await P('temperatura').inputValue() === '22,5' && await P('sala-reutilizada').isVisible(), 'trae la última medida y dice a qué hora se anotó');

  etapa('preparar: no reabre el que ya está validado');
  const deLuis = (await api('listarPreparaciones', { pacienteId: luis.id })).find(p => p.estado === 'preparado');
  await ir('/hoy'); await pag.evaluate(id => { sessionStorage.setItem('spd.abrirPreparacion', String(id)); }, deLuis.id);
  await ir(`/preparar/${luis.id}`); await pag.waitForSelector('[data-prueba="validar"]');
  await api('validarPreparacion', deLuis.id, {});
  await ir('/hoy'); await pag.evaluate(id => { sessionStorage.setItem('spd.abrirPreparacion', String(id)); }, deLuis.id);
  await ir(`/preparar/${luis.id}`); await pag.waitForTimeout(600);
  await ir('/hoy'); await ir('/preparar'); await pag.waitForTimeout(500);
  comprobar(/Preparar un blíster/.test(await texto('cabecera-preparar')) && !/Luis/.test(await texto('cabecera-preparar')), '«Preparar» empieza uno nuevo, sin el paciente anterior');

  etapa('buscador');
  const buscar = pag.getByRole('combobox', { name: /Buscar paciente/ });
  await buscar.fill('NUEVO2'); await P('buscar-lote-global').waitFor(); await pag.keyboard.press('Enter'); await pag.waitForTimeout(900);
  comprobar(/#\/blisteres/.test(pag.url()) && /NUEVO2/.test(await pag.locator('#contenido').innerText()) && /Eva Ríos/.test(await pag.locator('#contenido').innerText()), 'busca un lote desde cualquier pantalla');
  await buscar.fill('PruebinaC'); await pag.waitForSelector('[role=option]'); await pag.waitForTimeout(400); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[data-prueba="ficha-med"]').catch(() => {});
  comprobar(/PruebinaC/.test(await texto('ficha-med')), 'y un medicamento abre su ficha, no sólo la pantalla');
  await foto('04-buscador');
} catch (e) { fallos++; console.error('FALLO:', e.message.split('\n').slice(0, 4).join('\n')); await foto('fallo').catch(() => {}); }

const inesperados = fallosApi.filter(f => !esperado(f));
if (inesperados.length) { fallos++; console.error('Respuestas de error inesperadas:'); for (const f of inesperados) console.error('  ', JSON.stringify(f)); }
if (errores.length) { fallos++; console.error('Errores de la página:'); for (const e of errores) console.error('  ', e); }
await navegador.close(); web.close(); await srv.cerrar();
if (!process.env.SPD_CONSERVAR_DATOS) rmSync(DATOS, { recursive: true, force: true });
console.log(fallos ? `\n${fallos} fallos de ${n} comprobaciones` : `\nTodo bien: ${n} comprobaciones`);
process.exit(fallos ? 1 : 0);
