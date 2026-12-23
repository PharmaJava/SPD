// Recorrido «modo Residencia» con Chromium contra el backend de Rust (src-tauri/dev-servidor) y la interfaz compilada:
//   lista por planta y habitación con el estado de cada blíster · preparar uno tras otro con «Siguiente paciente» ·
//   hoja por planta · entrega por lotes (sólo los listos; quién recoge con DNI/NIE comprobado, firma y confirmación de
//   no autorizado) · justificante sin la marca del programa · historial del paciente · planta en la ficha · Ajustes → Entrega.
//
//   npm run build:interfaz && node tests/interfaz-residencia.mjs
//   SPD_CAPTURAS=capturas/rust/residencia (por defecto)
//
// Datos inventados (ningún paciente real). Los datos de partida se crean por la API; lo que se comprueba, por pantalla.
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5195), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5196);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'residencia-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/residencia'); mkdirSync(CAP, { recursive: true });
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
const centro = await api('guardarCentro', { nombre: 'Residencia Los Almendros (inventada)', tipo: 'residencia_mayores' });
await api('guardarMedicamento', { cn: '600001', nombre: 'Metformina Ejemplo 850 mg 30 comprimidos', unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo' }, true);

const residente = async (p, conCaja = true) => {
  const pac = await api('guardarPaciente', { necesitaBraille: false, letraGrande: false, centroId: centro.id, ...p });
  for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: `${p.nombre} ${p.apellido1}`, dniNie: p.dniNie, calidad: 'paciente' });
  const t = await api('guardarTratamiento', { pacienteId: pac.id, principioActivo: 'Metformina', cnPreferente: '600001', emblistable: true });
  await api('guardarPauta', t.id, { vigenteDesde: HOY, origen: 'receta', origenDetalle: 'Receta inventada', patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }, { momentoId: CEN, unidades: 1 }] });
  if (conCaja) { const r = await api('registrarEnvase', { pacienteId: pac.id, tratamientoId: t.id, cn: '600001', lote: 'L' + pac.id, caducidad: '2028-12-31', unidades: 30 }); if (!r.ok) throw new Error('caja: ' + JSON.stringify(r.bloqueos)); }
  return pac;
};
const rosa = await residente({ nombre: 'Rosa', apellido1: 'Martín', dniNie: '11111111H', planta: '1', habitacion: '101' });
const tomas = await residente({ nombre: 'Tomás', apellido1: 'Ruiz', dniNie: '22222222J', planta: '1', habitacion: '102' });
const pilar = await residente({ nombre: 'Pilar', apellido1: 'Soto', dniNie: '33333333P', planta: '2', habitacion: '201' }, false);   // sin cajas: bloqueado
const manuel = await residente({ nombre: 'Manuel', apellido1: 'Vega', dniNie: '44444444A', habitacion: '5' });                   // sin planta anotada
// El blíster de Manuel ya está validado (listo para entregar).
const pm = await api('crearPreparacion', { pacienteId: manuel.id, desde: HOY, dias: 7, fechaPreparacion: HOY, temperatura: 22, humedad: 50 });
await api('marcarPreparada', pm.id); await api('validarPreparacion', pm.id, {});

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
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
  { paso: 'entrega-lote', metodo: 'entregarLoteResidencia', codigo: 'DOCUMENTO_LETRA_INCORRECTA' },
  { paso: 'entrega-lote', metodo: 'entregarLoteResidencia', codigo: 'RECOGE_NO_AUTORIZADO' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre, completa = false) => { await pag.waitForTimeout(300); await pag.screenshot({ path: join(CAP, nombre + '.png'), fullPage: completa }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
const fila = (nombre) => P('fila-lote').filter({ hasText: nombre });
const estadoDe = (nombre) => fila(nombre).getAttribute('data-estado');
const llenarYValidar = async () => {
  await P('empezar-llenar').click(); await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="siguiente"]');
  let v = 0; while (await P('siguiente').count() && v++ < 200) { await P('marcar-siguiente').click(); await pag.waitForTimeout(100); }
  await P('temperatura').fill('22'); await P('humedad').fill('50');
  await P('marcar-preparado').click(); await pag.waitForSelector('[data-prueba="validar"]');
  await P('he-comparado').check(); await P('validar').click(); await pag.waitForSelector('#validada');
};

try {
  // ───────── 1. Lista por planta y habitación ─────────
  etapa('lista');
  await ir('/residencia'); await pag.waitForSelector('[data-prueba="residencia-centro"]');
  await pag.selectOption('[data-prueba="residencia-centro"]', String(centro.id));
  await P('residencia-desde').fill(HOY); await pag.selectOption('[data-prueba="residencia-dias"]', '7');
  await pag.waitForSelector('[data-prueba="fila-lote"]'); await pag.waitForTimeout(500);
  const titulos = await P('planta').locator('h2').allInnerTexts();
  comprobar(titulos.length === 3 && /^Planta 1/.test(titulos[0]) && /^Planta 2/.test(titulos[1]) && /^Sin planta anotada/.test(titulos[2]), `agrupa por planta, con «sin planta» al final (${titulos.join(' | ')})`);
  const ordenP1 = await P('planta').first().locator('[data-prueba="fila-lote"] td:first-child').allInnerTexts();
  comprobar(ordenP1.join(',') === '101,102', 'dentro de la planta, por habitación');
  comprobar(await estadoDe('Rosa') === 'sin_empezar' && await estadoDe('Tomás') === 'sin_empezar', 'Rosa y Tomás: sin empezar');
  comprobar(await estadoDe('Pilar') === 'bloqueado' && (await fila('Pilar').innerText()).length > 40, 'Pilar (sin cajas): bloqueado, con el motivo a la vista');
  comprobar(await estadoDe('Manuel') === 'listo', 'Manuel: listo para entregar');
  comprobar(/Bloqueado/.test(await fila('Pilar').innerText()) && /Listo para entregar/.test(await fila('Manuel').innerText()), 'cada estado lleva su texto (no sólo color)');
  comprobar(!(await P('lista-entrega').count()), 'la entrega por lotes no se abre sola');
  await foto('01-residencia-lista', true);

  // ───────── 2. Preparar uno tras otro, sin volver a buscar ─────────
  etapa('preparar-siguiente');
  await P('preparar-siguiente').click(); await pag.waitForSelector('#modo-residencia'); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  await pag.waitForFunction(() => !/Preparar un blíster$/.test(document.querySelector('[data-prueba="cabecera-preparar"] h1')?.textContent ?? ''), null, { timeout: 8000 }).catch(() => {});
  comprobar(/Rosa/.test(await P('cabecera-preparar').innerText()), '«Preparar el siguiente» abre a Rosa (planta 1, hab. 101)');
  comprobar(/Residencia Los Almendros/.test(await pag.locator('#modo-residencia').innerText()), 'con la franja de la residencia');
  await pag.waitForTimeout(1200);
  await foto('02-preparar-con-residencia');
  await llenarYValidar();
  comprobar(true, 'el blíster de Rosa pasa sus comprobaciones y se valida uno a uno');
  await P('siguiente-paciente').click(); await pag.waitForTimeout(1500); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  comprobar(/Tomás/.test(await P('cabecera-preparar').innerText()), '«Siguiente paciente» pasa a Tomás sin volver a buscar');
  await P('volver-residencia').click(); await pag.waitForSelector('[data-prueba="fila-lote"]'); await pag.waitForTimeout(500);
  comprobar(await estadoDe('Rosa') === 'listo', 'de vuelta en la lista, Rosa ya está lista');

  // ───────── 3. Hoja por planta ─────────
  etapa('hoja');
  await P('ver-hoja-lote').click(); await pag.waitForSelector('iframe[title="Todas las plantas"]');
  const hoja = await pag.locator('iframe[title="Todas las plantas"]').getAttribute('srcdoc');
  comprobar(/Planta 1/.test(hoja) && /Planta 2/.test(hoja) && /Sin planta anotada/.test(hoja) && /Rosa/.test(hoja) && /Manuel/.test(hoja), 'la hoja trae una sección por planta con sus residentes');
  await foto('03-hoja-por-planta');
  await pag.keyboard.press('Escape'); await pag.waitForTimeout(300);
  await pag.selectOption('[data-prueba="planta-hoja"]', '2'); await P('ver-hoja-lote').click(); await pag.waitForSelector('iframe[title="Planta 2"]');
  const hoja2 = await pag.locator('iframe[title="Planta 2"]').getAttribute('srcdoc');
  comprobar(/Pilar/.test(hoja2) && !/Rosa/.test(hoja2), 'la hoja de una planta sólo trae esa planta');
  await pag.keyboard.press('Escape'); await pag.waitForTimeout(300);

  // ───────── 4. Entrega por lotes ─────────
  etapa('entrega-lote');
  await P('entregar-lote').click(); await pag.waitForSelector('[data-prueba="lista-entrega"]');
  const lista = await P('lista-entrega').innerText();
  comprobar(/Rosa/.test(lista) && /Manuel/.test(lista) && !/Tomás|Pilar/.test(lista), 'sólo se ofrecen los listos (Rosa y Manuel)');
  const fuera = await pag.locator('#lote-fuera').innerText();
  comprobar(/Tomás/.test(fuera) && /Pilar/.test(fuera), `y dice cuáles no entran (${fuera.replace(/\s+/g, ' ').slice(0, 120)})`);
  await P('recoge-nombre').fill('Marta Gómez (inventada)');
  comprobar(await P('recoge-relacion').inputValue() === 'residencia', 'por defecto recoge personal del centro');
  await P('recoge-documento').fill('00000000A'); await P('confirmar-entrega-lote').click(); await pag.waitForTimeout(700);
  comprobar(/letra/i.test(await P('error-documento').innerText().catch(() => '')), 'con la letra del DNI mal, avisa en el campo');
  await P('recoge-documento').fill('00000000T');
  const caja = await P('firma').boundingBox();
  await pag.mouse.move(caja.x + 40, caja.y + 70); await pag.mouse.down();
  for (let i = 1; i <= 10; i++) await pag.mouse.move(caja.x + 40 + i * 25, caja.y + 70 + (i % 2 ? -20 : 20));
  await pag.mouse.up();
  await P('confirmar-entrega-lote').click(); await pag.waitForSelector('#aviso-no-autorizado');
  comprobar(/autorizad/i.test(await pag.locator('#aviso-no-autorizado').innerText()), 'quien recoge no es autorizado de esos residentes: avisa y pide confirmar');
  await foto('04-entrega-lote-confirmar');
  await P('confirmar-no-autorizado').click(); await pag.waitForSelector('#lote-entregado');
  comprobar(/Entregados 2 blísteres/.test(await pag.locator('#lote-entregado').innerText()), 'se entregan los dos listos en un acto');
  await pag.waitForSelector('iframe[title="Justificante de entrega"]');
  const just = await pag.locator('iframe[title="Justificante de entrega"]').getAttribute('srcdoc');
  const sinEstilo = just.replace(/<style[\s\S]*?<\/style>/g, '');
  comprobar(/Rosa/.test(just) && /Manuel/.test(just) && /\*+00T/.test(just) && !/00000000T/.test(just) && /<img/.test(just) && !/\bSPD\b/.test(sinEstilo), 'justificante con los dos blísteres, documento enmascarado y firma, sin la marca del programa');
  await foto('05-entrega-lote-justificante');
  await P('cerrar-entrega-lote').click(); await pag.waitForTimeout(800);
  comprobar(await estadoDe('Rosa') === 'entregado' && await estadoDe('Manuel') === 'entregado' && await estadoDe('Tomás') === 'sin_empezar', 'la lista se actualiza: Rosa y Manuel entregados; Tomás sigue sin empezar');
  const histRosa = await api('listarAuditoria', { entidad: 'paciente', entidadId: String(rosa.id) });
  comprobar(histRosa.some(h => h.accion === 'entregar' && /Marta/.test(h.resumen)), 'cada entrega queda en el historial de su paciente');
  const prepsRosa = await api('listarPreparaciones', { pacienteId: rosa.id, estado: 'todas' });
  const entregaRosa = await api('obtenerEntrega', prepsRosa[0].id);
  comprobar(entregaRosa && entregaRosa.noAutorizado && entregaRosa.conFirma && entregaRosa.relacion === 'residencia' && entregaRosa.albaranId, 'por debajo, una entrega por blíster con quién, relación, firma y albarán');
  await foto('06-residencia-tras-entrega', true);

  // ───────── 5. Planta en la ficha y Ajustes → Entrega ─────────
  etapa('ficha-ajustes');
  await ir(`/pacientes/${pilar.id}`); await pag.waitForSelector('text=Planta 2', { timeout: 5000 }).catch(() => {});
  comprobar(/Planta 2/.test(await pag.locator('.contenido').innerText()), 'la ficha enseña la planta');
  await ir('/ajustes/entrega'); await pag.waitForSelector('[data-prueba="doc-opcional-paciente"]');
  await P('admite-doc-extranjero').click(); await pag.waitForSelector('dialog[open]');
  await pag.locator('dialog[open] textarea, dialog[open] input[type="text"]').first().fill('Clientela extranjera habitual (inventado)');
  await pag.locator('dialog[open]').getByRole('button', { name: /Sí, la farmacia/ }).click(); await pag.waitForTimeout(800);
  comprobar((await api('obtenerAjustes')).admiteDocumentoExtranjero === true, 'el titular admite documentos extranjeros, con motivo');
  comprobar(await P('admite-doc-extranjero').isChecked(), 'y la casilla lo refleja');
  await foto('07-ajustes-entrega');

  // ───────── 6. Ventana pequeña ─────────
  etapa('ventana-pequena');
  await pag.setViewportSize({ width: 1024, height: 700 });
  await ir('/residencia'); await pag.waitForSelector('[data-prueba="fila-lote"]'); await pag.waitForTimeout(500);
  comprobar(!(await pag.evaluate(() => document.documentElement.scrollWidth > innerWidth + 1)), '1024×700 /residencia: sin desborde horizontal');
  await foto('08-residencia-1024');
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
