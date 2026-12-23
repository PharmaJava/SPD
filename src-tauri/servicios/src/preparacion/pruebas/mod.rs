//! Pruebas del grupo de preparación: traducen `tests/clinica-preparacion*.test.ts`, `documento-sin-marca`,
//! y las partes de preparación/documentos de `consentimientos-opcionales` y `correcciones-funcionales`.
//! Los datos clínicos se insertan con SQL directo (como en el TS): no dependen de los demás servicios.

mod p_afectados;
mod p_alergias_atc;
mod p_alertas;
mod p_ciclo;
mod p_consentimientos;
mod p_correccion_blister;
mod p_correcciones;
mod p_documentos;
mod p_entrega;
mod p_finalizar;
mod p_flujo;
mod p_llenado;
mod p_indicaciones;
mod p_otra_caja;
mod p_residencia;
mod p_tarjeta;
mod p_vigencia;
mod p_vistas;

use chrono::{DateTime, Utc};
use rusqlite::params;
use serde_json::Value;

use crate::contexto_pruebas::{crear_contexto_pruebas, ContextoPruebas, FECHA_PRUEBAS};
use crate::contrato::{
    CrearPreparacionParams, EvaluarPreparacionParams, PreparacionDto, RolUsuario,
};
use crate::error::{ErrorSpd, ResultadoSpd};

use super::ciclo;
use super::documentos;
use super::vistas;

pub const DESDE: &str = "2026-11-03"; // martes; hoy = 2026-11-02 (reloj de pruebas)

pub fn params() -> CrearPreparacionParams {
    CrearPreparacionParams {
        evaluacion: EvaluarPreparacionParams {
            paciente_id: 1.0,
            desde: DESDE.into(),
            dias: 7.0,
            fecha_preparacion: "2026-11-02".into(),
            dias_validez: None,
            justificacion: None,
            confirmar_alergias: None,
            omisiones: None,
            sustituciones: None,
        },
        temperatura: None,
        humedad: None,
        observaciones: None,
    }
}

pub fn con(desde: &str, dias: f64) -> CrearPreparacionParams {
    let mut p = params();
    p.evaluacion.desde = desde.into();
    p.evaluacion.dias = dias;
    p
}

pub fn ok<T>(r: ResultadoSpd<T>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("se esperaba éxito: {} [{}]", e.mensaje, e.codigo),
    }
}

pub fn ko<T>(r: ResultadoSpd<T>) -> ErrorSpd {
    match r {
        Ok(_) => panic!("se esperaba un fallo"),
        Err(e) => e,
    }
}

pub fn uid(t: &ContextoPruebas, rol: RolUsuario) -> i64 {
    t.id_de(rol)
}

pub fn pauta(
    t: &ContextoPruebas,
    tratamiento_id: i64,
    dosis: &[(i64, f64)],
    version: i64,
    desde: &str,
    patron: &str,
    dias_semana: Option<&str>,
) -> i64 {
    let id = t
        .bd
        .run(
            "INSERT INTO pauta_version(tratamiento_id, version, vigente_desde, vigente_hasta, patron, dias_semana, origen, creado_por) VALUES (?,?,?,NULL,?,?, 'receta', ?)",
            params![tratamiento_id, version, desde, patron, dias_semana, uid(t, RolUsuario::Farmaceutico)],
        )
        .unwrap()
        .ultimo_id;
    for (m, u) in dosis {
        t.bd.run(
            "INSERT INTO pauta_dosis(pauta_version_id, momento_id, unidades) VALUES (?,?,?)",
            params![id, m, u],
        )
        .unwrap();
    }
    id
}

pub fn pauta_simple(t: &ContextoPruebas, tratamiento_id: i64, dosis: &[(i64, f64)]) -> i64 {
    pauta(t, tratamiento_id, dosis, 1, "2026-01-01", "diario", None)
}

pub fn envase(
    t: &ContextoPruebas,
    cn: &str,
    tratamiento_id: Option<i64>,
    lote: &str,
    caducidad: &str,
    unidades: f64,
) -> i64 {
    t.bd
        .run(
            "INSERT INTO envase(paciente_id, tratamiento_id, cn, lote, caducidad, origen_lectura, unidades_inicio, unidades_restantes, recibido_por) VALUES (1,?,?,?,?, 'manual', ?, ?, ?)",
            params![tratamiento_id, cn, lote, caducidad, unidades, unidades, uid(t, RolUsuario::Farmaceutico)],
        )
        .unwrap()
        .ultimo_id
}

pub fn firmar(t: &ContextoPruebas) {
    ok(documentos::sembrar_plantillas(t));
    for codigo in ["consentimiento_spd", "info_rgpd"] {
        let pid: i64 =
            t.bd.query_row(
                "SELECT id FROM plantilla_documento WHERE codigo = ? AND vigente = 1",
                [codigo],
                |r| r.get(0),
            )
            .unwrap();
        t.bd.run(
            "INSERT INTO documento_firmado(id_publico, paciente_id, plantilla_id, firmante, firmante_calidad, firmado_en, texto_impreso, hash_texto, registrado_por)
             VALUES (?,1,?, 'Ana López Pérez','paciente','2026-10-01T10:00:00Z','x','h',?)",
            params![format!("doc-{codigo}"), pid, uid(t, RolUsuario::Farmaceutico)],
        )
        .unwrap();
    }
}

/// Paciente 1; metformina (trat. 1: desayuno+cena, caja de 28) y enalapril (trat. 2: desayuno, caja de 30).
pub fn montar(rol: Option<RolUsuario>, consentimientos: bool) -> ContextoPruebas {
    let t = crear_contexto_pruebas(rol, FECHA_PRUEBAS);
    let f = uid(&t, RolUsuario::Farmaceutico);
    let b = &t.bd;
    b.exec("UPDATE farmacia SET telefono='955 000 000', direccion='Calle Sol 1', municipio='Sevilla', nif='B12345678', email='f@farmacia.test', rgpd_dpd='No designado' WHERE id=1").unwrap();
    b.exec("INSERT INTO paciente(id, id_publico, nombre, apellido1, apellido2, dni_nie, fecha_nacimiento, direccion, codigo_postal, municipio) VALUES (1,'aaaaaaaa-1111-4111-8111-111111111111','Ana','López','Pérez','12345678Z','1940-03-04','Calle Luna 5','41001','Sevilla')").unwrap();
    b.run("INSERT INTO medicamento(cn,nombre,descripcion_fisica,descripcion_estado,descripcion_confirmada_por) VALUES ('654321','Metformina Test 850 mg 28 comp','comprimido blanco, oblongo','confirmada',?)", [f]).unwrap();
    b.run("INSERT INTO medicamento(cn,nombre,descripcion_fisica,marcas_grabado,descripcion_estado,descripcion_confirmada_por) VALUES ('123456','Enalapril Test 10 mg 30 comp','comprimido blanco, redondo, ranurado','E10','confirmada',?)", [f]).unwrap();
    b.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, cn_preferente, emblistable) VALUES (1,1,'Metformina','850 mg','654321',1)").unwrap();
    b.exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, cn_preferente, emblistable) VALUES (2,1,'Enalapril','10 mg','123456',1)").unwrap();
    pauta_simple(&t, 1, &[(1, 1.0), (3, 1.0)]);
    pauta_simple(&t, 2, &[(1, 1.0)]);
    envase(&t, "654321", Some(1), "MET1", "2028-05-31", 28.0);
    envase(&t, "123456", Some(2), "ENA1", "2027-12-31", 30.0);
    if consentimientos {
        firmar(&t);
    }
    t
}

pub fn montar_f() -> ContextoPruebas {
    montar(Some(RolUsuario::Farmaceutico), true)
}

pub fn usar(t: &ContextoPruebas, rol: RolUsuario) {
    t.cambiar_usuario(Some(rol));
}

pub fn mover_reloj(t: &ContextoPruebas, iso: &str) {
    *t.reloj.borrow_mut() = DateTime::parse_from_rfc3339(iso)
        .unwrap()
        .with_timezone(&Utc);
}

pub fn prep(t: &ContextoPruebas) -> PreparacionDto {
    ok(ciclo::crear_preparacion(t, Some(&params())))
}

pub fn prep_con(t: &ContextoPruebas, p: &CrearPreparacionParams) -> PreparacionDto {
    ok(ciclo::crear_preparacion(t, Some(p)))
}

pub fn preparada(t: &ContextoPruebas) -> PreparacionDto {
    let b = prep(t);
    ok(ciclo::marcar_preparada(t, b.id as f64))
}

pub fn validada(t: &ContextoPruebas) -> PreparacionDto {
    let p = preparada(t);
    ok(ciclo::validar_preparacion(t, p.id as f64, None))
}

pub fn restantes(t: &ContextoPruebas, id: i64) -> (f64, String) {
    t.bd.query_row(
        "SELECT unidades_restantes, estado FROM envase WHERE id = ?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

pub fn cuenta(t: &ContextoPruebas, tabla: &str) -> i64 {
    t.bd.query_row(&format!("SELECT count(*) FROM {tabla}"), [], |r| r.get(0))
        .unwrap()
}

/// La evaluación como JSON (lo que recibe la interfaz).
pub fn json<T: serde::Serialize>(x: &T) -> Value {
    serde_json::to_value(x).unwrap()
}

pub fn codigos(v: &Value, campo: &str) -> Vec<String> {
    v[campo]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["codigo"].as_str().unwrap().to_string())
        .collect()
}

pub fn textos(v: &Value, campo: &str) -> Vec<String> {
    v[campo]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["texto"].as_str().unwrap().to_string())
        .collect()
}
