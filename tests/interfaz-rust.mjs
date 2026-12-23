// Recorrido clínico COMPLETO por la interfaz, con Chromium, contra el backend de Rust (src-tauri/dev-servidor) y la
// interfaz compilada. Todo se hace por pantalla, como lo haría la farmacia, desde una carpeta de datos vacía:
// primer uso → iniciar sesión → alta de paciente → medicamento a mano → tratamiento con pauta → consentimientos →
// entrada de caja con DataMatrix (texto GS1) → preparación → validación → etiqueta y hoja (vista) → entrega →
// copia de seguridad → bloquear y desbloquear → auditoría.
//
//   npm run build:interfaz && node tests/interfaz-rust.mjs
//   SPD_CAPTURAS=capturas/rust/recorrido (por defecto)
//
// Datos inventados (ningún paciente real). Recoge los errores de consola y TODAS las respuestas {ok:false} del
// backend; las que no estén en la lista de esperadas hacen fallar el recorrido.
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

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5191), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5192);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'recorrido-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/recorrido'); mkdirSync(CAP, { recursive: true });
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

// ── datos inventados ──
const PIN = '2468', PASS = 'Frase-de-prueba-larga-2026';
const CN = '654321';
// DataMatrix de la caja: GTIN-14 del CN (847000 + CN + dígito de control), caducidad 31/12/2028, lote y serie con GS.
const digitoControlGS1 = (d) => { let s = 0; [...d].reverse().forEach((c, i) => { s += Number(c) * (i % 2 === 0 ? 3 : 1); }); return (10 - (s % 10)) % 10; };
const GS = '\x1d';
const ean13 = '847000' + CN + digitoControlGS1('847000' + CN);
const gtin14 = '0' + ean13;
const LOTE = 'MET26A';
const DATAMATRIX = `01${gtin14}17281231${'10' + LOTE}${GS}21SERIE0001`;

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1, locale: 'es-ES', timezoneId: 'Europe/Madrid' });  // como un equipo en España: el servidor fecha «hoy» en hora de Madrid
const pag = await ctx.newPage();
const errores = [];
pag.on('pageerror', e => errores.push('pageerror: ' + e.message));
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push('console: ' + m.text()); });
// Respuestas del backend: todas las llamadas y los {ok:false}, con el paso en que ocurrieron.
let paso = 'inicio';
const llamadas = [], fallosApi = [];
// SPD_FORMAS=<fichero>: guarda la FORMA de cada respuesta (claves, tipos, null) para comparar dos backends.
const formas = [];
const forma = (v) => v === null ? 'null' : Array.isArray(v) ? [...new Set(v.map(x => JSON.stringify(forma(x))))].sort().map(x => JSON.parse(x))
  : typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map(k => [k, forma(v[k])])) : typeof v;
pag.on('response', async r => {
  const m = /\/api\/(\w+)$/.exec(r.url()); if (!m) return;
  llamadas.push(m[1]);
  if (process.env.SPD_FORMAS) { try { formas.push({ paso, metodo: m[1], args: JSON.parse(r.request().postData() ?? '{}').args, forma: forma(await r.json()) }); } catch { /* sin cuerpo */ } }
  try { const j = await r.json(); if (!j.ok) fallosApi.push({ paso, metodo: m[1], codigo: j.codigo ?? '', error: j.error }); } catch { fallosApi.push({ paso, metodo: m[1], codigo: 'HTTP ' + r.status(), error: 'respuesta sin JSON' }); }
});
// {ok:false} que el recorrido provoca a propósito (o que da el backend sin Tauri); cualquier otro es un desajuste.
const ESPERADOS = [
  { paso: 'bloquear-desbloquear', metodo: 'desbloquear', codigo: 'CONTRASENA_INCORRECTA' },
  // Una lectura de ajustes que ya iba de camino al pulsar «Bloquear» recibe BLOQUEADO: quien la pide la ignora y se
  // queda con los valores seguros (el inicio de sesión sigue pidiendo el PIN). Pasa de vez en cuando, según el reloj.
  { paso: 'bloquear-desbloquear', metodo: 'obtenerAjustes', codigo: 'BLOQUEADO' },
  { paso: 'copia', metodo: 'crearCopia', codigo: 'SIN_CARPETA_COPIAS' },
  { paso: 'copia', metodo: 'elegirCarpeta', codigo: 'NO_IMPLEMENTADO' },
  { metodo: 'listarImpresoras', codigo: 'NO_IMPLEMENTADO' },
  { metodo: 'estadoActualizaciones', codigo: 'NO_IMPLEMENTADO' },
];
const esperado = (f) => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);

let fallos = 0, n = 0;
const comprobar = (cond, msg) => { n++; if (!cond) { fallos++; console.error('  ✗', msg); } else console.log('  ✓', msg); };
// `entera`: la pantalla desplaza dentro de .contenido, así que para verla entera se agranda la ventana un momento.
const foto = async (nombre, entera = false) => {
  await pag.evaluate(() => document.querySelector('.contenido')?.scrollTo(0, 0));
  if (entera) { const alto = await pag.evaluate(() => Math.min(4000, (document.querySelector('.contenido')?.scrollHeight ?? 800) + 80)); await pag.setViewportSize({ width: 1280, height: Math.max(800, alto) }); }
  await pag.waitForTimeout(400); await pag.screenshot({ path: join(CAP, nombre + '.png') });
  if (entera) await pag.setViewportSize({ width: 1280, height: 800 });
};
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(400); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = (p) => { paso = p; console.log(p); };
const sigue = async () => { await pag.getByRole('button', { name: /Continuar|Crear mi farmacia|Comprobar y continuar/ }).click(); await pag.waitForTimeout(300); };
const cerrarTostadas = async () => { const b = pag.getByRole('button', { name: 'Cerrar todas' }); if (await b.isVisible().catch(() => false)) await b.click(); };

let pacienteId = null;
try {
  // ───────── 1. Primer uso ─────────
  etapa('primer-uso');
  await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/`); await pag.waitForSelector('text=Vamos a preparar');
  await foto('01-primer-uso');
  await pag.getByLabel(/He leído y acepto/).check(); await sigue();
  await pag.getByLabel('Nombre de la farmacia').fill('Farmacia de Pruebas'); await pag.getByLabel(/Titular \(nombre/).fill('Titular de Pruebas');
  await pag.getByLabel('Municipio').fill('Villaejemplo'); await sigue();
  await pag.getByLabel('PIN (4 a 8 cifras)').fill(PIN); await pag.getByLabel('Repite el PIN').fill(PIN); await sigue();
  await pag.getByLabel(/^Contraseña\s*\*?$/).fill(PASS); await pag.getByLabel('Repite la contraseña').fill(PASS); await sigue();
  await pag.waitForSelector('text=Momentos de toma'); await sigue();
  await pag.waitForSelector('.clave');
  const grupos = (await pag.locator('.clave .cod').allInnerTexts()).map(t => t.trim());
  comprobar(grupos.length >= 8 && grupos.every(g => /^[A-Z2-7]{1,5}$/.test(g)), 'la clave de recuperación sale en grupos Base32');
  if (!grupos.every(g => /^[A-Z2-7]{1,5}$/.test(g))) console.log('   grupos:', grupos.length, grupos.slice(0, 3));
  await pag.getByLabel(/Ya he guardado/).check(); await sigue();
  const campos = pag.locator('input[maxlength="5"]');
  for (let i = 0; i < await campos.count(); i++) { const et = await campos.nth(i).evaluate(e => document.querySelector(`label[for="${e.id}"]`).textContent); const k = +/\d+/.exec(et)[0]; await campos.nth(i).fill(grupos[k - 1]); }
  await sigue(); await pag.waitForSelector('text=Todo listo');
  await pag.getByRole('button', { name: /Empezar a usar/ }).click();
  // Sin carpeta de copias no se hace ninguna copia: «Hoy» lo dice en rojo (bloqueo que no se puede quitar).
  const AVISO_SIN_CARPETA = 'No se está haciendo ninguna copia de seguridad';
  const avisoHoy = (texto) => P('aviso-hoy').filter({ hasText: texto });
  await avisoHoy(AVISO_SIN_CARPETA).waitFor();
  comprobar(true, 'primer uso terminado: pantalla «Hoy»');
  const tareaSinCarpeta = avisoHoy(AVISO_SIN_CARPETA);
  comprobar(await tareaSinCarpeta.evaluate(e => e.classList.contains('bloqueo')), 'sin carpeta de copias, «Hoy» enseña un bloqueo');
  comprobar(await pag.locator('section[aria-label="Hay que resolver ya"]').filter({ hasText: AVISO_SIN_CARPETA }).count() === 1, 'el aviso va en «Hay que resolver ya»');
  comprobar(await tareaSinCarpeta.locator('[data-prueba="aviso-quitar"]').count() === 0, 'el aviso de copias sin carpeta no se puede quitar');
  await P('sin-copias-barra').waitFor();
  comprobar(await pag.getByText('Copia de seguridad atrasada').count() === 0, 'la barra dice «Sin copias de seguridad», no «atrasada»');
  await foto('02-hoy');
  await tareaSinCarpeta.getByRole('button', { name: /^Elegir carpeta/ }).click();
  await pag.waitForSelector('text=Ninguna: no se están haciendo copias');
  comprobar(pag.url().endsWith('#/ajustes/copias'), '«Elegir carpeta» lleva a Ajustes → Copias de seguridad');
  comprobar(await P('sin-carpeta-copias').evaluate(e => getComputedStyle(e).color) === await pag.locator('.aviso.bloqueo').first().evaluate(e => getComputedStyle(e).color), 'en Ajustes, «Ninguna» sale en rojo');
  await foto('02b-ajustes-copias-sin-carpeta');
  await ir('/hoy');

  // ───────── 2. Iniciar sesión (tras bloquear) ─────────
  etapa('iniciar-sesion');
  await pag.getByRole('button', { name: 'Bloquear' }).click(); await pag.waitForSelector('text=Programa bloqueado');
  await pag.getByLabel(/Contraseña de la farmacia/).fill(PASS); await pag.keyboard.press('Enter');
  await pag.waitForSelector('text=¿Quién eres?'); await foto('03-quien-eres');
  await pag.getByLabel('PIN').fill(PIN); await pag.keyboard.press('Enter');
  await avisoHoy(AVISO_SIN_CARPETA).waitFor();
  comprobar(await pag.getByText('Titular de Pruebas').first().isVisible(), 'sesión iniciada con el PIN del titular');

  // Datos de la farmacia que los consentimientos exigen (sin ellos no se puede registrar la firma).
  await ir('/ajustes/farmacia'); await pag.getByLabel('NIF').fill('B12345678'); await pag.getByLabel('Dirección').fill('Calle Inventada 1');
  await pag.getByLabel('Contacto para protección de datos').fill('datos@farmacia.invalid');
  await pag.getByRole('button', { name: 'Guardar', exact: true }).click(); await pag.waitForTimeout(600);

  // ───────── 3. Medicamento dado de alta a mano y aspecto confirmado ─────────
  etapa('medicamento');
  await ir('/medicamentos'); await P('nuevo-med').click();
  await P('alta-cn').fill(CN); await P('alta-nombre').fill('Metformina Ejemplo 850 mg 28 comprimidos'); await P('alta-unidades').fill('28');
  await foto('04-medicamento-alta');
  await P('alta-guardar').click(); await pag.waitForSelector('[data-prueba="ficha-med"]');
  comprobar((await pag.locator('[data-prueba="ficha-med"] h2').innerText()).includes('Metformina'), 'el alta manual abre su ficha');
  await P('color').selectOption('blanco'); await P('forma').selectOption('oblongo');
  await P('descripcion').fill('Comprimido blanco, oblongo, ranurado');
  await P('aptitud').selectOption('apto');
  await P('confirmar-aspecto').click(); await pag.waitForSelector('#ok-form');
  comprobar(true, 'aspecto confirmado por el farmacéutico');
  await foto('05-medicamento-ficha');

  // ───────── 4. Alta de paciente ─────────
  etapa('paciente');
  await ir('/pacientes'); await pag.getByRole('button', { name: 'Nuevo paciente' }).first().click();
  await pag.getByLabel(/^Nombre\s*\*?$/).fill('Paciente'); await pag.getByLabel('Primer apellido').fill('Ficticio'); await pag.getByLabel('Segundo apellido').fill('Prueba');
  await pag.getByLabel('Fecha de nacimiento').fill('1940-01-15'); await pag.getByLabel('DNI / NIE').fill('12345678Z'); await pag.getByLabel('Teléfono', { exact: true }).fill('600000000');
  await foto('06-paciente-nuevo');
  await pag.getByRole('button', { name: 'Crear paciente' }).click(); await pag.waitForSelector('h1:has-text("Paciente Ficticio")');
  pacienteId = Number(/pacientes\/(\d+)/.exec(pag.url())?.[1]);
  comprobar(Number.isInteger(pacienteId) && pacienteId > 0, `ficha del paciente creada (id ${pacienteId})`);
  await pag.getByRole('tab', { name: 'Datos' }).click(); await pag.getByRole('button', { name: 'Añadir dato' }).click();
  await pag.getByLabel(/^Descripción/).fill('Penicilina'); await pag.getByRole('button', { name: 'Guardar', exact: true }).click();
  await pag.waitForSelector('.etiqueta.alergia');
  comprobar(true, 'alergia registrada');

  // ───────── 5. Tratamiento con pauta ─────────
  etapa('tratamiento');
  await pag.getByRole('tab', { name: /Tratamiento/ }).click(); await pag.getByRole('button', { name: 'Nuevo tratamiento' }).first().click();
  await pag.getByLabel('Medicamento o principio activo').fill('Metformina'); await pag.getByLabel('Dosis del envase (texto)').fill('850 mg');
  await pag.getByLabel(/Código nacional \(CN\) del envase/).fill(CN);
  await foto('07-tratamiento-nuevo');
  await pag.getByRole('button', { name: 'Guardar y definir la pauta' }).click(); await pag.waitForSelector('text=Pauta de Metformina');
  await pag.getByLabel('Dosis en Desayuno').selectOption('1'); await pag.getByLabel('Dosis en Cena').selectOption('1');
  await pag.getByLabel(/Detalle del origen/).fill('Receta de prueba');
  await foto('08-pauta');
  await pag.getByRole('button', { name: 'Guardar pauta' }).click(); await pag.waitForSelector('.pauta-texto:has-text("desayuno")');
  comprobar((await pag.locator('.pauta-texto').first().innerText()).includes('cena'), 'pauta guardada: desayuno y cena');
  await cerrarTostadas(); await foto('09-tratamiento');

  // ───────── 6. Consentimientos ─────────
  etapa('consentimientos');
  await ir(`/pacientes/${pacienteId}/documentos`); await pag.waitForSelector('[data-prueba="tabla-docs"]');
  comprobar(await pag.locator('#docs-faltan').isVisible(), 'avisa de que faltan consentimientos');
  for (const cod of ['consentimiento_spd', 'info_rgpd']) {
    await P('doc-' + cod).click(); await pag.waitForSelector('[data-prueba="texto-documento"]');
    if (cod === 'consentimiento_spd') await foto('10-consentimiento');
    await P('marcar-firmado').click(); await pag.waitForTimeout(500);
  }
  comprobar(await pag.locator('#docs-completos').isVisible(), 'consentimientos completos tras firmar');

  // ───────── 7. Entrada de caja con DataMatrix ─────────
  etapa('caja');
  await ir('/cajas'); await pag.waitForSelector('#busca-paciente');
  await pag.fill('#busca-paciente', 'Ficticio'); await pag.waitForSelector('[role=option]'); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[data-prueba="paciente-elegido"]');
  await P('escaneo').fill(DATAMATRIX); await pag.keyboard.press('Enter');
  // Leída entera, de su tratamiento y sin avisos: se guarda sola, sin otro Intro.
  await pag.waitForSelector('#exito', { timeout: 8000 }).catch(() => {});
  comprobar((await pag.locator('#exito').innerText().catch(() => '')).includes(LOTE), 'el DataMatrix completo guarda la caja con su lote');
  comprobar(/31\/12\/2028/.test(await P('entradas-hoy').innerText()), 'y con su caducidad');
  await foto('11-caja-datamatrix');
  comprobar((await P('entradas-hoy').innerText()).includes(LOTE), 'la caja aparece en «Entradas de hoy»');
  // la misma caja otra vez: el programa pregunta (no la mete dos veces sin decirlo)
  await P('escaneo').fill(DATAMATRIX); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[data-prueba="resumen-envase"]'); await pag.waitForTimeout(600);
  // Mismo nº de serie: es la MISMA caja física. Bloquea (no basta con preguntar) y «Guardar» no se puede pulsar.
  await pag.waitForSelector('text=Ese nº de serie ya está registrado');
  comprobar(await P('guardar').isDisabled(), 'la misma caja (mismo nº de serie) escaneada otra vez: bloquea y no deja guardarla');
  await pag.getByText('Ese nº de serie ya está registrado').scrollIntoViewIfNeeded(); await pag.waitForTimeout(200);
  await pag.screenshot({ path: join(CAP, '12-caja-repetida.png') });
  await ir(`/pacientes/${pacienteId}/cajas`); await pag.waitForSelector('[data-prueba="cajas-en-uso"]');
  comprobar((await P('cajas-en-uso').locator('tbody tr').count()) === 1, 'al cancelar, el paciente sigue con una sola caja');

  // ───────── 8. Preparación ─────────
  etapa('preparacion');
  await ir(`/preparar/${pacienteId}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  await pag.selectOption('[data-prueba="dias"]', '7'); await pag.waitForTimeout(1200);
  const hoy = pag.getByRole('button', { name: /^Hoy ·/ });
  if (await hoy.isVisible().catch(() => false)) { await hoy.click(); await pag.waitForTimeout(1200); }
  await foto('13-preparar-revisar');
  comprobar(await P('empezar-llenar').isEnabled(), 'con caja, pauta, aspecto y consentimientos se puede empezar a llenar');
  await P('empezar-llenar').click(); await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="siguiente"]');
  await foto('14-preparar-llenar');
  let vueltas = 0;
  while (await P('siguiente').count() && vueltas++ < 100) { await P('marcar-siguiente').click(); await pag.waitForTimeout(280); }
  const avance = await P('total-avance').innerText();
  comprobar(/^(\d+) de \1 /.test(avance), `todos los puestos marcados (${avance})`);
  await P('temperatura').fill('21,5'); await P('humedad').fill('45');
  await P('marcar-preparado').click();

  // ───────── 9. Validación ─────────
  etapa('validacion');
  await pag.waitForSelector('[data-prueba="validar"]');
  await foto('15-validar', true);
  comprobar(await P('validar').isDisabled(), '«Validar» exige marcar la comparación');
  await P('he-comparado').check();
  if (await P('alergia-revisada').count()) await P('alergia-revisada').check();
  await P('validar').click();
  await pag.waitForSelector('#validada');
  comprobar(true, 'preparación validada');

  // ───────── 10. Etiqueta y hoja del paciente (sólo la vista) ─────────
  etapa('etiqueta-hoja');
  await pag.waitForSelector('iframe'); await pag.waitForTimeout(800);
  const htmlEtiqueta = await pag.frameLocator('iframe').first().locator('body').innerText().catch(() => '');
  comprobar(htmlEtiqueta.includes('Ficticio') || htmlEtiqueta.includes('FICTICIO'), 'la etiqueta lleva el nombre del paciente');
  comprobar(htmlEtiqueta.includes(LOTE), 'la etiqueta lleva el lote de la caja');
  await foto('16-etiqueta', true);
  await P('pestana-hoja').click(); await pag.waitForTimeout(1200);
  await foto('17-hoja-paciente', true);

  // ───────── 11. Entrega ─────────
  etapa('entrega');
  await P('registrar-entrega').click(); await pag.waitForSelector('[data-prueba="confirmar-entrega"]');
  // Recoge el propio paciente: su DNI (obligatorio por defecto; se comprueba la letra y que sea el de su ficha).
  await P('recoge-documento').fill('12345678Z');
  await foto('18-entrega');
  await P('confirmar-entrega').click(); await pag.waitForSelector('#entregada');
  comprobar(true, 'entrega registrada');
  await foto('19-entregada');
  await ir(`/pacientes/${pacienteId}/blisteres`); await pag.waitForSelector('[data-prueba="lista-blisteres"]');
  await foto('20-ficha-blisteres');

  // ───────── 12. Copia de seguridad ─────────
  etapa('copia');
  await ir('/ajustes/copias'); await pag.getByRole('button', { name: 'Crear copia ahora' }).click();
  // Como en el TS, la copia manual exige una carpeta elegida en Ajustes; aquí no se inventa ninguna.
  await pag.waitForSelector('text=No hay carpeta de copias configurada');
  comprobar(true, 'sin carpeta elegida, «Crear copia ahora» lo dice y no hace nada');
  await foto('21a-copia-sin-carpeta');
  await cerrarTostadas();
  // «Elegir carpeta…» abre el diálogo del sistema: sin Tauri responde NO_IMPLEMENTADO.
  await pag.getByRole('button', { name: 'Elegir carpeta…' }).click(); await pag.waitForTimeout(600);
  await cerrarTostadas();
  // Lo que haría el diálogo: guardar la carpeta en los ajustes (por el backend, con la misma sesión).
  const carpetaCopias = join(DATOS, 'copias-elegidas'); mkdirSync(carpetaCopias, { recursive: true });
  const rAj = await (await fetch(`http://127.0.0.1:${PUERTO_API}/api/guardarAjustes`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ args: [{ carpetaCopias }] }) })).json();
  comprobar(rAj.ok, 'carpeta de copias guardada en los ajustes' + (rAj.ok ? '' : ': ' + rAj.error));
  // Con el diálogo de verdad, Ajustes avisa al resto de la interfaz; aquí se guardó por detrás, así que se recarga.
  await pag.reload(); await ir('/hoy');
  await avisoHoy('Todavía no se ha hecho ninguna copia de seguridad.').waitFor();
  comprobar(await P('sin-copias-barra').count() === 0, 'con carpeta elegida, la barra ya no dice «Sin copias de seguridad»');
  comprobar(await avisoHoy(AVISO_SIN_CARPETA).count() === 0, 'con carpeta elegida, desaparece el bloqueo de «Hoy»');
  comprobar(await avisoHoy('Todavía no se ha hecho ninguna copia de seguridad.').evaluate(e => e.classList.contains('atencion')), 'con carpeta y sin copias, «Hoy» avisa (atención)');
  await foto('21-hoy-1-con-carpeta-sin-copias');
  await ir('/ajustes/copias');
  comprobar(await P('sin-carpeta-copias').count() === 0 && (await pag.locator('dl.par').first().innerText()).includes(carpetaCopias), 'Ajustes enseña la carpeta elegida');
  await pag.getByRole('button', { name: 'Crear copia ahora' }).click();
  await pag.waitForSelector('text=Copia de seguridad creada.');
  await pag.waitForSelector('table:has-text("Restaurar")');
  comprobar(await pag.getByRole('button', { name: /^Restaurar la copia/ }).count() === 1, 'la copia aparece en la lista');
  await cerrarTostadas(); await foto('21-copia');
  await ir('/hoy'); await pag.waitForSelector('.cifras'); await pag.waitForTimeout(300);
  comprobar(await P('aviso-hoy').filter({ hasText: /copia de seguridad/ }).count() === 0, 'con una copia reciente, «Hoy» ya no avisa de copias');
  await foto('21-hoy-2-con-copia'); await ir('/ajustes/copias');

  // Restaurar esa copia (la contraseña de la farmacia y la palabra RESTAURAR): los datos siguen ahí.
  etapa('restaurar');
  await pag.getByRole('button', { name: /^Restaurar la copia/ }).click();
  await pag.getByLabel(/^Contraseña de la farmacia/).fill(PASS); await pag.getByLabel(/Escribe RESTAURAR/).fill('RESTAURAR');
  await foto('21b-restaurar');
  await pag.getByRole('button', { name: /^Restaurar copia del/ }).click();
  await pag.waitForSelector('text=Restaurar una copia', { state: 'detached', timeout: 20000 });
  // Restaurar cierra la sesión: la interfaz tiene que pedir el PIN (no seguir como si nada).
  await pag.waitForSelector('text=¿Quién eres?');
  comprobar(true, 'tras restaurar, pide otra vez el PIN');
  await foto('21c-restaurada');
  await pag.getByLabel('PIN').fill(PIN); await pag.keyboard.press('Enter'); await pag.waitForSelector('text=¿Quién eres?', { state: 'detached' });
  await cerrarTostadas();
  await ir(`/pacientes/${pacienteId}/blisteres`); await pag.waitForSelector('[data-prueba="lista-blisteres"]');
  comprobar((await P('lista-blisteres').innerText()).includes('Entregado'), 'tras restaurar, el blíster entregado sigue ahí');

  // ───────── 13. Bloquear y desbloquear ─────────
  etapa('bloquear-desbloquear');
  await pag.getByRole('button', { name: 'Bloquear' }).click(); await pag.waitForSelector('text=Programa bloqueado');
  await foto('22-bloqueado');
  await pag.getByLabel(/Contraseña de la farmacia/).fill('no-es-la-contrasena'); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[role=alert]');
  comprobar(true, 'una contraseña equivocada no desbloquea');
  await pag.waitForTimeout(2500);
  await pag.getByLabel(/Contraseña de la farmacia/).fill(PASS); await pag.keyboard.press('Enter');
  await pag.waitForSelector('text=¿Quién eres?');
  await pag.getByLabel('PIN').fill(PIN); await pag.keyboard.press('Enter');
  // Vuelve a la pantalla en la que estaba (los blísteres del paciente), con la sesión del titular.
  await pag.waitForSelector('text=¿Quién eres?', { state: 'detached' });
  await pag.waitForSelector('[data-prueba="lista-blisteres"]');
  comprobar(await pag.getByRole('button', { name: 'Bloquear' }).isVisible(), 'desbloqueado con la contraseña y el PIN: vuelve a donde estaba');
  await ir(`/pacientes/${pacienteId}/historial`); await pag.waitForSelector('[data-prueba="historial"]');
  await foto('23-historial');

  // Contraseña perdida: la clave de recuperación abre los datos y pone una contraseña nueva.
  etapa('recuperar');
  const PASS2 = 'Otra-frase-de-prueba-2027';
  await pag.getByRole('button', { name: 'Bloquear' }).click(); await pag.waitForSelector('text=Programa bloqueado');
  await pag.getByRole('button', { name: 'He perdido la contraseña' }).click();
  await pag.getByLabel('Clave de recuperación').fill(grupos.join('-'));
  await pag.getByLabel(/^Contraseña nueva/).fill(PASS2); await pag.getByLabel('Repite la contraseña nueva').fill(PASS2);
  await foto('23b-recuperar');
  await pag.getByRole('button', { name: /Cambiar contraseña y entrar/ }).click();
  await pag.waitForSelector('text=Recuperar el acceso', { state: 'detached', timeout: 90000 });
  await pag.waitForTimeout(800); await foto('23c-recuperado');
  const quien = pag.getByText('¿Quién eres?');
  if (await quien.isVisible().catch(() => false)) { await pag.getByLabel('PIN').fill(PIN); await pag.keyboard.press('Enter'); await pag.waitForSelector('text=¿Quién eres?', { state: 'detached' }); }
  await pag.getByRole('button', { name: 'Bloquear' }).click(); await pag.waitForSelector('text=Programa bloqueado');
  await pag.getByLabel(/Contraseña de la farmacia/).fill(PASS2); await pag.keyboard.press('Enter');
  await pag.waitForSelector('text=¿Quién eres?');
  comprobar(true, 'con la clave de recuperación se pone una contraseña nueva, y la nueva abre');
  await pag.getByLabel('PIN').fill(PIN); await pag.keyboard.press('Enter'); await pag.waitForSelector('text=¿Quién eres?', { state: 'detached' });

  // ───────── 14. Auditoría ─────────
  etapa('auditoria');
  await ir('/auditoria'); await pag.waitForSelector('[data-prueba="tabla-auditoria"]');
  await P('verificar').click(); await pag.waitForSelector('#veredicto');
  comprobar((await pag.locator('#veredicto').innerText()).includes('Todo en orden'), 'la cadena de auditoría está íntegra');
  await foto('24-auditoria');
} catch (e) {
  fallos++; console.error(`FALLO en «${paso}»:`, e.message.split('\n').slice(0, 4).join(' ')); await pag.screenshot({ path: join(CAP, 'zz-fallo.png'), fullPage: true }).catch(() => {});
}

await pag.waitForTimeout(300);
const inesperados = fallosApi.filter(f => !esperado(f));
console.log(`\nLlamadas al backend: ${llamadas.length} (${new Set(llamadas).size} métodos distintos)`);
if (fallosApi.length) console.log('Respuestas {ok:false}:\n' + fallosApi.map(f => `  ${esperado(f) ? '·' : '✗'} [${f.paso}] ${f.metodo}: ${f.codigo} ${f.error}`).join('\n'));
if (errores.length) console.error('Errores de consola:\n  ' + [...new Set(errores)].join('\n  '));
comprobar(llamadas.length > 0, 'el recorrido habló con el backend');
comprobar(!inesperados.length, 'ninguna respuesta {ok:false} inesperada');
comprobar(!errores.length, 'ningún error de consola');
if (process.env.SPD_FORMAS) (await import('node:fs')).writeFileSync(process.env.SPD_FORMAS, JSON.stringify(formas, null, 1));
await navegador.close(); web.close(); await srv.cerrar();
if (!process.env.SPD_CONSERVAR_DATOS) rmSync(DATOS, { recursive: true, force: true });
console.log(`\n${n - fallos}/${n} comprobaciones correctas`);
process.exit(fallos ? 1 : 0);
