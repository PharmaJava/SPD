// Capturas de revisión de la interfaz (UX): todas las pantallas, con varios pacientes, tratamientos y cajas, contra el
// backend de Rust (src-tauri/dev-servidor). Sirve para comparar el antes y el después de un cambio visual.
//
//   npm run build:interfaz && node tests/capturas-ux.mjs                 → capturas/ux/despues
//   SPD_CAPTURAS=capturas/ux/antes node tests/capturas-ux.mjs           → otra carpeta
//
// Hace fotos a 1280×800 (claro), a 1280×800 en tema oscuro y a 1024×700 (la ventana mínima), con densidad 2.
// Datos INVENTADOS: «Farmacia Luz del Sur» y pacientes ficticios; CN ficticios. No es una prueba: no comprueba reglas
// (eso lo hace tests/interfaz-rust.mjs); sólo falla si una pantalla no carga.
import http from 'node:http';
import { createRequire } from 'node:module';
import { mkdirSync, mkdtempSync, readFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, extname, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const RAIZ = join(dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(import.meta.url);
process.env.PLAYWRIGHT_BROWSERS_PATH ??= '/opt/pw-browsers';
process.env.CARGO_TARGET_DIR ??= join(RAIZ, 'src-tauri', 'target-agente-ux');
const { chromium } = require('/opt/node22/lib/node_modules/playwright');
const { arrancarServidorRust } = await import(pathToFileURL(join(RAIZ, 'tests/ayudas/servidor-rust.mjs')).href);

const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5391), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5392);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'capturas-ux-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/ux/despues'); mkdirSync(CAP, { recursive: true });
const DIST = join(RAIZ, 'dist/interfaz');
if (!existsSync(join(DIST, 'index.html'))) { console.error('Falta la interfaz compilada: npm run build:interfaz'); process.exit(2); }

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

/** Llamada directa al backend (la misma sesión que la interfaz: el dev-servidor tiene una sola). */
async function api(metodo, ...args) {
  const r = await (await fetch(`http://127.0.0.1:${PUERTO_API}/api/${metodo}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ args }) })).json();
  if (!r.ok) throw new Error(`${metodo}: ${r.codigo ?? ''} ${r.error}`);
  return r.datos;
}

const PIN = '2468', PASS = 'Frase-de-ejemplo-larga-2026';
const digitoControlGS1 = (d) => { let s = 0; [...d].reverse().forEach((c, i) => { s += Number(c) * (i % 2 === 0 ? 3 : 1); }); return (10 - (s % 10)) % 10; };
const GS = '\x1d';
const datamatrix = (cn, aammdd, lote, serie) => { const e = '847000' + cn; return `010${e}${digitoControlGS1(e)}17${aammdd}10${lote}${GS}21${serie}`; };
const MEDS = [
  { cn: '654321', nombre: 'Metformina Ejemplo 850 mg 28 comprimidos', color: 'blanco', forma: 'oblongo', descripcion: 'Comprimido blanco, oblongo, ranurado', partible: 'si' },
  { cn: '765432', nombre: 'Enalapril Ejemplo 10 mg 28 comprimidos', color: 'blanco', forma: 'redondo', descripcion: 'Comprimido blanco, redondo, ranurado (grabado: E10)', partible: 'no' },
  { cn: '876543', nombre: 'Atorvastatina Ejemplo 20 mg 28 comprimidos', color: 'blanco', forma: 'oval', descripcion: 'Comprimido recubierto blanco, ovalado', partible: 'no' },
  // Sin aspecto confirmado: deja una «ficha por completar».
  { cn: '987654', nombre: 'Amlodipino Ejemplo 5 mg 30 comprimidos', sinConfirmar: true },
];

const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 2, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
const pag = await ctx.newPage();
const errores = [];
pag.on('pageerror', e => errores.push('pageerror: ' + e.message));
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push('console: ' + m.text()); });
const P = s => pag.locator(`[data-prueba="${s}"]`);
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(700); };
const sigue = async () => { await pag.getByRole('button', { name: /Continuar|Crear mi farmacia|Comprobar y continuar/ }).click(); await pag.waitForTimeout(300); };
const cerrarTostadas = async () => {
  const b = P('cerrar-todas-tostadas'); if (await b.count()) await b.evaluate(e => e.click()).catch(() => {});
  const x = pag.locator('[data-prueba="tostada"] [aria-label="Cerrar este aviso"]');
  for (let i = 0; i < 10 && await x.count(); i++) await x.first().evaluate(e => e.click()).catch(() => {});
};
const foto = async (nombre, { entera = false } = {}) => {
  await cerrarTostadas();
  await pag.evaluate(() => document.querySelector('.contenido')?.scrollTo(0, 0));
  const vp = pag.viewportSize();
  if (entera) { const alto = await pag.evaluate(() => Math.min(3000, (document.querySelector('.contenido')?.scrollHeight ?? 800) + 90)); await pag.setViewportSize({ width: vp.width, height: Math.max(vp.height, alto) }); }
  await pag.waitForTimeout(400); await pag.screenshot({ path: join(CAP, nombre + '.png') });
  if (entera) await pag.setViewportSize(vp);
  console.log('  ✓', nombre);
};
const tema = async (t) => { await pag.evaluate((t) => { const a = JSON.parse(localStorage.getItem('spd.aspecto') ?? '{}'); localStorage.setItem('spd.aspecto', JSON.stringify({ ...a, tema: t })); }, t); };

let paso = 'inicio';
try {
  // ── Primer uso ──
  paso = 'primer-uso';
  await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/`); await pag.waitForSelector('text=Vamos a preparar');
  await foto('00-primer-uso');
  await pag.getByLabel(/He leído y acepto/).check(); await sigue();
  await pag.getByLabel('Nombre de la farmacia').fill('Farmacia Luz del Sur'); await pag.getByLabel(/Titular \(nombre/).fill('Marta Etxeberria');
  await pag.getByLabel('NIF').fill('B00000000'); await pag.getByLabel('Dirección').fill('Calle Inventada 1');
  await pag.getByLabel('Código postal').fill('41000'); await pag.getByLabel('Municipio').fill('Villaejemplo'); await pag.getByLabel('Teléfono').fill('955 000 000');
  await sigue();
  await pag.getByLabel('PIN (4 a 8 cifras)').fill(PIN); await pag.getByLabel('Repite el PIN').fill(PIN); await sigue();
  await pag.getByLabel(/^Contraseña\s*\*?$/).fill(PASS); await pag.getByLabel('Repite la contraseña').fill(PASS); await sigue();
  await pag.waitForSelector('text=Momentos de toma'); await sigue();
  await pag.waitForSelector('.clave');
  const grupos = (await pag.locator('.clave .cod').allInnerTexts()).map(t => t.trim());
  await pag.getByLabel(/Ya he guardado/).check(); await sigue();
  const campos = pag.locator('input[maxlength="5"]');
  for (let i = 0; i < await campos.count(); i++) { const et = await campos.nth(i).evaluate(e => document.querySelector(`label[for="${e.id}"]`).textContent); const k = +/\d+/.exec(et)[0]; await campos.nth(i).fill(grupos[k - 1]); }
  await sigue(); await pag.waitForSelector('text=Todo listo');
  await pag.getByRole('button', { name: /Empezar a usar/ }).click();
  await P('aviso-hoy').first().waitFor();

  // ── Estados vacíos (antes de tener datos) ──
  paso = 'vacios';
  await foto('01-hoy-vacio');
  await ir('/pacientes'); await foto('02-pacientes-vacio');
  await ir('/cajas'); await foto('03-cajas-vacio');
  await ir('/preparar'); await foto('04-preparar-vacio');
  await ir('/medicamentos'); await foto('05-medicamentos-vacio');

  // ── Carpeta de copias, primera copia y contacto de protección de datos ──
  paso = 'ajustes-base';
  const carpetaCopias = join(DATOS, 'copias'); mkdirSync(carpetaCopias, { recursive: true });
  await api('guardarAjustes', { carpetaCopias });
  await pag.reload(); await ir('/ajustes/copias');
  await pag.getByRole('button', { name: 'Crear copia ahora' }).click(); await pag.waitForSelector('text=Copias al día');
  await ir('/ajustes/farmacia');
  await pag.getByLabel('Contacto para protección de datos').fill('datos@farmacia.invalid');
  await pag.getByRole('button', { name: 'Guardar', exact: true }).click(); await pag.waitForTimeout(600);

  // ── Medicamentos (por pantalla: el aspecto lo confirma una persona) ──
  paso = 'medicamentos';
  for (const m of MEDS) {
    await ir('/medicamentos'); await P('nuevo-med').click();
    await P('alta-cn').fill(m.cn); await P('alta-nombre').fill(m.nombre); await P('alta-unidades').fill(m.cn === '987654' ? '30' : '28');
    await P('alta-guardar').click();
    await pag.waitForSelector(`[data-prueba="ficha-med"] h2:has-text("${m.nombre.split(' ')[0]}")`); await pag.waitForTimeout(500);
    if (m.sinConfirmar) continue;
    await P('color').selectOption(m.color); await P('forma').selectOption(m.forma).catch(() => P('forma').selectOption({ index: 1 }));
    await pag.getByLabel('¿Se puede partir?').selectOption(m.partible);
    await P('descripcion').fill(m.descripcion); await P('aptitud').selectOption('apto');
    await P('confirmar-aspecto').click(); await pag.waitForSelector('#ok-form');
  }

  // ── Pacientes, tratamientos, documentos y cajas (por el backend, para ir rápido) ──
  paso = 'datos';
  const momentos = await api('listarMomentos');
  const mom = (n) => momentos.find(m => m.nombre.toLowerCase().startsWith(n)).id;
  const centro = (await api('obtenerOCrearCentro', { nombre: 'Residencia Los Olivos', tipo: 'residencia_mayores' }).catch(() => api('obtenerOCrearCentro', { nombre: 'Residencia Los Olivos', tipo: 'otro' }))).centro;
  const hoy = new Date().toISOString().slice(0, 10);
  const PACS = [
    { nombre: 'Ana', apellido1: 'López', apellido2: 'Pérez', fechaNacimiento: '1940-03-10', sexo: 'M', dniNie: '12345678Z', centroId: centro.id, habitacion: 'Planta 1, hab. 12',
      alergia: 'Penicilina', firma: true,
      trat: [['Metformina', '850 mg', '654321', { desayuno: 1, cena: 0.5 }, '281231', 'MET26A'], ['Enalapril', '10 mg', '765432', { desayuno: 1 }, '290630', 'ENA26B']] },
    { nombre: 'José', apellido1: 'Martín', apellido2: 'Ruiz', fechaNacimiento: '1948-11-02', sexo: 'H', dniNie: '00000000T', telefono: '600 000 001', firma: true,
      trat: [['Enalapril', '10 mg', '765432', { desayuno: 1 }, '290630', 'ENA26C'], ['Atorvastatina', '20 mg', '876543', { cena: 1 }, null, null]] },
    { nombre: 'Carmen', apellido1: 'Díaz', apellido2: 'Gil', fechaNacimiento: '1935-06-21', sexo: 'M', centroId: centro.id, habitacion: 'Planta 2, hab. 4', firma: false,
      trat: [['Metformina', '850 mg', '654321', { desayuno: 1, cena: 1 }, '281231', 'MET26D']] },
    { nombre: 'Luisa', apellido1: 'Romero', apellido2: 'Castro', fechaNacimiento: '1952-01-15', sexo: 'M', telefono: '600 000 002', firma: false, trat: [] },
    { nombre: 'Pedro', apellido1: 'Sánchez', apellido2: 'Vidal', fechaNacimiento: '1944-09-30', sexo: 'H', dniNie: '11111111H', firma: true, pausado: 'Ingresado en el hospital',
      trat: [['Amlodipino', '5 mg', '987654', { desayuno: 1 }, '280131', 'AML26E']] },
  ];
  const ids = [];
  for (const p of PACS) {
    const { trat, alergia, firma, pausado, ...datos } = p;
    const pac = await api('guardarPaciente', { necesitaBraille: false, letraGrande: false, ...datos });
    ids.push(pac.id);
    if (alergia) await api('guardarSalud', { pacienteId: pac.id, tipo: 'alergia', descripcion: alergia, vigente: true });
    for (const [pa, dosis, cn, pauta, cad, lote] of trat) {
      const t = await api('guardarTratamiento', { pacienteId: pac.id, principioActivo: pa, dosisTexto: dosis, cnPreferente: cn, emblistable: true });
      await api('guardarPauta', t.id, { vigenteDesde: hoy, patron: 'diario', origen: 'receta', origenDetalle: 'Receta de ejemplo',
        dosis: Object.entries(pauta).map(([m, u]) => ({ momentoId: mom(m), unidades: u })) });
      if (cad) {
        const caducidad = `20${cad.slice(0, 2)}-${cad.slice(2, 4)}-${cad.slice(4, 6)}`;
        await api('registrarEnvase', { pacienteId: pac.id, tratamientoId: t.id, cn, lote, caducidad, unidades: cn === '987654' ? 30 : 28 });
      }
    }
    if (firma) for (const cod of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', cod, pac.id, { nombre: `${p.nombre} ${p.apellido1}`, dniNie: p.dniNie, calidad: 'paciente' }).catch(e => console.warn('  ! firma', e.message));
    if (pausado) await api('darDeBajaPaciente', pac.id, pausado, 'pausado');
  }
  const [ana, jose] = ids;

  // ── Pantallas con datos ──
  const pantallas = async (sufijo = '') => {
    paso = 'pantallas' + sufijo;
    await ir('/hoy'); await foto('10-hoy' + sufijo, { entera: !sufijo });
    await ir('/pacientes'); await foto('11-pacientes' + sufijo);
    await ir(`/pacientes/${ana}`); await foto('12-ficha-resumen' + sufijo);
    await ir(`/pacientes/${jose}`); await foto('13-ficha-resumen-falta-caja' + sufijo);
    await ir(`/pacientes/${ana}/tratamiento`); await foto('14-ficha-tratamiento' + sufijo);
    await ir(`/pacientes/${ana}/cajas`); await foto('15-ficha-cajas' + sufijo);
    await ir(`/pacientes/${ana}/blisteres`); await foto('16-ficha-blisteres' + sufijo);
    await ir(`/pacientes/${ana}/documentos`); await foto('17-ficha-documentos' + sufijo);
    await ir(`/cajas/${ana}`); await pag.waitForTimeout(600); await foto('18-cajas' + sufijo);
    await ir('/medicamentos'); await foto('19-medicamentos' + sufijo);
    await ir('/auditoria'); await foto('20-auditoria' + sufijo);
    await ir('/ajustes/farmacia'); await foto('21-ajustes' + sufijo);
    await ir(`/preparar/${ana}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1200); await foto('22-preparar-revisar' + sufijo);
    await ir(`/preparar/${jose}`); await pag.waitForTimeout(1500); await foto('23-preparar-revisar-bloqueo' + sufijo);
    await pag.evaluate(() => localStorage.removeItem('spd.preparar.curso'));
  };
  await pantallas();

  // ── Preparar a Ana: llenar, validar y etiqueta ──
  paso = 'preparar';
  await ir(`/preparar/${ana}`); await pag.waitForSelector('[data-prueba="empezar-llenar"]'); await pag.waitForTimeout(1200);
  const botonHoy = pag.getByRole('button', { name: /^Hoy ·/ });
  if (await botonHoy.isVisible().catch(() => false)) { await botonHoy.click(); await pag.waitForTimeout(1200); }
  await P('empezar-llenar').click(); await P('modo-alveolo').click(); await pag.waitForSelector('[data-prueba="siguiente"]');
  for (let i = 0; i < 3; i++) { await P('marcar-siguiente').click(); await pag.waitForTimeout(200); }
  await foto('24-preparar-llenar');
  await pag.setViewportSize({ width: 1024, height: 700 }); await foto('24-preparar-llenar-1024'); await pag.setViewportSize({ width: 1280, height: 800 });
  let vueltas = 0;
  while (await P('siguiente').count() && vueltas++ < 200) { await P('marcar-siguiente').click(); await pag.waitForTimeout(120); }
  await P('temperatura').fill('21,5'); await P('humedad').fill('48');
  await P('marcar-preparado').click(); await pag.waitForSelector('[data-prueba="validar"]'); await pag.waitForTimeout(800);
  await foto('25-preparar-validar');
  await P('he-comparado').check();
  if (await P('alergia-revisada').count()) await P('alergia-revisada').check();
  await P('validar').click(); await pag.waitForSelector('#validada'); await pag.waitForSelector('iframe'); await pag.waitForTimeout(1200);
  await foto('26-preparar-etiqueta');
  await pag.evaluate(() => localStorage.removeItem('spd.preparar.curso'));
  await ir('/hoy'); await foto('27-hoy-con-preparacion', { entera: true });
  await ir(`/pacientes/${ana}/blisteres`); await foto('28-ficha-blisteres-con-uno');

  // ── Tema oscuro ──
  await tema('oscuro'); await pag.reload(); await pag.waitForTimeout(600);
  await pantallas('-oscuro');
  await tema('claro'); await pag.reload();

  // ── Ventana mínima (1024×700) ──
  await pag.setViewportSize({ width: 1024, height: 700 });
  await pantallas('-1024');
} catch (e) {
  console.error(`FALLO en «${paso}»:`, e.message.split('\n').slice(0, 4).join(' '));
  await pag.screenshot({ path: join(CAP, 'zz-fallo.png') }).catch(() => {});
  process.exitCode = 1;
}
if (errores.length) console.error('Errores de consola:\n  ' + [...new Set(errores)].join('\n  '));
await navegador.close(); web.close(); await srv.cerrar();
if (!process.env.SPD_CONSERVAR_DATOS) rmSync(DATOS, { recursive: true, force: true });
