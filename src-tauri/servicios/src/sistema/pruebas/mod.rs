//! Traducción de `tests/sistema.test.ts` (y de la parte de sistema de las demás pruebas) sobre una carpeta temporal.

mod bloque1;
mod bloque2;
mod bloque3;
mod bloque4;
mod bloque5;
mod bloque6;
mod bloque7;

use std::path::PathBuf;

use chrono::{DateTime, Duration, Utc};

use super::{EstadoAcceso, Sistema};
use crate::almacen::{Almacen, OpcionesAlmacen};
use crate::contexto::sello_auditoria;
use crate::contrato::*;
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::llave::ParametrosKdf;

pub const PASS: &str = "mi-contraseña-farmacia";
pub const PIN: &str = "4821";
pub const KDF: ParametrosKdf = ParametrosKdf { m: 64, t: 1, p: 1 };

pub fn primer_uso() -> PrimerUso {
    PrimerUso {
        farmacia: DatosFarmacia {
            nombre: "Farmacia Luz del Sur".into(),
            titular: "Marta Etxeberria".into(),
            municipio: Some("Vitoria-Gasteiz".into()),
            provincia: Some("Álava".into()),
            ..Default::default()
        },
        titular: TitularPrimerUso {
            nombre: "Marta Etxeberria".into(),
            iniciales: "ME".into(),
            pin: PIN.into(),
        },
        contrasena: Some(PASS.into()),
        sin_contrasena: None,
        reconoce_riesgo_sin_contrasena: None,
        momentos: ["Desayuno|08:00", "Comida|14:00", "Cena|21:00", "Acostarse"]
            .iter()
            .map(|m| {
                let (n, h) = m
                    .split_once('|')
                    .map_or((*m, None), |(n, h)| (n, Some(h.to_string())));
                MomentoPrimerUso {
                    nombre: n.into(),
                    hora: h,
                }
            })
            .collect(),
    }
}

/// Entorno de pruebas: lo que en la aplicación vive en el estado (almacén, sesión…), con reloj propio.
pub struct Entorno {
    pub _dir: tempfile::TempDir,
    pub almacen: Almacen,
    pub sesion: Option<UsuarioPublico>,
    pub aviso: Option<String>,
    pub error: Option<ErrorSpd>,
    pub acceso: EstadoAcceso,
    pub reloj: DateTime<Utc>,
    pub ruta: PathBuf,
}

pub fn almacen_en(ruta: &std::path::Path) -> Almacen {
    let mut op = OpcionesAlmacen::new(ruta);
    op.kdf = KDF;
    op.sello = Some(Box::new(sello_auditoria));
    Almacen::new(op)
}

pub fn entorno_en(ruta: PathBuf, dir: tempfile::TempDir) -> Entorno {
    let acceso = EstadoAcceso {
        kdf_pin: KDF,
        ..Default::default()
    };
    Entorno {
        almacen: almacen_en(&ruta),
        _dir: dir,
        sesion: None,
        aviso: None,
        error: None,
        acceso,
        reloj: "2026-11-02T09:00:00Z".parse().unwrap(),
        ruta,
    }
}

pub fn entorno() -> Entorno {
    let dir = tempfile::tempdir().unwrap();
    let ruta = dir.path().to_path_buf();
    entorno_en(ruta, dir)
}

impl Entorno {
    pub fn s(&mut self) -> Sistema<'_> {
        Sistema::new(
            &mut self.almacen,
            &mut self.sesion,
            &mut self.aviso,
            &mut self.error,
            &mut self.acceso,
            self.reloj,
            "1.0.5",
            &self.ruta,
        )
    }

    /// `cerrar()` del TS + `crearSistema` de nuevo sobre la misma carpeta (limitadores nuevos).
    pub fn reabrir(&mut self) {
        let _ = self.s().bloqueo(Some("cierre del programa"), true);
        self.almacen = almacen_en(&self.ruta);
        self.sesion = None;
        self.aviso = None;
        self.acceso = EstadoAcceso {
            kdf_pin: KDF,
            ..Default::default()
        };
    }

    pub fn avanzar_ms(&mut self, ms: i64) {
        self.reloj += Duration::milliseconds(ms);
    }

    pub fn existe(&self, nombre: &str) -> bool {
        self.ruta.join(nombre).exists()
    }
}

pub fn con_primer_uso() -> Entorno {
    let mut e = entorno();
    e.s().primer_uso(&primer_uso()).unwrap();
    e
}

/// `mal(r, codigo)`.
#[track_caller]
pub fn mal<T>(r: ResultadoSpd<T>, codigo: &str) -> ErrorSpd {
    match r {
        Ok(_) => panic!("se esperaba un fallo {codigo}"),
        Err(e) => {
            assert_eq!(e.codigo, codigo, "{}", e.mensaje);
            e
        }
    }
}
