// Recorrido «un día de farmacia» con Chromium contra el backend de Rust (src-tauri/dev-servidor) y la interfaz compilada.
// Cubre lo que no cubren interfaz-rust.mjs, interfaz-u1.mjs e interfaz-u2.mjs:
//   varios pacientes y una residencia · búsqueda (sin acentos) · pautas no diarias (días de la semana, cada N días,
//   ciclos y medias pastillas) · medicación «aparte» · caja que se acaba y caja que caduca a mitad del periodo ·
//   lector con separador configurado · lote/medicamento equivocado al llenar · alerta de calidad · alergia ·
//   técnico frente a titular · validación con errores · entrega · cambio de pauta y fin de tratamiento con un blíster
//   ya hecho · auditoría · modo oscuro · solo teclado · ventana de 1024×700 · bloqueo por inactividad.
//
//   npm run build:interfaz && node tests/interfaz-farmacia.mjs
//   SPD_CAPTURAS=capturas/rust/farmacia (por defecto)
//
// Datos inventados (ningún paciente real). Los datos de partida se crean por la API (como interfaz-u2.mjs); lo que se
// comprueba se hace por pantalla. Recoge los errores de consola y los {ok:false} del backend: los no esperados fallan.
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5193), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5194);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'farmacia-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/farmacia'); mkdirSync(CAP, { recursive: true });
const DIST = join(RAIZ, 'dist/interfaz');
if (!existsSync(join(DIST, 'index.html'))) { console.error('Falta la interfaz compilada: npm run build:interfaz'); process.exit(2); }

// ── backend de Rust + servidor estático con proxy /api (sin Origin, Host local, como Vite) ──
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
// Si falla la preparación de los datos, se cierra el servidor (si no, se queda escuchando en el puerto).
process.on('uncaughtException', async (e) => { console.error('FALLO al preparar los datos:', e.message); web.close(); await srv.cerrar(); process.exit(1); });

// ── fechas (relativas a hoy: el recorrido vale cualquier día) ──
// «Hoy» en hora de Madrid, como lo fecha el servidor (y como lo ve un equipo en España).
const HOY = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Madrid' }).format(new Date());
const mas = (d, n) => new Date(Date.parse(d + 'T00:00:00Z') + n * 864e5).toISOString().slice(0, 10);
const diaSemana = (d) => { const x = new Date(d + 'T00:00:00Z').getUTCDay(); return x === 0 ? 7 : x; };   // 1 = lunes … 7 = domingo

// ── DataMatrix inventados ──
const dcGS1 = (d) => { let s = 0; [...d].reverse().forEach((c, i) => { s += Number(c) * (i % 2 === 0 ? 3 : 1); }); return (10 - (s % 10)) % 10; };
const GS = '\x1d';
const gtin = (cn) => { const b = '0847000' + cn; return b + dcGS1(b); };
const aammdd = (iso) => iso.slice(2, 4) + iso.slice(5, 7) + iso.slice(8, 10);
const datamatrix = (cn, cad, lote, serie, sep = GS) => `01${gtin(cn)}17${aammdd(cad)}10${lote}${sep}21${serie}`;

// ── datos de partida (por la API) ──
const PIN = '2468', PIN_TEC = '1357', PASS = 'Frase-de-prueba-larga-2026';
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' },
  titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN }, contrasena: PASS,
  momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Comida', hora: '14:00' }, { nombre: 'Cena', hora: '21:00' }, { nombre: 'Acostarse', hora: '23:00' }] });
await llamarApi('desbloquear', PASS);
const titular = (await api('listarUsuarios'))[0];
await api('iniciarSesion', titular.id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', provincia: 'Ejemplo', rgpdContacto: 'datos@farmacia.invalid' });
const tecnico = await api('crearUsuario', { nombre: 'Técnica de Pruebas', iniciales: 'TC', rol: 'tecnico', pin: PIN_TEC });
const [DES, COM, CEN] = (await api('listarMomentos')).map(m => m.id);
const centro = await api('guardarCentro', { nombre: 'Residencia El Pinar (inventada)', tipo: 'residencia_mayores' });

const medicamento = (cn, nombre, unidades, extra = {}) => api('guardarMedicamento', { cn, nombre, unidadesEnvase: unidades, color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo', ...extra }, true);
await medicamento('600001', 'Metformina Ejemplo 850 mg 30 comprimidos', 30);
await medicamento('600002', 'Enalapril Ejemplo 10 mg 30 comprimidos', 30, { ranurado: true });
await medicamento('600003', 'Furosemida Ejemplo 40 mg 30 comprimidos', 30, { ranurado: true });
await medicamento('600004', 'Alendronato Ejemplo 70 mg 4 comprimidos', 4);
await medicamento('600005', 'Prednisona Ejemplo 5 mg 30 comprimidos', 30);
await medicamento('600006', 'Amoxicilina Ejemplo 500 mg 30 cápsulas', 30, { forma: 'oblongo', descripcionFisica: 'Cápsula blanca' });
await medicamento('600007', 'Insulina Ejemplo 100 UI/ml pluma', 5, { forma: 'cilíndrico', descripcionFisica: 'Pluma precargada' });
await medicamento('600008', 'Omeprazol Ejemplo 20 mg 28 cápsulas', 28, { forma: 'oblongo', descripcionFisica: 'Cápsula blanca' });

const paciente = async (p, firmar = true) => {
  const pac = await api('guardarPaciente', { necesitaBraille: false, letraGrande: false, ...p });
  if (firmar) for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: `${p.nombre} ${p.apellido1}`, dniNie: p.dniNie, calidad: 'paciente' });
  return pac;
};
const tratamiento = async (pacienteId, principioActivo, cn, pauta, extra = {}) => {
  const t = await api('guardarTratamiento', { pacienteId, principioActivo, cnPreferente: cn, emblistable: true, ...extra });
  if (pauta) await api('guardarPauta', t.id, { vigenteDesde: mas(HOY, -30), origen: 'receta', origenDetalle: 'Receta inventada', ...pauta });
  return t;
};
const caja = async (pacienteId, tratamientoId, cn, lote, caducidad, unidades) => {
  const r = await api('registrarEnvase', { pacienteId, tratamientoId, cn, lote, caducidad, unidades });
  if (!r.ok) throw new Error(`caja ${cn}/${lote}: ${JSON.stringify(r.bloqueos)}`);
};

// Paciente 1 (individual): pautas de todo tipo, caja que se acaba, caja que caduca a mitad y medicación aparte.
const ana = await paciente({ nombre: 'Ana', apellido1: 'López', apellido2: 'Pérez', dniNie: '12345678Z', fechaNacimiento: '1936-02-29' });
const tMet = await tratamiento(ana.id, 'Metformina', '600001', { patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }, { momentoId: CEN, unidades: 1 }] });
const tEna = await tratamiento(ana.id, 'Enalapril', '600002', { patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }] });
const tFur = await tratamiento(ana.id, 'Furosemida', '600003', { patron: 'cada_n_dias', cadaNDias: 2, fechaAncla: HOY, dosis: [{ momentoId: DES, unidades: 0.5 }] });
const tAle = await tratamiento(ana.id, 'Alendronato', '600004', { patron: 'dias_semana', diasSemana: [diaSemana(mas(HOY, 2))], dosis: [{ momentoId: DES, unidades: 1 }] });
const tPre = await tratamiento(ana.id, 'Prednisona', '600005', { patron: 'ciclo', cicloOn: 5, cicloOff: 2, fechaAncla: HOY, dosis: [{ momentoId: COM, unidades: 1 }] });
const tIns = await tratamiento(ana.id, 'Insulina', '600007', null, { emblistable: false, motivoNoEmblistable: 'Inyectable: se administra aparte' });
await caja(ana.id, tMet.id, '600001', 'MA1', '2028-12-31', 3);    // se acaba el 2.º día
await caja(ana.id, tMet.id, '600001', 'MA2', '2028-12-31', 30);
await caja(ana.id, tEna.id, '600002', 'EB1', mas(HOY, 3), 30);    // caduca a mitad del periodo
await caja(ana.id, tEna.id, '600002', 'EB2', '2028-06-30', 30);
await caja(ana.id, tFur.id, '600003', 'FU1', '2028-12-31', 30);
await caja(ana.id, tAle.id, '600004', 'AL1', '2028-12-31', 4);
await caja(ana.id, tPre.id, '600005', 'PR1', '2028-12-31', 30);
await caja(ana.id, tIns.id, '600007', 'IN1', '2027-12-31', 5);
// Pacientes 2 y 3 (residencia). José es alérgico a la amoxicilina que tiene pautada.
const jose = await paciente({ nombre: 'José', apellido1: 'Núñez', dniNie: '87654321X', centroId: centro.id, habitacion: '12' });
await api('guardarSalud', { pacienteId: jose.id, tipo: 'alergia', descripcion: 'Amoxicilina', vigente: true });
const tAmo = await tratamiento(jose.id, 'Amoxicilina', '600006', { patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }, { momentoId: CEN, unidades: 1 }] });
await caja(jose.id, tAmo.id, '600006', 'AM1', '2028-12-31', 30);
const tOme = await tratamiento(jose.id, 'Omeprazol', '600008', { patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }] });
await caja(jose.id, tOme.id, '600008', 'OM1', '2028-12-31', 28);
const carmen = await paciente({ nombre: 'Carmen', apellido1: 'Ibáñez', apellido2: 'Güell', dniNie: 'X1234567L', centroId: centro.id, habitacion: '14' }, false);
// Carmen tiene un tratamiento con pauta y NINGUNA caja: no está cubierta (lista, ficha y «Hoy» tienen que decir lo mismo).
await medicamento('600009', 'Atorvastatina Ejemplo 20 mg 28 comprimidos', 28);
await tratamiento(carmen.id, 'Atorvastatina', '600009', { patron: 'diario', dosis: [{ momentoId: CEN, unidades: 1 }] });

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
await ctx.clock.install();   // el reloj corre normal; sirve para adelantarlo en la prueba de inactividad
const pag = await ctx.newPage();
const errores = [];
pag.on('pageerror', e => errores.push('pageerror: ' + e.message));
// `ctx.clock.install()` mete un script en cada marco nuevo; en las vistas previas (iframes srcdoc sin `allow-scripts`, a
// propósito) Chromium lo bloquea y lo anota en la consola. Es de la prueba, no de la aplicación: se ignora sólo ese aviso.
const DE_LA_PRUEBA = /^Blocked script execution in 'about:srcdoc' because the document's frame is sandboxed/;
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text()) && !DE_LA_PRUEBA.test(m.text())) errores.push(`console [${paso}]: ` + m.text()); });
let paso = 'inicio';
const llamadas = [], fallosApi = [];
pag.on('response', async r => {
  const m = /\/api\/(\w+)$/.exec(r.url()); if (!m) return;
  llamadas.push(m[1]);
  try { const j = await r.json(); if (!j.ok) fallosApi.push({ paso, metodo: m[1], codigo: j.codigo ?? '', error: j.error }); } catch { fallosApi.push({ paso, metodo: m[1], codigo: 'HTTP ' + r.status(), error: 'respuesta sin JSON' }); }
});
const ESPERADOS = [
  { metodo: 'listarImpresoras', codigo: 'NO_IMPLEMENTADO' },
  { metodo: 'estadoActualizaciones', codigo: 'NO_IMPLEMENTADO' },
  { paso: 'tecnico', metodo: 'listarAuditoria', codigo: 'SIN_PERMISO' },
  { paso: 'entrega', metodo: 'registrarEntrega', codigo: 'RECOGE_SIN_DOCUMENTO' },
  { paso: 'entrega', metodo: 'registrarEntrega', codigo: 'DOCUMENTO_LETRA_INCORRECTA' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre) => { await pag.evaluate(() => document.querySelector('.contenido')?.scrollTo(0, 0)); await pag.waitForTimeout(300); await pag.screenshot({ path: join(CAP, nombre + '.png') }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(400); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
const cerrarTostadas = async () => { const b = pag.getByRole('button', { name: 'Cerrar todas' }); if (await b.isVisible().catch(() => false)) await b.click(); };
const textoContenido = () => pag.locator('.contenido').innerText();
// Una pantalla no se puede quedar en «Cargando…».
// Llamadas sin respuesta, para que un «Cargando…» atascado diga a qué esperaba.
const vivas = new Map();
pag.on('request', r => { if (r.url().includes('/api/')) vivas.set(r, Date.now()); });
for (const e of ['requestfinished', 'requestfailed']) pag.on(e, r => vivas.delete(r));
const sinCargando = async (donde) => {
  await pag.waitForTimeout(1500);
  const quedan = await pag.locator('.contenido').getByText(/^Cargando/).filter({ visible: true }).count();
  const cual = quedan ? await pag.locator('.contenido').getByText(/^Cargando/).filter({ visible: true }).first().evaluate(e => e.closest('.tarjeta, section')?.innerText.slice(0, 160).replace(/\n/g, ' / ') ?? '') : '';
  if (quedan) console.log('   llamadas sin respuesta:', [...vivas].map(([r, t]) => `${r.url().split('/api/')[1]} ${Date.now() - t} ms`).join(', ') || 'ninguna');
  comprobar(quedan === 0, `${donde}: no se queda en «Cargando…»${cual ? ` (${cual})` : ''}`);
};
// Tras bloquear, el blíster a medias se retoma desde la ficha del paciente → Blísteres → «Abrir».
const abrirBlister = async (pacienteId) => {
  await ir(`/pacientes/${pacienteId}/blisteres`); await pag.waitForSelector('[data-prueba="lista-blisteres"]');
  await P('lista-blisteres').getByRole('button', { name: /^Abrir/ }).first().click(); await pag.waitForTimeout(1500);
};
const entrarComo = async (nombre, pin) => {
  await pag.getByRole('button', { name: 'Bloquear' }).click(); await pag.waitForSelector('text=Programa bloqueado');
  await pag.getByLabel(/Contraseña de la farmacia/).fill(PASS); await pag.keyboard.press('Enter');
  await pag.waitForSelector('text=¿Quién eres?');
  await pag.getByRole('button', { name: new RegExp(nombre) }).click();
  await pag.getByLabel('PIN').fill(pin); await pag.keyboard.press('Enter');
  await pag.waitForSelector('text=¿Quién eres?', { state: 'detached' });
};

try {
  // ───────── 1. Pacientes, residencia y búsqueda ─────────
  etapa('pacientes');
  await ir('/pacientes'); await pag.waitForSelector('table.tabla');
  comprobar(await pag.locator('table.tabla tbody tr').count() === 3, 'la lista enseña los tres pacientes');
  await pag.selectOption('#f-pac-centro', String(centro.id)); await pag.waitForTimeout(500);
  comprobar(await pag.locator('table.tabla tbody tr').count() === 2, 'filtrar por la residencia deja sus dos residentes');
  comprobar((await pag.locator('table.tabla tbody').innerText()).includes('· 12'), 'la lista enseña la habitación');
  await pag.selectOption('#f-pac-centro', ''); await pag.waitForTimeout(300);
  await pag.fill('#f-pac-texto', 'ibanez'); await pag.waitForTimeout(600);
  comprobar((await pag.locator('table.tabla tbody').innerText()).includes('Ibáñez'), 'buscar «ibanez» (sin tilde) encuentra a Carmen Ibáñez');
  await pag.fill('#f-pac-texto', 'NUÑEZ'); await pag.waitForTimeout(600);
  comprobar((await pag.locator('table.tabla tbody tr').count()) === 1 && (await pag.locator('table.tabla tbody').innerText()).includes('Núñez'), 'buscar en mayúsculas encuentra a José Núñez');
  await pag.fill('#f-pac-texto', '12345678Z'); await pag.waitForTimeout(600);
  comprobar((await pag.locator('table.tabla tbody').innerText()).includes('López'), 'buscar por DNI encuentra a Ana López');
  await foto('01-pacientes-busqueda');
  // Cobertura coherente entre lista, ficha y «Hoy» (Carmen: tratamiento sin cajas).
  await pag.fill('#f-pac-texto', 'Carmen'); await pag.waitForTimeout(600);
  const filaCarmen = await pag.locator('table.tabla tbody tr').first().innerText();
  await ir(`/pacientes/${carmen.id}`); await pag.waitForSelector('h1:has-text("Carmen")'); await pag.waitForTimeout(600);
  const fichaCarmen = await textoContenido();
  comprobar(/Sin cobertura/i.test(fichaCarmen), 'la ficha de Carmen (tratamiento sin cajas) dice «Sin cobertura»');
  comprobar(/Sin cobertura/i.test(filaCarmen), `y la lista de pacientes dice lo mismo (${filaCarmen.replace(/\s+/g, ' ')})`);
  const panel0 = await api('panelHoy');
  comprobar(panel0.cifras.pacientesSinCobertura >= 1 && panel0.tareas.some(t => t.tipo === 'cobertura_baja' && t.pacienteId === carmen.id), '«Hoy» la cuenta como paciente sin cobertura');
  await ir('/pacientes'); await pag.waitForSelector('table.tabla');
  // Buscador global de la barra (atajo «/»)
  await pag.locator('body').click({ position: { x: 5, y: 5 } }).catch(() => {});
  await pag.keyboard.press('/'); await pag.keyboard.type('lopez'); await pag.waitForSelector('#res-global [role=option]');
  comprobar((await pag.locator('#res-global').innerText()).includes('Ana López'), 'el buscador de la barra encuentra a Ana López sin tilde');
  await pag.keyboard.press('Enter'); await pag.waitForSelector('h1:has-text("Ana López")');
  comprobar(pag.url().includes(`/pacientes/${ana.id}`), 'Intro en el buscador abre la ficha');
  // Intro sin esperar a los resultados de lo último escrito: abre la ficha de lo escrito, no la de la búsqueda anterior.
  await pag.waitForTimeout(1000); await pag.getByRole('combobox', { name: 'Buscar paciente, medicamento o lote' }).focus(); await pag.keyboard.type('carmen'); await pag.waitForSelector('#res-global [role=option]');
  await pag.keyboard.press('Control+A'); await pag.keyboard.type('jose'); await pag.keyboard.press('Enter');
  await pag.waitForSelector('h1:has-text("José")', { timeout: 5000 }).catch(() => {});
  comprobar(pag.url().includes(`/pacientes/${jose.id}`), 'Intro inmediato en el buscador abre la ficha de lo escrito («jose»), no la de la búsqueda anterior');
  await sinCargando('ficha del paciente');

  // ───────── 2. Pautas no diarias, medias pastillas y aparte en la ficha ─────────
  etapa('pautas');
  await ir(`/pacientes/${ana.id}/tratamiento`); await pag.waitForSelector('.pauta-texto');
  const tratamientosTxt = await textoContenido();
  comprobar(/Furosemida[\s\S]*cada 2 días/i.test(tratamientosTxt), 'Furosemida se lee «cada 2 días»');
  comprobar(/0,5 desayuno/.test(await pag.locator('article.tratamiento').filter({ hasText: 'Furosemida' }).locator('.pauta-texto').innerText()), 'Furosemida enseña la media pastilla («0,5 desayuno»)');
  comprobar(/Prednisona[\s\S]*descanso/i.test(tratamientosTxt), 'Prednisona enseña los días de descanso del ciclo');
  comprobar(/Insulina[\s\S]*Va aparte del blíster/.test(tratamientosTxt), 'la insulina sale como «Va aparte del blíster»');
  await foto('02-tratamientos-pautas');

  // ───────── 3. Lector con separador configurado ─────────
  etapa('lector');
  await ir('/ajustes/lector'); await pag.getByLabel(/Carácter que sustituye al separador/).fill('~');
  await pag.getByRole('button', { name: /^Guardar/ }).first().click(); await pag.waitForTimeout(600); await cerrarTostadas();
  await ir('/cajas'); await pag.waitForSelector('#busca-paciente');
  // Se escribe y se pulsa Intro en cuanto sale la lista (la de antes de escribir): tiene que elegir a Ana, no al primero
  // de la lista anterior. En la 2.0.0 la caja acababa en la ficha de otro paciente.
  await pag.fill('#busca-paciente', 'Ana López'); await pag.waitForSelector('[role=option]'); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[data-prueba="paciente-elegido"]');
  comprobar((await P('paciente-elegido').innerText()).includes('Ana López'), `Intro rápido en «¿De quién es la caja?» elige a Ana López (${(await P('paciente-elegido').innerText()).split('\n')[0]})`);
  // El lector manda «~» en vez de GS y un espacio de sufijo.
  await P('escaneo').fill(datamatrix('600005', '2028-12-31', 'PR2', 'SERIEPR2', '~') + ' '); await pag.keyboard.press('Enter');
  // Leída entera, de su tratamiento y sin avisos: se guarda sola.
  await pag.waitForSelector('#exito', { timeout: 8000 }).catch(() => {});
  comprobar(/PR2\b/.test(await pag.locator('#exito').innerText().catch(() => '')), 'con el separador «~» configurado, el lote se lee bien y la caja se guarda (no la da por ambigua)');
  await foto('03-caja-separador');
  comprobar((await P('entradas-hoy').innerText().catch(() => '')).includes('PR2'), 'la caja leída con separador aparece en «Entradas de hoy»');
  const cajasAna = await api('listarEnvases', ana.id);
  const pr2 = cajasAna.find(e => e.lote?.startsWith('PR2'));
  if (!pr2) for (const q of [ana, jose, carmen]) console.log('   cajas', q.id, (await api('listarEnvases', q.id, true)).map(e => e.lote + '/' + e.numeroSerie + '/' + e.estado).join(' '));
  comprobar(pr2 && pr2.lote === 'PR2' && pr2.numeroSerie === 'SERIEPR2', `la caja se guarda con lote «PR2» y serie «SERIEPR2» (${pr2?.lote}/${pr2?.numeroSerie})`);
  // Alerta de calidad sobre esa caja: la siguiente lectura del mismo lote bloquea.
  await api('importarAlertaCalidad', { referencia: 'ALERTA-INVENTADA-1', cn: '600005', lote: 'PR3', descripcion: 'Retirada inventada para la prueba' });
  await P('escaneo').fill(datamatrix('600005', '2028-12-31', 'PR3', 'SERIEPR3', '~')); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[data-prueba="resumen-envase"]'); await pag.waitForTimeout(800);
  comprobar(await P('guardar').isDisabled() && /alerta/i.test(await textoContenido()), 'una caja de un lote con alerta de calidad no se puede guardar');
  await foto('04-caja-alerta');
  await ir('/ajustes/lector'); await pag.getByLabel(/Carácter que sustituye al separador/).fill('');
  await pag.getByRole('button', { name: /^Guardar/ }).first().click(); await pag.waitForTimeout(600); await cerrarTostadas();

  // ───────── 4. Preparar: caja que se acaba, caja que caduca, aparte, ciclo y semanal ─────────
  etapa('preparar');
  await ir(`/preparar/${ana.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  await pag.selectOption('[data-prueba="dias"]', '7'); await pag.waitForTimeout(1500);
  const hoyBtn = pag.getByRole('button', { name: /^Hoy ·/ });
  if (await hoyBtn.isVisible().catch(() => false)) { await hoyBtn.click(); await pag.waitForTimeout(1500); }
  const revisar = await textoContenido();
  comprobar(/EB1/.test(revisar) && /caduca/i.test(revisar), 'avisa de que la caja EB1 caduca a mitad del periodo y no se usa');
  comprobar(/Insulina/.test(revisar), 'la insulina sale como medicación aparte');
  await foto('05-revisar');
  // Lo que la pantalla enseña tiene que cuadrar con lo que calcula el programa.
  const ev = await api('evaluarPreparacion', { pacienteId: ana.id, desde: HOY, dias: 7, fechaPreparacion: HOY });
  const tomasDe = (id) => ev.tomas.filter(t => t.tratamientoId === id);
  comprobar(tomasDe(tFur.id).length === 4 && tomasDe(tFur.id).every(t => t.unidades === 0.5), 'furosemida: 4 medias pastillas en 7 días (cada 2 días)');
  comprobar(tomasDe(tAle.id).length === 1 && tomasDe(tAle.id)[0].fecha === mas(HOY, 2), 'alendronato: una sola toma semanal, el día que toca');
  comprobar(tomasDe(tPre.id).length === 5, 'prednisona: ciclo 5 de toma y 2 de descanso');
  comprobar(ev.aparte.some(a => a.tratamientoId === tIns.id) && !ev.tomas.some(t => t.tratamientoId === tIns.id), 'la insulina no entra en el blíster');
  comprobar(ev.validable, 'Ana se puede preparar (sin bloqueos): ' + JSON.stringify(ev.bloqueos.map(b => b.codigo)));
  const ocupadas = await pag.locator('[data-prueba="mapa"], .mapa').first().innerText().catch(() => '');
  void ocupadas;

  // ───────── 5. Llenar: caja equivocada ─────────
  etapa('llenar');
  await P('empezar-llenar').click(); await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="siguiente"]');
  // Lote de otra caja del blíster pero de OTRO medicamento (mismo lote y caducidad que MA2): no puede darse por buena.
  await P('escaneo-llenar').fill(datamatrix('600099', '2028-12-31', 'MA2', 'OTRA1')); await pag.keyboard.press('Enter'); await pag.waitForTimeout(800);
  const avisoLlenar = await textoContenido();
  comprobar(!/Caja correcta/.test(avisoLlenar) && /NO es una de las que se usan/.test(avisoLlenar), 'una caja de otro medicamento con el mismo lote NO se da por correcta');
  await foto('06-llenar-caja-equivocada');
  await P('escaneo-llenar').fill(datamatrix('600001', '2028-12-31', 'ZZ9', 'OTRA2')); await pag.keyboard.press('Enter'); await pag.waitForTimeout(800);
  comprobar(/NO es una de las que se usan/.test(await textoContenido()), 'el medicamento correcto con otro lote tampoco se da por bueno');
  await P('escaneo-llenar').fill(datamatrix('600001', '2028-12-31', 'MA2', 'BUENA1')); await pag.keyboard.press('Enter'); await pag.waitForTimeout(800);
  comprobar(/Caja correcta/.test(await textoContenido()), 'la caja buena (CN y lote del blíster) se da por correcta');
  // Solo teclado: Intro marca el siguiente alvéolo, Retroceso lo deshace.
  await pag.locator('h1').first().click();
  const antes = await P('total-avance').innerText();
  await pag.keyboard.press('Enter'); await pag.waitForTimeout(300);
  const despues = await P('total-avance').innerText();
  comprobar(antes !== despues, `Intro marca el siguiente alvéolo (${antes} → ${despues})`);
  await pag.keyboard.press('Backspace'); await pag.waitForTimeout(300);
  comprobar(await P('total-avance').innerText() === antes, 'Retroceso lo deshace');
  let vueltas = 0;
  while (await P('siguiente').count() && vueltas++ < 200) { await P('marcar-siguiente').click(); await pag.waitForTimeout(120); }
  comprobar(/^(\d+) de \1 /.test(await P('total-avance').innerText()), 'todos los alvéolos marcados');
  await P('temperatura').fill('22'); await P('humedad').fill('50');
  await P('marcar-preparado').click(); await pag.waitForSelector('[data-prueba="validar"]');
  const lotes = await P('lotes-usados').innerText().catch(() => '');
  comprobar(/MA1/.test(lotes) && /MA2/.test(lotes), `la metformina usa la caja que se acaba (MA1) y sigue con MA2 (${lotes.replace(/\s+/g, ' ').slice(0, 160)})`);
  comprobar(!/EB1/.test(lotes) && /EB2/.test(lotes), 'el enalapril usa EB2, no la que caduca');
  const prepAna = (await api('listarPreparaciones', { pacienteId: ana.id }))[0];

  // ───────── 6. Técnico: no puede validar ni ver la auditoría ─────────
  etapa('tecnico');
  await entrarComo('Técnica de Pruebas', PIN_TEC);
  await abrirBlister(ana.id);
  comprobar(await P('paso-validar').getAttribute('aria-current').catch(() => null) === 'step', 'la técnica abre el blíster preparado (paso «Validar»)');
  comprobar(await P('validar').count() === 0, 'la técnica no ve el botón «Validar»');
  comprobar(/farmacéutico|titular/i.test(await textoContenido()), 'y la pantalla dice que valida un farmacéutico');
  const rVal = await llamarApi('validarPreparacion', prepAna.id, {});
  comprobar(!rVal.ok, 'y el backend tampoco la deja validar (' + (rVal.codigo ?? '') + ')');
  await foto('07-tecnico-validar');
  await ir('/auditoria'); await pag.waitForTimeout(1200);
  comprobar(await P('tabla-auditoria').count() === 0, 'la técnica no ve la auditoría');
  await sinCargando('auditoría para la técnica');
  await foto('08-tecnico-auditoria');
  await ir('/hoy');
  await entrarComo('Titular de Pruebas', PIN);

  // ───────── 7. Validar (titular) y entregar ─────────
  etapa('validar');
  await abrirBlister(ana.id); await pag.waitForSelector('[data-prueba="validar"]');
  await P('he-comparado').check(); await P('validar').click(); await pag.waitForSelector('#validada');
  comprobar(true, 'el titular valida el blíster de Ana');
  etapa('entrega');
  await P('registrar-entrega').click(); await pag.waitForSelector('[data-prueba="confirmar-entrega"]');
  // Recoge la propia paciente: DNI obligatorio y con la letra comprobada (por defecto, la farmacia no lo deja opcional).
  await P('quien-recoge').selectOption('paciente');
  await P('confirmar-entrega').click(); await pag.waitForSelector('[data-prueba="error-documento"]');
  comprobar(/DNI|NIE|documento/i.test(await P('error-documento').innerText()), 'sin DNI/NIE no se registra la entrega y lo dice en el campo');
  await P('recoge-documento').fill('12345678A'); await P('confirmar-entrega').click(); await pag.waitForTimeout(600);
  comprobar(/letra/i.test(await P('error-documento').innerText().catch(() => '')), 'con la letra del DNI mal, avisa y deja corregirlo');
  await foto('07b-entrega-letra-mal');
  await P('recoge-documento').fill('12345678Z');
  // Firma en pantalla (opcional): un trazo con el ratón.
  const caja = await P('firma').boundingBox();
  await pag.mouse.move(caja.x + 30, caja.y + 80); await pag.mouse.down();
  for (let i = 1; i <= 12; i++) await pag.mouse.move(caja.x + 30 + i * 20, caja.y + 80 + (i % 2 ? -25 : 25));
  await pag.mouse.up(); await pag.waitForTimeout(200);
  comprobar(/Firma recogida/.test(await pag.locator('#firma-ayuda').innerText()), 'la firma en pantalla queda recogida');
  await P('confirmar-entrega').click(); await pag.waitForSelector('#entregada');
  comprobar(true, 'entrega registrada');
  await pag.waitForSelector('[data-prueba="recogido-por"]');
  const recogido = await P('recogido-por').innerText();
  comprobar(/Ana/.test(recogido) && /\*+78Z/.test(recogido) && !/12345678Z/.test(recogido) && /con firma/.test(recogido), `dice quién lo recogió con el DNI enmascarado y la firma (${recogido})`);
  await P('pestana-justificante').click(); await pag.waitForSelector('iframe[title="Justificante de entrega"]');
  const just = await pag.locator('iframe[title="Justificante de entrega"]').getAttribute('srcdoc');
  comprobar(/Justificante de entrega/.test(just) && /\*+78Z/.test(just) && !/12345678Z/.test(just) && /<img/.test(just) && !/\bSPD\b/.test(just.replace(/<style[\s\S]*?<\/style>/g, '')), 'el justificante enseña el documento enmascarado y la firma, sin la marca del programa');
  await foto('07c-justificante-entrega');
  const hist = await api('listarAuditoria', { entidad: 'paciente', entidadId: String(ana.id) });
  comprobar(hist.some(h => h.accion === 'entregar' && /\*+78Z/.test(h.resumen) && !/12345678Z/.test(h.resumen)), 'la entrega aparece en el historial del paciente (documento enmascarado)');
  await ir(`/pacientes/${ana.id}/blisteres`); await pag.waitForSelector('[data-prueba="lista-blisteres"]');
  comprobar((await P('lista-blisteres').innerText()).includes('Entregado'), 'la ficha enseña el blíster entregado');
  // Lo que dice «Hoy» tiene que cuadrar: ya no queda ninguna preparación pendiente de Ana.
  const panel = await api('panelHoy');
  comprobar(panel.cifras.preparacionesPendientes === 0, 'en «Hoy» no queda ninguna preparación pendiente');

  // ───────── 8. Cambio de pauta y fin de tratamiento con un blíster ya hecho ─────────
  etapa('cambio-pauta');
  await ir(`/pacientes/${ana.id}/tratamiento`); await pag.waitForSelector('.pauta-texto');
  const tarjetaEna = pag.locator('article.tratamiento').filter({ hasText: 'Enalapril' });
  await tarjetaEna.getByRole('button', { name: 'Cambiar la pauta' }).click(); await pag.waitForSelector('text=Pauta de Enalapril');
  await pag.getByLabel('Vale desde el día').fill(mas(HOY, 3));
  await pag.getByLabel('Dosis en Desayuno').selectOption('0.5'); await pag.getByLabel('Dosis en Cena').selectOption('0.5');
  await pag.getByLabel(/Detalle del origen/).fill('Informe inventado del médico');
  await pag.waitForTimeout(800);
  await pag.getByRole('button', { name: 'Guardar pauta' }).click(); await pag.waitForSelector('text=Pauta de Enalapril', { state: 'detached' });
  await pag.waitForTimeout(500);
  const trasCambio = await pag.locator('body').innerText();
  comprobar(/blíster .* contiene la pauta anterior/.test(trasCambio) && await P('avisos-tras-cambio').isVisible(), 'al cambiar la pauta, avisa de que el blíster ya entregado lleva la pauta anterior');
  await foto('09-cambio-pauta-aviso');
  await cerrarTostadas(); await pag.waitForTimeout(11000);
  comprobar(await P('avisos-tras-cambio').isVisible().catch(() => false), 'el aviso no se va solo a los pocos segundos');
  await P('avisos-tras-cambio').getByRole('button', { name: 'Entendido' }).click().catch(() => {});
  comprobar(await P('avisos-tras-cambio').count() === 0, '«Entendido» lo quita');
  etapa('finalizar');
  const tarjetaPre = pag.locator('article.tratamiento').filter({ hasText: 'Prednisona' });
  await tarjetaPre.getByRole('button', { name: 'Finalizar' }).click();
  await pag.getByLabel(/Motivo/).fill('Suspendido por el médico (inventado)');
  await pag.getByRole('dialog').getByRole('button', { name: 'Finalizar' }).click(); await pag.waitForTimeout(800);
  const trasFin = await pag.locator('body').innerText();
  comprobar(/blíster .* todavía contiene este medicamento/.test(trasFin) && await P('avisos-tras-cambio').isVisible(), 'al finalizar, avisa de que el blíster ya entregado todavía lleva ese medicamento');
  await foto('10-finalizar-aviso');
  await cerrarTostadas();
  const evSig = await api('evaluarPreparacion', { pacienteId: ana.id, desde: mas(HOY, 7), dias: 7, fechaPreparacion: mas(HOY, 7) });
  comprobar(!evSig.tomas.some(t => t.tratamientoId === tPre.id), 'el tratamiento finalizado ya no entra en la siguiente preparación');
  const enaSig = evSig.tomas.filter(t => t.tratamientoId === tEna.id);
  comprobar(enaSig.length === 14 && enaSig.every(t => t.unidades === 0.5), 'la siguiente preparación usa la pauta nueva del enalapril (½ + ½)');

  // ───────── 9. Validación con errores: alergia (José, residencia) ─────────
  etapa('alergia');
  await ir(`/preparar/${jose.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  await pag.selectOption('[data-prueba="dias"]', '7'); await pag.waitForTimeout(1200);
  const hoyBtn2 = pag.getByRole('button', { name: /^Hoy ·/ });
  if (await hoyBtn2.isVisible().catch(() => false)) { await hoyBtn2.click(); await pag.waitForTimeout(1200); }
  comprobar(/alergia/i.test(await textoContenido()), 'avisa de la posible alergia a la amoxicilina');
  await P('empezar-llenar').click(); await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="siguiente"]');
  vueltas = 0; while (await P('siguiente').count() && vueltas++ < 200) { await P('marcar-siguiente').click(); await pag.waitForTimeout(120); }
  await P('temperatura').fill('22'); await P('humedad').fill('50');
  await P('marcar-preparado').click(); await pag.waitForSelector('[data-prueba="validar"]');
  await P('he-comparado').check(); await pag.waitForTimeout(500);
  comprobar(await P('validar').isDisabled(), 'con una alergia sin revisar, «Validar» no se puede pulsar');
  await foto('11-validar-alergia');
  if (await P('alergia-revisada').count()) await P('alergia-revisada').check();
  await pag.waitForTimeout(300);
  comprobar(await P('validar').isEnabled(), 'cuando el farmacéutico marca la alergia como revisada, se puede validar');

  // ───────── 10. Auditoría ─────────
  etapa('auditoria');
  await ir('/auditoria'); await pag.waitForSelector('[data-prueba="tabla-auditoria"]');
  const aud = await P('tabla-auditoria').innerText();
  comprobar(/finaliz/i.test(aud) && /pauta/i.test(aud), 'la auditoría recoge el fin del tratamiento y la pauta nueva');
  await P('verificar').click(); await pag.waitForSelector('#veredicto');
  comprobar((await pag.locator('#veredicto').innerText()).includes('Todo en orden'), 'la cadena de auditoría está íntegra');
  await sinCargando('auditoría');

  // ───────── 11. Solo teclado: diálogo con Tab, Intro y Esc ─────────
  etapa('teclado');
  await ir('/pacientes'); await pag.waitForSelector('table.tabla');
  await pag.getByRole('button', { name: 'Nuevo paciente' }).first().focus(); await pag.keyboard.press('Enter');
  await pag.waitForSelector('dialog[open]');
  const enDialogo = () => pag.evaluate(() => !!document.activeElement?.closest('dialog[open]'));
  comprobar(await enDialogo(), 'al abrir «Nuevo paciente» con Intro, el foco entra en el diálogo');
  let fuera = 0;
  for (let i = 0; i < 40; i++) { await pag.keyboard.press('Tab'); if (await pag.evaluate(() => { const e = document.activeElement; return !!e && e !== document.body && !e.closest('dialog[open]'); })) fuera++; }
  comprobar(fuera === 0, 'con Tab el foco no se escapa del diálogo a la página de detrás');
  await pag.keyboard.press('Escape'); await pag.waitForTimeout(400);
  comprobar(await pag.locator('dialog[open]').count() === 0, 'Esc cierra el diálogo vacío');
  comprobar(await pag.evaluate(() => document.activeElement?.textContent?.includes('Nuevo paciente') ?? false), 'y el foco vuelve al botón que lo abrió');
  // Con datos escritos, Esc pregunta antes de descartarlos.
  await pag.getByRole('button', { name: 'Nuevo paciente' }).first().focus(); await pag.keyboard.press('Enter'); await pag.waitForSelector('dialog[open]');
  await pag.getByLabel(/^Nombre\s*\*?$/).fill('Borrador'); await pag.keyboard.press('Escape'); await pag.waitForTimeout(400);
  comprobar(await pag.getByText('¿Descartar los cambios?').isVisible(), 'con datos escritos, Esc pregunta antes de descartarlos');
  await pag.keyboard.press('Escape'); await pag.waitForTimeout(300);
  comprobar(await pag.getByLabel(/^Nombre\s*\*?$/).inputValue() === 'Borrador', 'y Esc en la pregunta vuelve al formulario sin perder lo escrito');
  await pag.getByRole('button', { name: /Cancelar/ }).first().click(); await pag.waitForTimeout(300);
  const descartar = pag.getByRole('button', { name: /Descartar/ });
  if (await descartar.isVisible().catch(() => false)) await descartar.click();
  await pag.waitForTimeout(300);
  // Todos los controles que se alcanzan con Tab enseñan el foco.
  await ir('/hoy'); await pag.waitForTimeout(600);
  const sinFocoVisible = [];
  for (let i = 0; i < 25; i++) {
    await pag.keyboard.press('Tab');
    const r = await pag.evaluate(() => { const e = document.activeElement; if (!e || e === document.body) return null; const s = getComputedStyle(e); return { t: (e.textContent || e.getAttribute('aria-label') || e.tagName).trim().slice(0, 30), visible: s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0 || s.boxShadow !== 'none' }; });
    if (r && !r.visible) sinFocoVisible.push(r.t);
  }
  comprobar(!sinFocoVisible.length, 'con Tab, cada control enseña el foco' + (sinFocoVisible.length ? ': faltan ' + [...new Set(sinFocoVisible)].join(', ') : ''));

  // ───────── 12. Modo oscuro ─────────
  etapa('oscuro');
  await pag.getByRole('button', { name: /Cambiar a tema oscuro/ }).click(); await pag.waitForTimeout(400);
  comprobar(await pag.evaluate(() => document.documentElement.dataset.tema) === 'oscuro', 'el botón de la barra pasa a tema oscuro');
  const lum = (c) => { const m = c.match(/[\d.]+/g).map(Number); const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(m[0]) + 0.7152 * f(m[1]) + 0.0722 * f(m[2]); };
  for (const ruta of ['/hoy', `/pacientes/${ana.id}/tratamiento`, `/preparar/${ana.id}`, '/cajas', '/medicamentos', '/ajustes/farmacia']) {
    await ir(ruta); await pag.waitForTimeout(800);
    // Contraste de los textos visibles con su fondo (WCAG AA 4,5:1 para texto normal).
    const malos = await pag.evaluate(() => {
      const fondo = (e) => { for (let x = e; x; x = x.parentElement) { const b = getComputedStyle(x).backgroundColor; if (b && !/rgba\(0, 0, 0, 0\)|transparent/.test(b)) return b; } return getComputedStyle(document.body).backgroundColor; };
      const out = [];
      for (const e of document.querySelectorAll('.contenido *, .barra *')) {
        if (!e.childNodes.length || ![...e.childNodes].some(c => c.nodeType === 3 && c.textContent.trim())) continue;
        const r = e.getBoundingClientRect(); if (!r.width || !r.height) continue;
        const s = getComputedStyle(e); if (s.visibility === 'hidden' || +s.opacity === 0) continue;
        out.push({ t: e.textContent.trim().slice(0, 40), c: s.color, f: fondo(e), grande: parseFloat(s.fontSize) >= 24 || (parseFloat(s.fontSize) >= 18.6 && +s.fontWeight >= 700) });
      }
      return out;
    });
    const bajos = malos.filter(x => { const a = lum(x.c), b = lum(x.f); const k = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05); return k < (x.grande ? 3 : 4.5); });
    comprobar(!bajos.length, `oscuro ${ruta}: textos con contraste suficiente` + (bajos.length ? ': ' + bajos.slice(0, 4).map(x => `«${x.t}» ${x.c} sobre ${x.f}`).join(' | ') : ''));
    await foto('12-oscuro' + ruta.replace(/\//g, '-'));
  }
  await pag.getByRole('button', { name: /Cambiar a tema claro/ }).click(); await pag.waitForTimeout(300);

  // ───────── 13. Ventana pequeña (1024×700): sin desbordes ni textos cortados ─────────
  etapa('ventana-pequena');
  await pag.setViewportSize({ width: 1024, height: 700 });
  for (const ruta of ['/hoy', '/pacientes', `/pacientes/${ana.id}`, `/pacientes/${ana.id}/tratamiento`, `/pacientes/${ana.id}/cajas`, `/pacientes/${ana.id}/blisteres`, `/pacientes/${ana.id}/documentos`, `/pacientes/${ana.id}/historial`, `/pacientes/${jose.id}/datos`, '/cajas', `/preparar/${jose.id}`, '/medicamentos', '/auditoria', '/ajustes/farmacia', '/ajustes/usuarios', '/ajustes/copias', '/ajustes/seguridad']) {
    await ir(ruta); await pag.waitForTimeout(900);
    const r = await pag.evaluate(() => {
      const desborde = document.documentElement.scrollWidth > innerWidth + 1;
      const cortados = [];
      for (const e of document.querySelectorAll('button, .btn, h1, h2, h3, label, th, .etiqueta, a.nav')) {
        const s = getComputedStyle(e); const rc = e.getBoundingClientRect(); if (!rc.width) continue;
        if ((s.overflow === 'hidden' || s.textOverflow === 'ellipsis' || s.whiteSpace === 'nowrap') && e.scrollWidth > e.clientWidth + 1) cortados.push(e.textContent.trim().slice(0, 40));
      }
      return { desborde, cortados };
    });
    comprobar(!r.desborde, `1024×700 ${ruta}: sin desborde horizontal`);
    comprobar(!r.cortados.length, `1024×700 ${ruta}: sin textos cortados` + (r.cortados.length ? ': ' + r.cortados.slice(0, 4).join(' | ') : ''));
    await sinCargando(`1024×700 ${ruta}`);
  }
  await foto('13-1024-preparar');
  await pag.setViewportSize({ width: 1280, height: 800 });

  // ───────── 14. Bloqueo por inactividad ─────────
  etapa('inactividad');
  await api('guardarAjustes', { bloqueoMinutos: 2 });
  await pag.reload(); await ir('/hoy'); await pag.waitForSelector('.cifras');
  await pag.clock.fastForward('01:40'); await pag.waitForTimeout(1500);
  comprobar(await pag.getByRole('button', { name: 'Seguir trabajando' }).isVisible().catch(() => false), 'a falta de 30 s, avisa con «Seguir trabajando»');
  await foto('14-inactividad-aviso');
  await pag.getByRole('button', { name: 'Seguir trabajando' }).click();
  await pag.clock.fastForward('01:40'); await pag.waitForTimeout(1200);
  comprobar(await pag.getByText('Programa bloqueado').count() === 0, '«Seguir trabajando» reinicia la cuenta');
  await pag.clock.fastForward('00:40'); await pag.waitForTimeout(2000);
  await pag.waitForSelector('text=Programa bloqueado', { timeout: 5000 }).catch(() => {});
  comprobar(await pag.getByText('Programa bloqueado').isVisible().catch(() => false), 'sin tocar nada, el programa se bloquea solo');
  comprobar(!(await pag.locator('body').innerText()).includes('López'), 'bloqueado, no queda ningún dato de paciente en pantalla');
  await foto('15-inactividad-bloqueado');
} catch (e) {
  fallos++; console.error(`FALLO en «${paso}»:`, e.message.split('\n').slice(0, 4).join(' ')); await pag.screenshot({ path: join(CAP, 'zz-fallo.png'), fullPage: true }).catch(() => {});
}

await pag.waitForTimeout(300);
const inesperados = fallosApi.filter(f => !esperado(f));
console.log(`\nLlamadas al backend: ${llamadas.length} (${new Set(llamadas).size} métodos distintos)`);
if (fallosApi.length) console.log('Respuestas {ok:false}:\n' + fallosApi.map(f => `  ${esperado(f) ? '·' : '✗'} [${f.paso}] ${f.metodo}: ${f.codigo} ${f.error}`).join('\n'));
if (errores.length) console.error('Errores de consola:\n  ' + [...new Set(errores)].join('\n  '));
comprobar(!inesperados.length, 'ninguna respuesta {ok:false} inesperada');
comprobar(!errores.length, 'ningún error de consola');
await navegador.close(); web.close(); await srv.cerrar();
if (!process.env.SPD_CONSERVAR_DATOS) rmSync(DATOS, { recursive: true, force: true });
console.log(`\n${n - fallos}/${n} comprobaciones correctas`);
process.exit(fallos ? 1 : 0);
