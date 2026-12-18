//! Bloque 3: farmacia, ajustes y momentos (sistema.test.ts).

use super::bloque2::nuevo;
use super::*;
use serde_json::json;
use spd_dominio::etiquetas_hoja::config_impresion_por_defecto;

/// `entrarComo`: crea un usuario con ese rol y entra con él.
pub fn entrar_como(e: &mut Entorno, rol: RolUsuario) {
    if rol == RolUsuario::Titular {
        return;
    }
    let u = e
        .s()
        .crear_usuario(&nuevo(
            &format!("Pruebas {}", rol.como_str()),
            "PR",
            rol,
            "9999",
        ))
        .unwrap()
        .usuario;
    e.s().iniciar_sesion(u.id as f64, Some("9999")).unwrap();
}

/// Ajustes parciales desde JSON (como los manda la interfaz).
pub fn aj(v: serde_json::Value) -> AjustesParciales {
    serde_json::from_value(v).unwrap()
}

fn ultima_de(e: &mut Entorno, entidad: &str) -> EntradaAuditoriaDto {
    e.s()
        .listar_auditoria(&FiltroAuditoria {
            entidad: Some(entidad.into()),
            ..Default::default()
        })
        .unwrap()
        .remove(0)
}

#[test]
fn farmacia_ida_y_vuelta_solo_titular_con_validacion_y_auditoria() {
    let mut e = con_primer_uso();
    let mut nueva = primer_uso().farmacia;
    nueva.nif = Some("B12345678".into());
    nueva.telefono = Some("945 000 000".into());
    nueva.email = Some("info@luz.example".into());
    let g = e.s().guardar_farmacia(&nueva).unwrap();
    assert_eq!(g.nif.as_deref(), Some("B12345678"));
    assert_eq!(g.direccion, None);
    assert_eq!(
        e.s().obtener_farmacia().unwrap().email.as_deref(),
        Some("info@luz.example")
    );
    let mut mala = nueva.clone();
    mala.nombre = " ".into();
    mal(e.s().guardar_farmacia(&mala), "FARMACIA_INVALIDA");
    let mut mala = nueva.clone();
    mala.email = Some("no-es-un-correo".into());
    mal(e.s().guardar_farmacia(&mala), "FARMACIA_INVALIDA");
    let r = ultima_de(&mut e, "farmacia").resumen;
    assert!(
        r.starts_with("modificar farmacia #1: ") && r.contains("nif: null → B12345678"),
        "{r}"
    );
    entrar_como(&mut e, RolUsuario::Tecnico);
    mal(e.s().guardar_farmacia(&nueva), "SIN_PERMISO");
}

#[test]
fn ajustes_por_defecto() {
    let mut e = con_primer_uso();
    let a = e.s().leer_ajustes().unwrap();
    assert_eq!(
        serde_json::to_value(&a).unwrap(),
        json!({
            "diasValidezSpd": 14, "validezExtendidaPermitida": false, "exigirConsentimientos": true,
            "conservacionAniosTrasBaja": 2, "bloqueoMinutos": 5, "inicioDia": "cronologico", "rotar180": false,
            "sentidoTomas": "izquierda_derecha", "posicionInicial": "izquierda", "lector": {"modo": "teclado", "separadorGs": ""},
            "impresoraEtiquetas": null, "impresoraDocumentos": null,
            "impresionEtiquetas": serde_json::to_value(config_impresion_por_defecto()).unwrap(),
            "carpetaCopias": null, "pedirPin": true, "pedirUsuarioAlArrancar": true, "usuarioPredeterminadoId": null,
            "diasPedido": 14,
            "documentoOpcionalSiRecogePaciente": false, "admiteDocumentoExtranjero": false,
            "tipoBlister": null, "calibracionTarjeta": {}, "plantillaEtiqueta": "estandar",
        })
    );
}

#[test]
fn dias_del_pedido_por_defecto_14_rango_1_a_90_y_auditado() {
    let mut e = con_primer_uso();
    assert_eq!(e.s().leer_ajustes().unwrap().dias_pedido, 14.0);
    for malo in [0.0, 91.0, 7.5, -1.0] {
        mal(
            e.s().guardar_ajustes(&aj(json!({ "diasPedido": malo }))),
            "AJUSTE_INVALIDO",
        );
    }
    let a = e
        .s()
        .guardar_ajustes(&aj(json!({ "diasPedido": 21 })))
        .unwrap();
    assert_eq!(a.dias_pedido, 21.0);
    assert_eq!(e.s().leer_ajustes().unwrap().dias_pedido, 21.0);
    let r = ultima_de(&mut e, "ajustes").resumen;
    assert!(r.contains("diasPedido"), "{r}");
}

#[test]
fn exigir_consentimientos_solo_titular_con_motivo_y_auditado() {
    let mut e = con_primer_uso();
    assert!(e.s().leer_ajustes().unwrap().exigir_consentimientos);
    // `'no'` como booleano no llega: lo rechaza la lectura del argumento (ARGUMENTOS).
    assert!(
        serde_json::from_value::<AjustesParciales>(json!({"exigirConsentimientos": "no"})).is_err()
    );
    mal(
        e.s()
            .guardar_ajustes(&aj(json!({"exigirConsentimientos": false}))),
        "MOTIVO_OBLIGATORIO",
    );
    mal(
        e.s()
            .guardar_ajustes(&aj(json!({"exigirConsentimientos": false, "motivo": "no"}))),
        "MOTIVO_OBLIGATORIO",
    );
    assert!(
        e.s().leer_ajustes().unwrap().exigir_consentimientos,
        "sin motivo no cambia"
    );
    let a = e
        .s()
        .guardar_ajustes(&aj(json!({"exigirConsentimientos": false, "motivo": "Los consentimientos los gestiona la residencia"})))
        .unwrap();
    assert!(!a.exigir_consentimientos);
    let l = ultima_de(&mut e, "ajustes");
    assert_eq!(
        l.motivo.as_deref(),
        Some("Los consentimientos los gestiona la residencia")
    );
    assert!(l.resumen.contains("exigirConsentimientos: true → false"));
    mal(
        e.s()
            .guardar_ajustes(&aj(json!({"exigirConsentimientos": true}))),
        "MOTIVO_OBLIGATORIO",
    );
    assert!(
        !e.s()
            .guardar_ajustes(&aj(json!({"bloqueoMinutos": 7})))
            .unwrap()
            .exigir_consentimientos
    );
    assert!(
        e.s()
            .guardar_ajustes(&aj(
                json!({"exigirConsentimientos": true, "motivo": "Volvemos a exigirlos"})
            ))
            .unwrap()
            .exigir_consentimientos
    );
    entrar_como(&mut e, RolUsuario::Farmaceutico);
    mal(
        e.s().guardar_ajustes(&aj(
            json!({"exigirConsentimientos": false, "motivo": "Lo hago yo mismo"}),
        )),
        "SIN_PERMISO",
    );
    assert!(e.s().leer_ajustes().unwrap().exigir_consentimientos);
    e.reabrir();
    e.s().desbloqueo(PASS).unwrap();
    assert!(e.s().leer_ajustes().unwrap().exigir_consentimientos);
}

#[test]
fn politica_de_recogida_solo_titular_con_motivo() {
    let mut e = con_primer_uso();
    for clave in [
        "documentoOpcionalSiRecogePaciente",
        "admiteDocumentoExtranjero",
    ] {
        mal(
            e.s().guardar_ajustes(&aj(json!({ clave: true }))),
            "MOTIVO_OBLIGATORIO",
        );
        let a = e
            .s()
            .guardar_ajustes(&aj(
                json!({ clave: true, "motivo": "Lo decide la titular" }),
            ))
            .unwrap();
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(v[clave], json!(true), "{clave}");
        let l = ultima_de(&mut e, "ajustes");
        assert!(
            l.resumen.contains(&format!("{clave}: false → true")),
            "{}",
            l.resumen
        );
    }
    let a = e.s().leer_ajustes().unwrap();
    assert!(a.documento_opcional_si_recoge_paciente && a.admite_documento_extranjero);
    entrar_como(&mut e, RolUsuario::Farmaceutico);
    mal(
        e.s().guardar_ajustes(&aj(
            json!({"admiteDocumentoExtranjero": false, "motivo": "Lo hago yo mismo"}),
        )),
        "SIN_PERMISO",
    );
    assert!(e.s().leer_ajustes().unwrap().admite_documento_extranjero);
}

#[test]
fn ajustes_rangos_y_tipos() {
    let mut e = con_primer_uso();
    for v in [
        json!({"diasValidezSpd": 0}),
        json!({"diasValidezSpd": 31}),
        json!({"diasValidezSpd": 7.5}),
        json!({"bloqueoMinutos": -1}),
        json!({"bloqueoMinutos": 241}),
        json!({"conservacionAniosTrasBaja": 0}),
        json!({"conservacionAniosTrasBaja": 51}),
        json!({"lector": {"modo": "usb", "separadorGs": ""}}),
        json!({"lector": {"modo": "serie", "separadorGs": "", "baudios": 5}}),
        json!({"lector": {"modo": "serie", "separadorGs": "demasiado-largo"}}),
    ] {
        mal(e.s().guardar_ajustes(&aj(v.clone())), "AJUSTE_INVALIDO");
    }
    // Tipos y valores de enumeración equivocados no llegan: los rechaza la lectura del argumento.
    for v in [
        json!({"diasValidezSpd": "14"}),
        json!({"inicioDia": "otro"}),
        json!({"sentidoTomas": "arriba"}),
        json!({"posicionInicial": "centro"}),
        json!({"rotar180": "si"}),
    ] {
        assert!(serde_json::from_value::<AjustesParciales>(v).is_err());
    }
    let antes = e.s().leer_ajustes().unwrap();
    let carpeta = e.ruta.display().to_string();
    let ok1 = e
        .s()
        .guardar_ajustes(&aj(json!({
            "diasValidezSpd": 7, "bloqueoMinutos": 10, "conservacionAniosTrasBaja": 5, "inicioDia": "cronologico", "rotar180": true,
            "sentidoTomas": "derecha_izquierda", "posicionInicial": "derecha",
            "lector": {"modo": "serie", "separadorGs": "|", "puerto": "COM3", "baudios": 9600},
            "impresoraEtiquetas": "Zebra ZD", "carpetaCopias": carpeta,
        })))
        .unwrap();
    assert_eq!(ok1.dias_validez_spd, 7.0);
    assert!(ok1.rotar180);
    assert_eq!(
        serde_json::to_value(&ok1.lector).unwrap(),
        json!({"modo": "serie", "separadorGs": "|", "puerto": "COM3", "baudios": 9600})
    );
    assert_ne!(ok1, antes);
    let parcial = e
        .s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 15})))
        .unwrap();
    assert_eq!(parcial.bloqueo_minutos, 15.0);
    assert_eq!(parcial.impresora_etiquetas.as_deref(), Some("Zebra ZD"));
    assert_eq!(parcial.dias_validez_spd, 7.0);
    assert_eq!(
        e.s()
            .guardar_ajustes(&aj(json!({"impresoraEtiquetas": null})))
            .unwrap()
            .impresora_etiquetas,
        None
    );
    assert_eq!(
        e.s()
            .guardar_ajustes(&aj(json!({"carpetaCopias": ""})))
            .unwrap()
            .carpeta_copias,
        None
    );
    assert_eq!(
        e.s()
            .guardar_ajustes(&aj(json!({"bloqueoMinutos": 0})))
            .unwrap()
            .bloqueo_minutos,
        0.0
    );
    assert_eq!(
        e.s()
            .guardar_ajustes(&aj(json!({"bloqueoMinutos": 240})))
            .unwrap()
            .bloqueo_minutos,
        240.0
    );
}

#[test]
fn ajustes_persisten_tras_cerrar_y_reabrir() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"diasValidezSpd": 10, "bloqueoMinutos": 20, "lector": {"modo": "serie", "separadorGs": "#"}})))
        .unwrap();
    e.reabrir();
    e.s().desbloqueo(PASS).unwrap();
    let a = e.s().leer_ajustes().unwrap();
    assert_eq!((a.dias_validez_spd, a.bloqueo_minutos), (10.0, 20.0));
    assert_eq!(
        serde_json::to_value(&a.lector).unwrap(),
        json!({"modo": "serie", "separadorGs": "#"})
    );
}

#[test]
fn validez_extendida_solo_titular_con_motivo_y_mas_de_14_exige_activarla() {
    let mut e = con_primer_uso();
    mal(
        e.s().guardar_ajustes(&aj(json!({"diasValidezSpd": 21}))),
        "VALIDEZ_NO_PERMITIDA",
    );
    mal(
        e.s()
            .guardar_ajustes(&aj(json!({"validezExtendidaPermitida": true}))),
        "MOTIVO_OBLIGATORIO",
    );
    mal(
        e.s().guardar_ajustes(&aj(
            json!({"validezExtendidaPermitida": true, "motivo": "sí"}),
        )),
        "MOTIVO_OBLIGATORIO",
    );
    assert!(!e.s().leer_ajustes().unwrap().validez_extendida_permitida);
    let a = e
        .s()
        .guardar_ajustes(&aj(json!({"validezExtendidaPermitida": true, "diasValidezSpd": 21, "motivo": "Residencia con dos entregas al mes"})))
        .unwrap();
    assert!(a.validez_extendida_permitida);
    assert_eq!(a.dias_validez_spd, 21.0);
    let fila: (i64, i64) = e
        .s()
        .bd()
        .unwrap()
        .query_row(
            "SELECT dias_validez_spd, validez_extendida_permitida FROM farmacia WHERE id = 1",
            [],
            |f| Ok((f.get(0)?, f.get(1)?)),
        )
        .unwrap();
    assert_eq!(fila, (21, 1));
    let l = ultima_de(&mut e, "ajustes");
    assert_eq!(
        l.motivo.as_deref(),
        Some("Residencia con dos entregas al mes")
    );
    assert!(l
        .resumen
        .contains("validezExtendidaPermitida: false → true"));
    mal(
        e.s()
            .guardar_ajustes(&aj(json!({"validezExtendidaPermitida": false}))),
        "VALIDEZ_NO_PERMITIDA",
    );
    e.s()
        .guardar_ajustes(&aj(
            json!({"validezExtendidaPermitida": false, "diasValidezSpd": 14}),
        ))
        .unwrap();
}

#[test]
fn validez_extendida_farmaceutico_y_tecnico_no_el_farmaceutico_si_otros_ajustes() {
    let mut e = con_primer_uso();
    entrar_como(&mut e, RolUsuario::Farmaceutico);
    mal(
        e.s().guardar_ajustes(&aj(
            json!({"validezExtendidaPermitida": true, "motivo": "porque sí, lo digo yo"}),
        )),
        "SIN_PERMISO",
    );
    assert_eq!(
        e.s()
            .guardar_ajustes(&aj(json!({"bloqueoMinutos": 8})))
            .unwrap()
            .bloqueo_minutos,
        8.0
    );
    e.s().iniciar_sesion(1.0, Some(PIN)).unwrap();
    entrar_como(&mut e, RolUsuario::Tecnico);
    mal(
        e.s().guardar_ajustes(&aj(json!({"bloqueoMinutos": 9}))),
        "SIN_PERMISO",
    );
    assert_eq!(e.s().leer_ajustes().unwrap().bloqueo_minutos, 8.0);
    e.s().cerrar_sesion().unwrap();
    mal(
        e.s().guardar_ajustes(&aj(json!({"bloqueoMinutos": 9}))),
        "SIN_SESION",
    );
}

#[test]
fn guardar_ajustes_sin_cambios_no_ensucia_la_auditoria() {
    let mut e = con_primer_uso();
    let n = e.s().verificar_auditoria().unwrap().entradas;
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 5})))
        .unwrap();
    assert_eq!(e.s().verificar_auditoria().unwrap().entradas, n);
}

fn momento(id: Option<i64>, nombre: &str, hora: Option<&str>, orden: f64) -> MomentoEntrada {
    MomentoEntrada {
        id: id.map(|i| i as f64),
        nombre: nombre.into(),
        hora: hora.map(str::to_string),
        orden,
        activo: None,
    }
}

#[test]
fn momentos_editar_anadir_y_reordenar_los_que_faltan_y_no_se_usan_se_borran() {
    let mut e = con_primer_uso();
    let m = e.s().listar_momentos().unwrap();
    let r = e
        .s()
        .guardar_momentos(&[
            momento(Some(m[0].id), "Desayuno", Some("07:30"), 2.0),
            momento(Some(m[1].id), "Comida", Some("14:00"), 3.0),
            momento(None, "Media mañana", Some("11:00"), 1.0),
        ])
        .unwrap();
    let v: Vec<(String, Option<String>, i64, bool)> = r
        .iter()
        .map(|x| (x.nombre.clone(), x.hora.clone(), x.orden, x.activo))
        .collect();
    assert_eq!(
        v,
        vec![
            ("Media mañana".into(), Some("11:00".into()), 1, true),
            ("Desayuno".into(), Some("07:30".into()), 2, true),
            ("Comida".into(), Some("14:00".into()), 3, true),
        ]
    );
    assert!(!r.iter().any(|x| x.nombre == "Cena"));
}

#[test]
fn momentos_uno_usado_por_una_pauta_no_se_borra_se_desactiva() {
    let mut e = con_primer_uso();
    let m = e.s().listar_momentos().unwrap();
    let cena = m.iter().find(|x| x.nombre == "Cena").unwrap().id;
    {
        let s = e.s();
        let bd = s.bd().unwrap();
        bd.exec(
            "INSERT INTO paciente(id_publico,nombre,apellido1) VALUES ('uuid-1','Pac','Iente')",
        )
        .unwrap();
        bd.exec("INSERT INTO tratamiento(paciente_id,principio_activo) VALUES (1,'metformina')")
            .unwrap();
        bd.exec("INSERT INTO pauta_version(tratamiento_id,version,vigente_desde,patron,origen,creado_por) VALUES (1,1,'2026-11-01','diario','receta',1)").unwrap();
        bd.run(
            "INSERT INTO pauta_dosis(pauta_version_id,momento_id,unidades) VALUES (1,?,1)",
            [cena],
        )
        .unwrap();
    }
    let lista: Vec<MomentoEntrada> = m
        .iter()
        .filter(|x| x.nombre != "Cena" && x.nombre != "Acostarse")
        .map(|x| momento(Some(x.id), &x.nombre, x.hora.as_deref(), x.orden as f64))
        .collect();
    let r = e.s().guardar_momentos(&lista).unwrap();
    assert!(!r.iter().find(|x| x.id == cena).unwrap().activo);
    assert!(!r.iter().any(|x| x.nombre == "Acostarse"));
    let n: i64 = e
        .s()
        .bd()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM pauta_dosis WHERE momento_id = ?",
            [cena],
            |f| f.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn momentos_validaciones() {
    let mut e = con_primer_uso();
    let n = e.s().listar_momentos().unwrap().len();
    mal(e.s().guardar_momentos(&[]), "MOMENTOS_INVALIDOS");
    let mut unico = momento(None, "Único", None, 1.0);
    unico.activo = Some(false);
    mal(e.s().guardar_momentos(&[unico]), "MOMENTOS_INVALIDOS");
    mal(
        e.s().guardar_momentos(&[
            momento(None, "A", None, 1.0),
            momento(None, " a ", None, 2.0),
        ]),
        "MOMENTOS_INVALIDOS",
    );
    mal(
        e.s()
            .guardar_momentos(&[momento(None, "A", Some("8:00"), 1.0)]),
        "MOMENTOS_INVALIDOS",
    );
    mal(
        e.s().guardar_momentos(&[momento(None, "A", None, 1.5)]),
        "MOMENTOS_INVALIDOS",
    );
    mal(
        e.s()
            .guardar_momentos(&[momento(Some(999), "A", None, 1.0)]),
        "MOMENTOS_INVALIDOS",
    );
    assert_eq!(e.s().listar_momentos().unwrap().len(), n);
    entrar_como(&mut e, RolUsuario::Tecnico);
    mal(
        e.s().guardar_momentos(&[momento(None, "A", None, 1.0)]),
        "SIN_PERMISO",
    );
}

#[test]
fn la_disposicion_elegida_en_ajustes_llega_a_la_preparacion() {
    use crate::preparacion::util::leer_ajustes_prep;
    use spd_dominio::disposicion_blister::{InicioDia, PosicionInicial, SentidoTomas};
    let mut e = con_primer_uso();
    // Sin tocar Ajustes: no se fuerza nada (se aplica el valor por defecto del dominio).
    let d = leer_ajustes_prep(e.s().bd().unwrap()).unwrap().disposicion;
    assert_eq!(d.inicio_dia, None);
    // Lo que se guarda en Ajustes (claves `inicio_dia`, `rotar_180`…) es lo que usa la preparación. Antes se leían
    // otras claves y la tarjeta con los días impresos se llenaba con la disposición equivocada.
    e.s()
        .guardar_ajustes(&aj(json!({
            "inicioDia": "convencional", "rotar180": true,
            "sentidoTomas": "derecha_izquierda", "posicionInicial": "derecha"
        })))
        .unwrap();
    let d = leer_ajustes_prep(e.s().bd().unwrap()).unwrap().disposicion;
    assert_eq!(d.inicio_dia, Some(InicioDia::Convencional));
    assert_eq!(d.rotar180, Some(true));
    assert_eq!(d.sentido_tomas, Some(SentidoTomas::DerechaIzquierda));
    assert_eq!(d.posicion_inicial, Some(PosicionInicial::Derecha));
    e.s()
        .guardar_ajustes(&aj(json!({ "inicioDia": "cronologico" })))
        .unwrap();
    let d = leer_ajustes_prep(e.s().bd().unwrap()).unwrap().disposicion;
    assert_eq!(d.inicio_dia, Some(InicioDia::Cronologico));
}

// ───────────────────────── tipo de blíster (tarjeta semanal) ─────────────────────────

fn tipo_tarjeta(columnas: usize, dias_impresos: bool) -> serde_json::Value {
    let rotulos: Vec<String> = (1..=columnas).map(|i| format!("TOMA {i}")).collect();
    json!({
        "nombre": "Tarjeta de pruebas", "filas": 7, "columnas": columnas, "rotulosTomas": rotulos,
        "diasImpresos": dias_impresos, "anchoTarjetaMm": 210, "altoTarjetaMm": 297,
        "zonaEtiqueta": {"xMm": 10, "yMm": 10, "anchoMm": 190, "altoMm": 88}, "loteMaterial": "TB-0001",
    })
}

fn activos(e: &mut Entorno) -> usize {
    e.s()
        .listar_momentos()
        .unwrap()
        .iter()
        .filter(|m| m.activo)
        .count()
}

#[test]
fn tarjeta_con_dias_impresos_exige_dias_fijos_de_la_semana_y_sin_giro() {
    let mut e = con_primer_uso();
    let n = activos(&mut e);
    // Con «empieza en el primer día» (por defecto) una tarjeta con Lun … Dom impresos se rechaza y se explica.
    let x = mal(
        e.s().guardar_ajustes(&aj(
            json!({"tipoBlister": tipo_tarjeta(n, true), "inicioDia": "cronologico"}),
        )),
        "DISPOSICION_TARJETA",
    );
    assert!(x.mensaje.contains("Lun"), "{}", x.mensaje);
    assert_eq!(
        e.s().leer_ajustes().unwrap().tipo_blister,
        None,
        "no se guardó nada"
    );
    // Con días fijos, sí; y entonces no se puede volver al primer día ni girar la tarjeta.
    let g = e
        .s()
        .guardar_ajustes(&aj(
            json!({"tipoBlister": tipo_tarjeta(n, true), "inicioDia": "convencional"}),
        ))
        .unwrap();
    assert_eq!(g.tipo_blister.as_ref().unwrap().lote_material, "TB-0001");
    mal(
        e.s()
            .guardar_ajustes(&aj(json!({"inicioDia": "cronologico"}))),
        "DISPOSICION_TARJETA",
    );
    mal(
        e.s().guardar_ajustes(&aj(json!({"rotar180": true}))),
        "DISPOSICION_TARJETA",
    );
    // Una tarjeta SIN días impresos admite cualquier disposición.
    e.s()
        .guardar_ajustes(&aj(json!({"tipoBlister": tipo_tarjeta(n, false), "inicioDia": "cronologico", "rotar180": true})))
        .unwrap();
    // Quitar el tipo deja la disposición como estaba.
    let sin = e
        .s()
        .guardar_ajustes(&aj(json!({"tipoBlister": null})))
        .unwrap();
    assert_eq!(sin.tipo_blister, None);
    let ult = ultima_de(&mut e, "ajustes");
    assert!(ult.resumen.contains("tipoBlister"), "{}", ult.resumen);
}

#[test]
fn tarjeta_con_otras_columnas_que_las_tomas_activas_se_rechaza() {
    let mut e = con_primer_uso();
    let n = activos(&mut e);
    let x = mal(
        e.s()
            .guardar_ajustes(&aj(json!({"tipoBlister": tipo_tarjeta(n + 1, false)}))),
        "DISPOSICION_TARJETA",
    );
    assert!(x.mensaje.contains("columnas"), "{}", x.mensaje);
    // Un tipo mal formado (filas ≠ 7) ni siquiera llega a la regla.
    let mut malo = tipo_tarjeta(n, false);
    malo["filas"] = json!(6);
    mal(
        e.s().guardar_ajustes(&aj(json!({"tipoBlister": malo}))),
        "AJUSTE_INVALIDO",
    );
    // Calibración fuera de márgenes y plantilla que no existe.
    mal(
        e.s().guardar_ajustes(&aj(
            json!({"calibracionTarjeta": {"Impresora A": {"dxMm": 25, "dyMm": 0}}}),
        )),
        "AJUSTE_INVALIDO",
    );
    mal(
        e.s()
            .guardar_ajustes(&aj(json!({"plantillaEtiqueta": "no_existe"}))),
        "AJUSTE_INVALIDO",
    );
    let c = e
        .s()
        .guardar_ajustes(&aj(json!({"calibracionTarjeta": {"Impresora A": {"dxMm": 1.5, "dyMm": -0.5}}, "plantillaEtiqueta": "tarjeta_cabecera"})))
        .unwrap();
    assert_eq!(c.calibracion_tarjeta["Impresora A"]["dxMm"], 1.5);
    assert_eq!(c.plantilla_etiqueta, "tarjeta_cabecera");
}

#[test]
fn logo_de_la_farmacia_solo_titular_png_o_jpeg_limitado_y_auditado() {
    use base64::Engine;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    png.extend_from_slice(&[7; 32]);
    let url = format!("data:image/png;base64,{}", b64(&png));
    let mut e = con_primer_uso();
    assert_eq!(e.s().obtener_logo_farmacia().unwrap(), None);
    assert_eq!(
        e.s().guardar_logo_farmacia(Some(&url)).unwrap(),
        Some(url.clone())
    );
    assert_eq!(e.s().obtener_logo_farmacia().unwrap(), Some(url.clone()));
    let a = ultima_de(&mut e, "farmacia");
    assert!(a.resumen.contains("sha256"), "{}", a.resumen);
    // Lo que no es PNG/JPEG de verdad, aunque lo diga el data URL, no entra; tampoco uno demasiado grande.
    let gif = format!("data:image/png;base64,{}", b64(b"GIF89a......"));
    mal(e.s().guardar_logo_farmacia(Some(&gif)), "LOGO_INVALIDO");
    let jpeg_como_png = format!("data:image/png;base64,{}", b64(&[0xFF, 0xD8, 0xFF, 0xE0]));
    mal(
        e.s().guardar_logo_farmacia(Some(&jpeg_como_png)),
        "LOGO_INVALIDO",
    );
    mal(
        e.s().guardar_logo_farmacia(Some("no es un data url")),
        "LOGO_INVALIDO",
    );
    let mut grande = png.clone();
    grande.resize(spd_dominio::etiqueta_blister::LOGO_MAX_BYTES + 1, 0);
    let x = mal(
        e.s()
            .guardar_logo_farmacia(Some(&format!("data:image/png;base64,{}", b64(&grande)))),
        "LOGO_INVALIDO",
    );
    assert!(x.mensaje.contains("KB"));
    assert_eq!(
        e.s().obtener_logo_farmacia().unwrap(),
        Some(url),
        "sigue el de antes"
    );
    // Otro rol no puede.
    entrar_como(&mut e, RolUsuario::Farmaceutico);
    assert!(e.s().guardar_logo_farmacia(None).is_err());
}

#[test]
fn quitar_el_logo_lo_deja_vacio() {
    let mut e = con_primer_uso();
    let url = "data:image/jpeg;base64,/9j/4AAQ";
    assert!(e.s().guardar_logo_farmacia(Some(url)).unwrap().is_some());
    assert_eq!(e.s().guardar_logo_farmacia(None).unwrap(), None);
    assert_eq!(e.s().obtener_logo_farmacia().unwrap(), None);
}
