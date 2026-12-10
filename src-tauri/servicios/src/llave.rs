//! Fichero `spd.llave`: la clave de datos (32 bytes aleatorios con los que SQLCipher cifra `spd.db`) envuelta con la
//! contraseña de arranque o con el almacén de claves del sistema. Sustituye a la cabecera de `spd.datos` del TS
//! (`seguridad.ts`); la base ya no va aquí, va en `spd.db`.
//!
//! Formato (JSON UTF-8, una línea; campos exactos, cualquier otro campo → `FICHERO_CORRUPTO`):
//!
//! ```text
//! modo contraseña:
//!   {"formato":"spd.llave","version":1,"modo":"contrasena",
//!    "kdf":{"alg":"argon2id","v":19,"m":65536,"t":3,"p":1,"sal":"<base64, 16 B>"},
//!    "nonce":"<base64, 12 B>","cifrado":"<base64, 48 B = clave de datos 32 B + etiqueta GCM 16 B>"}
//! modo sistema:
//!   {"formato":"spd.llave","version":1,"modo":"sistema",
//!    "sistema":{"alg":"dpapi","cifrado":"<base64, blob de DPAPI, 16..2048 B>"}}
//! ```
//!
//! Modo contraseña: clave derivada = Argon2id(NFKC(contraseña), sal, m KiB, t pasadas, p carriles) de 32 bytes;
//! `cifrado` = AES-256-GCM(clave derivada, nonce, clave de datos) con AAD = cabecera canónica
//! `SPD-llave|1|contrasena|argon2id|19|<m>|<t>|<p>|<sal en base64>`: cambiar la versión, el modo, los parámetros o la sal
//! hace fallar la etiqueta. Un fallo de etiqueta no distingue contraseña errónea de fichero manipulado: se dice las dos
//! cosas (`CONTRASENA_INCORRECTA`). Lo que se puede reconocer sin la clave (JSON roto, campos que faltan o sobran,
//! tamaños, parámetros hostiles) es `FICHERO_CORRUPTO`.
//!
//! Modo sistema: `cifrado` = DPAPI(clave de datos). Una clave mal devuelta no abre `spd.db` (SQLCipher autentica cada página).

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use subtle_eq::iguales;
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::error::*;
use crate::protector::ProtectorClave;

/// Nombre del fichero de claves en la carpeta de datos.
pub const NOMBRE_LLAVE: &str = "spd.llave";
pub const FORMATO: &str = "spd.llave";
pub const VERSION_FORMATO: u64 = 1;
/// Tope del tamaño de `spd.llave` al leer (uno válido ronda los 250 B).
pub const LLAVE_MAX_B: usize = 16 * 1024;

/// Clave de datos de 32 bytes, que se borra de memoria al soltarla.
pub type ClaveDatos = Zeroizing<[u8; 32]>;

/// Clave de datos aleatoria nueva.
pub fn nueva_clave_datos() -> ClaveDatos {
    let mut k = Zeroizing::new([0u8; 32]);
    getrandom::getrandom(&mut k[..]).expect("el sistema no da números aleatorios");
    k
}

fn aleatorio<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("el sistema no da números aleatorios");
    b
}

/// Copia una clave de 32 bytes a `ClaveDatos`; `CLAVE_INVALIDA` si no mide 32.
pub fn clave_desde_bytes(b: &[u8]) -> ResultadoSpd<ClaveDatos> {
    if b.len() != 32 {
        return Err(ErrorSpd::new(
            "La clave de datos debe tener 32 bytes.",
            COD_CLAVE_INVALIDA,
        ));
    }
    let mut k = Zeroizing::new([0u8; 32]);
    k.copy_from_slice(b);
    Ok(k)
}

// ───────────────────────────── parámetros de Argon2id ─────────────────────────────

/// Parámetros de Argon2id: memoria `m` en KiB, `t` pasadas, `p` carriles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParametrosKdf {
    pub m: u32,
    pub t: u32,
    pub p: u32,
}

/// Al CREAR y al cambiar la contraseña: 64 MiB, 3 pasadas, 1 carril (perfil «segundo recomendado» de la RFC 9106).
pub const KDF_POR_DEFECTO: ParametrosKdf = ParametrosKdf {
    m: 65_536,
    t: 3,
    p: 1,
};
/// Techos al LEER (evitan que un fichero hostil agote la memoria o el tiempo).
pub const KDF_MAX_M: u32 = 262_144; // 256 MiB
pub const KDF_MAX_T: u32 = 10;
pub const KDF_MAX_P: u32 = 4;
/// Tope de memoria × pasadas (KiB·pasada): el por defecto usa 196 608.
pub const KDF_MAX_COSTE: u64 = 1_048_576;
pub const SAL_MIN_B: usize = 16;
pub const SAL_MAX_B: usize = 64;

/// ¿Se aceptan estos parámetros al leer? (port de `kdfAceptable`).
pub fn kdf_aceptable(k: &ParametrosKdf) -> bool {
    k.p >= 1
        && k.p <= KDF_MAX_P
        && k.t >= 1
        && k.t <= KDF_MAX_T
        && k.m >= 8 * k.p
        && k.m <= KDF_MAX_M
        && (k.m as u64) * (k.t as u64) <= KDF_MAX_COSTE
}

pub(crate) fn derivar(
    contrasena: &str,
    sal: &[u8],
    k: &ParametrosKdf,
) -> ResultadoSpd<Zeroizing<[u8; 32]>> {
    if !kdf_aceptable(k) {
        return Err(ErrorSpd::new(
            format!(
                "Los parámetros de derivación de la clave (m={}, t={}, p={}) están fuera de lo aceptado: el fichero está dañado o ha sido modificado.",
                k.m, k.t, k.p
            ),
            COD_FICHERO,
        ));
    }
    let error = || {
        ErrorSpd::new(
            "No se pudo derivar la clave con los parámetros del fichero (memoria insuficiente o parámetros no válidos).",
            COD_FICHERO,
        )
    };
    let params = Params::new(k.m, k.t, k.p, Some(32)).map_err(|_| error())?;
    let a = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let normalizada = Zeroizing::new(contrasena.nfkc().collect::<String>());
    let mut out = Zeroizing::new([0u8; 32]);
    a.hash_password_into(normalizada.as_bytes(), sal, &mut out[..])
        .map_err(|_| error())?;
    Ok(out)
}

// ───────────────────────────── formato ─────────────────────────────

/// Cómo se protege la clave de datos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modo {
    Contrasena,
    Sistema,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KdfJson {
    alg: String,
    v: u32,
    m: u32,
    t: u32,
    p: u32,
    sal: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SistemaJson {
    alg: String,
    cifrado: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LlaveJson {
    formato: String,
    version: u64,
    modo: Modo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kdf: Option<KdfJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nonce: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cifrado: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sistema: Option<SistemaJson>,
}

/// `spd.llave` leído y comprobado (sin autenticar: eso sólo lo hace la contraseña o el sistema).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Llave {
    Contrasena {
        kdf: ParametrosKdf,
        /// Sal en base64 tal cual está escrita (entra en la AAD).
        sal_b64: String,
        sal: Vec<u8>,
        nonce: [u8; 12],
        cifrado: Vec<u8>,
    },
    Sistema {
        cifrado: Vec<u8>,
    },
}

const ALG_KDF: &str = "argon2id";
const VERSION_ARGON2: u32 = 19;
const ALG_SISTEMA: &str = "dpapi";
const SISTEMA_MIN_B: usize = 16;
/// Un blob de DPAPI ronda los 200-300 B.
const SISTEMA_MAX_B: usize = 2048;

pub(crate) fn aad(k: &ParametrosKdf, sal_b64: &str) -> Vec<u8> {
    format!(
        "SPD-llave|{VERSION_FORMATO}|contrasena|{ALG_KDF}|{VERSION_ARGON2}|{}|{}|{}|{sal_b64}",
        k.m, k.t, k.p
    )
    .into_bytes()
}

fn de_b64(s: &str) -> ResultadoSpd<Vec<u8>> {
    B64.decode(s)
        .map_err(|_| ErrorSpd::corrupto("cabecera con tamaños no válidos"))
}

impl Llave {
    pub fn modo(&self) -> Modo {
        match self {
            Llave::Contrasena { .. } => Modo::Contrasena,
            Llave::Sistema { .. } => Modo::Sistema,
        }
    }

    /// Lee y comprueba la forma del fichero. No autentica nada.
    pub fn leer(bytes: &[u8]) -> ResultadoSpd<Llave> {
        if bytes.is_empty() || bytes.len() > LLAVE_MAX_B {
            return Err(ErrorSpd::corrupto("no es un fichero de claves de SPD"));
        }
        let valor: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| ErrorSpd::corrupto("cabecera ilegible"))?;
        let obj = valor
            .as_object()
            .ok_or_else(|| ErrorSpd::corrupto("cabecera incompleta"))?;
        if obj.get("formato").and_then(|f| f.as_str()) != Some(FORMATO) {
            return Err(ErrorSpd::corrupto("no es un fichero de claves de SPD"));
        }
        // La versión, antes que la forma: una versión futura dice «no soportada», no «dañado».
        match obj.get("version").and_then(|v| v.as_u64()) {
            Some(VERSION_FORMATO) => {}
            Some(v) => {
                return Err(ErrorSpd::new(
                    format!("Versión de fichero no soportada ({v})."),
                    COD_VERSION_FICHERO,
                ))
            }
            None => return Err(ErrorSpd::corrupto("cabecera incompleta")),
        }
        let j: LlaveJson =
            serde_json::from_value(valor).map_err(|_| ErrorSpd::corrupto("cabecera incompleta"))?;
        match j.modo {
            Modo::Contrasena => {
                let (Some(k), Some(nonce), Some(cifrado), None) =
                    (j.kdf, j.nonce, j.cifrado, j.sistema)
                else {
                    return Err(ErrorSpd::corrupto("cabecera incompleta"));
                };
                if k.alg != ALG_KDF || k.v != VERSION_ARGON2 {
                    return Err(ErrorSpd::corrupto("cabecera incompleta"));
                }
                let kdf = ParametrosKdf {
                    m: k.m,
                    t: k.t,
                    p: k.p,
                };
                if !kdf_aceptable(&kdf) {
                    return Err(ErrorSpd::corrupto(
                        "parámetros de derivación fuera de rango",
                    ));
                }
                let sal = de_b64(&k.sal)?;
                let nonce_b = de_b64(&nonce)?;
                let cifrado = de_b64(&cifrado)?;
                if !(SAL_MIN_B..=SAL_MAX_B).contains(&sal.len())
                    || nonce_b.len() != 12
                    || cifrado.len() != 48
                {
                    return Err(ErrorSpd::corrupto("cabecera con tamaños no válidos"));
                }
                let mut n = [0u8; 12];
                n.copy_from_slice(&nonce_b);
                Ok(Llave::Contrasena {
                    kdf,
                    sal_b64: k.sal,
                    sal,
                    nonce: n,
                    cifrado,
                })
            }
            Modo::Sistema => {
                let (None, None, None, Some(s)) = (j.kdf, j.nonce, j.cifrado, j.sistema) else {
                    return Err(ErrorSpd::corrupto("cabecera incompleta"));
                };
                if s.alg != ALG_SISTEMA {
                    return Err(ErrorSpd::corrupto("cabecera incompleta"));
                }
                let cifrado = de_b64(&s.cifrado)?;
                if !(SISTEMA_MIN_B..=SISTEMA_MAX_B).contains(&cifrado.len()) {
                    return Err(ErrorSpd::corrupto("cabecera con tamaños no válidos"));
                }
                Ok(Llave::Sistema { cifrado })
            }
        }
    }

    /// Bytes del fichero.
    pub fn a_bytes(&self) -> Vec<u8> {
        let j = match self {
            Llave::Contrasena {
                kdf,
                sal_b64,
                nonce,
                cifrado,
                ..
            } => LlaveJson {
                formato: FORMATO.into(),
                version: VERSION_FORMATO,
                modo: Modo::Contrasena,
                kdf: Some(KdfJson {
                    alg: ALG_KDF.into(),
                    v: VERSION_ARGON2,
                    m: kdf.m,
                    t: kdf.t,
                    p: kdf.p,
                    sal: sal_b64.clone(),
                }),
                nonce: Some(B64.encode(nonce)),
                cifrado: Some(B64.encode(cifrado)),
                sistema: None,
            },
            Llave::Sistema { cifrado } => LlaveJson {
                formato: FORMATO.into(),
                version: VERSION_FORMATO,
                modo: Modo::Sistema,
                kdf: None,
                nonce: None,
                cifrado: None,
                sistema: Some(SistemaJson {
                    alg: ALG_SISTEMA.into(),
                    cifrado: B64.encode(cifrado),
                }),
            },
        };
        serde_json::to_vec(&j).expect("serializar spd.llave")
    }

    /// Parámetros de Argon2id (sólo modo contraseña).
    pub fn parametros_kdf(&self) -> Option<ParametrosKdf> {
        match self {
            Llave::Contrasena { kdf, .. } => Some(*kdf),
            Llave::Sistema { .. } => None,
        }
    }

    /// ¿Hay que rehacer la envoltura con parámetros más fuertes? (port de `kdfPorMigrar`; nunca en modo sistema).
    pub fn kdf_por_migrar(&self, objetivo: &ParametrosKdf) -> bool {
        match self.parametros_kdf() {
            Some(k) => k.m < objetivo.m || k.t < objetivo.t || k.p < objetivo.p,
            None => false,
        }
    }
}

// ───────────────────────────── envolver y abrir ─────────────────────────────

/// Envuelve la clave de datos con una contraseña. `CONTRASENA_VACIA` si está vacía.
pub fn envolver_con_contrasena(
    clave: &[u8; 32],
    contrasena: &str,
    kdf: &ParametrosKdf,
) -> ResultadoSpd<Llave> {
    if contrasena.is_empty() {
        return Err(ErrorSpd::new(
            "La contraseña no puede estar vacía.",
            COD_CONTRASENA_VACIA,
        ));
    }
    let sal = aleatorio::<16>().to_vec();
    let sal_b64 = B64.encode(&sal);
    let nonce = aleatorio::<12>();
    let derivada = derivar(contrasena, &sal, kdf)?;
    let cifrador = Aes256Gcm::new_from_slice(&derivada[..]).expect("clave de 32 B");
    let cifrado = cifrador
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &clave[..],
                aad: &aad(kdf, &sal_b64),
            },
        )
        .expect("AES-GCM no falla al cifrar");
    Ok(Llave::Contrasena {
        kdf: *kdf,
        sal_b64,
        sal,
        nonce,
        cifrado,
    })
}

/// Abre con la contraseña. Errónea → `CONTRASENA_INCORRECTA`; datos sin contraseña → `SIN_CONTRASENA`.
pub fn abrir_con_contrasena(llave: &Llave, contrasena: &str) -> ResultadoSpd<ClaveDatos> {
    let Llave::Contrasena {
        kdf,
        sal_b64,
        sal,
        nonce,
        cifrado,
    } = llave
    else {
        return Err(ErrorSpd::new(
            "Estos datos no tienen contraseña de arranque: se abren con el usuario de Windows.",
            COD_SIN_CONTRASENA,
        ));
    };
    let derivada = derivar(contrasena, sal, kdf)?;
    let cifrador = Aes256Gcm::new_from_slice(&derivada[..]).expect("clave de 32 B");
    let claro = cifrador
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: cifrado,
                aad: &aad(kdf, sal_b64),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| {
            ErrorSpd::new(
                "Contraseña incorrecta (o el fichero de claves está dañado).",
                COD_CONTRASENA,
            )
        })?;
    clave_desde_bytes(&claro)
}

/// Mensaje cuando el sistema operativo no puede abrir lo que él mismo guardó.
pub const TEXTO_CLAVE_SISTEMA: &str = "Estos datos están ligados al usuario de Windows (y al equipo) con que se crearon, y este usuario no puede abrirlos. Si los has copiado a otro equipo o los usa otro usuario de Windows, introduce la clave de recuperación.";

fn sin_protector(p: Option<&dyn ProtectorClave>) -> ResultadoSpd<&dyn ProtectorClave> {
    p.ok_or_else(|| {
        ErrorSpd::new(
            "Este programa no tiene acceso al almacén de claves de Windows, así que no puede abrir ni crear datos sin contraseña.",
            COD_PROTECTOR,
        )
    })
}

/// Envuelve la clave de datos con el sistema operativo. Comprueba ANTES de dar nada por bueno que lo cifrado se puede
/// volver a descifrar y da la misma clave: un protector que cifra pero no descifra dejaría los datos sin forma de abrirse.
pub fn envolver_con_protector(
    clave: &[u8; 32],
    protector: Option<&dyn ProtectorClave>,
) -> ResultadoSpd<Llave> {
    let p = sin_protector(protector)?;
    if !p.disponible() {
        let motivo = p.motivo_no_disponible();
        let motivo = if motivo.is_empty() {
            "el almacén de claves del sistema no está disponible".to_string()
        } else {
            motivo
        };
        return Err(ErrorSpd::new(
            format!("No se puede proteger la clave con Windows: {motivo}."),
            COD_PROTECTOR,
        ));
    }
    let cifrado = p.cifrar(&clave[..]).map_err(|_| {
        ErrorSpd::new(
            "Windows no ha podido proteger la clave de los datos. No se ha cambiado nada.",
            COD_PROTECTOR,
        )
    })?;
    let bien = matches!(p.descifrar(&cifrado), Ok(v) if iguales(&v, &clave[..]));
    if !bien || cifrado.len() < SISTEMA_MIN_B || cifrado.len() > SISTEMA_MAX_B {
        return Err(ErrorSpd::new(
            "Windows protege la clave pero no consigue recuperarla (comprobación fallida). No se ha cambiado nada.",
            COD_PROTECTOR,
        ));
    }
    Ok(Llave::Sistema { cifrado })
}

/// Abre con el almacén de claves del sistema. Si no puede descifrar → `CLAVE_SISTEMA_ILEGIBLE` (la salida es la clave de
/// recuperación); datos con contraseña → `CON_CONTRASENA`; sin protector → `PROTECTOR_NO_DISPONIBLE`.
pub fn abrir_con_protector(
    llave: &Llave,
    protector: Option<&dyn ProtectorClave>,
) -> ResultadoSpd<ClaveDatos> {
    let Llave::Sistema { cifrado } = llave else {
        return Err(ErrorSpd::new(
            "Estos datos están protegidos con contraseña.",
            COD_CON_CONTRASENA,
        ));
    };
    let p = sin_protector(protector)?;
    match p.descifrar(cifrado) {
        Ok(v) if v.len() == 32 => clave_desde_bytes(&v),
        _ => Err(ErrorSpd::new(TEXTO_CLAVE_SISTEMA, COD_CLAVE_SISTEMA)),
    }
}

/// Comparación en tiempo constante.
mod subtle_eq {
    pub fn iguales(a: &[u8], b: &[u8]) -> bool {
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
    }
}
