// Pauta, indicaciones de la toma y blísteres que se quedan viejos, por la interfaz y contra el backend de Rust:
//  - alta de un tratamiento con un CN que no está en Medicamentos, sin perder el formulario; principio activo propuesto;
//  - fecha de fin («7 días»), con lo que pasa después; el rechazo se lee junto al botón;
//  - medicación aparte con su pauta, nota interna y nota impresa;
//  - la hoja del paciente (HTML y PDF en A4) lleva las instrucciones y no la nota interna, y no se corta nada;
//  - un cambio de pauta con el blíster entregado se ve en la ficha y en Blísteres DESPUÉS de «Entendido», hasta corregirlo.
//
//   npm run build:interfaz && node tests/interfaz-pauta-hoja.mjs
//   SPD_CAPTURAS=capturas/rust/pauta-hoja (por defecto)
//
// Datos inventados. Los errores de consola y los {ok:false} no esperados hacen fallar el recorrido.
import http from 'node:http';
import { createRequire } from 'node:module';
import { mkdirSync, mkdtempSync, readFileSync, existsSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, extname, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const RAIZ = join(dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(import.meta.url);
process.env.PLAYWRIGHT_BROWSERS_PATH ??= '/opt/pw-browsers';
const { chromium } = require('/opt/node22/lib/node_modules/playwright');
const { arrancarServidorRust } = await import(pathToFileURL(join(RAIZ, 'tests/ayudas/servidor-rust.mjs')).href);
const PUERTO_API = Number(process.env.SPD_PUERTO_API ?? 5991), PUERTO_WEB = Number(process.env.SPD_PUERTO_WEB ?? 5992);
mkdirSync(join(tmpdir(), 'SPD'), { recursive: true });
const DATOS = mkdtempSync(join(tmpdir(), 'SPD', 'pauta-'));
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/rust/pauta-hoja'); mkdirSync(CAP, { recursive: true });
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

const llamar = async (m, ...args) => (await fetch(`http://127.0.0.1:${PUERTO_API}/api/${m}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ args }) })).json();
const api = async (m, ...args) => { const r = await llamar(m, ...args); if (!r.ok) throw new Error(`${m}: ${r.error} [${r.codigo}]`); return r.datos; };

// ── datos de partida ──
const HOY = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Madrid' }).format(new Date());
const mas = (iso, n) => { const d = new Date(iso + 'T00:00:00Z'); d.setUTCDate(d.getUTCDate() + n); return d.toISOString().slice(0, 10); };
const es = (iso) => iso.split('-').reverse().join('/');
const PIN = '2468', PASS = 'Frase-de-prueba-larga-2026';
await api('primerUso', { farmacia: { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', municipio: 'Villaejemplo' }, titular: { nombre: 'Titular de Pruebas', iniciales: 'TP', pin: PIN },
  contrasena: PASS, momentos: [{ nombre: 'Desayuno', hora: '08:00' }, { nombre: 'Comida', hora: '14:00' }, { nombre: 'Cena', hora: '21:00' }, { nombre: 'Acostarse', hora: '23:00' }] });
await llamar('desbloquear', PASS);
await api('iniciarSesion', (await api('listarUsuarios'))[0].id, PIN);
await api('guardarFarmacia', { nombre: 'Farmacia de Pruebas', titular: 'Titular de Pruebas', nif: 'B12345678', direccion: 'Calle Inventada 1', municipio: 'Villaejemplo', telefono: '955 000 000', rgpdContacto: 'datos@farmacia.invalid' });
const [DES, , CEN] = (await api('listarMomentos')).map(m => m.id);
const medicamento = (cn, nombre, extra = {}) => api('guardarMedicamento', { cn, nombre, unidadesEnvase: 30, color: 'blanco', forma: 'redondo', descripcionFisica: 'Comprimido blanco, redondo', ...extra }, true);
await medicamento('600001', 'Metformina Ejemplo 850 mg 30 comprimidos');
await medicamento('600002', 'Enalapril Ejemplo 10 mg 30 comprimidos', { principiosActivos: 'enalapril' });
const ana = await api('guardarPaciente', { nombre: 'Ana', apellido1: 'López', apellido2: 'Pérez', dniNie: '12345678Z', fechaNacimiento: '1936-02-29', necesitaBraille: false, letraGrande: false });
for (const c of ['consentimiento_spd', 'info_rgpd']) await api('registrarDocumentoFirmado', c, ana.id, { nombre: 'Ana López', dniNie: '12345678Z', calidad: 'paciente' });
const NOTA = 'Llamar a la hija si no recoge (nota interna)';
const tMet = await api('guardarTratamiento', { pacienteId: ana.id, principioActivo: 'Metformina', dosisTexto: '850 mg', cnPreferente: '600001', emblistable: true, notaFarmaceutico: NOTA });
await api('guardarPauta', tMet.id, { vigenteDesde: mas(HOY, -30), origen: 'receta', patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }, { momentoId: CEN, unidades: 1 }], instrucciones: 'Durante las comidas, con un vaso de agua.\nNo <partir> los comprimidos.' });
const caja = async (t, cn, lote, u) => { const r = await api('registrarEnvase', { pacienteId: ana.id, tratamientoId: t, cn, lote, caducidad: '2028-12-31', unidades: u }); if (!r.ok) throw new Error(JSON.stringify(r.bloqueos)); };
await caja(tMet.id, '600001', 'MA1', 30);

// ── navegador ──
const navegador = await chromium.launch();
const ctx = await navegador.newContext({ viewport: { width: 1280, height: 800 }, locale: 'es-ES', timezoneId: 'Europe/Madrid' });
const pag = await ctx.newPage();
const errores = []; const fallosApi = []; let paso = 'inicio';
pag.on('pageerror', e => errores.push(`pageerror [${paso}]: ${e.message}`));
pag.on('console', m => { if (m.type() === 'error' && !/favicon/.test(m.text())) errores.push(`console [${paso}]: ${m.text()}`); });
pag.on('response', async r => { const m = /\/api\/(\w+)$/.exec(r.url()); if (!m) return; try { const j = await r.json(); if (!j.ok) fallosApi.push({ paso, metodo: m[1], codigo: j.codigo ?? '', error: j.error }); } catch { /* cerrada */ } });
const ESPERADOS = [{ metodo: 'listarImpresoras', codigo: 'NO_IMPLEMENTADO' }, { metodo: 'estadoActualizaciones', codigo: 'NO_IMPLEMENTADO' }, { paso: 'mismo-dia', metodo: 'guardarPauta', codigo: 'VALIDACION' }];
const esperado = f => ESPERADOS.some(e => (!e.paso || e.paso === f.paso) && e.metodo === f.metodo && e.codigo === f.codigo);
let fallos = 0, n = 0;
const comprobar = (cond, msg, extra) => { n++; if (!cond) { fallos++; console.error('  ✗', msg, extra ?? ''); } else console.log('  ✓', msg); };
const foto = async (nombre) => { await pag.waitForTimeout(250); await pag.screenshot({ path: join(CAP, nombre + '.png') }); };
const ir = async h => { await pag.goto(`http://127.0.0.1:${PUERTO_WEB}/#${h}`); await pag.waitForTimeout(500); };
const P = s => pag.locator(`[data-prueba="${s}"]`);
const etapa = p => { paso = p; console.log(p); };
const contenido = () => pag.locator('.contenido').innerText();
const tarjeta = nombre => pag.locator('article.tratamiento').filter({ hasText: nombre });
const visible = async loc => { const c = await loc.boundingBox(); return !!c && c.y >= 0 && c.y + c.height <= 800; };
const guardarPauta = async () => { await pag.waitForTimeout(500); await pag.getByRole('button', { name: 'Guardar pauta' }).click(); await pag.waitForSelector('dialog h2:has-text("Pauta de")', { state: 'detached' }); await pag.waitForTimeout(500); };

try {
  // ───────── 1. Tratamiento nuevo con un CN desconocido ─────────
  etapa('cn');
  await ir(`/pacientes/${ana.id}/tratamiento`); await pag.waitForSelector('.pauta-texto');
  comprobar((await tarjeta('Metformina').innerText()).includes('Nota interna'), 'la nota de lo que va en el blíster se rotula «Nota interna»');
  await pag.getByRole('button', { name: 'Nuevo tratamiento' }).first().click();
  // CN del catálogo: propone el principio activo; lo escrito a mano no se pisa.
  await pag.getByLabel(/Código nacional \(CN\) del envase/).fill('600002'); await P('cn-en-catalogo').waitFor();
  comprobar(await pag.getByLabel('Medicamento o principio activo').inputValue() === 'enalapril', 'un CN del catálogo propone su principio activo');
  comprobar(await pag.getByLabel('Dosis del envase (texto)').inputValue() === '', 'la dosis no se deduce del nombre');
  await foto('01-cn-del-catalogo');
  await pag.getByLabel('Medicamento o principio activo').fill('Ciprofloxacino'); await pag.getByLabel('Dosis del envase (texto)').fill('500 mg');
  await pag.getByLabel(/Código nacional \(CN\) del envase/).fill('600777'); await P('cn-nuevo').waitFor();
  await pag.getByLabel('¿Para qué lo toma?').fill('Infección (inventada)');
  await pag.getByRole('button', { name: 'Guardar y definir la pauta' }).click();
  comprobar((await pag.locator('dialog[open]').innerText()).includes('añádelo aquí debajo'), 'con un CN que no está, dice que se añade ahí mismo');
  await foto('02-cn-desconocido');
  await P('anadir-medicamento').click();
  comprobar((await P('cn-nuevo').innerText()).includes('Escribe el nombre'), 'sin nombre no se da de alta nada');
  await pag.getByLabel('Nombre del medicamento, como viene en la caja').fill('Ciprofloxacino Ejemplo 500 mg 10 comprimidos');
  await P('anadir-medicamento').click(); await P('cn-en-catalogo').waitFor();
  comprobar(await pag.getByLabel('Medicamento o principio activo').inputValue() === 'Ciprofloxacino' && await pag.getByLabel('¿Para qué lo toma?').inputValue() === 'Infección (inventada)', 'el formulario sigue como estaba');
  await pag.getByRole('button', { name: 'Guardar y definir la pauta' }).click(); await pag.waitForSelector('text=Pauta de Ciprofloxacino');

  // ───────── 2. Fecha de fin ─────────
  etapa('fin');
  comprobar(await visible(pag.getByLabel('Vale desde el día')) && await visible(pag.getByLabel('Hasta el día (opcional)')), 'las fechas de la pauta se ven sin desplazarse');
  await pag.getByLabel('Dosis en Desayuno').selectOption('1');
  await pag.getByRole('button', { name: '7 días' }).click();
  comprobar(await pag.getByLabel('Hasta el día (opcional)').inputValue() === mas(HOY, 6), '«7 días» cuenta el primero: termina a los seis días');
  await pag.getByLabel('Vale desde el día').fill(mas(HOY, 1)); await pag.waitForTimeout(600);
  comprobar(await pag.getByLabel('Hasta el día (opcional)').inputValue() === mas(HOY, 7), 'y se mueve con «Vale desde»');
  await pag.getByLabel('Vale desde el día').fill(HOY); await pag.getByLabel('Hasta el día (opcional)').fill(mas(HOY, 4)); await pag.waitForTimeout(700);
  const fin = await P('fin-pauta').innerText();
  comprobar(new RegExp(`Última toma: \\S+ ${es(mas(HOY, 4))}\\. Después deja de entrar en el blíster`).test(fin), 'dice cuál es la última toma y qué pasa después', fin);
  comprobar(await P('dia-sin-pauta').count() === 2, 'la vista de la semana marca los dos días sin pauta');
  await pag.getByLabel('Instrucciones para la toma').fill('Dos horas antes de los lácteos'); await foto('03-fecha-de-fin');
  await pag.getByLabel('Hasta el día (opcional)').fill(mas(HOY, -1)); await pag.waitForTimeout(300); await pag.getByRole('button', { name: 'Guardar pauta' }).click();
  comprobar((await P('error-pauta').innerText()).includes('no puede ser anterior') && await visible(P('error-pauta')), 'el rechazo se lee junto al botón');
  await foto('04-error-junto-al-boton');
  await pag.getByLabel('Hasta el día (opcional)').fill(mas(HOY, 4)); await guardarPauta();
  comprobar((await tarjeta('Ciprofloxacino').innerText()).includes(`hasta el ${es(mas(HOY, 4))}`), 'la ficha dice hasta cuándo');
  const tCip = (await api('listarTratamientos', ana.id)).find(t => t.principioActivo === 'Ciprofloxacino');
  await medicamento('600777', 'Ciprofloxacino Ejemplo 500 mg 10 comprimidos', { unidadesEnvase: 10 }); await caja(tCip.id, '600777', 'CI1', 10);
  await ir('/hoy'); await ir(`/pacientes/${ana.id}/tratamiento`); await pag.waitForSelector('.pauta-texto');
  comprobar((await tarjeta('Ciprofloxacino').innerText()).includes('Cubre hasta el final'), 'con caja de sobra, dice que cubre hasta el final');

  // ───────── 3. Medicación aparte ─────────
  etapa('aparte');
  await pag.getByRole('button', { name: 'Nuevo tratamiento' }).first().click();
  await pag.getByLabel('Medicamento o principio activo').fill('Macrogol'); await pag.getByLabel('Va en el blíster').uncheck();
  await pag.getByLabel('¿Por qué no va en el blíster?').fill('es un sobre');
  await pag.getByRole('button', { name: 'Guardar sin pauta' }).click(); await pag.waitForTimeout(700);
  comprobar((await tarjeta('Macrogol').innerText()).includes('Sin posología'), 'aparte sin pauta ni nota: la ficha lo dice');
  await ir(`/preparar/${ana.id}`); await P('empezar-llenar').waitFor(); await pag.selectOption('[data-prueba="dias"]', '7');
  await pag.getByRole('button', { name: /^Hoy ·/ }).click(); await pag.waitForTimeout(1500);
  comprobar((await contenido()).includes('Macrogol: se da aparte sin decir cómo se toma') && await P('empezar-llenar').isEnabled(), 'Revisar avisa y deja seguir');
  await foto('05-revisar-aparte-sin-posologia');
  await ir(`/pacientes/${ana.id}/tratamiento`); await tarjeta('Macrogol').getByRole('button', { name: 'Definir la pauta' }).click(); await pag.waitForSelector('text=Pauta de Macrogol');
  await pag.getByLabel('Dosis en Cena').selectOption('1'); await pag.waitForTimeout(700);
  comprobar(await P('aviso-hoja').count() === 1, 'sin instrucciones avisa de que la hoja no dirá la unidad');
  await pag.getByLabel('Instrucciones para la toma').fill('sobres, disueltos en medio vaso de agua'); await pag.waitForTimeout(700);
  comprobar(await P('aviso-hoja').count() === 0, 'y al escribirlas deja de avisar'); await foto('06-pauta-aparte'); await guardarPauta();

  // ───────── 4. Preparar: nota, textos y hoja de trabajo ─────────
  etapa('preparar');
  await ir(`/preparar/${ana.id}`); await P('empezar-llenar').waitFor(); await pag.selectOption('[data-prueba="dias"]', '7');
  await pag.getByRole('button', { name: /^Hoy ·/ }).click(); await pag.waitForTimeout(1500);
  const rev = await contenido();
  comprobar(rev.includes(NOTA) && rev.includes('Durante las comidas'), 'Revisar enseña la nota interna y las instrucciones');
  comprobar((await P('textos-aparte').innerText()).includes('Macrogol: 1 cena, a diario — sobres, disueltos en medio vaso de agua'), 'y lo que se imprimirá de lo que va aparte');
  comprobar(rev.includes(`termina el ${es(mas(HOY, 4))}`), 'avisa de que el ciprofloxacino se acaba a mitad del blíster');
  await pag.locator('.contenido').evaluate(e => e.scrollTo(0, 420)); await foto('07-revisar-nota');
  await P('empezar-llenar').click(); await P('modo-alveolo').click(); await P('siguiente').waitFor();
  comprobar((await P('siguiente').innerText()).includes(NOTA), 'Llenar enseña la nota junto al medicamento que toca'); await foto('08-llenar-nota');
  let v = 0; while (await P('siguiente').count() && v++ < 100) { await P('marcar-siguiente').click(); await pag.waitForTimeout(150); }
  await P('temperatura').fill('21'); await P('humedad').fill('45'); await P('marcar-preparado').click(); await P('validar').waitFor();
  await P('he-comparado').check(); await pag.waitForTimeout(400); await P('validar').click(); await pag.waitForSelector('#validada');
  const prep = (await api('listarPreparaciones', { pacienteId: ana.id, estado: 'todas' }))[0];

  // ───────── 5. La hoja del paciente ─────────
  etapa('hoja');
  const hoja = await api('vistaHojaPaciente', prep.id);
  comprobar(hoja.imprimible, 'la hoja se puede imprimir', hoja.problemas);
  comprobar(!hoja.html.includes('Llamar a la hija'), 'la nota interna NO sale en la hoja del paciente');
  const papel = await ctx.newPage(); await papel.setContent(hoja.html); await papel.emulateMedia({ media: 'print' });
  await papel.setViewportSize({ width: 718, height: 1000 });
  const filaMet = await papel.locator('tr', { hasText: 'Metformina' }).innerText();
  comprobar(filaMet.includes('Durante las comidas, con un vaso de agua.') && filaMet.includes('No <partir> los comprimidos.'), 'las instrucciones salen junto a la metformina, tal como se escribieron', filaMet);
  comprobar((await papel.locator('tr', { hasText: 'Ciprofloxacino' }).innerText()).includes('Dos horas antes de los lácteos'), 'y las del ciprofloxacino junto al suyo');
  comprobar((await papel.locator('li', { hasText: 'Macrogol' }).innerText()).includes('1 cena, a diario — sobres, disueltos'), 'lo que va aparte dice cómo se toma');
  comprobar(await papel.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'nada se sale por la derecha');
  await papel.screenshot({ path: join(CAP, '09-hoja-paciente.png'), fullPage: true });
  writeFileSync(join(CAP, '09-hoja-paciente.pdf'), await papel.pdf({ preferCSSPageSize: true, printBackground: true }));
  const largo = hoja.html.replace('Dos horas antes de los lácteos', ('Palabra '.repeat(60) + 'X'.repeat(200) + ' FINAL').trim());
  await papel.setContent(largo.replace('</tbody></table><h2>Administrar', '<tr><td>Z</td><td>' + 'relleno<br>'.repeat(60) + 'ULTIMA</td><td></td><td></td></tr></tbody></table><h2>Administrar'));
  comprobar(await papel.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'unas instrucciones de 500 letras (y una palabra larguísima) no se salen');
  writeFileSync(join(CAP, '10-hoja-larga.pdf'), await papel.pdf({ preferCSSPageSize: true, printBackground: true })); await papel.close();
  await P('pestana-hoja').click(); await pag.waitForTimeout(1200); await foto('11-validar-hoja');

  // ───────── 6. Cambio de pauta con el blíster hecho ─────────
  etapa('afectado');
  await api('registrarEntrega', prep.id, { entregadoA: 'Ana López Pérez', relacion: 'paciente', documento: '12345678Z' });
  await ir('/hoy'); await ir(`/pacientes/${ana.id}`); await pag.waitForTimeout(700);
  comprobar(await P('blister-afectado').count() === 0, 'recién entregado, no hay nada que decir');
  await pag.getByRole('tab', { name: /Tratamiento/ }).click(); await tarjeta('Metformina').getByRole('button', { name: 'Cambiar la pauta' }).click(); await pag.waitForSelector('text=Pauta de Metformina');
  await pag.getByLabel('Vale desde el día').fill(mas(HOY, 2)); await pag.getByLabel('Dosis en Cena').selectOption('0.5'); await guardarPauta();
  comprobar(/contiene la pauta anterior de Metformina 850 mg/.test(await P('avisos-tras-cambio').innerText()), 'avisa al guardar'); await foto('12-aviso-al-cambiar');
  await P('avisos-tras-cambio').getByRole('button', { name: 'Entendido' }).click();
  await pag.getByRole('tab', { name: 'Resumen' }).click(); await pag.waitForTimeout(500);
  const resumen = await contenido();
  comprobar(/no coincide con el tratamiento de hoy/.test(resumen) && !/Todo en orden/.test(resumen), 'después de «Entendido», el Resumen lo sigue diciendo');
  comprobar(/1 cosa pendiente/.test(await P('pendientes-ficha').innerText()), 'y la cabecera lo cuenta'); await foto('13-resumen');
  await ir('/blisteres'); await P('blister-afectado').waitFor();
  comprobar(/Ana López Pérez/.test(await P('blister-afectado').innerText()), 'la pantalla Blísteres lo dice, sin pedir el histórico'); await foto('14-blisteres');
  await pag.getByLabel(/Histórico/).check(); await P('fila-afectada').waitFor();
  comprobar(await pag.locator('[data-prueba="fila-blister"] .etiqueta.ok').count() === 0, 'y su fila no sale en verde');
  await ir(`/pacientes/${ana.id}/blisteres`); await P('fila-afectada').waitFor();
  comprobar(await P('corregir-fila').count() === 1, '«Corregir» está en la fila de la ficha'); await foto('15-ficha-blisteres');
  // Un medicamento nuevo también avisa.
  await pag.getByRole('tab', { name: /Tratamiento/ }).click(); await pag.getByRole('button', { name: 'Nuevo tratamiento' }).first().click();
  await pag.getByLabel('Medicamento o principio activo').fill('Enalapril'); await pag.getByRole('button', { name: 'Guardar sin pauta' }).click(); await P('avisos-tras-cambio').waitFor();
  comprobar(/NO lleva Enalapril/.test(await P('avisos-tras-cambio').innerText()), 'al añadir un medicamento nuevo, dice que el blíster no lo lleva'); await foto('16-aviso-al-anadir');
  await tarjeta('Enalapril').getByRole('button', { name: 'Finalizar', exact: true }).click(); await pag.getByLabel(/Motivo/).fill('Error al teclear'); await pag.getByRole('dialog').getByRole('button', { name: 'Finalizar' }).click(); await pag.waitForTimeout(700);
  // Se corrige desde la fila: desaparece.
  await pag.getByRole('tab', { name: 'Blísteres' }).click(); await P('corregir-afectado').click();
  await P('confirmar-retirada').check(); await P('motivo-correccion').fill('Cambio de pauta de metformina'); await P('confirmar-correccion').click(); await pag.waitForTimeout(1500);
  comprobar(pag.url().includes(`/preparar/${ana.id}`), 'corregir abre el blíster nuevo');
  await ir('/hoy'); await ir(`/pacientes/${ana.id}`); await pag.waitForTimeout(700);
  comprobar(await P('blister-afectado').count() === 0, 'corregido, el aviso desaparece');

  // ───────── 7. Corregir una pauta del mismo día y pauta terminada ─────────
  etapa('mismo-dia');
  await pag.getByRole('tab', { name: /Tratamiento/ }).click(); await tarjeta('Ciprofloxacino').getByRole('button', { name: 'Cambiar la pauta' }).click(); await pag.waitForSelector('text=Pauta de Ciprofloxacino');
  await pag.getByLabel('Dosis en Cena').selectOption('1'); await pag.waitForTimeout(700); await pag.getByRole('button', { name: 'Guardar pauta' }).click(); await P('corregir-hoy').waitFor();
  comprobar(await visible(P('corregir-hoy')), 'una pauta del mismo día: el rechazo y la salida se ven junto al botón'); await foto('17-mismo-dia');
  await P('corregir-hoy').click(); await pag.getByLabel('¿Qué estaba mal en la pauta anterior?').fill('Faltaba la cena'); await guardarPauta();
  etapa('terminada');
  const tFin = await api('guardarTratamiento', { pacienteId: ana.id, principioActivo: 'Amoxicilina', dosisTexto: '500 mg', emblistable: true });
  await api('guardarPauta', tFin.id, { vigenteDesde: mas(HOY, -10), vigenteHasta: mas(HOY, -3), origen: 'receta', patron: 'diario', dosis: [{ momentoId: DES, unidades: 1 }] });
  await ir('/hoy'); await ir(`/pacientes/${ana.id}`); await pag.waitForTimeout(600);
  comprobar(new RegExp(`Amoxicilina terminó el ${es(mas(HOY, -3))}`).test(await contenido()), 'el Resumen dice que la pauta terminó');
  await pag.getByRole('tab', { name: /Tratamiento/ }).click(); await P('pauta-terminada').waitFor(); await P('pauta-terminada').scrollIntoViewIfNeeded(); await foto('18-pauta-terminada');
  await P('pauta-terminada').getByRole('button', { name: 'Finalizar el tratamiento' }).click(); await pag.getByLabel(/Motivo/).fill('Fin del antibiótico'); await pag.getByRole('dialog').getByRole('button', { name: 'Finalizar' }).click(); await pag.waitForTimeout(700);
  comprobar(await P('pauta-terminada').count() === 0 && await P('avisos-tras-cambio').count() === 0, 'se finaliza desde ahí, sin avisos falsos');
} catch (e) {
  fallos++; console.error(`  ✗ [${paso}] ${e.stack ?? e}`); await pag.screenshot({ path: join(CAP, 'error.png') }).catch(() => {});
} finally {
  const raros = fallosApi.filter(f => !esperado(f));
  comprobar(!raros.length, 'el backend no ha rechazado nada que no se esperara', raros);
  comprobar(!errores.length, 'sin errores de consola', errores);
  await navegador.close(); web.close(); await srv.cerrar(); rmSync(DATOS, { recursive: true, force: true });
  console.log(fallos ? `\n${fallos} de ${n} comprobaciones han fallado` : `\n${n} comprobaciones, todas bien`);
  process.exit(fallos ? 1 : 0);
}
