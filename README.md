# SPD — Gestión de Sistemas Personalizados de Dosificación

Programa de escritorio para **Windows** con el que una oficina de farmacia
gestiona su servicio de SPD de principio a fin:

- **Pacientes**: datos personales, tarjeta sanitaria, contactos (cuidador,
  residencia, médico), datos de salud relevantes (alergias, diagnósticos,
  observaciones) y consentimientos firmados.
- **Tratamientos**: pauta totalmente editable (dosis, tomas, días, ciclos,
  «si precisa», no emblistable) con historial de versiones.
- **Envases custodiados**: cada caja que entra se registra con su **código
  nacional, lote, caducidad y número de serie**, leídos del **DataMatrix**.
  Cuando se acaban sus unidades se añade la siguiente (mismo CN u otro).
- **Preparación**: orden de llenado por alvéolo, comprobación con lector,
  doble validación y registro de qué lote fue a qué blíster (trazabilidad).
- **Etiquetas** personalizables para cualquier impresora y tamaño de etiqueta
  en blanco, y **hoja A4** de plan de administración.
- **Consulta a la AEMPS (CIMA)**: buscar el medicamento, ver su ficha, su
  foto y la descripción física del comprimido (color, forma, marcas).
- **Legal**: consentimientos del servicio y de protección de datos
  imprimibles, registro de auditoría, copias cifradas, derechos RGPD.

> **Programa gratuito (freeware)**: ver [LICENSE.txt](LICENSE.txt). Ámbito: España (nacional).

> Estado: **versión 2.5** (Tauri + Rust; no importa los datos de la 1.x). Programa completo para Windows (instalador y manual en PDF en
> [la última versión](https://github.com/PharmaJava/SPD/releases/latest);
> descarga directa del instalador: <https://github.com/PharmaJava/SPD/releases/latest/download/SPD-Instalador-Windows.exe>). Pendiente antes de uso real:
> revisión jurídica de los consentimientos (son borradores), prueba de la lectura de
> CIMA e impresión con el hardware de cada farmacia, y firma de código (el instalador
> no está firmado: Windows SmartScreen avisará).
>
> Desarrollado por **PharmaJava** · parte de la suite de herramientas y atención farmacéutica de [conveniodefarmacia.com](https://conveniodefarmacia.com).

## Documentación

**¿Eres personal de farmacia?** Empieza por el [Manual de usuario](docs/manual/manual-usuario.md) ([PDF](docs/manual/manual-usuario.pdf), 9 páginas).

| Fichero | Qué contiene |
|---|---|
| [docs/capturas.md](docs/capturas.md) | Galería de capturas de pantalla del manual, con qué es cada una |
| [docs/01-vision-y-alcance.md](docs/01-vision-y-alcance.md) | Qué es, para quién, qué entra y qué no |
| [docs/02-arquitectura.md](docs/02-arquitectura.md) | Decisión de stack y por qué (ADR) |
| [docs/03-modelo-de-datos.md](docs/03-modelo-de-datos.md) | Entidades y reglas; el DDL está en `db/schema.sql` |
| [docs/04-flujos.md](docs/04-flujos.md) | Alta, envases, preparación, validación, entrega, cambios |
| [docs/05-aemps-cima.md](docs/05-aemps-cima.md) | Integración con CIMA y uso sin conexión |
| [docs/06-datamatrix.md](docs/06-datamatrix.md) | Lectura GS1, lectores, trampas |
| [docs/07-etiquetas-e-impresion.md](docs/07-etiquetas-e-impresion.md) | Diseñador de etiquetas, impresoras, hoja A4 |
| [docs/08-legal-y-rgpd.md](docs/08-legal-y-rgpd.md) | Marco legal del SPD y protección de datos |
| [docs/09-consentimientos.md](docs/09-consentimientos.md) | Documentos que se imprimen y firman |
| [docs/10-seguridad.md](docs/10-seguridad.md) | Cifrado, usuarios, auditoría, copias |
| [docs/11-roadmap.md](docs/11-roadmap.md) | Fases de desarrollo |
| [docs/12-decisiones-pendientes.md](docs/12-decisiones-pendientes.md) | Decisiones tomadas y pendientes |
| [docs/13-interfaz.md](docs/13-interfaz.md) | Diseño de la interfaz |
| [docs/14-distribucion.md](docs/14-distribucion.md) | Releases en GitHub, actualizaciones, firma |
| [docs/15-analisis-programa-comercial.md](docs/15-analisis-programa-comercial.md) | Qué aprender de un programa comercial de SPD |

## Arquitectura

Desde la versión 2.0 el programa es una aplicación **Tauri 2** con el backend en **Rust** (la 1.x era Electron con
TypeScript; ver [docs/MIGRACION-TAURI.md](docs/MIGRACION-TAURI.md)):

- `src-tauri/dominio` (crate `spd-dominio`): reglas puras (pauta, caducidad, reparto de cajas, blíster, GS1,
  etiquetas, documentos…), sin disco, red ni interfaz.
- `src-tauri/servicios` (crate `spd-servicios`): base de datos cifrada (SQLCipher), clave y copias, auditoría,
  servicios clínicos y de preparación, CIMA.
- `src-tauri/src` (crate `spd`): la capa Tauri (ventana, impresión, actualizaciones, bloqueo por inactividad) y el
  comando único `invocar`, que atiende los métodos del contrato.
- `src-tauri/dev-servidor` (crate `spd-dev-servidor`): el mismo despacho por HTTP en 127.0.0.1, sólo para desarrollar
  y para los recorridos con navegador. No entra en el instalador.
- `src/interfaz`: la interfaz (Svelte + Vite). Pide todo al programa; no lleva reglas.
- `src/servicios/api.ts` y `metodos.ts`: el contrato tipado entre la interfaz y el programa (las pruebas de Rust lo
  leen para comprobar que el despacho atiende exactamente esos métodos).

## Desarrollo

Requisitos: Node ≥ 22.18, Rust estable y, en Linux, las dependencias de WebKitGTK de Tauri.

```bash
npm ci
npm run tauri:dev        # la aplicación de escritorio, con recarga de la interfaz
npm run tauri:build      # instalador NSIS (en Windows)
```

Sin Tauri, en un navegador: `npm run dev:servidor` (backend de Rust en 127.0.0.1:5174, datos en una carpeta
temporal salvo que se indique `SPD_DATOS`) y, en otra terminal, `npm run dev:interfaz` (Vite en
http://localhost:5173, que reenvía `/api/` al servidor).

## Pruebas

```bash
npm test                 # pruebas de la interfaz (node --test)
npm run typecheck        # tipos del contrato, la interfaz y las pruebas
npm run build:interfaz   # la interfaz compila

cd src-tauri
cargo test --workspace   # dominio, servicios, capa Tauri y servidor de desarrollo
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

Recorridos completos con Chromium contra el backend de Rust: `npm run build:interfaz && node tests/interfaz-rust.mjs`
(también `tests/interfaz-u2.mjs`).

## Apoya el proyecto

¿Te ha gustado SPD? Apoya el software gratuito con una [donación por PayPal](https://paypal.me/boarding87).
Donar es voluntario y no da ninguna ventaja: el programa es igual para todos.

## Autor

SPD lo desarrolla **PharmaJava** (farmacéutico y programador). Es gratuito (freeware) y forma parte de la suite de
herramientas y atención farmacéutica de [conveniodefarmacia.com](https://conveniodefarmacia.com).
