# Migración de Electron a Tauri 2

Rama `tauri`. Este documento recoge **cada decisión con su motivo** y las convenciones del port. Lo que no
está aquí se hace como en el TypeScript original.

## Estructura

```
src-tauri/                 workspace de Cargo
├── Cargo.toml             crate `spd`: la capa de Tauri (ventana, comando `invocar`, impresión, diálogos, actualizador)
├── dominio/               crate `spd-dominio`: reglas puras. SIN Tauri, sin disco, sin red
│   └── src/<modulo>.rs    port de src/dominio/<modulo>.ts
│       └── pruebas/       una traducción por cada tests/<nombre>.test.ts de dominio
├── servicios/             crate `spd-servicios`: SQLCipher, claves, copias, CIMA. SIN Tauri
└── tauri.conf.json, capabilities/
src/interfaz/              Svelte 5, igual que antes; sólo cambia api.ts (window.spd → invoke)
```

## Decisiones

| Decisión | Motivo |
|---|---|
| Tres crates en un workspace (`spd-dominio`, `spd-servicios`, `spd`) | La regla 5 (dominio puro) la comprueba el compilador: `spd-dominio` no puede depender de Tauri, de disco ni de red. Y las pruebas del dominio compilan en segundos |
| Un único comando de Tauri, `invocar(metodo, args)`, que devuelve siempre un `Resultado` JSON | Mismo contrato que el preload de Electron: la interfaz no cambia y nunca recibe un rechazo. La capacidad sólo concede `allow-invocar` |
| Capacidades: `core:*:default` + `allow-invocar`; ningún plugin de fs, shell, http, dialog ni opener expuesto | Lo que necesite disco, red o diálogos lo hace Rust detrás de un método del contrato |
| `tauri-plugin-single-instance` | Una sola instancia: abrir otra enfoca la que ya está en marcha |
| CSP: `default-src 'self'`, `script-src 'self'`, `style-src 'self' 'unsafe-inline'` (Svelte inyecta estilos), sin `connect-src` externo | La interfaz no puede hablar con internet; CIMA y GitHub se consultan desde Rust |
| Números que el dominio valida → `f64` | Igual que en TS: un 2,5 llega a la regla y recibe su mensaje, en vez de fallar al deserializar |
| Fechas como `String` ISO en las firmas; `chrono` por dentro | Mismo formato JSON que la interfaz espera; la aritmética de fechas reproduce la del TS (UTC) |

## Convenciones del port (obligatorias)

1. **Comportamiento exacto.** Si no está claro qué hacía el TS, se copia tal cual; no se «mejora». Ningún dato
   clínico se inventa ni se rellena por defecto.
2. **Nombres**: módulos y funciones en `snake_case` con el mismo nombre español (`calcularCaducidad` →
   `calcular_caducidad`); tipos con el mismo nombre (`ResultadoPreparacion`). Todo lo que el TS exporta es `pub`.
3. **Serde**: structs con `#[serde(rename_all = "camelCase")]`; uniones de literales → `enum` con el literal
   exacto (`rename_all = "snake_case"` o `#[serde(rename = "…")]`); opcionales `Option<T>` con
   `#[serde(default, skip_serializing_if = "Option::is_none")]` para que el JSON sea el mismo que el del TS.
4. **Errores**: un `throw new Error(msg)` del dominio → `Err(String)` con **el mismo texto**. Las funciones que no
   lanzan devuelven el valor directamente.
5. **Pureza**: el dominio no lee el reloj si el TS recibe `hoy` por parámetro; nada de `std::fs`, red ni hilos.
6. **Pruebas**: `dominio/src/pruebas/<nombre>.rs` traduce `tests/<nombre>.test.ts` con **las mismas aserciones**
   (mismo caso, mismo valor esperado). Una prueba por cada `test(...)` del TS, con nombre en `snake_case`. Si una
   prueba no se puede traducir porque prueba servicios o interfaz, se dice en el informe; no se borra en silencio.
7. **Comprobación** antes de dar algo por hecho: `cargo test -p spd-dominio`,
   `cargo clippy -p spd-dominio --all-targets -- -D warnings`, `cargo fmt --all --check`.

## Almacenamiento (diseño nuevo, sin compatibilidad con la versión Electron)

| Pieza | Diseño | Motivo |
|---|---|---|
| Base de datos | SQLite real en disco cifrado con **SQLCipher 4** (`rusqlite` + `bundled-sqlcipher-vendored-openssl`), fichero `spd.db` | Se escribe por transacciones en disco: sin recifrar el fichero entero en cada guardado como hacía sql.js en memoria. OpenSSL vendorizado: el instalador no depende de DLL del sistema |
| Clave de la base | 32 bytes aleatorios (la «clave de datos»), pasada como clave cruda `PRAGMA key = "x'…'"` | Así SQLCipher no deriva nada: la derivación es nuestra y una sola |
| Envoltura | Fichero `spd.llave` (JSON). Modo `contrasena`: clave de datos cifrada con AES-256-GCM bajo una clave **Argon2id**(contraseña NFKC, sal). Modo `sistema`: clave de datos cifrada con **DPAPI** (usuario de Windows) | Argon2id es el estándar actual para contraseñas (resiste GPU mejor que scrypt). DPAPI = «recordar en este equipo» opcional |
| Clave de recuperación | ES la clave de datos, en grupos Base32 + URI otpauth (port de `clave-recuperacion.ts`) | Abre los datos sin contraseña, igual que antes |
| Cambio de contraseña | Clave de datos nueva + `PRAGMA rekey` + envoltura nueva + clave de recuperación nueva | Igual que antes: quien conocía la contraseña o la clave anteriores no abre el fichero nuevo |
| Claves en memoria | `zeroize::Zeroizing` | Se borran al bloquear o al soltarlas |
| Migraciones | `db/schema.sql` (v3) se aplica entera a una base nueva; las siguientes versiones van numeradas en `spd-servicios` | No hay bases antiguas que migrar: las migraciones v2 y v3 del TS sobran |

## Dominio: decisiones por módulo

### calendario-pauta y disposicion-blister

| Decisión | Motivo |
|---|---|
| Fechas leídas a mano con dígitos ASCII | `\d` de JS sin la bandera `u` no acepta dígitos de ancho completo; `\d` de la crate regex sí |
| Calendario: años 0000-0099 no válidos; blíster: sí | Reproduce `Date.UTC` (los lleva a 1900-1999) frente al parseo ISO, que no los desplaza |
| `Math.round` reproducido (las mitades suben hacia +∞) y números de los mensajes con formato JS (`1e+21`) | `f64::round` redondea las mitades alejándose de cero; los mensajes deben ser idénticos |
| `Partial<OpcionesDisposicion>` → `OpcionesDisposicionParcial` con campos `Option` | Mismo efecto: lo que falta toma la disposición por defecto |
| Opciones de blíster desconocidas: el TS las ignoraba en silencio; en Rust se rechazan al deserializar | Más estricto y más seguro: un valor mal escrito no cambia el orden de llenado sin que nadie lo sepa |
| Patrón de pauta desconocido: se rechaza al deserializar (enum) en vez de con «patrón desconocido» | Única prueba TS no traducible tal cual; el resultado (rechazo) es el mismo |
| **Cambio de texto**: fecha de inicio del blíster con mes o día fuera de rango → «Fecha de inicio no válida.» en vez de «Invalid time value» | El TS dejaba escapar el texto inglés de V8. El efecto (error que bloquea) no cambia; regla 7 |
| **Prueba añadida**: tope de 10 unidades por toma | Ninguna prueba TS lo comprobaba: subirlo a 1000 no fallaba. Ahora sí |

### auditoria, documentos, documentos-gestion y caducidad-spd

| Decisión | Motivo |
|---|---|
| `unknown` del TS → `serde_json::Value` | Único tipo JSON genérico; por eso `serializar_canonico` no falla y devuelve `String` |
| `Diferencia.antes/despues` → `Option<Value>` (`None` = `undefined`, omitido al serializar) | Mismo JSON que `JSON.stringify`, del que depende el hash |
| Orden de claves y comparación de cadenas por unidades UTF-16 (`cmp_utf16`); longitudes y recortes (300, `slice(0, 80)`) también en UTF-16 | Así ordena y mide JS; ordenar por punto de código cambiaría el hash |
| Números escritos como `Number.prototype.toString` de JS (`numero_js`, a mano) | Ninguna crate lo hace; el hash depende de cómo se escribe cada número |
| Espacio en blanco de JS a mano (`trim_js`) y `(?i)` de «A COMPLETAR» como clases ASCII | `char::is_whitespace` incluye U+0085 y no U+FEFF; la `i` de JS sin `u` no pliega Unicode |
| Fechas con ida y vuelta implementadas a mano en el dominio | Reproducen `Date`/`toISOString` también fuera de 0000-9999 |
| `EstadoConsentimientos.exigido` con `serde(default = true)` | Un estado guardado sin el campo bloquea, igual que `exigido !== false` en el TS |
| Valores imposibles en Rust (`NaN`, `undefined`, `Symbol`…) | Cuatro pruebas TS se traducen comprobando que no pueden llegar al dominio |
| Hashes comprobados contra Node | Dos pruebas fijan hashes calculados con el TS para entradas difíciles (emoji, `-0`, `1e21`, controles) |

### etiquetas y etiquetas-hoja

| Decisión | Motivo |
|---|---|
| `serde_json::Value` donde el TS recibe `unknown` (validar plantillas, rejillas, configuración de impresión, datos de la etiqueta) | Un dato de tipo equivocado recibe el mismo mensaje que en TS |
| Semántica de JS reproducida a mano: `String(n)`, `Math.round`, `Math.max/min` con NaN, `\s`, `trim`, `Array.slice`; `\d` como `[0-9]` | El HTML de la etiqueta debe salir idéntico carácter a carácter |
| Constantes con datos expuestas como funciones (`plantillas_hoja()`, `config_impresion_por_defecto()`…); `tam_etiqueta_por_defecto()` derivado de la plantilla 100×150 | En Rust no pueden ser `const`; se mantiene una sola fuente |
| Tomas mal formadas → `html` vacío, `imprimible: false` y el problema dicho | En TS lanzaban un TypeError y no se generaba nada: el efecto (no se imprime) es el mismo |
| Parte de `etiquetas-hoja.test.ts` que prueba `principal/impresion.ts` (`argumentosPdf`: ancho de página en pulgadas) no se traduce aquí | No es dominio; se probará con la impresión de la capa Tauri |
| **Guarda añadida** en `repartir_en_hojas`: rejilla sin huecos o copias infinitas → no reparte | En el TS era un bucle infinito (comprobado: sin la guarda la prueba agota la memoria). Hoy no se alcanzaba porque se valida antes, pero en el backend congelaría el programa |

### gs1, alertas-calidad, entrada-envase y consumo-envases

| Decisión | Motivo |
|---|---|
| AI del DataMatrix recorridos en el orden de `Object.keys` (11, 17, 01, 10, 21, 712, 714) | Ese orden decide qué candidata sale primero |
| Posiciones del DataMatrix en unidades UTF-16; `\d` sólo ASCII | Igual que `slice` y las regex de JS |
| `OpcionesGS1.hoy` opcional (si falta, hoy en UTC) | Igual que `new Date()` del TS |
| Pruebas aleatorias con los mismos generadores y semillas en aritmética de 32 bits | Salen exactamente los mismos casos que en TS |
| Sin la caché `memo` de `claveLote`/`claveCn` | Era sólo rendimiento; el resultado es el mismo |
| **Corrección de seguridad**: una caducidad con año de 4 cifras por debajo de 1000 («02/0028», «12/0099») ya no se acepta: bloquea con CADUCIDAD_INVALIDA | En el TS salía como «28-02-29», que al compararse como texto no contaba como caducado ni daba aviso: la caja entraba sin que nadie lo viera (comprobado en Node). Regla 1: ante la duda, bloquea. Prueba añadida y comprobada con mutación |

Dudas de diseño copiadas tal cual del TS (para que las revise el farmacéutico):
- «12/99» se lee como 2099 y sólo avisa (CADUCIDAD_LEJANA), no bloquea.
- Con una lectura ambigua del DataMatrix, el AI 712 se toma de la primera candidata.
- Una alerta de calidad en la entrada sólo exige que su CN no quede vacío; `alertas-calidad` exige 3-6 dígitos.
- No se comprueba que las tomas se salgan del fin del periodo o de la caducidad (ya anotado en el TS).

### aptitud-spd, alergias-medicacion, origen-paciente, descripcion-fisica y actualizaciones

| Decisión | Motivo |
|---|---|
| `avisos.ts` **no se porta**: se queda en TypeScript en la interfaz con su prueba | Sólo lo usa la interfaz (qué avisos ha marcado o quitado la persona en pantalla). Tenerlo también en Rust sería una segunda copia (regla 5) |
| Analizador de URL WHATWG de `actualizaciones` hecho a mano (sin crate) | Comprobado contra el TS con 42 URL difíciles: mismos resultados. Donde difiere (hosts no ASCII o `xn--`, que exigirían IDNA) Rust **rechaza de más, nunca acepta de más** |
| `\b` de las reglas de forma → frontera ASCII `(?-u:\b)` | Es la de JS sin la bandera `u` |
| `localeCompare(…, 'es')` → `comparar_es`, aproximación sin ICU (ñ entre n y o) | Sólo desempata el orden de nombres de centro |
| `Date.parse` sólo en formato ISO; fecha-hora sin zona tomada como UTC | V8 usaría la hora local; aquí el resultado no depende del equipo |
| Topes de tiempo de las pruebas de rendimiento ×10 sólo en depuración | Siguen detectando un coste cuadrático |

Dudas copiadas tal cual del TS: «Solución inyectable…» sale como «líquida oral» (el estado, no apto, es correcto; el motivo no);
las alergias sólo casan por palabra entera («aspirina» no casa con ácido acetilsalicílico); `amlodipino/valsartan` no se
alcanza por nombre y queda como «no se sabe» (decide el farmacéutico).

## Almacenamiento: cómo quedó

En disco: `spd.db` (SQLCipher), `spd.llave` (envoltura de la clave) y `spd.estado` (sello anti-retroceso).

```
{"formato":"spd.llave","version":1,"modo":"contrasena",
 "kdf":{"alg":"argon2id","v":19,"m":65536,"t":3,"p":1,"sal":"<b64 16 B>"},"nonce":"<b64 12 B>","cifrado":"<b64 48 B>"}
{"formato":"spd.llave","version":1,"modo":"sistema","sistema":{"alg":"dpapi","cifrado":"<b64>"}}
```

| Decisión | Motivo |
|---|---|
| AAD de la envoltura = cabecera canónica (`SPD-llave|1|modo|argon2id|19|m|t|p|sal`), no los bytes del JSON | Autentica versión, modo, parámetros y sal sin depender del formato del JSON. Una prueba la fija (sin ella, quitar la AAD no fallaba) |
| Topes al leer: m ≤ 256 MiB, t ≤ 10, p ≤ 4, m·t ≤ 1 GiB·pasada; campo de más o de menos → FICHERO_CORRUPTO | Equivale a `kdfAceptable`: un fichero hostil no agota memoria ni tiempo |
| `journal_mode = DELETE` (se ignora el `WAL` de `schema.sql`) | La base es un solo fichero y `rekey` trabaja sobre él |
| Primer uso en `spd.db.nuevo` → `spd.llave` → renombrar; rotación con `spd.llave.nueva` → `rekey` → renombrar, y al abrir se prueban las dos llaves | Un corte a mitad nunca deja una base sin llave que la abra |
| La clave se comprueba abriendo la base (SQLCipher autentica cada página); no hay verificador en `spd.llave` | La clave de recuperación abre aunque `spd.llave` falte o esté dañada |
| Fallo de GCM → CONTRASENA_INCORRECTA «(o el fichero de claves está dañado)» | Sin la clave no se distingue una contraseña errónea de un fichero manipulado |
| Se mantiene `spd.estado` (HMAC con clave derivada por HKDF) | Una copia antigua de `spd.db` abriría con la misma clave: hay que detectar el retroceso |
| DPAPI con `CRYPTPROTECT_UI_FORBIDDEN` y entropía fija | Sin diálogos del sistema; ligada al usuario de Windows |

Sin verificar aquí: DPAPI real y SQLCipher compilado con MSVC (el módulo DPAPI sí pasa `cargo check` y clippy para
`x86_64-pc-windows-msvc` en un crate aparte). Se verifica en la CI de Windows.

Pendiente para la capa de sistema: el hash del PIN (en el TS, scrypt) no está portado; irá con Argon2id.

## Capa de servicios: base común

| Decisión | Motivo |
|---|---|
| `spd_servicios::contrato` con todos los tipos de `api.ts`; `a_resultado` produce `{ok,datos}` / `{ok:false,error,codigo?}` | Mismo JSON que el TS; los servicios devuelven `ResultadoSpd<T>` y nunca un JSON a mano |
| Campos `x?: T \| null` de salida se escriben como `null`; en los parciales de entrada `Option<Option<T>>` distingue ausente de `null` | Los servicios TS construyen con `?? null` y tratan distinto `undefined` (no tocar) y `null` (borrar) |
| Una sola escritura de la auditoría encadenada (`contexto::auditar_en`), la de `sistema.ts`, con testigo `auditoria_ultimo_hash` | Una sola copia; el testigo es lo que permitirá detectar que se borre la última entrada |
| `persistir` se anota una vez al terminar la llamada | Equivale a la agrupación por temporizador del TS |
| Dos cerrojos en `EstadoApp` (núcleo y externo) | Una consulta a CIMA o un diálogo abierto no bloquean la base |
| `invocar` corre en `spawn_blocking`, captura los pánicos (ERROR_INTERNO), limita a 8 argumentos (ARGUMENTOS) y usa lista blanca (NO_IMPLEMENTADO) | Mismo orden de comprobación que `ipc-nucleo.ts`; la interfaz nunca recibe un rechazo |
| Un argumento con tipo JSON equivocado da ARGUMENTOS en vez del mensaje propio del servicio TS | La interfaz está tipada y no debería mandarlo nunca |
| Las pruebas leen `metodos.ts` y `api.ts` y exigen las mismas listas de métodos, en el mismo orden | El contrato no puede desincronizarse sin que falle una prueba |

### preparacion y utilidades JS (`js.rs`)

| Decisión | Motivo |
|---|---|
| Una sola copia de las utilidades que imitan JS en `dominio/src/js.rs` | Cada módulo se había hecho la suya; comparadas sobre 600.000 números y todo Unicode coincidían, salvo el signo de −0 en `Math.round`/`max`/`min` y NaN/Infinity en `numero_js` de auditoría, ya corregidos |
| **Pruebas añadidas**: una alergia sin confirmar bloquea la validación; una descripción física sin confirmar no se da por buena | Mutar esas dos reglas no hacía fallar ninguna prueba, ni en TS ni en Rust |
| Entradas imposibles (rol o disposición desconocidos, tipos equivocados) se rechazan al deserializar | Las ramas ENTRADA_INVALIDA del TS no se alcanzan; el efecto (rechazo) es el mismo |

Pendientes de seguridad heredados del TS (copiados tal cual; para revisar):
- ~~Se puede imprimir una etiqueta a la que le faltan unidades~~ → **corregido** (ver abajo).
- Un consentimiento `{completo: true}` sin más campos cuenta como válido.
- Si no llegan los medicamentos, la descripción física no se comprueba.
- El bloqueo CAJA_CADUCA_EN_PERIODO no se alcanza nunca (el reparto ya evita esas cajas): es una segunda barrera.

### Corrección: etiqueta a la que le faltan unidades

| Decisión | Motivo |
|---|---|
| Si la plantilla tiene bloque de tomas y no llegan las `unidadesEsperadas` de la pauta, la etiqueta **no es imprimible** («no se puede comprobar que la etiqueta lleve todas las tomas») | En el TS, sin ese dato se daba por imprimible sin comprobar nada: una etiqueta con tomas ausentes podía imprimirse. Regla 1: ante la duda, bloquea. El servicio de producción ya lo pasaba; ahora olvidarlo bloquea en vez de dejar pasar |
| Una sola cuenta de las unidades de la etiqueta: `etiquetas::unidades_en_tomas` (y `unidades_en_datos`) | La usan la comprobación y las pruebas; no hay dos copias |
| Pruebas: la `todo` del TS («la etiqueta debería rechazarse si lleva menos unidades que la pauta») ya pasa; la prueba `BRECHA` que fijaba lo contrario exige ahora el bloqueo; la «retrocompatible» exige que sin lo esperado no sea imprimible | Comprobado con mutaciones: sin la regla nueva falla 1 prueba; sin la comparación con la pauta fallan 7 |
| El servicio `vistaEtiqueta` (en Rust) debe pasar siempre `unidadesEsperadas`, como hacía el TS | Si no lo pasa, ahora la etiqueta sale no imprimible y se ve enseguida |

## Pendiente (no se resuelve en el dominio)

- **Borrar la última entrada de la auditoría no se detecta** (limitación que ya tenía el TS y que fija una de sus
  pruebas): la cadena no ancla su último hash fuera de sí misma. Se resolverá en `spd-servicios` guardando el
  último hash fuera de la base (junto al estado local) y comprobándolo al abrir.

## Servicios de sistema (26 métodos, integrados)

- PIN con Argon2id (`argon2id$19$m$t$p$sal$hash`, NFKC) en vez de scrypt: misma familia de derivación que la llave; la política (5 fallos → 30 s, limitador que sobrevive al bloqueo, comparación en tiempo constante) es la del TS.
- `verificarAuditoria` compara también con el sello firmado de `spd.estado`: así se detecta borrar o sustituir la última entrada, que en el TS pasaba sin aviso.
- Copias: un solo fichero `spd-AAAAMMDD-HHMMSS.datos` (cabecera `SPDCOPIA` + llaves de entonces + base cifrada) y su ficha `.json` sin datos de pacientes; se abre con la contraseña o la clave de recuperación de entonces y se recifra con la actual al restaurar.
- Antes de restaurar se pasan `PRAGMA cipher_integrity_check` e `integrity_check`: SQLCipher sólo autentica las páginas que lee.
- Carpeta de copias por defecto `ruta_datos/copias`; `desbloquearConCopia` ya no tiene `.bak` que usar.

Pendiente de revisar (copiado del TS o efecto del port):
- Sin PIN y sin «pedir usuario al arrancar» entra el usuario predeterminado sin credencial.
- En modo sin contraseña basta ser titular para restaurar; la confirmación la pide sólo la interfaz.
- `guardarAjustes` con `lector: null` se acepta (el TS lo rechazaba) y el lector guardado pierde claves desconocidas.
- ~~Faltan por traducir `endurecimiento.test.ts`, `correcciones-funcionales.test.ts` y unas 9 pruebas de `sistema.test.ts`~~ → traducidas en la limpieza de Electron (ver «Limpieza de Electron»).

## Servicios de clínica y preparación (27 + 16 métodos, integrados)

- Enumeraciones inválidas (sexo, estado, tipo…) dan ARGUMENTOS y no VALIDACION: el contrato tipado las rechaza al leer los argumentos.
- La hora de Madrid se calcula con la regla europea del cambio de hora (último domingo de marzo/octubre, 01:00 UTC), sin `chrono-tz`: idéntico al TS desde 1996.
- Las plantillas de consentimiento se incrustan al compilar desde `plantillas/consentimientos/*.md`: no hay copia generada que se desvíe.
- `vistaEtiqueta` pasa siempre `unidadesEsperadas` (las unidades que pide la pauta); sin ellas, la etiqueta no es imprimible.
- Hay consultas repetidas entre clínica y preparación (tratamientos activos, envases con medicamento, momentos, alertas, consentimientos): pendiente unificarlas.

Pendiente de revisar (copiado del TS):
- Una corrección del mismo día cierra la versión errónea con `vigente_hasta = vigente_desde`.
- Una caja duplicada se admite con `confirmarDuplicado`; sólo queda el motivo en la auditoría.
- La entrega está protegida dos veces con el mismo código ESTADO.
- Sin ajuste, la validez del SPD es 14 días (configuración, no dato clínico).

## Escritorio: impresión, PDF, ventana, inactividad y copias programadas (integrado)

- Impresión y PDF con un WebView2 oculto (`ICoreWebView2_16::Print`, `ICoreWebView2_7::PrintToPdf`) e impresoras con `EnumPrintersW`: sin crates de PDF ni de impresión. Fuera de Windows devuelven «sólo está disponible en Windows».
- La página oculta arranca en `about:blank`, sin scripts y con una CSP en `<meta>` dentro del documento, porque un `file://` no lleva cabeceras; su etiqueta no está en ninguna capacidad.
- Con diálogo se usa `PrintDlgW` y luego `Print`, en vez de `ShowPrintUI`, que no avisa al terminar y no dejaría borrar el temporal.
- Ventana creada desde Rust con `on_navigation` (sólo la interfaz), `on_new_window` denegado, permisos y descargas denegados; los enlaces de la lista blanca se abren con `open`.
- Diálogos con `tauri-plugin-dialog` y portapapeles con `arboard`, los dos sólo desde Rust; la interfaz no recibe ningún permiso de plugin.
- Inactividad: comando `actividad` (como mucho un envío por segundo desde `api.ts`), un hilo que relee `bloqueoMinutos` cada 30 s, y al vencer `sistema::bloquear_por_inactividad` + evento `spd:estado`.
- Copias programadas: la primera a los 2 min y luego cada 3 h, una por día UTC.
- El menú nativo no se porta: lo que ofrecía ya está en la interfaz. Se pierden los atajos Ctrl+L y la copia desde el menú.
- `connect-src` pasa de `'none'` a `'self' ipc: http://ipc.localhost`, que es lo que necesita el IPC de Tauri; ningún origen remoto.

Sin verificar (sólo se puede en Windows): impresión real, PDF, lista de impresoras, `PrintDlgW` y que WebView2 respete `@page`.

## Externo: CIMA, códigos y actualizador (integrado)

Los 6 métodos de `src-tauri/src/metodos/externa/red.rs` (`codigoSvg`, `consultarCima`, `estadoActualizaciones`,
`guardarPreferenciasActualizaciones`, `buscarActualizaciones`, `listarVersiones`) están conectados. La lógica está en
`spd-servicios` (`cima.rs`, `codigos.rs`, `actualizador.rs`, `http.rs`) y el adaptador de la aplicación en
`metodos/externa/actualizador.rs`.

| Decisión | Motivo |
|---|---|
| Un solo `ClienteReqwest` (rustls + `ring`, sin redirecciones automáticas, proxy del sistema) para CIMA y el actualizador; se crea en `lib.rs`. Si no se puede crear, CIMA responde «Este equipo no puede consultar CIMA.» y el actualizador no se conecta | Lo que hacía `fetchExterno`. Sin OpenSSL del sistema ni aws-lc (cmake/nasm en Windows) |
| `red.rs` clona el cliente o las dependencias y **suelta el cerrojo `externa`** antes de ir a la red; el núcleo sólo lo toma la copia previa, y la suelta ella misma | Un diálogo abierto o una descarga de minutos no bloquean la base ni el resto del grupo. Una prueba abre un «diálogo» y comprueba que los dos cerrojos están libres y que una segunda búsqueda da OCUPADO enseguida |
| `ocupado` del actualizador en `EstadoRed` (compartido entre llamadas) | Es el `let ocupado` del cierre del TS |
| `consultarCima`: un pánico da `disponible: false` con «No se pudo consultar CIMA: …»; un CN mal escrito sigue siendo el **fallo** `CN_NO_VALIDO` | Es el `catch` de `externo.ts`. En el TS el CN inválido no se lanzaba, se devolvía como fallo |
| **CIMA, redirecciones**: 301/302/303/307/308 son un error de red. Se reintenta una vez y se da el aviso de «sin conexión» | El `fetch` del TS lleva `redirect: 'error'`. La prueba TS «otros códigos (403, 429, 301)» espera una sola llamada con 301 sólo porque su doble ignora `redirect`. Se sigue la semántica real, y la prueba Rust prueba el 301 aparte |
| **CIMA, mayúsculas**: las regex que en JS llevan `/i` (sin `u`) se escriben con clases a mano (`[sS]`, `[íÍ]`) | `(?i)` de la crate regex pliega `ſ`→`s` y `K` (Kelvin)→`k`, y JS sin `u` no. Comprobado contra Node: «30 bliſteres» da 30 y `<ſcript>` no es un bloque |
| Las 6 pruebas de `http_real` atacan `ClienteReqwest` contra un servidor local | Comprueban que no sigue redirecciones, que sólo envía `Accept`, `User-Agent` y `Host`, y que el tiempo límite corta la petición y también la lectura del cuerpo |
| Preferencias del actualizador en `<datos>/actualizaciones.json`, **fuera de la base cifrada**, escritas con `fs_atomico` | Igual que el TS, porque hacen falta antes de desbloquear. El TS usaba `writeFile` sin más. No llevan datos de nadie |
| Diálogos con `tauri-plugin-dialog` desde Rust y los textos del TS (`message` y `detail` van juntos en un solo texto) | Lo único que se ofrece es el `MessageDialogBuilder` |
| **Orden de los botones**: «Más tarde» va primero en el aviso y «Cancelar» primero en el de cierre | El `TaskDialog` de Windows (rfd) hace predeterminado el primer botón, e Intro lo pulsaría. En Electron el `defaultId` y el `cancelId` eran el botón seguro. Cerrar el diálogo o recibir un resultado inesperado cuenta como «Más tarde». Sólo la etiqueta exacta «Instalar ahora» instala |
| Descarga en `temp_dir()/spd-actualizacion-…`: carpeta 0700 y fichero 0600, abierto con `create_new` | El `mkdtemp` del TS. Nunca se escribe encima de un fichero que ya estuviera |
| Antes de lanzar el instalador se hace un **bloqueo total** («cierre del programa») con un tope de 8 s; luego se lanza el instalador desligado y se sale con `app.exit(0)` | Es el `servicios.cerrar()` del TS |
| **Diferencia**: si el instalador no arranca, SPD **no se cierra**. Queda bloqueado, se avisa a la interfaz (`spd:estado`) y se devuelve `LANZAR` | El TS salía igualmente y dejaba a la farmacia sin programa |
| Plataforma `"win32"` sólo en Windows | En cualquier otro sistema, `buscarActualizaciones` responde `PLATAFORMA` sin salir a la red |
| La comprobación al arrancar va en un hilo propio, a los 20 s y sólo si `!tauri::is_dev()`; no enseña errores ni lanza | Equivale a `app.isPackaged` y al `setTimeout` de `main.ts` |
| `EXTERNOS_SIN_PLATAFORMA` = `consultarCima` y `codigoSvg` (en `src/pruebas.rs`) | Responden sin Tauri. El resto del grupo externo (impresión, diálogos, portapapeles y actualizador) da NO_IMPLEMENTADO sin su adaptador |
| **2.0: el instalador se llama `SPD-<v>-x64-setup.exe`** (en `elegir_instalador`, sin distinguir mayúsculas). El de la 1.x era `SPD-<v>-win-x64.exe`. El TS de la 1.x no se toca | La 2.0 no importa los datos de la 1.x (otro formato y otra carpeta). Si conservara el nombre, una 1.x instalada **se actualizaría sola a un programa que abriría vacío**. Con el nombre nuevo, una 1.x ve las releases 2.x como «sin instalador», y una 2.x tampoco instala una release que sólo traiga el nombre antiguo (hay pruebas de las dos cosas) |

Pruebas añadidas:
- Las 12 pruebas del actualizador de servicios no se compilaban, porque faltaba `mod actualizador` en `pruebas/mod.rs`; por eso clippy avisaba de que `redir` no se usaba.
- 7 de redirecciones:
  - relativa;
  - cadena de 5 saltos y más de 5;
  - sin `Location` o con una que no es una URL;
  - a un host parecido, con credenciales o con otro puerto;
  - la API fuera de `api.github.com`;
  - suma comprobada tras una redirección.
- La prueba TS «enlaces externos» se traduce en `pruebas_ventana.rs`.
- Pruebas de ida y vuelta: el QR de la URI `otpauth` de la clave de recuperación se lee con `rqrr` y sale idéntico, y de él sale la misma clave. El DataMatrix con GS se lee con `DataMatrix::decode`.
- Mutaciones comprobadas:
  - quitar la comprobación SHA-256: fallan 2 pruebas;
  - quitar el control del host de la redirección: falla 1 (antes, ninguna, porque lo tapaba la lista de la petición siguiente);
  - quitar los dos controles de host: fallan 3;
  - 3xx de CIMA tratado como respuesta: fallan 2;
  - volver a `(?i)`: falla 1;
  - nombre del instalador de la 1.x: fallan varias;
  - «Instalar» como decisión por defecto: fallan 2;
  - no soltar el cerrojo: falla 1.

Dudas para el farmacéutico (copiadas tal cual del TS):
- «…, 30 blister» y «30 blíster», en singular, **no** se reconocen como envase: la regex es `blisteres?`. Se proponen como 30 unidades. Es una propuesta que confirma el farmacéutico, pero un envase de 30 blísteres podría proponerse como 30 unidades. Hay una prueba que lo fija.
- El DataMatrix codifica el GS (0x1D) tal cual, como un byte, y no como FNC1. Se lee igual con `datamatrix`, pero no se ha probado con un lector GS1 real.

Sin verificar aquí (sólo se puede en Windows):
- los diálogos reales (`TaskDialog`): orden, botón predeterminado y que Esc cuente como «Más tarde»;
- el lanzamiento desligado del instalador (`DETACHED_PROCESS`);
- `app.exit` desde un hilo de trabajo;
- el proxy del sistema y los certificados de Windows con rustls;
- la petición real a CIMA y a GitHub: el entorno de desarrollo no llega a `cima.aemps.es`, igual que ya pasaba con el TS.

El código `#[cfg(windows)]` del adaptador no se ha podido compilar en Linux, porque falta el objetivo MSVC.

## Interfaz conectada al dominio de Rust

La interfaz (`src/interfaz`) ya no importa código de `src/dominio`: las reglas que aplicaba en pantalla las pide al
programa con el grupo «dominio» del contrato (`ApiDominio` en `api.ts`, `src-tauri/src/metodos/dominio.rs`), que en
Tauri las sirve `spd_dominio`. En Electron y en el servidor de desarrollo las sirve `src/servicios/dominio-api.ts`
envolviendo `src/dominio`, sin lógica propia, hasta la limpieza final de Electron (ya hecha: `dominio-api.ts` y
`src/dominio` se retiraron).

| Decisión | Motivo |
|---|---|
| 19 métodos puros (no tocan la base ni piden sesión): `constantesDominio`, `parsearGS1`, `normalizarCN`, `tomasDelPeriodo`, `avisosPauta`, `normalizarConfigImpresion`, `tamanoDeEtiqueta`, `componerImpresion`, `hojaDePrueba`, `bloqueosParaMostrar`, `ordenLlenado`, `sugerirCentros`, `buscarCentroIgual`, `resumenDescripcion`, `validarRejilla`, `validarPosicionLibre`, `validarRollo`, `validarAjustable`, `libresDesde` | Son exactamente las reglas que importaba la interfaz; cada uno llama a una función del dominio y nada más |
| Un error de la regla (`Err(String)`) → `{ok:false, codigo:'DOMINIO'}` con el mismo texto; un argumento mal formado → ARGUMENTOS | La interfaz distingue «la regla rechaza» (p. ej. no hay vista previa de una pauta inválida, como antes) de «no se ha podido preguntar» (se dice y se bloquea) |
| Constantes (topes, listas de opciones, nombres de tipos de centro y de modos, plantillas de hoja, escala) en `constantesDominio`, pedidas una vez al arrancar; sin ellas `App.svelte` no enseña ninguna pantalla de trabajo | Una sola fuente; `textos-centro.ts` del WIP era una segunda copia de `ETIQUETA_TIPO_CENTRO` y se ha quitado |
| `src/interfaz/lib/dominio.ts`: `pedidor` (sólo la última respuesta cuenta) y `vigente` (una respuesta sólo vale para las entradas con que se pidió, comparadas por su JSON) | Mientras se teclea, una respuesta lenta o de otras entradas nunca se toma por buena |
| Mientras no llega la respuesta de lo que hay en pantalla, la acción que depende de ella queda bloqueada: imprimir/guardar PDF de la etiqueta, guardar la pauta, seguir a llenar, validar, marcar alvéolos y dar el blíster por preparado, guardar la caja | Antes era síncrono; ahora hay un momento sin respuesta y en ese momento no se puede dar nada por bueno |
| En la impresión de la etiqueta se sigue enseñando la composición anterior mientras llega la nueva, pero **nunca imprimible** | Si la vista desapareciera en cada tecla, el campo que se está escribiendo (dentro de la vista) perdería el foco |
| FormPaciente vuelve a preguntar `buscarCentroIgual` al guardar | Lo que se ve en pantalla puede ser de hace un momento; al guardar decide lo escrito en ese momento |
| PasoValidar no deja validar hasta tener los bloqueos de esa evaluación tal como se enseñan | Antes el botón no dependía de ellos (el servicio vuelve a comprobar); ahora además nadie valida sin haberlos visto |
| `avisos.ts` vive sólo en `src/interfaz/lib/reglas-avisos.ts`; se quita `src/dominio/avisos.ts` | El WIP lo había copiado y quedaban dos copias idénticas |
| `tests/interfaz-sin-dominio.test.ts` falla si un fichero de `src/interfaz` importa de `src/dominio` algo que no sea `import type` | La regla 5 queda vigilada (comprobado añadiendo un import) |
| Pruebas en `metodos/dominio.rs` (cada método contra la función del dominio y el fallo DOMINIO con su texto) y `tests/dominio-api.test.ts` (lo mismo para Electron) | Si el grupo deja de ser una envoltura, falla |

Cambios de comportamiento a revisar:
- Una configuración de impresión con un campo vacío (`null`) ya no llega a la regla de composición: da ARGUMENTOS y se
  enseña «No se ha podido componer la página…» en vez de los motivos del dominio. El efecto (no se imprime) es el mismo;
  los motivos siguen saliendo en el editor, que valida con `validarRejilla`/`validarRollo`/`validarAjustable` sobre `unknown`.
- Al proponer el tratamiento de una caja, si no se puede leer el CN de algún tratamiento no se propone ninguno (lo elige la persona).

## Servidor de desarrollo en Rust y recorridos de la interfaz

- `src-tauri/dev-servidor` (crate `spd-dev-servidor`): el protocolo de `scripts/dev-servidor.mjs` (`POST /api/<metodo>` con `{"args":[…]}`, sólo 127.0.0.1, `Host`/`Origin` locales, CORS sólo para Vite, 404/400/405/413/415, `GET /salud`) sobre `invocar_en`, el MISMO despacho que el comando `invocar`. Es otro crate del workspace: nada de `spd` depende de él ni de `tiny_http`, así que no entra en el instalador. `npm run dev:servidor` lo usa. (El `.mjs` se retiró en la limpieza de Electron.)
- Sin Tauri, el escritorio (impresoras, imprimir, PDF, diálogo de carpeta, portapapeles) y el actualizador responden `NO_IMPLEMENTADO`. CIMA sí (sólo sale el CN); `SPD_DEV_SIN_RED=1` la apaga.
- Diferencia con el `.mjs`: la ruta se normaliza a mano (`.`, `..`, `%2e`, `\`), no con `new URL`; ante una ruta rara responde 404, nunca sirve otra cosa.
- `api.ts` de la interfaz: fuera de Tauri (`isTauri()` falso) cada método va por `fetch('/api/…')`. Al pasar a Tauri se había quitado y en un navegador todo daba `SIN_CONEXION`. La actividad y el evento `spd:estado` sólo se enganchan en Tauri.
- Recorridos con Chromium: `tests/interfaz-u1.mjs` (vite + `dev:servidor`), `tests/interfaz-u2.mjs` y `tests/interfaz-rust.mjs` (interfaz compilada + servidor de Rust, que arrancan ellos). `interfaz-rust.mjs` hace el flujo clínico entero desde una carpeta vacía y falla con cualquier `{ok:false}` no previsto o error de consola. Con `SPD_FORMAS=<fichero>` guardan la forma (claves, tipos, `null`) de cada respuesta: comparadas contra el `.mjs` (`SPD_SERVIDOR=ts`, antes de retirarlo), las de los 67 métodos que se llaman eran idénticas.
- Encontrado al recorrerla (las tres en la interfaz; el backend de Rust hacía lo mismo que el TS): tras restaurar una copia la pantalla seguía con la sesión que el programa ya había cerrado; la lista de copias no se refrescaba al crear una; la ayuda de unidades de Cajas perdía un espacio. Pruebas: `src-tauri/src/pruebas_recorrido.rs`.

### Copias: aviso sin carpeta (cambio respecto a la 1.x)

Decidido por el farmacéutico: «aviso rojo + carpeta obligatoria». En la 1.x, si la farmacia no elegía carpeta, no se
hacía ninguna copia (`SIN_CARPETA_COPIAS` en la manual y en la automática diaria) y nada lo decía: el panel sólo
avisaba de una copia de hace más de 7 días, y además leía `ultima_copia` de `ajuste`, que nadie escribía (ni el TS
ni el port), así que ese aviso no salía nunca. Ajustes enseñaba «La carpeta por defecto del programa», que para
esas copias no existe.

| Cambio | Motivo |
|---|---|
| Panel «Hoy»: sin carpeta, tarea `sin_carpeta_copias` de gravedad **bloqueo**, la primera de `ORDEN_TIPO`, con la acción `elegirCarpetaCopias` (botón «Elegir carpeta» → Ajustes → Copias de seguridad) | Al ser bloqueo, la interfaz no deja marcarla como vista ni quitarla (`esAvisoProtegido`) |
| Con carpeta y sin ninguna copia en ella, `sin_copias` (**atención**). Con copias, `copia_atrasada` si la última tiene más de **30 días** | Antes eran 7 en el panel y 2 en la barra superior; ahora un solo umbral (`copias::DIAS_COPIA_ATRASADA`) y menos avisos que estorben. Los dos son ámbar y se pueden quitar |
| `estado_copias_panel` lee las copias que **hay** en la carpeta (`copias::estado_de_copias`, la misma fuente que `estadoCopias`), no `ultima_copia` | Un dato que nadie escribe no puede decidir un aviso. Sólo cuentan las copias con nombre propio, fecha no futura y cabecera; una carpeta que no existe (USB desconectado) cuenta como «sin copias» |
| No se copia a escondidas en el mismo disco: la copia manual y la automática siguen dando `SIN_CARPETA_COPIAS`. El planificador no lo anota como fallo ni da el día por hecho: al elegir carpeta, el siguiente turno copia | El aviso lo da el panel, no el planificador |
| La copia previa a una actualización y la de antes de cambiar la contraseña siguen usando la carpeta del programa si no hay otra (`carpeta_de_copias()`, `carpeta_copias_por_defecto`) | Sirven para deshacer ese cambio, no son copias de seguridad, y no cuentan para el panel |
| Ajustes: sin carpeta, aviso rojo y «Ninguna: no se están haciendo copias»; la barra superior dice «Sin copias de seguridad: elige carpeta» (rojo, no se puede quitar) en vez de «Copia de seguridad atrasada» | Lo que se enseña es lo que pasa |

Pruebas: `panel_sin_carpeta_*`, `panel_con_carpeta_y_sin_ninguna_copia_avisa`,
`panel_con_carpeta_y_copia_reciente_no_dice_nada_de_copias` y la de `copia_atrasada` (ahora con ficheros), en
`clinica_base_clinico.rs`; de punta a punta por `invocar`, `hoy_avisa_en_rojo_sin_carpeta_de_copias_y_deja_de_avisar_al_copiar`
(`pruebas_recorrido.rs`); y en Chromium, `tests/interfaz-rust.mjs` (capturas `02-hoy`, `02b-ajustes-copias-sin-carpeta`,
`21-hoy-1-con-carpeta-sin-copias` y `21-hoy-2-con-copia`). Mutaciones comprobadas: quitar el bloqueo (fallan 2), quitar
el aviso de «sin copias» (falla 1), bajar el bloqueo a atención (fallan 2), cambiar el orden (falla 1), cambiar la regla
de los 7 días (fallan 2) y copiar sin carpeta a la del programa (fallan 2 de `spd` y 2 de `spd-servicios`).

## Limpieza de Electron

Se retiraron Electron y el TypeScript que ya no hacía falta. Antes de borrar nada se repasaron, una a una, las pruebas
de `tests/*.test.ts` que probaban el código que se iba (`src/dominio`, `src/servicios`, `src/principal`): lo que
seguía aplicando y no tenía equivalente en Rust se tradujo con las mismas aserciones. Ninguna prueba de seguridad del
paciente se ha quitado sin su equivalente.

### Qué se borró y qué se queda

| Borrado | Por qué |
|---|---|
| `src/principal/` (proceso principal, preload, IPC, menú, impresión, protector `safeStorage`, modo de pruebas) | Lo hace la capa Tauri (`src-tauri/src`) |
| `src/dominio/*.ts` | Las reglas están en `spd-dominio` (`src-tauri/dominio`), con sus pruebas traducidas |
| `src/servicios/*` salvo `api.ts` y `metodos.ts` (sistema, almacén, sql.js, scrypt, copias, CIMA, códigos, clínica, preparación, `dominio-api.ts`, `esquema-sql.ts`, `plantillas-documentos.ts`) | Lo hace `spd-servicios` y el despacho de `spd`; sólo los usaban Electron y `scripts/dev-servidor.mjs` |
| `scripts/dev-servidor.mjs` | Sustituido por `src-tauri/dev-servidor` (`npm run dev:servidor`) |
| `scripts/after-pack.cjs`, `copiar-recursos.mjs`, `gen-esquema.mjs`, `gen-plantillas.mjs`, `capturas.mjs` | Fuses de Electron, copia de `sql-wasm.wasm`, esquema y plantillas como `.ts` (Rust las embebe con `include_str!`), capturas lanzando Electron (hoy: `scripts/probar-arranque.sh` y los recorridos con Chromium) |
| De `package.json`: `electron`, `electron-builder`, `@electron/fuses`, `sql.js`, `@types/sql.js`, `esbuild`, `bwip-js`, el bloque `build`, `main` y los scripts `build`, `start`, `dist:win`, `build:principal`, `gen:*`, `dev:servidor-ts`, `dev:servidor-rust` | `esbuild` sigue en el lockfile sólo como dependencia de Vite. Nuevos: `tauri:dev` y `tauri:build` (`tauri build --bundles nsis`) |
| CI: `ELECTRON_SKIP_BINARY_DOWNLOAD` en `pruebas.yml` y `release.yml` | Ya no hay binario de Electron que descargar. `pruebas.yml` compila además la interfaz |

| Se queda | Por qué |
|---|---|
| `src/servicios/api.ts`, `metodos.ts` | Contrato tipado de la interfaz; `src-tauri/src/pruebas.rs` los lee para comprobar que el despacho atiende exactamente esos métodos y grupos |
| `src/servicios/tipos-dominio.ts` (nuevo) | Los tipos del dominio que viajan por el contrato (`ResultadoPreparacion`, `Bloqueo`, `MapaBlister`, `ConfigImpresion`, `LecturaGS1`…), copiados con la misma forma de los `src/dominio/*.ts`; `api.ts` los reexporta. Único cambio de nombre: el `Aviso` de la preparación se llama aquí `AvisoPreparacion` para no chocar con el `Aviso` del contrato (el de la entrada de envases), que es el que ya exportaba `api.ts`. `TipoCentro` es la unión literal en vez de `typeof TIPOS_CENTRO` |
| `db/schema.sql`, `plantillas/consentimientos/*.md`, `build/icon.*` | Rust los embebe (`bd.rs`, `plantillas.rs`) y Tauri usa los iconos |
| `src/interfaz/` y sus pruebas TS | La interfaz sigue siendo Svelte |

`tests/interfaz-sin-dominio.test.ts` vigila ahora la regla al revés y más estricta: un fichero de `src/interfaz` sólo
importa paquetes, otros ficheros de `src/interfaz` y, con `import type`, el contrato (`api.ts` / `tipos-dominio.ts`);
y `src/dominio` no existe.

Las cabeceras «Port del antiguo `src/…`» de los módulos de Rust dicen de dónde salió cada uno: esos ficheros ya no
están en la rama (están en el historial de git, p. ej. en 9f0c3f4). `CSP_INTERFAZ_ELECTRON` (`ventana.rs`) se queda
a propósito: es la CSP de la 1.x congelada como referencia, y `pruebas_ventana.rs` comprueba que la de Tauri no es
más laxa.

### Defecto encontrado al traducir

`sistema.test.ts` «fichero principal dañado»: con un `spd.db` truncado, desbloquear devolvía `ERROR_INTERNO`
(«database disk image is malformed») y **dejaba el programa desbloqueado** sobre una base rota. Ahora `Bd::abrir_con`
pasa `PRAGMA cipher_integrity_check` e `integrity_check` nada más abrir (`bd::comprobar_integridad`, la misma
comprobación que ya se hacía antes de restaurar una copia y que ahora es una sola función): `FICHERO_CORRUPTO`, el
programa sigue bloqueado y no cuenta como intento fallido de contraseña. Prueba:
`fichero_principal_danado_error_claro_sin_abrir_a_medias_ni_contar_como_fallo_de_contrasena` (`sistema/pruebas/bloque6.rs`).

### Pruebas TS: dónde está cada una

«Traducida» = ya estaba en Rust antes de la limpieza; «traducida ahora» = se tradujo en la limpieza. Los números
entre paréntesis son pruebas (TS → Rust).

| Fichero TS | Estado | Dónde (Rust) |
|---|---|---|
| `actualizaciones` (7), `alertas-calidad` (44), `aptitud-spd` (33), `auditoria` (50), `caducidad-spd` (10), `calendario-pauta` (48), `clave-recuperacion` (5), `consumo-envases` (48), `correcciones-tester` (13), `descripcion-fisica` (50), `disposicion-blister` (15), `documentos` (44), `entrada-envase` (41), `etiquetas` (73), `etiquetas-ampliacion` (43), `gs1` (11), `integracion` (36), `origen-paciente` (7), `preparacion` (63), `verif-auditoria-aptitud` (23), `verif-calendario-disposicion` (12), `verif-envases` (32), `verif-etiquetas-documentos` (79), `contexto-pruebas` (1) | Traducidas (en Rust hay tantas o más) | `src-tauri/dominio/src/pruebas/<mismo nombre>.rs` |
| `etiquetas-hoja` (17) | Traducida; la parte de `argumentosPdf` (proceso principal), en la capa Tauri | `dominio/src/pruebas/etiquetas_hoja.rs` (18); `src/metodos/externa/escritorio/pruebas_impresion.rs` |
| `verif-gs1-clave-caducidad` (33) | **Traducida ahora** (sólo había la cabecera) | `dominio/src/pruebas/verif_gs1_clave_caducidad.rs` (33) |
| `correcciones-funcionales` (29) | Traducidas; **ahora** las que faltaban: 1 y 4 (dominio), 5 (política de contraseñas, en primer uso, cambio y recuperación), 10, 14, 15 (las tres de copias) | `dominio/src/pruebas/correcciones_funcionales.rs`, `servicios/src/pruebas/{contrasena,copias}.rs`, `servicios/src/sistema/pruebas/bloque6.rs`, `src-tauri/src/pruebas_acceso.rs` (15: la copia que se restaura no se rota); las de clínica y preparación en `clinica/pruebas/correcciones.rs` y `preparacion/pruebas/p_correcciones.rs`; la 17 en `aptitud_spd.rs` |
| `sistema` (59) | Traducidas en `sistema/pruebas/bloque1-5.rs`; **ahora** las 9 que faltaban: versión y claves de `estado`, `cerrar` repetible, ajustes de impresión, persistir/auditar bloqueado, fichero dañado, fichero ajeno, compatibilidad con una copia de un esquema posterior y «ningún método lanza» | `sistema/pruebas/bloque6.rs`; «ningún método lanza» en `src-tauri/src/pruebas_acceso.rs`, que barre los 80 métodos del contrato (en el TS, sólo los de sistema) |
| `endurecimiento` (13) | **Traducidas ahora**: rotación de la clave al cambiar la contraseña, copia anterior al cambio, marcha atrás del fichero de datos y del fichero de estado, auditoría del listado de pacientes. Ya estaban: copias plantadas (`copias.rs`), impresión bloqueada (`pruebas_externo.rs`). Siguen en TS: localStorage y `efimero` (`tests/interfaz-efimero.test.ts`) | `sistema/pruebas/bloque6.rs`, `clinica/pruebas/endurecimiento.rs` |
| `acceso-sin-contrasena` (20) | Fichero, protector, quitar/poner contraseña, primer uso: traducidas (`servicios/src/pruebas/almacen.rs`, `sistema/pruebas/bloque5.rs`). **Ahora**, por el despacho completo: límite de intentos, otro usuario de Windows, copia sin contraseña en otro usuario, ida y vuelta, marcha atrás en modo sistema, bloquear, pedir PIN, no pedir usuario al arrancar, validar con y sin PIN | `src-tauri/src/pruebas_acceso.rs` (12) |
| `almacen` (22), `seguridad` (25), `db` (7), `copias` (11), `copias-restauracion` (8) | Traducidas | `servicios/src/pruebas/{almacen,llave,bd,copias}.rs`, `sistema/pruebas/bloque5.rs`; copia de un esquema posterior, **ahora** en `bloque6.rs` |
| `clinica-base` (40), `clinica-base-clinico` (49), `origen-paciente-servicio` (11) | Traducidas | `servicios/src/clinica/pruebas/` |
| `clinica-preparacion` (75), `clinica-preparacion-documentos` (22), `consentimientos-opcionales` (19) | Traducidas; **ahora** las dos de `finalizarTratamiento` con blísteres ya hechos y medicación «aparte». La de la interfaz de consentimientos sigue en TS (`tests/consentimientos-interfaz.test.ts`) | `servicios/src/preparacion/pruebas/` (`p_finalizar.rs`) |
| `cima` (39), `codigos` (9) | Traducidas | `servicios/src/pruebas/cima.rs` (43), `servicios/src/codigos.rs` (13) |
| `dominio-api` (4) | Traducidas (el envoltorio TS desaparece) | `src-tauri/src/metodos/dominio.rs` (11) |
| `principal-metodos` (3), `principal-ipc` (11), `principal-servicios` (1) | Traducidas en lo que aplica: lista de métodos = `metodos.ts` = `api.ts`, lista blanca, demasiados argumentos, `ERROR_INTERNO` sin el mensaje del pánico | `src-tauri/src/pruebas.rs` |
| `principal-seguridad` (10), `principal-misc` (17), `principal-externo` (19), `principal-impresion` (8), `principal-actualizaciones` (10), `principal-dev-servidor` (14) | Traducidas en lo que aplica | `pruebas_ventana.rs`, `pruebas_inactividad.rs`, `pruebas_planificador.rs`, `metodos/externa/escritorio/pruebas_{externo,impresion}.rs`, `metodos/externa/pruebas_{actualizador,red}.rs`, `servicios/src/pruebas/actualizador.rs`, `dev-servidor/src/pruebas.rs` (18) |
| `documento-sin-marca` (6) | Las de plantillas embebidas y texto impreso, traducidas (`dominio/src/pruebas/documentos.rs`, `p_documentos.rs`). Las que miran la interfaz, el README y el manual siguen en TS | `tests/documento-sin-marca.test.ts` (5) |
| `pdf-nombre-sugerido` (2) | El tamaño del PDF, traducido; el nombre sugerido (interfaz) sigue en TS | `pruebas_impresion.rs`; `tests/pdf-nombre-sugerido.test.ts` |
| `notificaciones` (15), `interfaz-sin-dominio` (2 → 3) | Siguen en TS (prueban la interfaz); la segunda, adaptada (arriba) | `tests/` |

### Lo que no aplica (y por qué)

| Prueba TS | Por qué no aplica |
|---|---|
| scrypt: N por defecto, migrar N=2^15, rehacer la envoltura con N bajo, parámetros hostiles (`endurecimiento`, `seguridad`) | No hay scrypt: la llave usa Argon2id. Equivalentes: `parametros_hostiles_se_rechazan_sin_calcularlos` y `kdf_por_migrar_compara_con_el_objetivo` (`llave.rs`), `desbloquear_migra_una_llave_con_argon2_mas_flojo_sin_cambiar_la_clave` (`almacen.rs`) y, para el PIN, `hash_del_pin_argon2id_rechaza_hashes_mal_formados_y_parametros_hostiles` (`sistema/pruebas/bloque2.rs`) |
| Formato `spd.datos` (versión, cabecera, bytes tocados), IV nuevo en cada guardado (`seguridad`, `acceso-sin-contrasena`) | El formato es otro (`spd.db` SQLCipher + `spd.llave`). Equivalentes: `cada_envoltura_usa_sal_y_nonce_nuevos`, `un_solo_bit_cambiado_en_cualquier_byte_hace_fallar_la_apertura`, `sistema_cualquier_byte_tocado_falla` (`llave.rs`) y `clave_erronea_o_fichero_ajeno_dan_fichero_corrupto_sin_panico` (`bd.rs`) |
| Debounce de escritura, `.bak`, `usarCopia`, fallo de escritura con el disco roto, «cambios sin guardar» (`almacen`) | Eran del diseño de sql.js en memoria volcado a disco. SQLCipher escribe cada transacción en disco: no hay nada que retrasar ni `.bak` que usar (`desbloquearConCopia` sólo desbloquea) |
| `desbloquearConCopia` con `.bak` (`sistema`) | Lo mismo: sin `.bak`. La versión que aplica (fichero dañado → error claro, sigue bloqueado) está en `bloque6.rs` |
| Migraciones v0→v1, v1→v2 (`origen-paciente-servicio`), v2→v3 (`consentimientos-opcionales`), copia v0 (`copias-restauracion`) | La 2.0 no lee datos de la 1.x (decisión de almacenamiento): empieza con el esquema actual. Que el esquema es `db/schema.sql` lo fija `bd.rs` |
| `protectorDeSafeStorage` (`acceso-sin-contrasena`) | Era `safeStorage` de Electron; en Tauri es DPAPI (`ProtectorDpapi`), que se prueba de verdad en la CI de Windows |
| Sesión de impresión que sólo lee su carpeta de `userData` (`endurecimiento`) | En Tauri se imprime en una ventana oculta sobre `about:blank` con la CSP de impresión delante (`tauri_real.rs`; el documento con su CSP, `ventana::documento_con_csp`, en `pruebas_externo.rs`) |
| preload, `ipcMain`/sender, menú de Electron, `loadFile`, devtools, fuses (`principal-*`) | No existen en Tauri. Ventana endurecida, un único comando `invocar` y CSP en `pruebas_ventana.rs` y `pruebas.rs` |
| Modo de pruebas `SPD_CAPTURAS` (`principal-modo-pruebas`, 4) | No se portó: las capturas salen de los recorridos con Chromium contra el servidor de Rust y de `scripts/probar-arranque.sh` |
| `gen:esquema` / `gen:plantillas` al día | Ya no hay `.ts` generados: Rust embebe `db/schema.sql` y las plantillas `.md` |

### Comprobaciones

`npm test`, `npm run typecheck`, `npm run build:interfaz`; en `src-tauri`, `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings` (también con la 1.100.0) y `cargo test --workspace`.
