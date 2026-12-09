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
