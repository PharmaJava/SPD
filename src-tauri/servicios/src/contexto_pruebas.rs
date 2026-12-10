//! Contexto de pruebas para los servicios: port de `tests/ayudas/contexto-pruebas.ts`. Base en memoria (sin cifrar),
//! un usuario por rol, sesión iniciada, reloj fijo y auditoría REAL encadenada ([`auditar_en`]), sin ficheros.
//!
//! Disponible en las pruebas de este crate y, con el feature `pruebas`, en las de los demás (la capa Tauri lo activa
//! en `dev-dependencies`).
//!
//! Diferencias con el TS (a propósito: así se prueba lo que hace el programa de verdad): la auditoría enmascara los
//! campos ocultos, anota el testigo `auditoria_ultimo_hash` y respeta `usuario_id` de [`DatosAuditoria`], como el
//! contexto real de sistema.ts.

use std::cell::{Cell, RefCell};

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::params;

use crate::bd::Bd;
use crate::contexto::{auditar_en, Contexto, DatosAuditoria};
use crate::contrato::{RolUsuario, UsuarioPublico};
use crate::error::ResultadoSpd;

/// Fecha por defecto del reloj de pruebas (la del TS).
pub const FECHA_PRUEBAS: &str = "2026-11-02T09:00:00Z";

/// `NOMBRES` del TS.
pub fn nombre_de(rol: RolUsuario) -> &'static str {
    match rol {
        RolUsuario::Titular => "Titular Prueba",
        RolUsuario::Farmaceutico => "Farma Prueba",
        RolUsuario::Tecnico => "Técnico Prueba",
        RolUsuario::Administrativo => "Admin Prueba",
    }
}

/// `r.slice(0, 2).toUpperCase()`.
pub fn iniciales_de(rol: RolUsuario) -> String {
    rol.como_str()[..2].to_uppercase()
}

pub struct ContextoPruebas {
    pub bd: Bd,
    /// Reloj del programa: se puede mover (`*ctx.reloj.borrow_mut() = …`).
    pub reloj: RefCell<DateTime<Utc>>,
    /// Lo que se ha pedido auditar, en orden.
    pub auditadas: RefCell<Vec<DatosAuditoria>>,
    sesion: RefCell<Option<UsuarioPublico>>,
    ids: [(RolUsuario, i64); 4],
    persistencias: Cell<u32>,
}

/// Crea la base, un usuario por rol, la farmacia y cuatro momentos, y deja la sesión iniciada con `rol`
/// (`None` = sin sesión). `fecha` en ISO (p. ej. [`FECHA_PRUEBAS`]).
pub fn crear_contexto_pruebas(rol: Option<RolUsuario>, fecha: &str) -> ContextoPruebas {
    let bd = Bd::en_memoria().expect("base en memoria");
    let mut ids = [(RolUsuario::Titular, 0); 4];
    for (i, r) in RolUsuario::TODOS.into_iter().enumerate() {
        let id = bd
            .run(
                "INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES (?,?,?,?)",
                params![nombre_de(r), iniciales_de(r), r.como_str(), "x"],
            )
            .expect("usuario de prueba")
            .ultimo_id;
        ids[i] = (r, id);
    }
    bd.exec(
        "INSERT INTO farmacia(id,nombre,titular) VALUES (1,'Farmacia de Prueba','Titular Prueba')",
    )
    .expect("farmacia de prueba");
    for (i, n) in ["Desayuno", "Comida", "Cena", "Acostarse"]
        .iter()
        .enumerate()
    {
        bd.run(
            "INSERT INTO momento_toma(nombre,orden) VALUES (?,?)",
            params![n, i as i64 + 1],
        )
        .expect("momento de prueba");
    }
    let reloj = DateTime::parse_from_rfc3339(fecha)
        .expect("fecha de prueba en ISO")
        .with_timezone(&Utc);
    let ctx = ContextoPruebas {
        bd,
        reloj: RefCell::new(reloj),
        auditadas: RefCell::new(Vec::new()),
        sesion: RefCell::new(None),
        ids,
        persistencias: Cell::new(0),
    };
    ctx.cambiar_usuario(rol);
    ctx
}

impl ContextoPruebas {
    /// Contexto por defecto del TS: farmacéutico, 2026-11-02T09:00:00Z.
    pub fn por_defecto() -> Self {
        crear_contexto_pruebas(Some(RolUsuario::Farmaceutico), FECHA_PRUEBAS)
    }

    /// Id del usuario de prueba con ese rol.
    pub fn id_de(&self, rol: RolUsuario) -> i64 {
        self.ids
            .iter()
            .find(|(r, _)| *r == rol)
            .map(|(_, id)| *id)
            .unwrap_or(0)
    }

    /// Cambia la sesión al usuario de `rol` (`None` = sin sesión) y lo devuelve.
    pub fn cambiar_usuario(&self, rol: Option<RolUsuario>) -> Option<UsuarioPublico> {
        let u = rol.map(|r| UsuarioPublico {
            id: self.id_de(r),
            nombre: nombre_de(r).to_string(),
            iniciales: iniciales_de(r),
            rol: r,
        });
        *self.sesion.borrow_mut() = u.clone();
        u
    }

    /// Cuántas veces se ha llamado a `persistir`.
    pub fn persistencias(&self) -> u32 {
        self.persistencias.get()
    }

    /// Momento de la auditoría: el reloj con los milisegundos a `.000Z` (`replace(/(\.\d+)?Z$/, '.000Z')`).
    pub fn momento(&self) -> String {
        let s = self
            .reloj
            .borrow()
            .to_rfc3339_opts(SecondsFormat::Secs, true);
        format!("{}.000Z", s.trim_end_matches('Z'))
    }
}

impl Contexto for ContextoPruebas {
    fn bd(&self) -> ResultadoSpd<&Bd> {
        Ok(&self.bd)
    }

    fn ahora(&self) -> DateTime<Utc> {
        *self.reloj.borrow()
    }

    fn sesion(&self) -> Option<UsuarioPublico> {
        self.sesion.borrow().clone()
    }

    fn auditar(&self, d: DatosAuditoria) -> ResultadoSpd<()> {
        let usuario = d.usuario_efectivo(self.sesion.borrow().as_ref());
        // Como el TS: se anota antes de escribir.
        self.auditadas.borrow_mut().push(d.clone());
        auditar_en(&self.bd, &d, usuario, &self.momento()).map(|_| ())
    }

    fn persistir(&self) {
        self.persistencias.set(self.persistencias.get() + 1);
    }
}
