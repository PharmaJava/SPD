// Gestión por pantalla, con Chromium y el backend de Rust: usuarios, alertas de calidad, pausar/baja/reactivar, revisión
// hecha, centros, y lo que enseña la cabecera de la ficha al firmar, revocar, cerrar cajas o anular un blíster.
// Los datos de partida se siembran por la API; lo que se prueba se hace por pantalla.
//
//   npm run build:interfaz && node tests/interfaz-gestion.mjs
//   SPD_CAPTURAS=capturas/rust/gestion · SPD_PUERTO_API=6091 · SPD_PUERTO_WEB=6092 (por defecto)
//
// Datos inventados (ningún paciente real). Falla también con errores de consola o con un {ok:false} que no se espere.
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 6091), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 6092);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'gestion-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/gestion'); mkdirSync(CAP, { recursive: true });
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

const crudo = async (metodo, ...args) => (await fetch(`http://127.0.0.1:${PUERTO_API}/api/${metodo}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ args }) })).json();
const api = async (metodo, ...args) => { const r = await crudo(metodo, ...args); if (!r.ok) throw new Error(`${metodo}: ${r.codigo ?? ''} ${r.error}`); return r.datos; };

const PIN = '2468', PASS = 'Frase-de-prueba-larga-2026';
const madrid = (d) => new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Madrid' }).format(d);
const HOY = madrid(new Date()); const mas = (n) => { const d = new Date(HOY + 'T12:00:00Z'); d.setUTCDate(d.getUTCDate() + n); return d.toISOString().slice(0, 10); };

const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
const pag = await ctx.newPage(); pag.setDefaultTimeout(8000);
const errores = [], fallosApi = []; let paso = 'inicio';
pag.on('pageerror', e => errores.push(`${paso}: pageerror: ${e.message}`));
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push(`${paso}: console: ${m.text()}`); });
pag.on('response', async r => { const m = /\/api\/(\w+)$/.exec(r.url()); if (!m) return; try { const j = await r.json(); if (!j.ok) fallosApi.push({ metodo: m[1], codigo: j.codigo ?? '', error: j.error }); } catch { /* sin cuerpo */ } });
/** {ok:false} que el guion provoca a propósito. */
const ESPERADOS = ['cambiarMiPin/PIN_INCORRECTO', 'cambiarRolUsuario/ULTIMO_TITULAR', 'previsualizarAlertaCalidad/VALIDACION', 'listarImpresoras/NO_IMPLEMENTADO', 'estadoActualizaciones/NO_IMPLEMENTADO', 'registrarRevision/VALIDACION'];

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
const foto = async (nombre, entera = false) => {
  if (entera) { const alto = await pag.evaluate(() => Math.min(4000, (document.querySelector('.contenido')?.scrollHeight ?? 800) + 80)); await pag.setViewportSize({ width: 1280, height: Math.max(800, alto) }); }
  await pag.waitForTimeout(350); await pag.screenshot({ path: join(CAP, nombre + '.png') });
  if (entera) await pag.setViewportSize({ width: 1280, height: 800 });
};
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(450); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = p => { paso = p; console.log(p); };
const boton = (nombre) => pag.getByRole('button', { name: nombre });
const dialogo = () => pag.locator('dialog[open]').last();
const cerrarTostadas = async () => { for (let i = 0; i < 8; i++) { const x = pag.locator('[data-prueba="tostada"] [aria-label="Cerrar este aviso"]').first(); if (!await x.isVisible().catch(() => false)) break; await x.click().catch(() => {}); } };
/** El foco no puede quedar en un botón al abrir un diálogo: un Intro de más lo pulsaría. */
const focoSeguro = async (que) => { await pag.waitForTimeout(150); const t = await pag.evaluate(() => document.activeElement?.tagName); comprobar(['INPUT', 'SELECT', 'TEXTAREA', 'DIALOG'].includes(t), `${que}: el foco no está en un botón (${t})`); return t; };
/** Espera a que se vea (la respuesta tarda un poco) y dice si se ha visto. */
const seVe = (loc) => loc.first().waitFor({ timeout: 4000 }).then(() => true, () => false);
const cabecera = () => pag.locator('.ficha-cab').innerText();

try {
  // ───────── Datos de partida ─────────
  etapa('siembra');
  await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Marta Titular', nif: 'B00000000', direccion: 'Calle Inventada 1', codigoPostal: '41000', municipio: 'Villaejemplo', telefono: '955 000 000', rgpdContacto: 'datos@farmacia.invalid', rgpdResponsable: 'Marta Titular' },
    titular: { nombre: 'Marta Titular', iniciales: 'MT', pin: PIN }, contrasena: PASS, momentos: [{ nombre: 'Desayuno', hora: '09:00' }, { nombre: 'Cena', hora: '21:00' }] });
  if (!(await api('estado')).desbloqueado) await api('desbloquear', PASS);
  await api('iniciarSesion', (await api('listarUsuarios'))[0].id, PIN);
  const diego = await api('crearUsuario', { nombre: 'Diego Técnico', iniciales: 'DT', rol: 'tecnico', pin: '1357' });
  await api('crearUsuario', { nombre: 'Elena Farmacéutica', iniciales: 'EF', rol: 'farmaceutico', numColegiado: '00000', pin: '1470' });
  const MEDS = { 654321: ['Metformina', '850 mg', 'Metformina Ejemplo 850 mg 50 comprimidos EFG', 50], 765432: ['Enalapril', '10 mg', 'Enalapril Ejemplo 10 mg 28 comprimidos EFG', 28] };
  for (const [cn, m] of Object.entries(MEDS)) await api('guardarMedicamento', { cn, nombre: m[2], principiosActivos: m[0], unidadesEnvase: m[3], color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo', ranurado: false, spdAptitud: 'apto', spdMotivo: 'Prueba', estupefaciente: false, psicotropo: false, creadoManual: true }, true);
  const mom = await api('listarMomentos');
  const centro = (await api('obtenerOCrearCentro', { nombre: 'Residencia Los Olivos', tipo: 'residencia_mayores' })).centro;
  const alta = async (nombre, apellido1, num, extra = {}, firma = true) => {
    const dni = num + 'TRWAGMYFPDXBNJZSQVHLCKE'[num % 23];
    const p = await api('guardarPaciente', { nombre, apellido1, dniNie: dni, fechaNacimiento: '1945-03-10', necesitaBraille: false, letraGrande: false, ...extra });
    for (const [cn, lote] of [['654321', 'MET26A'], ['765432', 'ENA26B']]) {
      const t = await api('guardarTratamiento', { pacienteId: p.id, principioActivo: MEDS[cn][0], dosisTexto: MEDS[cn][1], cnPreferente: cn, emblistable: true });
      await api('guardarPauta', t.id, { vigenteDesde: mas(-30), patron: 'diario', origen: 'receta', origenDetalle: 'Receta', dosis: [{ momentoId: mom[0].id, unidades: 1 }] });
      const r = await api('registrarEnvase', { pacienteId: p.id, tratamientoId: t.id, cn, lote, caducidad: mas(500), unidades: MEDS[cn][3], numeroSerie: `S${p.id}${cn}` });
      if (!r.ok) throw new Error('caja: ' + JSON.stringify(r.bloqueos));
      p['t' + cn] = t.id;
    }
    if (firma) for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, p.id, { nombre: `${nombre} ${apellido1}`, dniNie: dni, calidad: 'paciente' });
    return p;
  };
  const ana = await alta('Ana', 'López', 10000000, { telefono: '600 111 222' });
  const luis = await alta('Luis', 'Romero', 11111111, { centroId: centro.id, planta: '1', habitacion: '12' });
  const carmen = await alta('Carmen', 'Díaz', 22222222, { telefono: '600 333 444' });
  const rosa = await alta('Rosa', 'Vidal', 33333333, { telefono: '600 555 666' }, false);
  const blister = async (p, hasta) => {
    const b = await api('crearPreparacion', { pacienteId: p.id, desde: HOY, dias: 7, fechaPreparacion: HOY });
    if (hasta >= 1) await api('marcarPreparada', b.id); if (hasta >= 2) await api('validarPreparacion', b.id, {});
    if (hasta >= 3) await api('registrarEntrega', b.id, { entregadoA: `${p.nombre} ${p.apellido1}`, relacion: 'paciente', documento: p.dniNie });
    return b;
  };
  await blister(ana, 3); const bLuis = await blister(luis, 2); await blister(carmen, 1);
  await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/`); await pag.waitForSelector('.lateral');

  // ───────── Usuarios ─────────
  etapa('usuarios');
  await ir('/ajustes/usuarios'); await P('usuarios').waitFor();
  const fila = (nombre) => P('usuarios').locator('tr', { hasText: nombre });
  comprobar(await fila('Marta').getByRole('button', { name: /Desactivar/ }).count() === 0, 'en mi propia fila no se ofrece desactivar');
  await foto('01-usuarios');
  await fila('Diego').getByRole('button', { name: /Desactivar/ }).click(); await focoSeguro('desactivar usuario');
  await P('aplicar-usuario').click(); comprobar(await seVe(dialogo().getByText('Escribe el motivo')), 'sin motivo no se desactiva');
  await pag.locator('#motivo-usuario').fill('Deja la farmacia'); await foto('02-desactivar'); await pag.keyboard.press('Enter');
  await fila('Diego').getByText(/Desactivado el/).waitFor(); comprobar(true, 'la lista dice desde cuándo está desactivado');
  comprobar((await crudo('listarUsuarios')).datos.every(u => u.id !== diego.id), 'ya no sale al elegir usuario');
  comprobar(await pag.evaluate(() => document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll('.contenido .tarjeta')].every(e => e.getBoundingClientRect().right <= innerWidth) && [...document.querySelectorAll('.contenido .scroll-x')].every(e => e.scrollWidth <= e.clientWidth + 1)), 'la tabla de usuarios no se sale de la pantalla'); await foto('03-desactivado');
  await fila('Diego').getByRole('button', { name: 'Volver a activar' }).click(); await pag.locator('#motivo-usuario').fill('Vuelve a la farmacia'); await P('aplicar-usuario').click();
  await fila('Diego').getByRole('button', { name: /Desactivar/ }).waitFor(); comprobar(true, 'se puede volver a activar');
  await cerrarTostadas();
  await fila('Diego').getByRole('button', { name: /PIN nuevo/ }).click(); await pag.locator('#pin-nuevo').fill('9753'); await pag.locator('#pin-nuevo2').fill('9753'); await pag.locator('#motivo-usuario').fill('Lo ha olvidado'); await P('aplicar-usuario').click();
  await dialogo().waitFor({ state: 'hidden' }).catch(() => {});
  await fila('Diego').getByRole('button', { name: /función/i }).click(); await pag.locator('#rol-nuevo').selectOption('farmaceutico');
  comprobar(await seVe(dialogo().getByText('Podrá validar blísteres')), 'avisa de que podrá validar'); await foto('04-funcion');
  await pag.locator('#motivo-usuario').fill('Ya es farmacéutico'); await P('aplicar-usuario').click(); await fila('Diego').getByText('Farmacéutico').waitFor();
  await fila('Marta').getByRole('button', { name: /función/i }).click(); await pag.locator('#rol-nuevo').selectOption('tecnico'); await pag.locator('#motivo-usuario').fill('Prueba'); await pag.locator('#motivo-usuario').fill('Prueba de cambio'); await P('aplicar-usuario').click();
  comprobar(await seVe(dialogo().getByText('único titular activo')), 'el último titular no puede dejar de serlo'); await foto('05-ultimo-titular'); await boton('Cancelar').click();
  await P('cambiar-mi-pin').click(); comprobar(await focoSeguro('cambiar mi PIN') === 'INPUT', 'el foco está en el PIN actual');
  await pag.locator('#mi-pin-actual').fill('0000'); await pag.locator('#mi-pin-nuevo').fill('8642'); await pag.locator('#mi-pin-nuevo2').fill('8642'); await P('guardar-mi-pin').click();
  comprobar(await seVe(dialogo().getByText('PIN incorrecto')), 'sin el PIN actual no se cambia'); await foto('06-mi-pin');
  await pag.locator('#mi-pin-actual').fill(PIN); await P('guardar-mi-pin').click(); await pag.getByText('Tu PIN se ha cambiado').waitFor(); comprobar((await crudo('cambiarMiPin', '8642', PIN)).ok, 'el PIN nuevo es el que vale');
  // El programa se abre solo con la cuenta de Diego: al desactivarlo vuelve a pedir usuario.
  await api('guardarAjustes', { pedirPin: false, pedirUsuarioAlArrancar: false, usuarioPredeterminadoId: diego.id, motivo: 'Un solo puesto' });
  await ir('/ajustes/farmacia'); await ir('/ajustes/usuarios'); await fila('Diego').getByText('El programa se abre con esta cuenta').waitFor();
  await fila('Diego').getByRole('button', { name: /Desactivar/ }).click(); await pag.locator('#motivo-usuario').fill('Deja la farmacia'); await foto('07-predeterminado'); await P('aplicar-usuario').click(); await fila('Diego').getByText(/Desactivado el/).waitFor();
  const aj = await api('obtenerAjustes'); comprobar(aj.pedirUsuarioAlArrancar && aj.usuarioPredeterminadoId == null, 'el programa ya no se abre con la cuenta desactivada');
  await api('guardarAjustes', { pedirPin: true, motivo: 'Fin de la prueba' }); await cerrarTostadas();

  // ───────── Alertas de calidad ─────────
  etapa('alertas');
  await ir('/blisteres/lote'); await P('nueva-alerta').click(); comprobar(await focoSeguro('registrar alerta') === 'INPUT', 'el foco está en la referencia');
  await P('ver-a-quien').click(); comprobar(await seVe(dialogo().getByText('Escribe la referencia')), 'sin referencia no sigue');
  await pag.locator('#al-ref').fill('R_34/2026'); await P('ver-a-quien').click(); comprobar(await seVe(dialogo().getByText('necesita un CN o un lote')), 'sin CN ni lote no sigue');
  await pag.locator('#al-cn').fill('654321'); await pag.locator('#al-url').fill('https://ejemplo.com/aemps.gob.es'); await P('ver-a-quien').click();
  comprobar(await seVe(dialogo().getByText('tiene que ser de la web de la AEMPS')), 'un enlace que no es de la AEMPS no se admite'); await foto('10-alerta-datos');
  await pag.locator('#al-url').fill('https://www.aemps.gob.es/informa/nota-inventada/'); await pag.locator('#al-desc').fill('Defecto inventado para probar.');
  await P('ver-a-quien').click(); await P('todos-los-lotes').waitFor(); comprobar(await seVe(dialogo().getByText('no se puede borrar')), 'avisa de que una alerta registrada no se borra'); comprobar(true, 'sólo con CN avisa de que afecta a TODOS los lotes'); await foto('11-alerta-todos-los-lotes');
  await boton('Volver a los datos').click(); await pag.locator('#al-lote').fill('met-26a'); await P('ver-a-quien').click(); await P('afectados').waitFor();
  comprobar(await P('todos-los-lotes').count() === 0, 'con lote ya no lo dice');
  const ent = await P('afectados-entregados').innerText(); comprobar(/Ana López/.test(ent) && /600 111 222/.test(ent) && /Lo está tomando/.test(ent), 'el blíster ya entregado sale con el teléfono de la paciente');
  const sin = await P('afectados-sin-entregar').innerText(); comprobar(/Luis Romero/.test(sin) && /Carmen Díaz/.test(sin) && !/Ana/.test(sin), 'los que no se han entregado van aparte');
  comprobar((await P('afectados-cajas').locator('tbody tr').count()) === 4, 'las cuatro cajas de ese lote en custodia');
  comprobar((await api('listarAlertasCalidad')).length === 0, 'todavía no se ha guardado nada');
  await foto('12-alerta-afectados'); await P('registrar-alerta').click();
  await P('imprimir-afectados').waitFor(); await cerrarTostadas(); await foto('13-alerta-registrada');
  const nota = dialogo().getByRole('link', { name: /nota de la AEMPS/ }); comprobar(await nota.getAttribute('href') === 'https://www.aemps.gob.es/informa/nota-inventada/', 'el enlace es el de la AEMPS');
  await P('imprimir-afectados').click(); const marco = pag.frameLocator('dialog[open] iframe'); await marco.getByText('a quién afecta').waitFor();
  const hoja = await marco.locator('main').innerText(); comprobar(/600 111 222/.test(hoja) && /Avisado/.test(hoja), 'la lista para imprimir lleva teléfonos y hueco para anotar'); await foto('14-alerta-imprimir'); await boton('Cerrar').last().click();
  comprobar(/R_34\/2026/.test(await P('lista-alertas').innerText()), 'la alerta queda en la lista'); await foto('15-alertas-lista', true);
  // Bloquea de verdad: entrada de caja, preparar, validar y entregar.
  const entrada = await api('registrarEnvase', { pacienteId: carmen.id, tratamientoId: carmen.t654321, cn: '654321', lote: 'MET 26A', caducidad: mas(500), unidades: 50, numeroSerie: 'S999' });
  comprobar(!entrada.ok && entrada.bloqueos.some(b => b.codigo === 'LOTE_CON_ALERTA'), 'no deja entrar otra caja de ese lote');
  const e1 = await crudo('registrarEntrega', bLuis.id, { entregadoA: 'Luis Romero', relacion: 'paciente', documento: '11111111H' }); comprobar(!e1.ok && e1.codigo === 'ALERTA_CALIDAD', 'no deja entregar el validado');
  const prepCarmen = (await api('listarPreparaciones', { pacienteId: carmen.id, estado: 'todas' }))[0];
  comprobar(!(await crudo('validarPreparacion', prepCarmen.id, {})).ok, 'no deja validar el preparado');
  comprobar((await api('evaluarPreparacion', { pacienteId: rosa.id, desde: HOY, dias: 7, fechaPreparacion: HOY })).validable === false, 'no deja preparar con esa caja');

  // ───────── Cabecera de la ficha ─────────
  etapa('cabecera');
  await ir(`/pacientes/${rosa.id}/documentos`); await P('tabla-docs').waitFor();
  comprobar(/Faltan documentos/.test(await cabecera()), 'la cabecera dice que faltan documentos');
  comprobar(await P('docs-necesarios').locator('.etiqueta.bloqueo').count() === 2 && await P('docs-necesarios').locator('.btn.principal').count() === 2, 'los dos necesarios, en rojo y con botón principal');
  comprobar(await P('docs-otros').locator('.etiqueta.bloqueo, .btn.principal').count() === 0 && await P('docs-otros').locator('tbody tr').count() >= 3, 'los demás, ni en rojo ni con botón principal'); await foto('20-documentos', true);
  for (const c of ['consentimiento_spd', 'info_rgpd']) { await P(`doc-${c}`).click(); await focoSeguro(`documento ${c}`); await pag.locator('[data-prueba="marcar-firmado"]:not([disabled])').click(); await dialogo().waitFor({ state: 'hidden' }).catch(() => {}); await pag.waitForTimeout(500); }
  comprobar(await seVe(pag.locator('.ficha-cab').getByText('Completo')), 'al firmar, la cabecera dice «Completo» sin salir de la pestaña'); await foto('21-firmado');
  await P('docs-necesarios').getByRole('button', { name: /^Revocar/ }).first().click(); comprobar(await focoSeguro('revocar') === 'TEXTAREA', 'el foco está en el motivo');
  await pag.locator('#motivo-rev').fill('Se retira el consentimiento'); await dialogo().getByRole('button', { name: 'Revocar', exact: true }).click(); await pag.waitForTimeout(700);
  const cab = await cabecera(); comprobar(/Faltan documentos/.test(cab) && !/Sin pendientes/.test(cab), 'al revocar, la cabecera lo dice en el acto'); await foto('22-revocado');
  // Cajas: cerrar varias a la vez. La cobertura de la cabecera cambia.
  await ir(`/pacientes/${rosa.id}/cajas`); await P('cajas-en-uso').waitFor(); const antes = await cabecera(); await P('marcar-todas').check(); await P('cerrar-marcadas').click(); await focoSeguro('cerrar cajas');
  comprobar(await seVe(P('recibi-antes')), 'recuerda el recibí de devolución'); await pag.locator('#motivo-cierre').fill('Se le devuelven'); await foto('23-cerrar-varias'); await P('confirmar-cierre').click(); await pag.getByText('no tiene cajas en uso').waitFor(); await pag.waitForTimeout(400);
  comprobar(await cabecera() !== antes && /Sin cobertura/.test(await cabecera()), 'al cerrar las cajas, la cabecera pasa a «Sin cobertura»');
  // Blísteres: anular devuelve las unidades y cambia la cobertura.
  await ir(`/pacientes/${luis.id}/blisteres`); await P('lista-blisteres').waitFor(); const cobAntes = await cabecera(); await P('lista-blisteres').getByRole('button', { name: /^Anular/ }).click(); await focoSeguro('anular blíster');
  await pag.locator('#motivo-anular').fill('Lote con alerta'); await dialogo().getByRole('button', { name: 'Anular el blíster' }).click(); await P('lista-blisteres').getByText('Anulado').waitFor(); await pag.waitForTimeout(500);
  comprobar(await cabecera() !== cobAntes, 'al anular un blíster, la cabecera vuelve a contar la cobertura');

  // ───────── Pausar, dar de baja y volver ─────────
  etapa('situacion');
  await ir(`/pacientes/${carmen.id}/datos`); await P('salida-pausado').click(); await P('cabos-sueltos').getByText('Quedan 2 cajas en custodia').waitFor();
  comprobar(await seVe(P('cabos-sueltos').getByText('Hay 1 blíster sin entregar')) && await P('ir-recibi').count() === 0, 'al pausar enseña cajas y blíster sin entregar'); await focoSeguro('pausar'); await foto('30-pausar');
  await pag.getByLabel(/^Motivo/).fill('Ingreso en el hospital'); await P('confirmar-salida').click(); await P('aviso-situacion').waitFor();
  const av = await P('aviso-situacion').innerText(); comprobar(/desde el/.test(av) && /Ingreso en el hospital/.test(av), 'la ficha dice desde cuándo y por qué'); await cerrarTostadas(); await foto('31-pausado');
  await P('aviso-situacion').getByRole('button', { name: 'Volver a activar' }).click(); comprobar(await seVe(dialogo().getByText('Antes de preparar, revisa')), 'recuerda revisar tratamiento y cajas'); await pag.getByLabel(/^Motivo/).fill('Vuelve del hospital'); await foto('32-reactivar'); await P('confirmar-reactivar').click(); await P('aviso-situacion').waitFor({ state: 'detached' }); comprobar(true, 'vuelve a estar activa');
  await P('salida-baja').click(); await P('ir-recibi').waitFor(); await foto('33-baja'); await P('ir-recibi').click(); await P('tabla-docs').waitFor(); comprobar(/documentos/.test(pag.url()), 'lleva a imprimir el recibí antes de cerrar');
  await ir(`/pacientes/${carmen.id}/datos`); await P('salida-fallecido').click(); await P('cabos-sueltos').getByText('cajas en custodia').first().waitFor(); await pag.getByLabel(/^Motivo/).fill('Aviso de la familia'); await P('confirmar-salida').click(); await P('aviso-situacion').getByText('Consta como fallecido').waitFor();
  await P('reactivar').click(); await pag.getByLabel(/^Motivo/).fill('Era otra persona'); comprobar(await P('confirmar-reactivar').isDisabled(), 'un fallecido no se reactiva sin confirmar que fue un error'); await foto('34-fallecido'); await P('fue-un-error').check(); await P('confirmar-reactivar').click(); await P('aviso-situacion').waitFor({ state: 'detached' }); comprobar((await api('obtenerPaciente', carmen.id)).estado === 'activo', 'confirmándolo, sí');

  // ───────── Revisión hecha ─────────
  etapa('revision');
  await cerrarTostadas(); await ir(`/pacientes/${ana.id}`); await P('revision-hecha').first().click(); await focoSeguro('revisión hecha'); await pag.waitForTimeout(300);
  const propuesta = await pag.locator('#proxima-revision').inputValue(); comprobar(propuesta === await api('proponerRevision', HOY), 'propone la próxima a seis meses');
  await pag.locator('#proxima-revision').fill(HOY); await P('guardar-revision').click(); comprobar(await seVe(dialogo().getByText('posterior a hoy')), 'una fecha que no es posterior no se admite');
  await pag.locator('#proxima-revision').fill(mas(90)); await pag.locator('#nota-revision').fill('Sin cambios'); await foto('40-revision'); await P('guardar-revision').click(); await pag.getByText('Revisión anotada').waitFor();
  comprobar((await api('obtenerPaciente', ana.id)).proximaRevision === mas(90), 'queda la fecha elegida');
  const h = await api('listarAuditoria', { entidad: 'paciente', entidadId: String(ana.id) }); comprobar(h.some(x => x.accion === 'revisar_tratamiento' && /Sin cambios/.test(x.motivo ?? '')), 'la nota queda en el historial');

  // ───────── Centros ─────────
  etapa('centros');
  await ir('/ajustes/centros'); await P('centros').waitFor(); await foto('50-centros'); await boton('Editar Residencia Los Olivos').click(); await focoSeguro('editar centro'); await pag.locator('#ce-telefono').fill('955 777 888'); await pag.locator('#ce-contacto').fill('Enfermería');
  await P('centro-activo').uncheck(); comprobar(await seVe(dialogo().getByText('Le queda 1 paciente activo')), 'al desactivarlo dice cuántos pacientes le quedan'); await foto('51-centro'); await P('centro-activo').check(); await pag.locator('#ce-telefono').press('Enter'); await P('centros').getByText('955 777 888').waitFor();
  comprobar((await api('listarCentros'))[0].contacto === 'Enfermería', 'guarda teléfono y contacto');

  // ───────── Alta con Intro ─────────
  etapa('alta');
  await ir('/pacientes'); await boton(/Nuevo paciente/).first().click(); await pag.waitForTimeout(250);
  const orden = await dialogo().locator('h2').allInnerTexts(); comprobar(orden.indexOf('Origen del paciente') < orden.indexOf('Tarjeta sanitaria') && orden.indexOf('Contacto') < orden.indexOf('Tarjeta sanitaria'), 'origen y contacto van antes que la tarjeta sanitaria'); await foto('60-alta');
  await pag.getByLabel(/^Nombre/).first().fill('Pilar'); await pag.getByLabel(/^Primer apellido/).fill('Navas'); await pag.getByLabel('CIP autonómico').fill('XX00000000'); await pag.getByLabel('CIP autonómico').press('Enter'); await pag.waitForTimeout(300);
  comprobar(/#\/pacientes$/.test(pag.url()), 'el Intro del lector en la tarjeta no guarda a medias');
  await pag.getByLabel(/^Primer apellido/).press('Enter'); await pag.waitForURL(/#\/pacientes\/\d+/); comprobar((await api('listarPacientes', { texto: 'Navas' })).length === 1, 'Intro guarda, y una sola vez');
} catch (e) { fallos++; console.error('FALLO en', paso, '\n', e.message.split('\n').slice(0, 8).join('\n')); await pag.screenshot({ path: join(CAP, 'fallo.png') }).catch(() => {}); }

const raros = fallosApi.filter(f => !ESPERADOS.includes(`${f.metodo}/${f.codigo}`));
for (const f of raros) { fallos++; console.error('  ✗ respuesta inesperada:', f.metodo, f.codigo, f.error); }
for (const e of new Set(errores)) { fallos++; console.error('  ✗', e); }
await navegador.close(); web.close(); await srv.cerrar(); rmSync(DATOS, { recursive: true, force: true });
console.log(`\n${n} comprobaciones, ${fallos} fallos. Capturas en ${CAP}`);
process.exit(fallos ? 1 : 0);
