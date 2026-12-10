//! Almacén de claves del sistema operativo (`ProtectorClave` de `seguridad.ts` + `principal/protector-clave.ts`).
//!
//! En Windows es DPAPI (`CryptProtectData` / `CryptUnprotectData`), ligada al USUARIO de Windows y al equipo: la clave de
//! datos protegida así no se abre en otro equipo ni con otro usuario. NO protege frente a quien use esa sesión de Windows o
//! ejecute un proceso con ese usuario: ese puede pedirle a Windows que la descifre. Por eso el modo «sin contraseña de
//! arranque» es opcional y se avisa.
//!
//! Fuera de Windows no hay almacén: `protector_del_sistema()` devuelve uno «no disponible» con su motivo, y el modo sin
//! contraseña ni se activa ni abre (error `PROTECTOR_NO_DISPONIBLE`, nunca un fallo raro).

use zeroize::Zeroizing;

/// Lo que los servicios necesitan del almacén de claves del sistema. Se inyecta: así se prueba con un doble.
pub trait ProtectorClave: Send + Sync {
    /// ¿Puede este equipo proteger claves ahora?
    fn disponible(&self) -> bool;
    /// Por qué no está disponible, en lenguaje llano (para enseñarlo tal cual). Vacío si lo está.
    fn motivo_no_disponible(&self) -> String;
    /// Cifra bytes con el sistema; `Err` si no puede.
    fn cifrar(&self, claro: &[u8]) -> Result<Vec<u8>, String>;
    /// Descifra lo cifrado antes; `Err` si no puede (otro usuario de Windows, otro equipo…).
    fn descifrar(&self, cifrado: &[u8]) -> Result<Zeroizing<Vec<u8>>, String>;
}

/// El almacén de claves de este sistema: DPAPI en Windows, «no disponible» en el resto.
pub fn protector_del_sistema() -> Box<dyn ProtectorClave> {
    #[cfg(windows)]
    {
        Box::new(dpapi::ProtectorDpapi)
    }
    #[cfg(not(windows))]
    {
        Box::new(ProtectorNoDisponible::default())
    }
}

/// Protector que nunca está disponible (sistemas sin DPAPI). Cifrar y descifrar fallan.
#[derive(Debug, Clone)]
pub struct ProtectorNoDisponible {
    pub motivo: String,
}

impl Default for ProtectorNoDisponible {
    fn default() -> Self {
        ProtectorNoDisponible {
            motivo: "este sistema no tiene el almacén de claves de Windows".into(),
        }
    }
}

impl ProtectorClave for ProtectorNoDisponible {
    fn disponible(&self) -> bool {
        false
    }
    fn motivo_no_disponible(&self) -> String {
        self.motivo.clone()
    }
    fn cifrar(&self, _claro: &[u8]) -> Result<Vec<u8>, String> {
        Err("protector no disponible".into())
    }
    fn descifrar(&self, _cifrado: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
        Err("protector no disponible".into())
    }
}

#[cfg(windows)]
pub mod dpapi {
    //! DPAPI del usuario actual, sin interfaz (`CRYPTPROTECT_UI_FORBIDDEN`). Se añade una entropía fija para que el blob
    //! sólo sirva a SPD: otro programa del mismo usuario que llame a DPAPI sin ella no lo descifra.
    use super::ProtectorClave;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::{Zeroize, Zeroizing};

    const ENTROPIA: &[u8] = b"SPD-llave-v1";

    #[derive(Debug, Clone, Copy, Default)]
    pub struct ProtectorDpapi;

    fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: b.len() as u32,
            pbData: b.as_ptr() as *mut u8,
        }
    }

    /// Copia el resultado de DPAPI y libera (borrándolo antes) la memoria que reservó Windows.
    unsafe fn tomar(salida: &mut CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let v = if salida.pbData.is_null() {
            Vec::new()
        } else {
            let s = std::slice::from_raw_parts_mut(salida.pbData, salida.cbData as usize);
            let copia = s.to_vec();
            s.zeroize();
            copia
        };
        if !salida.pbData.is_null() {
            let _ = LocalFree(Some(HLOCAL(salida.pbData as *mut core::ffi::c_void)));
        }
        v
    }

    impl ProtectorClave for ProtectorDpapi {
        fn disponible(&self) -> bool {
            true
        }
        fn motivo_no_disponible(&self) -> String {
            String::new()
        }
        fn cifrar(&self, claro: &[u8]) -> Result<Vec<u8>, String> {
            let entrada = blob(claro);
            let entropia = blob(ENTROPIA);
            let mut salida = CRYPT_INTEGER_BLOB::default();
            unsafe {
                CryptProtectData(
                    &entrada,
                    PCWSTR::null(),
                    Some(&entropia),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut salida,
                )
                .map_err(|e| format!("Windows no ha podido proteger la clave: {e}"))?;
                Ok(tomar(&mut salida))
            }
        }
        fn descifrar(&self, cifrado: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
            let entrada = blob(cifrado);
            let entropia = blob(ENTROPIA);
            let mut salida = CRYPT_INTEGER_BLOB::default();
            unsafe {
                CryptUnprotectData(
                    &entrada,
                    None,
                    Some(&entropia),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut salida,
                )
                .map_err(|e| format!("Windows no ha podido recuperar la clave: {e}"))?;
                Ok(Zeroizing::new(tomar(&mut salida)))
            }
        }
    }
}

/// Doble del almacén de claves de Windows para pruebas (de este crate y de los que lo usan): la clave sólo se descifra con
/// el mismo «usuario de Windows». NO protege nada: es un XOR. Igual que el doble de `tests/acceso-sin-contrasena.test.ts`.
pub mod doble {
    use super::ProtectorClave;
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use zeroize::Zeroizing;

    #[derive(Debug, Default)]
    pub struct Llamadas {
        pub cifrar: AtomicUsize,
        pub descifrar: AtomicUsize,
    }

    #[derive(Debug, Clone)]
    pub struct ProtectorDoble {
        pub usuario: String,
        pub disponible: bool,
        /// Descifra devolviendo 32 bytes a cero (basura con la longitud correcta).
        pub rompe_al_descifrar: bool,
        /// `cifrar` falla.
        pub no_cifra: bool,
        pub llamadas: Arc<Llamadas>,
    }

    impl ProtectorDoble {
        pub fn new(usuario: &str) -> Self {
            ProtectorDoble {
                usuario: usuario.into(),
                disponible: true,
                rompe_al_descifrar: false,
                no_cifra: false,
                llamadas: Arc::default(),
            }
        }
        fn xor(&self, b: &[u8]) -> Vec<u8> {
            let k = Sha256::digest(format!("usuario:{}", self.usuario).as_bytes());
            b.iter()
                .enumerate()
                .map(|(i, x)| x ^ k[i % k.len()])
                .collect()
        }
    }

    impl ProtectorClave for ProtectorDoble {
        fn disponible(&self) -> bool {
            self.disponible
        }
        fn motivo_no_disponible(&self) -> String {
            "Windows no ofrece su almacén de claves para este usuario".into()
        }
        fn cifrar(&self, claro: &[u8]) -> Result<Vec<u8>, String> {
            self.llamadas.cifrar.fetch_add(1, Ordering::SeqCst);
            if self.no_cifra {
                return Err("no puedo".into());
            }
            let mut v = self.xor(claro);
            v.extend_from_slice(format!("|{}", self.usuario).as_bytes());
            Ok(v)
        }
        fn descifrar(&self, c: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
            self.llamadas.descifrar.fetch_add(1, Ordering::SeqCst);
            if self.rompe_al_descifrar {
                return Ok(Zeroizing::new(vec![0u8; 32]));
            }
            let marca = format!("|{}", self.usuario);
            if c.len() < marca.len() || &c[c.len() - marca.len()..] != marca.as_bytes() {
                return Err("otro usuario de Windows".into());
            }
            Ok(Zeroizing::new(self.xor(&c[..c.len() - marca.len()])))
        }
    }
}
