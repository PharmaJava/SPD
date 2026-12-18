//! Despachador: lista de métodos sincronizada con el TS, lista blanca, topes, pánicos y lectura de argumentos.
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use spd_dominio::auditoria::verificar_cadena;
use spd_servicios::almacen::OpcionesAlmacen;
use spd_servicios::contexto::{leer_auditoria, sello_auditoria, DatosAuditoria};
use spd_servicios::contrato::{EstadoPaciente, NuevoPaciente};
use spd_servicios::error::COD_BLOQUEADO;
use spd_servicios::llave::ParametrosKdf;

use crate::arg::{arg, arg_opcional, COD_ARGUMENTOS};
use crate::comandos::{error_interno, invocar_en, proteger, MAX_ARGUMENTOS};
use crate::contexto_app::con_contexto;
use crate::estado::EstadoApp;
use crate::metodos::{self, clinica, dominio, externa, preparacion, sistema};

const METODOS_TS: &str = include_str!("../../src/servicios/metodos.ts");
const API_TS: &str = include_str!("../../src/servicios/api.ts");

/// Pares (método, grupo) de `GRUPO_DE_METODO` en metodos.ts, en su orden.
fn grupos_ts() -> Vec<(String, String)> {
    let desde = METODOS_TS
        .find("GRUPO_DE_METODO")
        .expect("GRUPO_DE_METODO en metodos.ts");
    let cuerpo = &METODOS_TS[desde..];
    let cuerpo = &cuerpo[cuerpo.find('{').unwrap() + 1..cuerpo.find("};").unwrap()];
    let mut pares = Vec::new();
    for linea in cuerpo.lines().filter(|l| !l.trim_start().starts_with("//")) {
        for trozo in linea.split(',') {
            if let Some((m, g)) = trozo.split_once(':') {
                let g = g.trim().trim_matches('\'');
                pares.push((m.trim().to_string(), g.to_string()));
            }
        }
    }
    pares
}

/// Métodos declarados en las interfaces `ApiSistema`, `ApiClinica` y `ApiExterna` de api.ts.
fn metodos_api_ts() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for interfaz in ["ApiSistema", "ApiClinica", "ApiExterna", "ApiDominio"] {
        let desde = API_TS
            .find(&format!("export interface {interfaz} {{"))
            .unwrap();
        let cuerpo = &API_TS[desde..];
        let cuerpo = &cuerpo[..cuerpo.find("\n}").unwrap()];
        for linea in cuerpo.lines().skip(1) {
            let l = linea.trim_start();
            if let Some((nombre, _)) = l.split_once('(') {
                if !nombre.is_empty()
                    && nombre.chars().all(|c| c.is_ascii_alphanumeric())
                    && l.contains("Promise<Resultado<")
                {
                    out.insert(nombre.to_string());
                }
            }
        }
    }
    out
}

fn estado() -> (tempfile::TempDir, EstadoApp) {
    let dir = tempfile::tempdir().unwrap();
    let mut op = OpcionesAlmacen::new(dir.path());
    op.kdf = ParametrosKdf { m: 64, t: 1, p: 1 };
    op.sello = Some(Box::new(sello_auditoria));
    let reloj = || "2026-11-02T09:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let e = EstadoApp::con(op, "1.0.5", Box::new(reloj));
    (dir, e)
}

fn no_implementado() -> Value {
    json!({"ok": false, "error": "Función no disponible en esta versión.", "codigo": "NO_IMPLEMENTADO"})
}

#[test]
fn la_lista_de_metodos_es_la_de_metodos_ts() {
    let ts = grupos_ts();
    assert_eq!(ts.len(), 103, "{ts:?}");
    let de = |g: &str| {
        ts.iter()
            .filter(|(_, x)| x == g)
            .map(|(m, _)| m.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(sistema::METODOS, de("sistema").as_slice());
    // «clínica» del TS se reparte: de `evaluarPreparacion` en adelante es el grupo de preparación.
    let clin = de("clinica");
    let corte = clin
        .iter()
        .position(|m| *m == "evaluarPreparacion")
        .unwrap();
    assert_eq!(clinica::METODOS, &clin[..corte]);
    assert_eq!(preparacion::METODOS, &clin[corte..]);
    assert_eq!(preparacion::METODOS.first(), Some(&"evaluarPreparacion"));
    assert_eq!(
        preparacion::METODOS.last(),
        Some(&"gestionarDocumentosSinFirma")
    );
    assert!(preparacion::METODOS.contains(&"listarPlantillasDocumento"));
    assert_eq!(externa::METODOS, de("externa").as_slice());
    assert_eq!(dominio::METODOS, de("dominio").as_slice());
    assert_eq!(
        ts.iter()
            .filter(|(_, g)| !["sistema", "clinica", "externa", "dominio"].contains(&g.as_str()))
            .count(),
        0
    );
}

#[test]
fn la_lista_de_metodos_es_la_de_api_ts() {
    let rust: BTreeSet<String> = metodos::todos_los_metodos().map(String::from).collect();
    assert_eq!(
        rust.len(),
        metodos::todos_los_metodos().count(),
        "sin repetidos"
    );
    assert_eq!(rust, metodos_api_ts());
}

/// Métodos del grupo externo que responden sin plataforma (sin Tauri): los códigos y CIMA (sin cliente HTTP responde
/// «Este equipo no puede consultar CIMA.»). Impresión, diálogos, portapapeles y actualizador necesitan el adaptador.
const EXTERNOS_SIN_PLATAFORMA: [&str; 2] = ["consultarCima", "codigoSvg"];

#[test]
fn externos_sin_plataforma_son_del_grupo_externo() {
    for m in EXTERNOS_SIN_PLATAFORMA {
        assert!(externa::METODOS.contains(&m), "{m}");
    }
}

#[test]
fn cada_metodo_lo_atiende_solo_su_grupo() {
    let (_d, e) = estado();
    for m in metodos::todos_los_metodos() {
        // Un método que su grupo no atiende (falta su entrada en `despachar`) o que atienden dos, falla aquí.
        let atienden: Vec<&str> = metodos::GRUPOS
            .iter()
            .filter(|g| (g.despachar)(&e, m, &[]).is_some())
            .map(|g| g.nombre)
            .collect();
        assert_eq!(atienden.len(), 1, "{m} lo atienden {atienden:?}");
        let grupo = metodos::GRUPOS
            .iter()
            .find(|g| g.nombre == atienden[0])
            .unwrap();
        assert!(
            grupo.metodos.contains(&m),
            "{m} no está en la lista de su grupo"
        );
        // Siempre un `Resultado` (nunca un rechazo); los grupos portados no dicen NO_IMPLEMENTADO.
        let resultado = invocar_en(&e, &json!(m), Some(&json!([])));
        assert!(
            resultado.get("ok").is_some_and(|v| v.is_boolean()),
            "{m}: {resultado}"
        );
        if ["sistema", "clinica", "preparacion", "dominio"].contains(&grupo.nombre)
            || EXTERNOS_SIN_PLATAFORMA.contains(&m)
        {
            assert_ne!(resultado, no_implementado(), "{m}");
        } else {
            // El resto del grupo externo necesita la plataforma (Tauri) que pone `lib.rs`: sin ella, NO_IMPLEMENTADO.
            assert_eq!(resultado, no_implementado(), "{m}");
        }
    }
}

#[test]
fn metodo_desconocido_no_implementado() {
    let (_d, e) = estado();
    for m in [
        json!("noExiste"),
        json!("__proto__"),
        json!("constructor"),
        json!("toString"),
        json!(""),
        json!(5),
        json!(null),
    ] {
        assert_eq!(invocar_en(&e, &m, None), no_implementado(), "{m}");
    }
}

#[test]
fn demasiados_argumentos() {
    let (_d, e) = estado();
    let nueve = Value::Array(vec![json!(1); MAX_ARGUMENTOS + 1]);
    assert_eq!(
        invocar_en(&e, &json!("estado"), Some(&nueve)),
        json!({"ok": false, "error": "Demasiados argumentos.", "codigo": "ARGUMENTOS"})
    );
    // Antes que la lista blanca, como el núcleo IPC de Electron.
    assert_eq!(
        invocar_en(&e, &json!("noExiste"), Some(&nueve))["codigo"],
        "ARGUMENTOS"
    );
    let ocho = Value::Array(vec![json!(1); MAX_ARGUMENTOS]);
    assert_eq!(invocar_en(&e, &json!("estado"), Some(&ocho))["ok"], true);
    assert_eq!(
        invocar_en(&e, &json!("estado"), Some(&json!({"a": 1})))["codigo"],
        "ARGUMENTOS"
    );
}

#[test]
fn un_panico_se_convierte_en_error_interno() {
    assert_eq!(
        proteger(|| panic!("fallo de programación")),
        json!({"ok": false, "error": "Error interno del programa.", "codigo": "ERROR_INTERNO"})
    );
    assert_eq!(
        proteger(|| json!({"ok": true, "datos": 1})),
        json!({"ok": true, "datos": 1})
    );
    assert_eq!(error_interno()["codigo"], "ERROR_INTERNO");
    // Un pánico con el núcleo cogido no deja el programa colgado ni envenenado.
    let (_d, e) = estado();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _n = e.nucleo();
        panic!("con el cerrojo cogido");
    }));
    assert!(r.is_err());
    assert!(e.nucleo.is_poisoned());
    assert_eq!(invocar_en(&e, &json!("estado"), None)["ok"], true);
    assert!(e.nucleo().sesion.is_none());
    // Y un servicio que entra en pánico dentro de `con_contexto` responde ERROR_INTERNO.
    let v = proteger(|| {
        let _ = con_contexto(&e, |_ctx| -> spd_servicios::error::ResultadoSpd<()> {
            panic!("servicio")
        });
        json!(null)
    });
    assert_eq!(v, error_interno());
}

#[test]
fn argumentos_tipados() {
    let args = [
        json!(5),
        json!({"nombre": "R", "apellido1": "P", "necesitaBraille": false}),
        json!(null),
        json!("rarisimo"),
    ];
    assert_eq!(arg::<f64>(&args, 0).unwrap(), 5.0);
    let e = arg::<NuevoPaciente>(&args, 0).unwrap_err();
    assert_eq!(e.codigo, COD_ARGUMENTOS);
    assert_eq!(e.mensaje, "El argumento 1 no tiene el formato esperado.");
    let e = arg::<NuevoPaciente>(&args, 1).unwrap_err();
    assert_eq!(
        e.mensaje,
        "El argumento 2 no tiene el formato esperado: falta «letraGrande»."
    );
    let e = arg::<EstadoPaciente>(&args, 3).unwrap_err();
    assert_eq!(
        e.mensaje,
        "El argumento 4 no tiene el formato esperado: «rarisimo» no es un valor admitido."
    );
    let e = arg::<f64>(&args, 2).unwrap_err();
    assert_eq!(
        (e.mensaje.as_str(), e.codigo.as_str()),
        ("Falta el argumento 3.", "ARGUMENTOS")
    );
    assert_eq!(
        arg::<f64>(&args, 7).unwrap_err().mensaje,
        "Falta el argumento 8."
    );
    assert_eq!(arg_opcional::<f64>(&args, 2).unwrap(), None);
    assert_eq!(arg_opcional::<f64>(&args, 9).unwrap(), None);
    assert_eq!(
        arg_opcional::<String>(&args, 3).unwrap().as_deref(),
        Some("rarisimo")
    );
    assert!(arg_opcional::<bool>(&args, 0).is_err());
}

#[test]
fn contexto_real_bloqueado_y_desbloqueado() {
    let (_d, e) = estado();
    // Bloqueado: la base no está.
    let r = con_contexto(&e, |ctx| ctx.bd().map(|_| ()));
    assert_eq!(r.unwrap_err().codigo, COD_BLOQUEADO);
    // Primer uso mínimo y una entrada auditada con el contexto real.
    e.nucleo()
        .almacen
        .crear(Some("Contraseña-de-prueba-larga-1"), |bd| {
            bd.exec("INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES ('T','TI','titular','x')")
        })
        .unwrap();
    let r = con_contexto(&e, |ctx| {
        assert_eq!(ctx.ahora().to_rfc3339(), "2026-11-02T09:00:00+00:00");
        assert!(ctx.sesion().is_none());
        // Sin sesión, identificar a quien valida falla (SIN_SESION), igual que en el TS.
        assert_eq!(
            ctx.identificar_validador(None).unwrap().unwrap_err().codigo,
            "SIN_SESION"
        );
        ctx.bd()?
            .transaccion(|_| ctx.auditar(DatosAuditoria::new("crear", "farmacia").con_id(1)))?;
        ctx.auditar(DatosAuditoria::new("ver", "paciente").a_nombre_de(Some(1)))?;
        ctx.persistir();
        Ok(())
    });
    r.unwrap();
    assert!(e.nucleo().error_persistir.is_none());
    let n = e.nucleo();
    let entradas = leer_auditoria(n.almacen.bd().unwrap()).unwrap();
    assert_eq!(entradas.len(), 2);
    assert_eq!(entradas[0].momento, "2026-11-02T09:00:00.000Z");
    assert_eq!(entradas[0].usuario_id, None);
    assert_eq!(entradas[1].usuario_id, Some(1));
    assert!(verificar_cadena(&entradas).ok);
}
