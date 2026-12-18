// Vista previa FIEL de las etiquetas de la tarjeta semanal: genera las muestras con datos inventados
// (src-tauri/dominio/examples/muestras_etiquetas.rs), las pasa a PDF a tamaño real con Chromium y saca una imagen
// de cada una con deviceScaleFactor 2. Comprueba que ningún bloque se desborda (nada cortado).
//
//   node tests/etiquetas-tarjeta.mjs
//   SPD_CAPTURAS=capturas/etiquetas-tarjeta (por defecto)
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const RAIZ = join(dirname(fileURLToPath(import.meta.url)), '..');
process.env.PLAYWRIGHT_BROWSERS_PATH ??= '/opt/pw-browsers';
const { chromium } = createRequire(import.meta.url)('/opt/node22/lib/node_modules/playwright');
const CAP = join(RAIZ, process.env.SPD_CAPTURAS ?? 'capturas/etiquetas-tarjeta');
mkdirSync(CAP, { recursive: true });

execFileSync('cargo', ['run', '-q', '-p', 'spd-dominio', '--example', 'muestras_etiquetas', '--', CAP, join(RAIZ, 'tests/ayudas/logo-farmacia-pruebas.png')],
  { cwd: join(RAIZ, 'src-tauri'), stdio: 'inherit' });
const medidas = JSON.parse(readFileSync(join(CAP, 'medidas.json'), 'utf8'));
const PX_MM = 96 / 25.4;

const navegador = await chromium.launch();
const fallos = [];
for (const [nombre, { anchoMm, altoMm }] of Object.entries(medidas)) {
  const ctx = await navegador.newContext({ viewport: { width: Math.ceil(anchoMm * PX_MM), height: Math.ceil(altoMm * PX_MM) }, deviceScaleFactor: 2 });
  const pag = await ctx.newPage();
  await pag.goto(pathToFileURL(join(CAP, `${nombre}.html`)).href);
  // Un bloque cuyo contenido es más alto o más ancho que su caja se estaría cortando en el papel.
  const desbordes = await pag.evaluate(() => [...document.querySelectorAll('.b')].filter((b) => b.scrollHeight > b.clientHeight + 1 || b.scrollWidth > b.clientWidth + 1)
    .map((b) => `${b.textContent.slice(0, 50)}… (${b.scrollWidth}×${b.scrollHeight} en ${b.clientWidth}×${b.clientHeight})`));
  const celdas = await pag.evaluate(() => [...document.querySelectorAll('td,th')].filter((c) => c.scrollWidth > c.clientWidth + 1).map((c) => c.textContent.slice(0, 50)));
  for (const d of [...desbordes, ...celdas]) fallos.push(`${nombre}: se corta «${d}»`);
  await pag.screenshot({ path: join(CAP, `${nombre}.png`), fullPage: true });
  await pag.pdf({ path: join(CAP, `${nombre}.pdf`), width: `${anchoMm}mm`, height: `${altoMm}mm`, printBackground: true, preferCSSPageSize: true });
  await ctx.close();
}
await navegador.close();
if (fallos.length) { console.error(fallos.join('\n')); process.exit(1); }
console.log(`Etiquetas de la tarjeta: ${Object.keys(medidas).length} documentos sin desbordes en ${CAP}`);
