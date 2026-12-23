// Rehace las capturas del manual de usuario (docs/manual/img/*.png) con la interfaz actual, contra el backend de
// Rust (src-tauri/dev-servidor), como tests/interfaz-rust.mjs. Todo se hace por pantalla, como lo haría la farmacia,
// desde una carpeta de datos vacía. Ventana de 1280×800 con densidad 2 (las imágenes las lee una persona).
//
//   npm run build:interfaz && node docs/manual/capturas.mjs
//
// Datos INVENTADOS (ninguna farmacia ni paciente real): «Farmacia Luz del Sur», titular «Marta Etxeberria»,
// paciente «Ana López Pérez» (86 años, Residencia Los Olivos), Metformina y Enalapril de CN ficticios.
// Para compilar el dev-servidor sin pisar otros builds: CARGO_TARGET_DIR=src-tauri/target-agente-capturas (por defecto).
import http from 'node:http';
import { createRequire } from 'node:module';
import { mkdirSync, mkdtempSync, readFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, extname, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const AQUI = dirname(fileURLToPath(import.meta.url));
const RAIZ = join(AQUI, '..', '..');
const require = createRequire(import.meta.url);
process.env.PLAYWRIGHT_BROWSERS_PATH ??= '/opt/pw-browsers';
process.env.CARGO_TARGET_DIR ??= join(RAIZ, 'src-tauri', 'target-agente-capturas');
const { chromium } = require('/opt/node22/lib/node_modules/playwright');
const { arrancarServidorRust } = await import(pathToFileURL(join(RAIZ, 'tests/ayudas/servidor-rust.mjs')).href);

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5291), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5292);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'capturas-manual-'));
const IMG = join(AQUI, 'img'); mkdirSync(IMG, { recursive: true });
const DIST = join(RAIZ, 'dist/interfaz');
if (!existsSync(join(DIST, 'index.html'))) { console.error('Falta la interfaz compilada: npm run build:interfaz'); process.exit(2); }

// ── backend de Rust + servidor estático con proxy /api (sin Origin, Host local, como Vite) ──
const srv = await arrancarServidorRust({ puerto: PUERTO_API, datos: DATOS, sinRed: true });
const TIPOS = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.map': 'application/json', '.woff2': 'font/woff2' };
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
const PIN = '2468', PASS = 'Frase-de-ejemplo-larga-2026';
const digitoControlGS1 = (d) => { let s = 0; [...d].reverse().forEach((c, i) => { s += Number(c) * (i % 2 === 0 ? 3 : 1); }); return (10 - (s % 10)) % 10; };
const GS = '\x1d';
// DataMatrix de una caja: GTIN-14 del CN (847000 + CN + dígito de control), caducidad, lote y serie.
const datamatrix = (cn, aammdd, lote, serie) => { const e = '847000' + cn; return `010${e}${digitoControlGS1(e)}17${aammdd}10${lote}${GS}21${serie}`; };
const MEDS = [
  { cn: '654321', nombre: 'Metformina Ejemplo 850 mg 28 comprimidos', pa: 'Metformina', dosis: '850 mg', color: 'blanco', forma: 'oblongo',
    descripcion: 'Comprimido blanco, oblongo, ranurado', partible: 'si', lote: 'MET26A', cad: '281231', serie: 'SERIE0001' },
  { cn: '765432', nombre: 'Enalapril Ejemplo 10 mg 28 comprimidos', pa: 'Enalapril', dosis: '10 mg', color: 'blanco', forma: 'redondo',
    descripcion: 'Comprimido blanco, redondo, ranurado (grabado: E10)', partible: 'no', marcas: 'E10', lote: 'ENA26B', cad: '290630', serie: 'SERIE0002' },
];

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
const pag = await ctx.newPage();
const errores = [];
pag.on('pageerror', e => errores.push('pageerror: ' + e.message));
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push('console: ' + m.text()); });

const P = s => pag.locator(`[data-prueba="${s}"]`);
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const sigue = async () => { await pag.getByRole('button', { name: /Continuar|Crear mi farmacia|Comprobar y continuar/ }).click(); await pag.waitForTimeout(300); };
const cerrarTostadas = async () => {
  const b = P('cerrar-todas-tostadas');
  // Con un diálogo abierto, el fondo no recibe clics: se pulsa el botón desde el DOM.
  if (await b.count()) await b.evaluate(e => e.click());
  // Una sola tostada no lleva «Cerrar todas»: se cierra con su propio botón.
  const x = pag.locator('[data-prueba="tostada"] [aria-label="Cerrar este aviso"]');
  for (let i = 0; i < 10 && await x.count(); i++) await x.first().evaluate(e => e.click()).catch(() => {});
  await pag.waitForTimeout(300);
};
// Ninguna foto debe enseñar el distintivo «Sin copias de seguridad» (se elige carpeta y se hace copia al principio).
const foto = async (nombre, { tostadas = false } = {}) => {
  if (!tostadas) await cerrarTostadas();
  if (await P('sin-copias-barra').count()) throw new Error(`«${nombre}»: la barra enseña «Sin copias de seguridad»`);
  await pag.waitForTimeout(400);
  await pag.screenshot({ path: join(IMG, nombre + '.png') });
  console.log('  ✓', nombre + '.png');
};

let paso = 'inicio';
try {
  // ───────── Primer uso: clave de recuperación ─────────
  paso = 'primer-uso';
  await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/`); await pag.waitForSelector('text=Vamos a preparar');
  await pag.getByLabel(/He leído y acepto/).check(); await sigue();
  await pag.getByLabel('Nombre de la farmacia').fill('Farmacia Luz del Sur');
  await pag.getByLabel(/Titular \(nombre/).fill('Marta Etxeberria');
  await pag.getByLabel('NIF').fill('B00000000');
  await pag.getByLabel('Dirección').fill('Calle Inventada 1');
  await pag.getByLabel('Código postal').fill('41000');
  await pag.getByLabel('Municipio').fill('Villaejemplo');
  await pag.getByLabel('Teléfono').fill('955 000 000');
  await sigue();
  await pag.getByLabel('PIN (4 a 8 cifras)').fill(PIN); await pag.getByLabel('Repite el PIN').fill(PIN); await sigue();
  await pag.getByLabel(/^Contraseña\s*\*?$/).fill(PASS); await pag.getByLabel('Repite la contraseña').fill(PASS); await sigue();
  await pag.waitForSelector('text=Momentos de toma'); await sigue();
  await pag.waitForSelector('.clave');
  await foto('clave');
  const grupos = (await pag.locator('.clave .cod').allInnerTexts()).map(t => t.trim());
  await pag.getByLabel(/Ya he guardado/).check(); await sigue();
  const campos = pag.locator('input[maxlength="5"]');
  for (let i = 0; i < await campos.count(); i++) { const et = await campos.nth(i).evaluate(e => document.querySelector(`label[for="${e.id}"]`).textContent); const k = +/\d+/.exec(et)[0]; await campos.nth(i).fill(grupos[k - 1]); }
  await sigue(); await pag.waitForSelector('text=Todo listo');
  await pag.getByRole('button', { name: /Empezar a usar/ }).click();
  await P('aviso-hoy').first().waitFor();

  // ───────── Carpeta de copias y primera copia (para que la barra quede limpia en todas las fotos) ─────────
  paso = 'copias';
  // «Elegir carpeta…» abre el diálogo de Windows, que sin Tauri no existe: se guarda la carpeta como lo haría el
  // diálogo (por el backend, con la misma sesión) y se recarga para que la interfaz lo lea.
  const carpetaCopias = join(DATOS, 'copias-elegidas'); mkdirSync(carpetaCopias, { recursive: true });
  const rAj = await (await fetch(`http://127.0.0.1:${PUERTO_API}/api/guardarAjustes`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ args: [{ carpetaCopias }] }) })).json();
  if (!rAj.ok) throw new Error('No se pudo guardar la carpeta de copias: ' + rAj.error);
  await pag.reload(); await ir('/ajustes/copias');
  await pag.getByRole('button', { name: 'Crear copia ahora' }).click();
  await pag.waitForSelector('text=Copia de seguridad creada.'); await pag.waitForSelector('text=Copias al día');
  await cerrarTostadas();

  // Contacto de protección de datos: lo exigen los consentimientos.
  await ir('/ajustes/farmacia');
  await pag.getByLabel('Contacto para protección de datos').fill('datos@farmacia.invalid');
  await pag.getByRole('button', { name: 'Guardar', exact: true }).click(); await pag.waitForTimeout(600);

  // ───────── Medicamentos dados de alta a mano, con el aspecto confirmado ─────────
  paso = 'medicamentos';
  for (const m of MEDS) {
    await ir('/medicamentos'); await P('nuevo-med').click();
    await P('alta-cn').fill(m.cn); await P('alta-nombre').fill(m.nombre); await P('alta-unidades').fill('28');
    await P('alta-guardar').click();
    await pag.waitForSelector(`[data-prueba="ficha-med"] h2:has-text("${m.nombre.split(' ')[0]}")`); await pag.waitForTimeout(600);
    await P('color').selectOption(m.color); await P('forma').selectOption(m.forma);
    await pag.getByLabel('¿Se puede partir?').selectOption(m.partible);
    if (m.marcas) await pag.getByLabel('Marcas grabadas').fill(m.marcas);
    await P('descripcion').fill(m.descripcion);
    await P('aptitud').selectOption('apto');
    await P('confirmar-aspecto').click(); await pag.waitForSelector('#ok-form');
  }

  // ───────── Alta de paciente: origen ─────────
  paso = 'paciente';
  await ir('/pacientes'); await pag.getByRole('button', { name: 'Nuevo paciente' }).first().click();
  await pag.getByLabel(/^Nombre\s*\*?$/).fill('Ana'); await pag.getByLabel('Primer apellido').fill('López'); await pag.getByLabel('Segundo apellido').fill('Pérez');
  await pag.getByLabel('Fecha de nacimiento').fill('1940-03-10'); await pag.getByLabel('Sexo').selectOption('M');
  await pag.getByLabel('DNI / NIE').fill('12345678Z'); // DNI de ejemplo (el de los documentos de muestra); lo piden los consentimientos
  await pag.getByLabel('Procede de').selectOption('centro');
  await pag.getByLabel('Tipo de centro').selectOption({ label: 'Residencia de mayores' }).catch(() => {});
  await pag.getByLabel(/Nombre del centro/).fill('Residencia Los Olivos');
  await pag.getByLabel('Planta', { exact: true }).fill('1'); await pag.getByLabel('Habitación', { exact: true }).fill('12');
  await pag.getByLabel(/Nombre del centro/).focus();
  // Como en la captura antigua: el cuerpo del diálogo desplazado hasta el final (origen, accesibilidad y notas),
  // con el título del diálogo a la vista.
  await pag.getByText('Origen del paciente').first().evaluate(e => {
    let c = e.parentElement; while (c && !(c.scrollHeight > c.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(c).overflowY))) c = c.parentElement;
    if (c) c.scrollTop = c.scrollHeight;
  });
  await pag.waitForTimeout(300);
  await foto('paciente-origen');
  await pag.getByRole('button', { name: 'Crear paciente' }).click(); await pag.waitForSelector('h1:has-text("Ana López Pérez")');
  const pacienteId = Number(/pacientes\/(\d+)/.exec(pag.url())?.[1]);
  if (!(pacienteId > 0)) throw new Error('No se abrió la ficha del paciente');

  // ───────── Tratamientos y pauta ─────────
  paso = 'pauta';
  const pautas = { Metformina: { Desayuno: '1', Cena: '0.5' }, Enalapril: { Desayuno: '1' } };
  for (const m of MEDS) {
    await ir(`/pacientes/${pacienteId}/tratamiento`);
    await pag.getByRole('button', { name: 'Nuevo tratamiento' }).first().click();
    await pag.getByLabel('Medicamento o principio activo').fill(m.pa); await pag.getByLabel('Dosis del envase (texto)').fill(m.dosis);
    await pag.getByLabel(/Código nacional \(CN\) del envase/).fill(m.cn);
    await pag.getByRole('button', { name: 'Guardar y definir la pauta' }).click(); await pag.waitForSelector(`text=Pauta de ${m.pa}`);
    for (const [momento, v] of Object.entries(pautas[m.pa])) await pag.getByLabel(`Dosis en ${momento}`).selectOption(v);
    await pag.getByLabel(/Detalle del origen/).fill('Receta 123');
    if (m.pa === 'Metformina') { await pag.waitForTimeout(300); await foto('pauta'); }
    await pag.getByRole('button', { name: 'Guardar pauta' }).click(); await pag.waitForSelector(`text=Pauta de ${m.pa}`, { state: 'detached' });
    await pag.waitForTimeout(400);
  }

  // ───────── Documentos (antes de firmar) y firma de los obligatorios ─────────
  paso = 'documentos';
  await ir(`/pacientes/${pacienteId}/documentos`); await pag.waitForSelector('[data-prueba="tabla-docs"]');
  await foto('documentos');
  for (const cod of ['consentimiento_spd', 'info_rgpd']) {
    await P('doc-' + cod).click(); await pag.waitForSelector('[data-prueba="texto-documento"]');
    await P('marcar-firmado').click(); await pag.waitForTimeout(600);
  }
  await pag.waitForSelector('#docs-completos');

  // ───────── Entrada de cajas ─────────
  paso = 'cajas';
  await ir('/cajas'); await pag.waitForSelector('#busca-paciente');
  await pag.fill('#busca-paciente', 'López'); await pag.waitForSelector('[role=option]'); await pag.keyboard.press('Enter');
  await pag.waitForSelector('[data-prueba="paciente-elegido"]');
  for (const [i, m] of MEDS.entries()) {
    await P('escaneo').fill(datamatrix(m.cn, m.cad, m.lote, m.serie)); await pag.keyboard.press('Enter');
    // Una caja leída entera, de un tratamiento suyo y sin avisos se guarda sola.
    await pag.waitForSelector(`#exito:has-text("${m.lote}")`); await pag.waitForTimeout(500);
  }
  // Con las dos cajas guardadas: arriba la paciente elegida y el campo del lector; a la derecha la cobertura y las
  // entradas de hoy.
  await pag.evaluate(() => document.querySelector('.contenido')?.scrollTo(0, 0));
  await foto('cajas');

  // ───────── Preparar y validar ─────────
  paso = 'preparar';
  await ir(`/preparar/${pacienteId}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]');
  await pag.selectOption('[data-prueba="dias"]', '14'); await pag.waitForTimeout(1200);
  const hoy = pag.getByRole('button', { name: /^Hoy ·/ });
  if (await hoy.isVisible().catch(() => false)) { await hoy.click(); await pag.waitForTimeout(1200); }
  if (!await P('empezar-llenar').isEnabled()) throw new Error('No deja empezar a llenar');
  await P('empezar-llenar').click(); await pag.waitForSelector('[data-prueba="modo-alveolo"]'); await pag.waitForTimeout(500);
  await foto('llenar');
  await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="siguiente"]');
  let vueltas = 0;
  while (await P('siguiente').count() && vueltas++ < 200) { await P('marcar-siguiente').click(); await pag.waitForTimeout(250); }
  await P('temperatura').fill('21,5'); await P('humedad').fill('48');
  await P('marcar-preparado').click();
  await pag.waitForSelector('[data-prueba="validar"]'); await pag.waitForTimeout(800);
  await pag.evaluate(() => document.querySelector('.contenido')?.scrollTo(0, 0));
  await foto('validar');
  await P('he-comparado').check();
  if (await P('alergia-revisada').count()) await P('alergia-revisada').check();
  await P('validar').click(); await pag.waitForSelector('#validada');

  // ───────── Etiqueta ─────────
  paso = 'etiqueta';
  await pag.waitForSelector('iframe'); await pag.waitForTimeout(1200);
  // Encuadre: arriba la tarjeta «Imprimir» (Etiqueta / Hoja del paciente, Guardar como PDF, Imprimir) y debajo la
  // vista previa de la etiqueta.
  await pag.locator('#t-imp').evaluate(e => e.scrollIntoView({ block: 'start' }));
  await pag.evaluate(() => document.querySelector('.contenido')?.scrollBy(0, -16));
  await foto('etiqueta');

  // ───────── Hoy, con el blíster validado en «Listos para entregar» ─────────
  paso = 'hoy';
  await ir('/hoy'); await pag.waitForSelector('[data-prueba="tablero-hoy"]');
  await foto('hoy');

  // ───────── Ajustes ─────────
  paso = 'ajustes';
  await ir('/ajustes/copias'); await pag.waitForSelector('text=Copias al día'); await pag.waitForSelector('table:has-text("Restaurar")');
  // COSMÉTICO, sólo para la ilustración del manual: en Linux la carpeta de copias es /tmp/…; se cambia el TEXTO de
  // la ruta en el DOM, justo antes de la foto, por una ruta típica de Windows. No toca datos, backend ni interfaz.
  await pag.evaluate(([de, a]) => { for (const dd of document.querySelectorAll('dl.par dd')) if (dd.textContent.trim() === de) dd.textContent = a; }, [carpetaCopias, 'D:\\Copias SPD']);
  await foto('ajustes-copias');

  // Sin Tauri, el dev-servidor responde NO_IMPLEMENTADO a estadoActualizaciones y la tarjeta se queda en «Cargando…».
  // No se maquilla: si no carga, la foto real va a la carpeta temporal y la imagen del manual NO se sustituye.
  await ir('/ajustes/actualizaciones');
  const cargaAct = await pag.waitForSelector('text=Versión instalada', { timeout: 5000 }).then(() => true, () => false);
  if (cargaAct) { await pag.waitForTimeout(800); await foto('ajustes-actualizaciones'); }
  else {
    const f = join(tmpdir(), 'SPD', 'capturas-manual-actualizaciones-sin-tauri.png');
    await cerrarTostadas(); await pag.screenshot({ path: f });
    console.warn(`  ! ajustes-actualizaciones.png NO se rehace: sin Tauri la tarjeta se queda en «Cargando…» (foto real en ${f})`);
  }

  await ir('/ajustes/acerca'); await pag.waitForSelector('text=Acerca de SPD'); await pag.waitForTimeout(500);
  // COSMÉTICO, igual que la carpeta de copias: «Datos en» enseña la carpeta temporal de Linux; en Windows es la
  // carpeta de datos de la aplicación de Tauri (%APPDATA%\es.spd.gestion).
  await pag.evaluate(([de, a]) => { for (const dd of document.querySelectorAll('dl.par dd')) if (dd.textContent.trim() === de) dd.textContent = a; }, [DATOS, 'C:\\Users\\Farmacia\\AppData\\Roaming\\es.spd.gestion']);
  await foto('ajustes-acerca');
} catch (e) {
  console.error(`FALLO en «${paso}»:`, e.message.split('\n').slice(0, 4).join(' '));
  await pag.screenshot({ path: join(tmpdir(), 'SPD', 'capturas-manual-fallo.png'), fullPage: true }).catch(() => {});
  process.exitCode = 1;
}

if (errores.length) console.error('Errores de consola:\n  ' + [...new Set(errores)].join('\n  '));
await navegador.close(); web.close(); await srv.cerrar();
if (!process.env.SPD_CONSERVAR_DATOS) rmSync(DATOS, { recursive: true, force: true });
