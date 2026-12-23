//! Pruebas del grupo clínica base: traducen `tests/clinica-base*.test.ts` y las partes de clínica base de otros
//! ficheros. Llaman a los servicios con argumentos JSON (como la interfaz) a través de [`Api::llamar`].

mod clinica_base;
mod clinica_base_clinico;
mod correcciones;
mod endurecimiento;
mod origen_paciente;
mod pedido_atc;
mod situacion;

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::pacientes::{self, EstadoListado};
use super::{envases, medicamentos, panel, tratamientos};
use crate::bd::Bd;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contexto_pruebas::{crear_contexto_pruebas, ContextoPruebas, FECHA_PRUEBAS};
use crate::contrato::{RolUsuario, UsuarioPublico};
use crate::error::{ErrorSpd, ResultadoSpd};

pub const COD_ARGUMENTOS: &str = "ARGUMENTOS";

/// Contexto de pruebas que puede fingir el programa bloqueado o la auditoría caída (`{ ...t.ctx, db: () => throw }`).
pub struct Envoltura<'a> {
    pub base: &'a ContextoPruebas,
    pub bloqueada: bool,
    pub auditoria_rota: bool,
}

impl Contexto for Envoltura<'_> {
    fn bd(&self) -> ResultadoSpd<&Bd> {
        if self.bloqueada {
            Err(ErrorSpd::bloqueado())
        } else {
            self.base.bd()
        }
    }
    fn ahora(&self) -> DateTime<Utc> {
        self.base.ahora()
    }
    fn sesion(&self) -> Option<UsuarioPublico> {
        self.base.sesion()
    }
    fn auditar(&self, d: DatosAuditoria) -> ResultadoSpd<()> {
        if self.auditoria_rota {
            Err(ErrorSpd::new("auditoría caída", "ERROR_INTERNO"))
        } else {
            self.base.auditar(d)
        }
    }
    fn persistir(&self) {
        self.base.persistir()
    }
}

pub struct Montaje {
    pub t: ContextoPruebas,
    pub listado: EstadoListado,
}

pub fn montar(rol: Option<RolUsuario>) -> Montaje {
    montar_en(rol, FECHA_PRUEBAS)
}

pub fn montar_en(rol: Option<RolUsuario>, fecha: &str) -> Montaje {
    Montaje {
        t: crear_contexto_pruebas(rol, fecha),
        listado: EstadoListado::default(),
    }
}

pub fn farma() -> Montaje {
    montar(Some(RolUsuario::Farmaceutico))
}

impl Montaje {
    pub fn api(&self) -> Api<'_> {
        Api {
            ctx: &self.t,
            listado: &self.listado,
        }
    }
    pub fn bd(&self) -> &Bd {
        &self.t.bd
    }
    /// `SELECT count(*)…` (o cualquier escalar entero).
    pub fn n(&self, sql: &str) -> i64 {
        self.t.bd.query_row(sql, [], |r| r.get(0)).expect(sql)
    }
    pub fn texto(&self, sql: &str) -> Option<String> {
        self.t.bd.query_row(sql, [], |r| r.get(0)).ok()
    }
}

pub struct Api<'a> {
    pub ctx: &'a dyn Contexto,
    pub listado: &'a EstadoListado,
}

fn de<T: DeserializeOwned>(args: &[Value], i: usize) -> ResultadoSpd<Option<T>> {
    match args.get(i) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => T::deserialize(v)
            .map(Some)
            .map_err(|e| ErrorSpd::new(format!("argumento {}: {e}", i + 1), COD_ARGUMENTOS)),
    }
}

fn req<T: DeserializeOwned>(args: &[Value], i: usize) -> ResultadoSpd<T> {
    de(args, i)?
        .ok_or_else(|| ErrorSpd::new(format!("Falta el argumento {}.", i + 1), COD_ARGUMENTOS))
}

fn salida<T: serde::Serialize>(r: ResultadoSpd<T>) -> ResultadoSpd<Value> {
    r.map(|v| serde_json::to_value(v).expect("serializa"))
}

impl Api<'_> {
    /// Llama a un método del contrato con sus argumentos JSON (igual que `metodos/clinica.rs`).
    pub fn llamar(&self, metodo: &str, args: Value) -> ResultadoSpd<Value> {
        let args: Vec<Value> = match args {
            Value::Array(a) => a,
            Value::Null => vec![],
            v => vec![v],
        };
        let a = &args[..];
        let ctx = self.ctx;
        match metodo {
            "listarPacientes" => {
                let f: Option<crate::contrato::FiltroPacientes> = de(a, 0)?;
                salida(pacientes::listar_pacientes(ctx, self.listado, f.as_ref()))
            }
            "obtenerPaciente" => salida(pacientes::obtener_paciente(ctx, req(a, 0)?)),
            "guardarPaciente" => {
                let estado = a
                    .first()
                    .and_then(|v| v.get("estado"))
                    .and_then(Value::as_str);
                salida(pacientes::guardar_paciente(ctx, &req(a, 0)?, estado))
            }
            "darDeBajaPaciente" => {
                let m: Option<String> = de(a, 1)?;
                salida(pacientes::dar_de_baja_paciente(
                    ctx,
                    req(a, 0)?,
                    m.as_deref(),
                    req(a, 2)?,
                ))
            }
            "reactivarPaciente" => {
                let m: Option<String> = de(a, 1)?;
                let e: Option<bool> = de(a, 2)?;
                salida(super::situacion::reactivar_paciente(
                    ctx,
                    req(a, 0)?,
                    m.as_deref(),
                    e == Some(true),
                ))
            }
            "registrarRevision" => salida(super::situacion::registrar_revision(ctx, &req(a, 0)?)),
            "listarCentros" => salida(pacientes::listar_centros(ctx)),
            "guardarCentro" => salida(pacientes::guardar_centro(ctx, &req(a, 0)?)),
            "obtenerOCrearCentro" => salida(pacientes::obtener_o_crear_centro(ctx, &req(a, 0)?)),
            "resumenOrigen" => salida(pacientes::resumen_origen(ctx)),
            "listarContactos" => salida(pacientes::listar_contactos(ctx, req(a, 0)?)),
            "guardarContacto" => salida(pacientes::guardar_contacto(ctx, &req(a, 0)?)),
            "listarSalud" => salida(pacientes::listar_salud(ctx, req(a, 0)?)),
            "guardarSalud" => salida(pacientes::guardar_salud(ctx, &req(a, 0)?)),
            "buscarMedicamentos" => {
                let t: Option<String> = de(a, 0)?;
                salida(medicamentos::buscar_medicamentos(ctx, t.as_deref()))
            }
            "obtenerMedicamento" => {
                let cn: String = req(a, 0)?;
                salida(medicamentos::obtener_medicamento(ctx, &cn))
            }
            "guardarMedicamento" => {
                let c: Option<bool> = de(a, 1)?;
                salida(medicamentos::guardar_medicamento(
                    ctx,
                    &req(a, 0)?,
                    c.unwrap_or(false),
                ))
            }
            "analizarFichaTecnica" => {
                let t: String = req(a, 0)?;
                let n: Option<String> = de(a, 1)?;
                let f: Option<String> = de(a, 2)?;
                salida(medicamentos::analizar_ficha_tecnica(
                    ctx,
                    &t,
                    n.as_deref(),
                    f.as_deref(),
                ))
            }
            "fichasIncompletas" => salida(medicamentos::fichas_incompletas(ctx)),
            "listarTratamientos" => {
                let f: Option<bool> = de(a, 1)?;
                salida(tratamientos::listar_tratamientos(
                    ctx,
                    req(a, 0)?,
                    f.unwrap_or(false),
                ))
            }
            "guardarTratamiento" => salida(tratamientos::guardar_tratamiento(ctx, &req(a, 0)?)),
            "guardarPauta" => salida(tratamientos::guardar_pauta(ctx, req(a, 0)?, &req(a, 1)?)),
            "finalizarTratamiento" => {
                let m: Option<String> = de(a, 1)?;
                salida(tratamientos::finalizar_tratamiento(
                    ctx,
                    req(a, 0)?,
                    m.as_deref(),
                ))
            }
            "listarEnvases" => {
                let c: Option<bool> = de(a, 1)?;
                salida(envases::listar_envases(ctx, req(a, 0)?, c.unwrap_or(false)))
            }
            "comprobarEntradaEnvase" => {
                let fin = a
                    .first()
                    .and_then(|v| v.get("finPrevistoPeriodo"))
                    .and_then(Value::as_str);
                salida(envases::comprobar_entrada_envase(ctx, &req(a, 0)?, fin))
            }
            "registrarEnvase" => {
                let fin = a
                    .first()
                    .and_then(|v| v.get("finPrevistoPeriodo"))
                    .and_then(Value::as_str);
                salida(envases::registrar_envase(ctx, &req(a, 0)?, fin))
            }
            "cerrarEnvase" => {
                let m: Option<String> = de(a, 2)?;
                salida(envases::cerrar_envase(
                    ctx,
                    req(a, 0)?,
                    req(a, 1)?,
                    m.as_deref(),
                ))
            }
            "importarAlertaCalidad" => salida(envases::importar_alerta_calidad(ctx, &req(a, 0)?)),
            "guardarAtcMedicamento" => {
                let c: Option<bool> = de(a, 2)?;
                let cn: String = req(a, 0)?;
                salida(medicamentos::guardar_atc_medicamento(
                    ctx,
                    &cn,
                    &req(a, 1)?,
                    c.unwrap_or(false),
                ))
            }
            "nombreGrupoAtc" => {
                let p: String = req(a, 0)?;
                salida(medicamentos::nombre_grupo_atc(ctx, &p))
            }
            "necesidadesPedido" => salida(super::pedido::necesidades_pedido(ctx, de(a, 0)?)),
            "panelHoy" => salida(panel::panel_hoy(ctx)),
            "sugerirInicio" => salida(panel::sugerir_inicio(ctx, req(a, 0)?)),
            otro => Err(ErrorSpd::new(
                format!("método no portado: {otro}"),
                "NO_IMPLEMENTADO",
            )),
        }
    }
}

#[track_caller]
pub fn bien(r: ResultadoSpd<Value>) -> Value {
    match r {
        Ok(v) => v,
        Err(e) => panic!("se esperaba éxito: {} ({})", e.mensaje, e.codigo),
    }
}

/// Fallo con ese código (si se da) y cuyo mensaje contiene `texto` (si se da). Devuelve el mensaje.
#[track_caller]
pub fn mal(r: ResultadoSpd<Value>, codigo: Option<&str>, texto: Option<&str>) -> String {
    match r {
        Ok(v) => panic!("se esperaba un fallo: {v}"),
        Err(e) => {
            if let Some(c) = codigo {
                assert_eq!(e.codigo, c, "{}", e.mensaje);
            }
            if let Some(t) = texto {
                assert!(e.mensaje.contains(t), "«{}» no contiene «{t}»", e.mensaje);
            }
            e.mensaje
        }
    }
}
