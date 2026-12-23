// Recorrido «Llenado a medias y entrega segura» con Chromium contra el backend de Rust (src-tauri/dev-servidor):
//   se llenan 10 de 28 puestos y se bloquea: al volver (otra persona) se recuperan, diciendo cuántos, quién y cuándo, y no se
//   sigue sin confirmarlo · lo mismo al cerrar la ventana y al bloquearse solo por inactividad · si la pauta cambió entre
//   medias NO se recuperan: se dice qué ha cambiado y se empieza de cero con motivo · omitir a mitad vuelve a pendiente lo que ya
//   no va · «Validar» enseña lo que se llenó y avisa al abrir · un blíster validado no se entrega si después cambia la pauta (entrega
//   suelta, fila de Residencia y entrega por lotes) · nada del paciente en localStorage ni sessionStorage.
//
//   npm run build:interfaz && node tests/interfaz-llenado-recuperado.mjs
//   SPD_CAPTURAS=capturas/rust/llenado-recuperado (por defecto)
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5891), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5892);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'llenado-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/llenado-recuperado'); mkdirSync(CAP, { recursive: true });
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
const sumar = (iso, d) => { const x = new Date(iso + 'T00:00:00Z'); x.setUTCDate(x.getUTCDate() + d); return x.toISOString().slice(0, 10); };
const dma = (iso) => iso.split('-').reverse().join('/');

// ── datos de partida (por la API) ──
const PIN = '2468', PIN_T = '1357', PASS = 'Frase-de-prueba-larga-2026';
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' },
  titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN }, contrasena: PASS,
  momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Cena', hora: '21:00' }] });
await llamarApi('desbloquear', PASS);
const titular = (await api('listarUsuarios'))[0];
await api('iniciarSesion', titular.id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', provincia: 'Ejemplo', telefono: '900 000 000', rgpdContacto: 'datos@farmacia.invalid' });
const tecnico = await api('crearUsuario', { nombre: 'Ana Técnica', iniciales: 'AT', rol: 'tecnico', pin: PIN_T });
const [DES, CEN] = (await api('listarMomentos')).map(m => m.id);
for (const [cn, nombre, aspecto] of [['600011', 'Inventadol 500 mg 30 comprimidos', 'Comprimido blanco, redondo, ranurado'], ['600012', 'Ficticina 10 mg 30 comprimidos', 'Comprimido amarillo, oblongo']])
  await api('guardarMedicamento', { cn, nombre, unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: aspecto }, true);
const pautar = (id, desde, ...dosis) => api('guardarPauta', id, { vigenteDesde: desde, origen: 'receta', origenDetalle: 'Receta inventada', patron: 'diario', dosis: dosis.map(([momentoId, unidades]) => ({ momentoId, unidades })) });
let serie = 0;
const alta = async (datos) => {
  const pac = await api('guardarPaciente', { necesitaBraille: false, letraGrande: false, ...datos });
  for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, pac.id, { nombre: `${datos.nombre} ${datos.apellido1}`, dniNie: datos.dniNie, calidad: 'paciente' });
  const t = {};
  for (const [k, cn, pa] of [['inv', '600011', 'Inventadol'], ['fic', '600012', 'Ficticina']]) {
    t[k] = (await api('guardarTratamiento', { pacienteId: pac.id, principioActivo: pa, cnPreferente: cn, emblistable: true })).id;
    await pautar(t[k], HOY, [DES, 1], [CEN, 1]);
    const r = await api('registrarEnvase', { pacienteId: pac.id, tratamientoId: t[k], cn, lote: `L${++serie}`, caducidad: '2028-12-31', unidades: 30 });
    if (!r.ok) throw new Error('caja: ' + JSON.stringify(r.bloqueos));
  }
  return { ...pac, t };
};
const rosa = await alta({ nombre: 'Rosa', apellido1: 'Inventada', dniNie: '11111111H' });
const centro = await api('guardarCentro', { nombre: 'Residencia Los Almendros (inventada)', tipo: 'residencia_mayores' });
const luis = await alta({ nombre: 'Luis', apellido1: 'Figurado', dniNie: '22222222J', centroId: centro.id });
const marta = await alta({ nombre: 'Marta', apellido1: 'Supuesta', dniNie: '33333333P', centroId: centro.id });
const validado = async (p) => {
  const b = await api('crearPreparacion', { pacienteId: p.id, desde: HOY, dias: 7, fechaPreparacion: HOY, temperatura: 22, humedad: 50 });
  await api('marcarPreparada', b.id); return api('validarPreparacion', b.id);
};
const pedro = await alta({ nombre: 'Pedro', apellido1: 'Imaginado', dniNie: '44444444A' });
const blisterLuis = await validado(luis);
const blisterMarta = await validado(marta);

// ── navegador ──
const navegador = await chromium.launch();
let ctx, pag;
const errores = []; const fallosApi = [];
let paso = 'inicio';
/** Otra ventana: como cerrar el programa y volver a abrirlo (la memoria de la pantalla se pierde). */
const abrirVentana = async () => {
  await ctx?.close();
  ctx = await navegador.newContext({ viewport: { width: 1366, height: 900 }, deviceScaleFactor: 1, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
  pag = await ctx.newPage();
  pag.on('pageerror', e => errores.push(`pageerror [${paso}]: ` + e.message));
  pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push(`console [${paso}]: ` + m.text()); });
  pag.on('response', async r => {
    const m = /\/api\/(\w+)$/.exec(r.url()); if (!m) return;
    try { const j = await r.json(); if (!j.ok) fallosApi.push({ paso, metodo: m[1], codigo: j.codigo ?? '', error: j.error }); } catch { /* ventana cerrada a mitad de la respuesta */ }
  });
};
await abrirVentana();
const ESPERADOS = [
  { metodo: 'listarImpresoras', codigo: 'NO_IMPLEMENTADO' },
  { metodo: 'estadoActualizaciones', codigo: 'NO_IMPLEMENTADO' },
  // El reloj se adelanta seis minutos de golpe: la consulta periódica de copias coincide con el bloqueo.
  { paso: 'inactividad', metodo: 'estadoCopias', codigo: 'BLOQUEADO' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre, completa = false) => { await pag.waitForTimeout(300); await pag.screenshot({ path: join(CAP, nombre + '.png'), fullPage: completa }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const texto = async (s) => (await P(s).first().innerText().catch(() => '')).replace(/\s+/g, ' ');
const etapa = (p) => { paso = p; console.log(p); };
const entrar = async (nombre, pin) => {
  await pag.getByLabel(/Contraseña de la farmacia/).fill(PASS); await pag.keyboard.press('Enter');
  await pag.waitForSelector('text=¿Quién eres?'); await pag.getByRole('button', { name: new RegExp(nombre) }).click();
  await pag.getByLabel(/PIN/).first().fill(pin); await pag.keyboard.press('Enter');
  await pag.waitForSelector('text=¿Quién eres?', { state: 'detached' }); await pag.waitForTimeout(500);
};
const marcar = async (veces) => { for (let i = 0; i < veces; i++) { await P('marcar-siguiente').click(); await pag.waitForTimeout(280); } };
/** Espera a que el mapa tenga sus puestos (al abrirse, un instante, dice «0 de 0»). */
const avance = () => pag.waitForFunction(() => /de [1-9]\d* puestos/.test(document.querySelector('[data-prueba="total-avance"]')?.textContent ?? ''));
const guardado = async () => (await api('obtenerLlenado', { pacienteId: rosa.id, desde, dias: 7 }));
const enDisco = () => pag.evaluate(() => JSON.stringify({ ...localStorage }) + JSON.stringify({ ...sessionStorage }));
const auditoria = async (accion) => (await api('listarAuditoria', { entidad: 'paciente', entidadId: String(rosa.id) })).filter(a => a.accion === accion);
const abrirRosa = async () => { await ir(`/preparar/${rosa.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1200); };
let desde = HOY;

try {
  // ───────── 1. Llenar 10 de 28, bloquear y volver con otra persona ─────────
  etapa('bloquear');
  await abrirRosa();
  comprobar((await P('seguir-llenado').count()) === 0, 'sin nada a medias no se avisa de nada');
  await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="modo-alveolo"]'); await P('modo-alveolo').click();
  await pag.waitForSelector('[data-prueba="marcar-siguiente"]');
  await marcar(10);
  desde = (await api('listarLlenados'))[0].desde;
  // Sin esperar: lo último que se ha marcado tiene que guardarse ANTES de bloquear.
  comprobar(/^10 de 28/.test(await texto('total-avance')), `marcados 10 de 28 (${await texto('total-avance')})`);
  await pag.getByRole('button', { name: 'Bloquear' }).click();
  await pag.getByLabel(/Contraseña de la farmacia/).waitFor();
  comprobar(!/Rosa|Inventad|spd\.llenado/.test(await enDisco()), 'nada del paciente en localStorage ni sessionStorage');
  await entrar('Ana Técnica', PIN_T);
  await ir(`/preparar/${rosa.id}`); await pag.waitForSelector('[data-prueba="seguir-llenado"]');
  comprobar(/Este paciente tiene un blíster a medio llenar.*10 de 28 puestos/.test((await pag.locator('#contenido').innerText()).replace(/\s+/g, ' ')), '«Preparar» avisa de que ese paciente tiene un blíster a medio llenar');
  await foto('01-aviso-a-medias');
  await P('seguir-llenado').click(); await pag.waitForSelector('[data-prueba="llenado-recuperado"]');
  const rec = await texto('llenado-recuperado');
  comprobar(/Se ha recuperado el llenado a medias: 10 de 28 puestos, por Titular de Pruebas a las \d\d:\d\d\./.test(rec) && /Compruébalo contra el blíster antes de seguir/.test(rec), `lo dice con cuántos, quién y cuándo (${rec.slice(0, 130)})`);
  comprobar(await P('marcar-siguiente').count() === 0, 'no se puede marcar nada hasta comprobarlo');
  await foto('02-recuperado', true);
  await P('retomar-llenado').click(); await pag.waitForSelector('[data-prueba="marcar-siguiente"]');
  comprobar(/^10 de 28/.test(await texto('total-avance')), `se sigue donde se dejó (${await texto('total-avance')})`);
  await marcar(1); await pag.waitForTimeout(600);
  const g1 = await guardado();
  comprobar(g1.llenado.hechos === 11 && g1.llenado.guardadoPor === 'Ana Técnica' && g1.llenado.empezadoPor === 'Titular de Pruebas', 'lo que se marca después se guarda a nombre de quien lo marca');
  // Volver a Revisar y a Llenar en la misma sesión no pregunta otra vez.
  await P('paso-revisar').click(); await pag.waitForTimeout(400); await P('paso-llenar').click(); await avance();
  comprobar(/^11 de 28/.test(await texto('total-avance')), 'ir a «Revisar» y volver no pierde nada ni vuelve a preguntar');

  // ───────── 2. Se cierra el programa ─────────
  etapa('cerrar');
  await marcar(1);
  await abrirVentana(); await ir('/preparar'); await pag.waitForSelector('[data-prueba="seguir-llenado"]');
  comprobar(/Rosa Inventada: blíster a medio llenar/.test(await pag.locator('#contenido').innerText()), 'sin elegir paciente, «Preparar» dice de quién es el que está a medias');
  await ir(`/preparar/${rosa.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  await pag.waitForTimeout(1000); await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="llenado-recuperado"]');
  comprobar(/12 de 28 puestos, por Ana Técnica/.test(await texto('llenado-recuperado')), 'tras cerrar el programa también se recupera, aunque se entre por «Revisar»');

  // ───────── 3. Se bloquea solo por inactividad ─────────
  etapa('inactividad');
  await api('iniciarSesion', titular.id, PIN); await api('guardarAjustes', { bloqueoMinutos: 5 });
  comprobar((await auditoria('retomar_llenado')).length === 1, 'retomarlo queda en el historial del paciente');
  await abrirVentana(); await pag.clock.install(); await ir('/preparar'); await pag.waitForSelector('[data-prueba="seguir-llenado"]');
  await P('seguir-llenado').click(); await pag.waitForSelector('[data-prueba="retomar-llenado"]'); await P('retomar-llenado').click();
  await pag.waitForSelector('[data-prueba="marcar-siguiente"]'); await marcar(1);
  comprobar(/^13 de 28/.test(await texto('total-avance')), 'se marca uno más');
  await pag.clock.fastForward('06:00');
  await pag.getByLabel(/Contraseña de la farmacia/).waitFor({ timeout: 15000 });
  await entrar('Titular de Pruebas', PIN);
  await ir('/preparar'); await P('seguir-llenado').click(); await pag.waitForSelector('[data-prueba="llenado-recuperado"]');
  comprobar(/13 de 28 puestos/.test(await texto('llenado-recuperado')), 'tras el bloqueo por inactividad se recupera lo marcado');
  await api('guardarAjustes', { bloqueoMinutos: 0 });

  // ───────── 4. La pauta cambia mientras estaba a medias: no se recupera ─────────
  etapa('pauta-cambiada');
  const cambio = sumar(desde, 2);
  await pautar(rosa.t.fic, cambio, [CEN, 1]);
  await abrirVentana(); await ir('/preparar'); await P('seguir-llenado').click(); await pag.waitForSelector('[data-prueba="llenado-no-recuperable"]');
  const no = await texto('llenado-no-recuperable');
  comprobar(/13 de 28 puestos/.test(no) && /no se puede seguir donde se dejó/.test(no) && no.includes('Ficticina') && no.includes(dma(cambio)), `se bloquea y dice qué medicamento ha cambiado y desde qué día (${no.slice(0, 260)})`);
  comprobar(await P('retomar-llenado').count() === 0, 'no se ofrece seguir de todas formas');
  await foto('03-no-recuperable', true);
  await P('empezar-de-cero').click(); await pag.waitForSelector('[data-prueba="dialogo-descartar"]');
  await P('motivo-descartar').fill('Ha cambiado la pauta (inventado)');
  comprobar(await P('confirmar-descartar').isDisabled(), 'para empezar de cero hay que decir que el blíster está vacío');
  await P('blister-vaciado').check(); await foto('04-empezar-de-cero');
  await P('confirmar-descartar').click(); await pag.waitForSelector('[data-prueba="modo-alveolo"]'); await P('modo-alveolo').click(); await avance();
  comprobar(/^0 de 23/.test(await texto('total-avance')), `se empieza de cero con el reparto de ahora (${await texto('total-avance')})`);
  comprobar((await auditoria('descartar_llenado'))[0]?.motivo === 'Ha cambiado la pauta (inventado)' && !(await api('listarLlenados')).length, 'descartarlo queda en el historial, con su motivo');

  // ───────── 5. Omitir un medicamento a mitad ─────────
  etapa('omitir');
  await P(`leyenda-${rosa.t.fic}`).click(); await marcar(2); await P(`leyenda-${rosa.t.inv}`).click(); await marcar(3); await pag.waitForTimeout(500);
  await P(`leyenda-${rosa.t.fic}`).click(); await P('omitir-activo').click();
  await pag.locator('dialog[open] textarea').fill('Suspendido unos días (inventado)'); await pag.locator('dialog[open] button.principal, dialog[open] button.peligro').last().click();
  await pag.waitForSelector('[data-prueba="reabiertos"]');
  comprobar(/Ficticina/.test(await texto('reabiertos')) && /ya no lleva este medicamento/.test(await texto('reabiertos')), `lo que ya no va en el blíster se señala para sacarlo (${(await texto('reabiertos')).slice(0, 220)})`);
  comprobar(/^3 de 14/.test(await texto('total-avance')), `y lo demás se conserva (${await texto('total-avance')})`);
  await pag.waitForTimeout(700);
  const g2 = await guardado();
  comprobar(g2.recuperable && g2.llenado.hechos === 3 && g2.parametros.omisiones?.length === 1, 'el avance se guarda con la omisión');
  await foto('05-omitir-a-mitad', true);
  await abrirVentana(); await ir('/preparar'); await P('seguir-llenado').click(); await pag.waitForSelector('[data-prueba="retomar-llenado"]');
  await P('retomar-llenado').click(); await avance(); await pag.waitForTimeout(900);
  comprobar(/^3 de 14/.test(await texto('total-avance')) && /no va en este blíster: Suspendido unos días/.test(await pag.locator('#contenido').innerText()), 'al recuperarlo vuelve también la omisión, con su motivo');

  // ───────── 6. Preparado: el llenado se cierra. Validar con la pauta cambiada ─────────
  etapa('validar');
  await P('temperatura').fill('22'); await P('humedad').fill('50');
  await P('marcar-preparado').click(); await pag.waitForSelector('[data-prueba="confirmar-completo"]'); await P('confirmar-completo').click();
  await pag.waitForSelector('[data-prueba="he-comparado"]');
  comprobar(!(await api('listarLlenados')).length && (await guardado()) === null, 'al marcarlo preparado ya no hay nada a medias');
  const desdeInv = sumar(desde, 3);
  await pautar(rosa.t.inv, desdeInv, [DES, 2], [CEN, 1]);
  await abrirVentana(); await ir('/hoy'); await pag.waitForSelector('[data-prueba="tablero-hoy"]');
  await pag.getByRole('button', { name: /Validar: blíster de Rosa/ }).click(); await pag.waitForSelector('[data-prueba="anular-y-repetir"]');
  const val = await texto('que-ha-cambiado');
  comprobar(val.includes('Inventadol') && val.includes(dma(desdeInv)) && await P('validar').count() === 0, `al ABRIR «Validar» se dice arriba qué ha cambiado y no se ofrece validar (${val})`);
  await foto('06-validar-pauta-cambiada', true);
  await P('anular-y-repetir').click(); await pag.waitForSelector('[data-prueba="dialogo-anular"]'); await P('blister-apartado').check(); await P('confirmar-anular').click();
  await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(900);
  comprobar(/Rosa Inventada/.test(await texto('cabecera-preparar')), 'se anula y se vuelve a «Revisar» con el mismo paciente');
  await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="modo-alveolo"]'); await P('modo-alveolo').click(); await avance();
  comprobar(/^0 de/.test(await texto('total-avance')), 'el blíster nuevo empieza sin nada marcado');

  // ───────── 6 bis. Llenado por medicamento: vuelven las cajas comprobadas y lo completado ─────────
  etapa('por-medicamento');
  const cajaPedro = (await api('listarEnvases', pedro.id)).find(e => e.tratamientoId === pedro.t.inv);
  await ir(`/preparar/${pedro.id}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1200);
  await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="modo-medicamento"]'); await P('modo-medicamento').click(); await pag.waitForSelector('[data-prueba="escaneo-medicamento"]');
  const gtin = '0847000600011'; const dc = (10 - [...gtin].reverse().reduce((t, c, i) => t + Number(c) * (i % 2 ? 1 : 3), 0) % 10) % 10;
  await P('escaneo-medicamento').fill(`(01)${gtin}${dc}(17)281231(10)${cajaPedro.lote}(21)S1`); await P('escaneo-medicamento').press('Enter'); await pag.waitForTimeout(900);
  await P('medicamento-completado').click(); await pag.waitForTimeout(300);
  await abrirVentana(); await ir(`/preparar/${pedro.id}`); await P('seguir-llenado').click(); await pag.waitForSelector('[data-prueba="llenado-recuperado"]');
  comprobar(/14 de 28 puestos/.test(await texto('llenado-recuperado')), 'por medicamento también se recupera');
  await P('retomar-llenado').click(); await pag.waitForSelector(`[data-prueba="estado-${pedro.t.inv}"]`);
  comprobar(/Completado/.test(await texto(`estado-${pedro.t.inv}`)) && /1 de 2/.test(await texto('avance-medicamentos')) && await P('deshacer-medicamento').isEnabled(), 'el medicamento sigue completado, en el mismo modo, y se puede deshacer');
  const gp = await api('obtenerLlenado', { llenadoId: (await api('listarLlenados', pedro.id))[0].id });
  comprobar(gp.avance.verificaciones.some(v => v.envaseId === cajaPedro.id && v.origen === 'lector'), 'consta que la caja se comprobó con el lector');
  await P('cancelar-preparacion').click(); await P('motivo-cancelar').fill('Prueba terminada (inventada)'); await P('confirmar-cancelar').click(); await pag.waitForTimeout(700);
  comprobar(!(await api('listarLlenados', pedro.id)).length, 'cancelar la preparación también descarta lo guardado');

  // ───────── 7. Entregar un blíster validado cuyo tratamiento se ha finalizado ─────────
  etapa('entregar');
  await api('finalizarTratamiento', luis.t.fic, 'Fin del tratamiento (inventado)');
  await abrirVentana(); await ir('/hoy'); await pag.waitForSelector('[data-prueba="tablero-hoy"]');
  await pag.getByRole('button', { name: /Entregar: blíster de Luis/ }).click(); await pag.waitForSelector('#no-entregable');
  const imp = await texto('impedimentos');
  comprobar(/Ficticina/.test(imp), `antes de rellenar quién recoge se dice por qué no se puede entregar (${imp})`);
  comprobar(await P('registrar-entrega').isDisabled(), '«Registrar entrega» está apagado');
  comprobar(await P('corregir-desde-aviso').count() + await P('anular-desde-aviso').count() === 1, 'y se ofrece el camino para rehacerlo');
  await foto('07-no-entregable', true);
  const suelta = await llamarApi('registrarEntrega', blisterLuis.id, { entregadoA: 'Luis Figurado', relacion: 'paciente', documento: '22222222J' });
  comprobar(!suelta.ok && /Ficticina/.test(suelta.error), `el programa la rechaza aunque se pida directamente (${suelta.codigo}: ${suelta.error})`);

  // ───────── 8. Residencia: la fila y la entrega por lotes ─────────
  etapa('residencia');
  await ir('/residencia'); await pag.waitForSelector('[data-prueba="residencia-centro"]');
  await pag.selectOption('[data-prueba="residencia-centro"]', String(centro.id)); await P('residencia-desde').fill(HOY); await pag.selectOption('[data-prueba="residencia-dias"]', '7');
  await pag.waitForSelector('[data-prueba="fila-lote"]'); await pag.waitForTimeout(600);
  const fila = P('fila-lote').filter({ hasText: 'Luis' });
  comprobar(await fila.getAttribute('data-estado') === 'bloqueado' && /Ficticina/.test(await fila.innerText()), `la fila de Luis sale bloqueada y dice por qué (${(await fila.innerText()).replace(/\s+/g, ' ').slice(0, 200)})`);
  comprobar(await P('fila-lote').filter({ hasText: 'Marta' }).getAttribute('data-estado') === 'listo' && /\(1\)/.test(await texto('entregar-lote')), 'la de Marta sigue lista: sólo se entrega el suyo');
  await foto('08-residencia', true);
  const lote = await llamarApi('entregarLoteResidencia', { centroId: centro.id, desde: HOY, dias: 7, preparacionIds: [blisterLuis.id, blisterMarta.id], recoge: { nombre: 'Personal Inventado', relacion: 'residencia', documento: '44444444A', confirmarNoAutorizado: true } });
  comprobar(lote.ok && lote.datos.entregados.length === 1 && lote.datos.entregados[0].preparacionId === blisterMarta.id && lote.datos.noEntregados.some(x => x.pacienteId === luis.id && /Ficticina/.test(x.motivo)), `por lotes sólo sale el de Marta; el de Luis se queda, con el porqué (${lote.ok ? JSON.stringify(lote.datos.noEntregados) : lote.codigo + ': ' + lote.error})`);
  const estados = await api('listarPreparaciones', { pacienteId: luis.id, estado: 'todas' });
  comprobar(estados.find(p => p.id === blisterLuis.id).estado === 'validado', 'el blíster de Luis sigue sin entregar');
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
