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
- Faltan por traducir `endurecimiento.test.ts`, `correcciones-funcionales.test.ts` y unas 9 pruebas de `sistema.test.ts`.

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
envolviendo `src/dominio`, sin lógica propia, hasta la limpieza final de Electron.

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

- `src-tauri/dev-servidor` (crate `spd-dev-servidor`): el protocolo de `scripts/dev-servidor.mjs` (`POST /api/<metodo>` con `{"args":[…]}`, sólo 127.0.0.1, `Host`/`Origin` locales, CORS sólo para Vite, 404/400/405/413/415, `GET /salud`) sobre `invocar_en`, el MISMO despacho que el comando `invocar`. Es otro crate del workspace: nada de `spd` depende de él ni de `tiny_http`, así que no entra en el instalador. `npm run dev:servidor` lo usa; el `.mjs` queda como `dev:servidor-ts` hasta la limpieza.
- Sin Tauri, el escritorio (impresoras, imprimir, PDF, diálogo de carpeta, portapapeles) y el actualizador responden `NO_IMPLEMENTADO`. CIMA sí (sólo sale el CN); `SPD_DEV_SIN_RED=1` la apaga.
- Diferencia con el `.mjs`: la ruta se normaliza a mano (`.`, `..`, `%2e`, `\`), no con `new URL`; ante una ruta rara responde 404, nunca sirve otra cosa.
- `api.ts` de la interfaz: fuera de Tauri (`isTauri()` falso) cada método va por `fetch('/api/…')`. Al pasar a Tauri se había quitado y en un navegador todo daba `SIN_CONEXION`. La actividad y el evento `spd:estado` sólo se enganchan en Tauri.
- Recorridos con Chromium: `tests/interfaz-u1.mjs` (vite + `dev:servidor`), `tests/interfaz-u2.mjs` y `tests/interfaz-rust.mjs` (interfaz compilada + servidor de Rust, que arrancan ellos). `interfaz-rust.mjs` hace el flujo clínico entero desde una carpeta vacía y falla con cualquier `{ok:false}` no previsto o error de consola. Con `SPD_FORMAS=<fichero>` guardan la forma (claves, tipos, `null`) de cada respuesta: comparadas contra el `.mjs` (`SPD_SERVIDOR=ts`), las de los 67 métodos que se llaman son idénticas.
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
| Con carpeta y sin ninguna copia en ella, `sin_copias` (**atención**). Con copias, `copia_atrasada` si la última tiene más de 7 días (sin cambios) | — |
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
