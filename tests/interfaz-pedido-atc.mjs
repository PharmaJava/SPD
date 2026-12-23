// Recorrido con Chromium contra el backend de Rust de tres funciones:
//   1. «Qué cajas pedir»: resumen en «Hoy», pantalla con la lista agrupada y desplegable, «revisar a mano», días en Ajustes.
//   2. Texto GS1 legible con paréntesis en «Cajas» (bien y mal formado) y la pista en «Llenar».
//   3. Alergias por grupo ATC: grupo en la alergia, ATC en la ficha del medicamento (propuesto y confirmado) y lo que
//      dice la preparación en cada caso.
//
//   npm run build:interfaz && node tests/interfaz-pedido-atc.mjs
//   SPD_CAPTURAS=capturas/rust/pedido-atc (por defecto)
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
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'pedido-atc-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/pedido-atc'); mkdirSync(CAP, { recursive: true });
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
const dcGS1 = (d) => { let s = 0; [...d].reverse().forEach((c, i) => { s += Number(c) * (i % 2 === 0 ? 3 : 1); }); return (10 - (s % 10)) % 10; };
const gtin = (cn) => { const b = '0847000' + cn; return b + dcGS1(b); };
const aammdd = (iso) => iso.slice(2, 4) + iso.slice(5, 7) + iso.slice(8, 10);

// ── datos de partida ──
const PIN = '2468', PASS = 'Frase-de-prueba-larga-2026';
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' },
  titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN }, contrasena: PASS,
  momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Comida', hora: '14:00' }, { nombre: 'Cena', hora: '21:00' }] });
await llamarApi('desbloquear', PASS);
const titular = (await api('listarUsuarios'))[0];
await api('iniciarSesion', titular.id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', provincia: 'Ejemplo', rgpdContacto: 'datos@farmacia.invalid' });
const [DES, , CEN] = (await api('listarMomentos')).map(m => m.id);

const medicamento = (cn, nombre, unidades, extra = {}) => api('guardarMedicamento', { cn, nombre, unidadesEnvase: unidades, color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo', ...extra }, true);
await medicamento('600001', 'Metformina Ejemplo 850 mg 30 comprimidos', 30);
await medicamento('600006', 'Amoxicilina Ejemplo 500 mg 30 cápsulas', 30, { forma: 'oblongo', descripcionFisica: 'Cápsula blanca' });
await medicamento('600010', 'Paracetamol Ejemplo 1 g 40 comprimidos', 40);
const paciente = async (p) => {
  const pac = await api('guardarPaciente', { necesitaBraille: false, letraGrande: false, ...p });
  for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: `${p.nombre} ${p.apellido1}`, dniNie: p.dniNie, calidad: 'paciente' });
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
const diario = (momentos) => ({ patron: 'diario', dosis: momentos.map(m => ({ momentoId: m, unidades: 1 })) });

// Ana: metformina 1+1 con 10 unidades (faltan 18 para 14 días) y paracetamol «si precisa» (revisar a mano).
const ana = await paciente({ nombre: 'Ana', apellido1: 'López', apellido2: 'Pérez', dniNie: '12345678Z' });
const tMetAna = await tratamiento(ana.id, 'Metformina', '600001', diario([DES, CEN]));
await caja(ana.id, tMetAna.id, '600001', 'MA1', '2028-12-31', 10);
await tratamiento(ana.id, 'Paracetamol', '600010', { patron: 'si_precisa', dosis: [{ momentoId: DES, unidades: 1 }] });
// Benito: metformina 1+1 con una caja de 100 que caduca a los 3 días (sólo cuenta lo que se usa antes).
const benito = await paciente({ nombre: 'Benito', apellido1: 'Ruiz', dniNie: '87654321X' });
const tMetBen = await tratamiento(benito.id, 'Metformina', '600001', diario([DES, CEN]));
await caja(benito.id, tMetBen.id, '600001', 'MB1', mas(HOY, 2), 100);
// José: alergia a las penicilinas (se le pondrá el grupo J01C por pantalla) y amoxicilina pautada con caja suficiente.
const jose = await paciente({ nombre: 'José', apellido1: 'Núñez', dniNie: 'X1234567L' });
await api('guardarSalud', { pacienteId: jose.id, tipo: 'alergia', descripcion: 'Betalactámicos', vigente: true });
const tAmo = await tratamiento(jose.id, 'Amoxicilina', '600006', diario([DES]));
await caja(jose.id, tAmo.id, '600006', 'AM1', '2028-12-31', 30);

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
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
  // Sin Tauri no hay diálogo de guardar ni impresora: la pantalla lo tiene que decir.
  { paso: 'pedido', metodo: 'guardarCsv', codigo: 'NO_IMPLEMENTADO' },
  { paso: 'pedido', metodo: 'imprimirHtml', codigo: 'NO_IMPLEMENTADO' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre, completa = false) => { await pag.waitForTimeout(300); await pag.screenshot({ path: join(CAP, nombre + '.png'), fullPage: completa }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
const cerrarTostadas = async () => { const b = pag.getByRole('button', { name: 'Cerrar todas' }); if (await b.isVisible().catch(() => false)) await b.click(); };
const textoContenido = () => pag.locator('.contenido').innerText();

try {
  // La sesión ya está abierta (la abrió la preparación de datos): la interfaz entra directamente.
  await ir('/hoy'); await pag.waitForSelector('.cifras');

  // ───────── 1. Qué cajas pedir ─────────
  etapa('hoy');
  await ir('/hoy'); await pag.waitForSelector('[data-prueba="resumen-pedido"]');
  await pag.waitForFunction(() => !document.querySelector('[data-prueba="resumen-pedido"]')?.textContent?.includes('Calculando'));
  const resumen = await P('resumen-pedido').innerText();
  comprobar(/Falta 1 medicamento/.test(resumen) && /14 días/.test(resumen), `«Hoy» resume lo que falta para 14 días (${resumen.replace(/\s+/g, ' ')})`);
  comprobar(/1 para revisar a mano/.test(resumen), '«Hoy» dice que hay un tratamiento para revisar a mano');
  await P('resumen-pedido').scrollIntoViewIfNeeded(); await foto('01-hoy-resumen-pedido');

  etapa('pedido');
  await P('ir-pedido').click(); await pag.waitForSelector('[data-prueba="pedido-lista"]');
  comprobar(pag.url().includes('#/pedido'), 'el enlace lleva a la pantalla «Qué cajas pedir»');
  comprobar(await P('pedido-fila').count() === 1, 'una sola fila: la metformina de los dos pacientes agrupada por CN');
  const fila = await P('pedido-fila').innerText();
  // Ana: 28 − 10 = 18. Benito: la caja de 100 caduca a los 2 días → cubre 3 días (6 ud.), faltan 22. Total 40; 1 + 1 cajas.
  comprobar(/600001/.test(fila) && /\b40\b/.test(fila) && /\b30\b/.test(fila), `la fila dice CN, 40 unidades que faltan y 30 por caja (${fila.replace(/\s+/g, ' ')})`);
  comprobar(/\t2\t|\s2\s/.test(fila), 'y unas 2 cajas (una por paciente)');
  const calc = await api('necesidadesPedido');
  const benitoCalc = calc.medicamentos[0].pacientes.find(x => x.pacienteId === benito.id);
  comprobar(benitoCalc.unidadesCaducanSinUsar === 94 && benitoCalc.unidadesFaltan === 22, `la caja que caduca no cuenta más que lo que se usa antes (${benitoCalc.unidadesCubiertas} cubiertas, ${benitoCalc.unidadesCaducanSinUsar} caducan)`);
  const cobBenito = (await api('listarTratamientos', benito.id))[0].coberturaDias;
  comprobar(cobBenito === benitoCalc.coberturaDias, `la cobertura del pedido es la misma que la de la ficha (${cobBenito})`);
  await P('pedido-desplegar').click(); await pag.waitForSelector('[data-prueba="pedido-pacientes"]');
  const det = await P('pedido-pacientes').innerText();
  comprobar(/Ana López/.test(det) && /Benito Ruiz/.test(det), 'al desplegar se ven los dos pacientes');
  comprobar(/\b94\b/.test(det), 'y las 94 unidades que caducan sin usar');
  const mano = await P('pedido-revisar').innerText();
  comprobar(/Paracetamol/.test(mano) && /si precisa/.test(mano), '«Revisar a mano» lista el paracetamol «si precisa»');
  await foto('02-pedido-lista', true);
  // Días: un valor fuera de rango no se manda; 7 días cambia el cálculo.
  await P('pedido-dias').fill('0'); await P('pedido-recalcular').click(); await pag.waitForTimeout(300);
  comprobar(/entre 1 y 90/.test(await textoContenido()), 'con 0 días dice que tiene que ser entre 1 y 90');
  const r91 = await llamarApi('necesidadesPedido', 91);
  comprobar(!r91.ok && r91.codigo === 'VALIDACION', 'el programa también rechaza 91 días');
  await P('pedido-dias').fill('7'); await P('pedido-recalcular').click(); await pag.waitForTimeout(800);
  const fila7 = await P('pedido-fila').innerText();
  comprobar(/\b12\b/.test(fila7), `con 7 días faltan 12 unidades (Ana 4 + Benito 8) (${fila7.replace(/\s+/g, ' ')})`);
  // CSV e impresión: sin Tauri no hay diálogo; la pantalla lo dice en vez de callar.
  await P('pedido-csv').click(); await pag.waitForTimeout(500);
  comprobar(/No se ha podido guardar el CSV/.test(await textoContenido()), 'sin escritorio, exportar el CSV dice que no se ha podido');
  comprobar(calc.csv.startsWith('\ufeffCN;Medicamento;') && !/López|Ruiz|Ana|Benito/.test(calc.csv), 'el CSV lleva CN y medicamento y ningún dato de pacientes');
  await P('pedido-imprimir').click(); await pag.waitForTimeout(500);
  comprobar(/No se ha podido imprimir/.test(await textoContenido()), 'sin escritorio, imprimir dice que no se ha podido');

  etapa('ajustes');
  await ir('/ajustes/validez'); await pag.waitForSelector('[data-prueba="ajuste-dias-pedido"]');
  const campoDias = P('ajuste-dias-pedido').getByLabel('Días que tiene que cubrir la lista');
  comprobar(await campoDias.inputValue() === '14', 'Ajustes enseña 14 días por defecto');
  await campoDias.fill('21'); await P('guardar-dias-pedido').click(); await pag.waitForTimeout(600); await cerrarTostadas();
  await P('ajuste-dias-pedido').scrollIntoViewIfNeeded(); await foto('03-ajustes-dias-pedido');
  await ir('/pedido'); await pag.waitForSelector('[data-prueba="pedido-lista"]');
  comprobar(await P('pedido-dias').inputValue() === '21', 'la lista usa los 21 días guardados en Ajustes');
  await api('guardarAjustes', { diasPedido: 14 });

  // ───────── 2. Texto GS1 legible ─────────
  etapa('gs1');
  await ir('/cajas'); await pag.waitForSelector('#busca-paciente');
  comprobar(/con los paréntesis/.test(await P('pista-legible').innerText()), '«Cajas» explica que se puede escribir el texto de debajo del código');
  await pag.fill('#busca-paciente', 'Ana López'); await pag.waitForSelector('[role=option]'); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[data-prueba="paciente-elegido"]');
  // Bloques en otro orden y con espacios, como se teclea mirando la caja.
  await P('escaneo').fill(`(01)${gtin('600001')} (10)MLEG1 (17)${aammdd('2028-11-30')} (21)SERIELEG1`); await pag.keyboard.press('Enter');
  await pag.waitForSelector('#exito', { timeout: 8000 }).catch(() => {});
  const entradas = await P('entradas-hoy').innerText().catch(() => '');
  comprobar(/MLEG1\b/.test(entradas), 'el texto con paréntesis se lee y la caja se guarda: lote MLEG1');
  comprobar(/Metformina Ejemplo/.test(entradas) && /30\/11\/2028/.test(entradas), `con el medicamento y la caducidad (${entradas.replace(/\s+/g, ' ').slice(0, 120)})`);
  await foto('04-cajas-texto-legible');
  // Mal formado: GTIN con el dígito de control que no cuadra y un bloque sin cerrar.
  for (const [malo, que] of [[`(01)08470006543210(17)281231(10)MET26A`, 'dígito de control'], ['(01)' + gtin('600001') + '(10MET', 'cierre'], ['(01)' + gtin('600001') + '(99)X', 'no lo conoce']]) {
    await P('escaneo').fill(malo); await pag.keyboard.press('Enter'); await pag.waitForTimeout(500);
    const t = await textoContenido();
    comprobar(/No se puede usar ese texto/.test(t) && new RegExp(que).test(t), `«${malo}» se rechaza (${que})`);
  }
  await foto('05-cajas-texto-mal');

  // ───────── 3. Alergias por grupo ATC ─────────
  etapa('salud');
  await ir(`/pacientes/${jose.id}/datos`); await pag.waitForSelector('text=Betalactámicos');
  await pag.getByRole('button', { name: 'Editar: Betalactámicos' }).click();
  await pag.waitForSelector('[data-prueba="alergia-grupo"]');
  await pag.getByLabel('Código del grupo').fill('j01c');
  await P('buscar-nombre-grupo').click(); await pag.waitForTimeout(500);
  comprobar(/CIMA no ha dado el nombre/.test(await P('info-grupo').innerText()), 'sin nombre de CIMA guardado, lo dice y no inventa ninguno');
  await pag.getByLabel('Nombre del grupo').fill('Penicilinas');
  await foto('06-alergia-grupo-dialogo');
  await pag.getByRole('button', { name: 'Guardar', exact: true }).click(); await pag.waitForTimeout(800); await cerrarTostadas();
  const grupo = await P('grupo-atc').first().innerText();
  comprobar(/grupo ATC J01C/.test(grupo) && /Penicilinas/.test(grupo), `la alergia queda con su grupo ATC normalizado (${grupo})`);
  comprobar(/Betalactámicos \(grupo ATC J01C\)/.test(await textoContenido()), 'la cabecera del paciente enseña el grupo');
  const salud = await api('listarSalud', jose.id);
  comprobar(salud[0].atcGrupoFuente === 'farmaceutico', 'el nombre del grupo queda como escrito por el farmacéutico');
  await foto('07-alergia-grupo-guardada');

  etapa('preparar-sin-atc');
  // El medicamento no tiene ATC: la alergia por grupo no se puede comprobar y se dice.
  await ir(`/preparar/${jose.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1500);
  const rev1 = await textoContenido();
  comprobar(/No se puede comprobar si Amoxicilina/.test(rev1), '«Revisar» avisa de que la alergia por grupo no se puede comprobar');
  await foto('08-revisar-no-comprobable', true);
  // En «Llenar» está la pista del texto legible.
  await P('empezar-llenar').click(); await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="escaneo-llenar"]');
  comprobar(/con los paréntesis/.test(await P('pista-legible').innerText()), '«Llenar» también explica el texto con paréntesis');
  await foto('09-llenar-pista');

  etapa('atc');
  await ir('/medicamentos'); await pag.waitForSelector('[data-prueba="busca-med"]');
  await P('busca-med').fill('600006'); await pag.waitForTimeout(800);
  await pag.getByRole('button', { name: /Abrir la ficha de Amoxicilina/ }).click(); await pag.waitForSelector('[data-prueba="ficha-atc"]');
  comprobar(/Sin código ATC/.test(await P('estado-atc').innerText()), 'la ficha dice «Sin código ATC»');
  await P('atc-codigos').fill('j01ca04'); await P('guardar-atc').click(); await pag.waitForTimeout(600);
  comprobar(/ATC sin confirmar/.test(await P('estado-atc').innerText()), 'escrito a mano queda «ATC sin confirmar»');
  const sinConf = await api('evaluarPreparacion', { pacienteId: jose.id, desde: HOY, dias: 7, fechaPreparacion: HOY });
  comprobar(sinConf.avisos.some(a => a.codigo === 'ALERGIA_GRUPO_NO_COMPROBABLE') && !sinConf.avisos.some(a => a.codigo === 'POSIBLE_ALERGIA'), 'sin confirmar no cuenta: sigue «no se puede comprobar»');
  await P('confirmar-atc').click(); await pag.waitForTimeout(600);
  comprobar(/ATC confirmado/.test(await P('estado-atc').innerText()), 'el titular lo confirma: «ATC confirmado»');
  await P('ficha-atc').scrollIntoViewIfNeeded(); await foto('10-medicamento-atc-confirmado');

  etapa('preparar-con-atc');
  await ir(`/preparar/${jose.id}`); await pag.waitForTimeout(2000);
  const ev = await api('evaluarPreparacion', { pacienteId: jose.id, desde: HOY, dias: 7, fechaPreparacion: HOY });
  comprobar(ev.avisos.some(a => a.codigo === 'POSIBLE_ALERGIA' && /J01C/.test(a.texto)), 'con el ATC confirmado, la amoxicilina coincide con el grupo J01C');
  comprobar(ev.bloqueos.some(b => b.codigo === 'ALERGIA_SIN_CONFIRMAR'), 'y para validar hay que confirmar la alergia, igual que por nombre');
  comprobar(!ev.avisos.some(a => a.codigo === 'ALERGIA_GRUPO_NO_COMPROBABLE'), 'ya no dice «no se puede comprobar»');
  const txt = await textoContenido();
  comprobar(/grupo ATC J01C/.test(txt), 'la pantalla de preparar enseña la posible alergia por grupo');
  await foto('11-preparar-alergia-grupo', true);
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
