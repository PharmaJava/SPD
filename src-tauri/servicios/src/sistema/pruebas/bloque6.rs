//! Bloque 6: lo que faltaba por traducir al quitar el TypeScript.
//!  - `tests/sistema.test.ts`: versión y claves de `estado`, cerrar repetible, impresión de etiquetas en los ajustes,
//!    contexto (persistir y auditar bloqueado), fichero dañado y fichero ajeno (adaptados a `spd.db` + `spd.llave`).
//!  - `tests/correcciones-funcionales.test.ts`: 5 (misma política en primer uso, cambio y recuperación), 10 (iniciales
//!    repetidas) y 14 (carpeta de copias y minutos de bloqueo).
//!  - `tests/endurecimiento.test.ts`: cambiar la contraseña rota la clave de datos, copia anterior al cambio, marcha
//!    atrás y fichero de estado manipulado, en el nivel del sistema (con auditoría y avisos).

use std::fs;

use serde_json::json;

use super::bloque2::nuevo;
use super::bloque3::aj;
use super::*;
use crate::contexto::DatosAuditoria;

fn codigo<T>(r: ResultadoSpd<T>) -> String {
    match r {
        Ok(_) => "SIN_ERROR".into(),
        Err(e) => e.codigo,
    }
}

// ───────────────────────────── sistema.test.ts ─────────────────────────────

#[test]
fn la_version_de_estado_es_la_indicada_y_los_datos_de_estado_no_incluyen_secretos() {
    let mut e = entorno();
    let est = Sistema::new(
        &mut e.almacen,
        &mut e.sesion,
        &mut e.aviso,
        &mut e.error,
        &mut e.acceso,
        e.reloj,
        "9.9.9",
        &e.ruta,
    )
    .estado();
    assert_eq!(est.version, "9.9.9");
    let v = serde_json::to_value(&est).unwrap();
    let mut claves: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    claves.sort();
    // `motivoSistemaNoDisponible` sólo sale cuando hay motivo (aquí, sin almacén de claves del sistema, sí lo hay).
    let mut esperadas = vec![
        "accesoSistemaDisponible",
        "desbloqueado",
        "esperaIntento",
        "inicializado",
        "modoAcceso",
        "motivoSistemaNoDisponible",
        "rutaDatos",
        "sesion",
        "version",
    ];
    if est.motivo_sistema_no_disponible.is_none() {
        esperadas.retain(|c| *c != "motivoSistemaNoDisponible");
    }
    assert_eq!(claves, esperadas);
}

#[test]
fn cerrar_deja_todo_guardado_y_es_repetible() {
    let mut e = con_primer_uso();
    e.s()
        .guardar_ajustes(&aj(json!({"bloqueoMinutos": 77})))
        .unwrap();
    e.s().bloqueo(Some("cierre del programa"), true).unwrap();
    e.s().bloqueo(Some("cierre del programa"), true).unwrap();
    e.reabrir();
    e.s().desbloqueo(PASS).unwrap();
    assert_eq!(e.s().leer_ajustes().unwrap().bloqueo_minutos, 77.0);
}

fn norm(v: serde_json::Value) -> serde_json::Value {
    serde_json::to_value(serde_json::from_value::<ConfigImpresion>(v).unwrap()).unwrap()
}
fn norm_rollo(v: serde_json::Value) -> serde_json::Value {
    let mut c = norm(serde_json::to_value(ajustes_por_defecto_impresion()).unwrap());
    c["rollo"] = v;
    norm(c)["rollo"].clone()
}
fn ajustes_por_defecto_impresion() -> ConfigImpresion {
    crate::sistema::ajustes::ajustes_por_defecto()
        .impresion_etiquetas
        .unwrap()
}

#[test]
fn impresion_de_etiquetas_se_guarda_por_farmacia_se_valida_y_lo_invalido_no_cambia_nada() {
    let mut e = con_primer_uso();
    let por = serde_json::to_value(e.s().leer_ajustes().unwrap().impresion_etiquetas).unwrap();
    assert_eq!(por["modo"], "rollo");
    assert_eq!(
        por["rollo"],
        norm_rollo(json!({ "anchoMm": 100, "altoMm": 150 }))
    );
    let mut nueva = por.clone();
    nueva["modo"] = json!("hoja");
    nueva["hoja"]["primeraLibre"] = json!({ "fila": 3, "columna": 2 });
    nueva["ajustable"] = json!({ "escalaPct": 95, "dxMm": 1.5, "dyMm": -2 });
    // Los números vuelven como f64 (95.0): se compara con la configuración ya leída por el tipo del contrato.
    let nueva = norm(nueva);
    let g = e
        .s()
        .guardar_ajustes(&aj(json!({ "impresionEtiquetas": nueva })))
        .unwrap();
    assert_eq!(serde_json::to_value(g.impresion_etiquetas).unwrap(), nueva);
    let mut columnas = nueva.clone();
    columnas["hoja"]["columnas"] = json!(4);
    let mut escala = nueva.clone();
    escala["ajustable"] = json!({ "escalaPct": 300, "dxMm": 0, "dyMm": 0 });
    let mut modo = nueva.clone();
    modo["modo"] = json!("otro");
    for mala in [columnas, escala, modo] {
        // Lo que no deserializa lo rechaza la lectura del argumento (ARGUMENTOS); lo demás, la validación.
        if let Ok(a) =
            serde_json::from_value::<AjustesParciales>(json!({ "impresionEtiquetas": mala }))
        {
            mal(e.s().guardar_ajustes(&a), "AJUSTE_INVALIDO");
        }
    }
    assert_eq!(
        serde_json::to_value(e.s().leer_ajustes().unwrap().impresion_etiquetas).unwrap(),
        nueva,
        "lo inválido no cambia nada"
    );
}

#[test]
fn contexto_persistir_guarda_y_auditar_sin_base_falla() {
    let mut e = con_primer_uso();
    assert_eq!(e.reloj.to_rfc3339(), "2026-11-02T09:00:00+00:00");
    e.s()
        .bd()
        .unwrap()
        .exec("INSERT INTO ajuste(clave,valor) VALUES ('prueba','1')")
        .unwrap();
    e.s().persistir();
    e.s().bloqueo(None, false).unwrap();
    let err = e
        .s()
        .auditar(DatosAuditoria::new("x", "y"), None)
        .unwrap_err();
    assert!(
        err.mensaje.to_lowercase().contains("bloquead"),
        "{}",
        err.mensaje
    );
    e.reabrir();
    e.s().desbloqueo(PASS).unwrap();
    let v: String = e
        .s()
        .bd()
        .unwrap()
        .query_row("SELECT valor FROM ajuste WHERE clave = 'prueba'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(v, "1");
}

/// En el TS: «fichero principal dañado con copia buena: error con código propio y desbloquearConCopia con aviso». En el
/// diseño SQLCipher no hay `spd.datos.bak` (las copias van a la carpeta de copias y se restauran desde Ajustes), así
/// que lo que se conserva es: un fichero dañado da un error claro, nunca abre a medias, no cuenta como fallo de
/// contraseña y la contraseña equivocada sigue siendo CONTRASENA_INCORRECTA.
#[test]
fn fichero_principal_danado_error_claro_sin_abrir_a_medias_ni_contar_como_fallo_de_contrasena() {
    let mut e = con_primer_uso();
    e.reabrir();
    let p = e.ruta.join("spd.db");
    let b = fs::read(&p).unwrap();
    fs::write(&p, &b[..b.len() - 30]).unwrap();
    let r = e.s().desbloqueo(PASS);
    assert_eq!(codigo(r), "FICHERO_CORRUPTO");
    let s = e.s().estado();
    assert!(!s.desbloqueado);
    assert_eq!(s.espera_intento, 0.0, "no es un fallo de contraseña");
    // Con la contraseña equivocada el código es el de siempre (la llave no se abre).
    assert_eq!(
        codigo(e.s().desbloqueo("mi-contraseña-equivocada")),
        "CONTRASENA_INCORRECTA"
    );
    assert!(!e.s().estado().desbloqueado);
}

#[test]
fn fichero_ajeno_o_basura_en_la_carpeta_error_claro_nunca_excepcion() {
    let mut e = entorno();
    fs::write(e.ruta.join("spd.db"), b"esto no es un fichero de SPD").unwrap();
    fs::write(e.ruta.join("spd.llave"), b"esto tampoco").unwrap();
    let s = e.s().estado();
    assert!(s.inicializado);
    assert_eq!(codigo(e.s().desbloqueo(PASS)), "FICHERO_CORRUPTO");
    assert_eq!(codigo(e.s().primer_uso(&primer_uso())), "YA_INICIALIZADO");
    assert_eq!(
        fs::read(e.ruta.join("spd.db")).unwrap(),
        b"esto no es un fichero de SPD",
        "no se pisa"
    );
}

// ───────────────────────────── correcciones-funcionales.test.ts ─────────────────────────────

#[test]
fn c5_primer_uso_cambio_de_contrasena_y_recuperacion_aplican_la_misma_politica() {
    let mut e = entorno();
    for mala in ["12345678", "abcdefgh", "qwertyuiop", "contraseña-larga"] {
        let mut p = primer_uso();
        p.contrasena = Some(mala.into());
        mal(e.s().primer_uso(&p), "CONTRASENA_DEBIL");
    }
    let clave = e.s().primer_uso(&primer_uso()).unwrap().clave_recuperacion;
    for mala in ["12345678", "qwertyuiop"] {
        mal(e.s().cambiar_contrasena(PASS, mala), "CONTRASENA_DEBIL");
        e.avanzar_ms(2000);
    }
    e.s().cambiar_contrasena(PASS, "Otra-Contraseña-9").unwrap();
    e.s().bloqueo(None, false).unwrap();
    for mala in ["12345678", "qwertyuiop"] {
        mal(e.s().recuperacion(&clave, Some(mala)), "CONTRASENA_DEBIL");
    }
}

#[test]
fn c10_un_usuario_nuevo_con_iniciales_ya_usadas_avisa_sin_bloquear() {
    let mut e = con_primer_uso();
    let u1 = e
        .s()
        .crear_usuario(&nuevo(
            "Marta Echevarría",
            "me",
            RolUsuario::Tecnico,
            "1357",
        ))
        .unwrap();
    assert_eq!(
        (
            u1.usuario.nombre.as_str(),
            u1.usuario.iniciales.as_str(),
            u1.usuario.rol
        ),
        ("Marta Echevarría", "ME", RolUsuario::Tecnico)
    );
    let avisos = u1.avisos.unwrap_or_default();
    assert!(
        avisos
            .first()
            .is_some_and(|a| a.contains("iniciales «ME» ya las usa Marta Etxeberria")),
        "{avisos:?}"
    );
    let u2 = e
        .s()
        .crear_usuario(&nuevo("Pedro Gil", "PG", RolUsuario::Tecnico, "2468"))
        .unwrap();
    assert_eq!(u2.avisos, None);
    assert_eq!(e.s().listar_usuarios().unwrap().len(), 3);
}

#[test]
fn c14_la_carpeta_de_copias_tiene_que_ser_absoluta_existir_y_poder_escribirse_el_bloqueo_acepta_0_a_240(
) {
    let mut e = con_primer_uso();
    fs::write(e.ruta.join("fichero"), "x").unwrap();
    let carpeta = e.ruta.join("copias-elegidas");
    fs::create_dir_all(&carpeta).unwrap();
    for mala in [
        e.ruta.join("no-existe").display().to_string(),
        e.ruta.join("fichero").display().to_string(),
        "relativa/copias".into(),
        "..\\copias".into(),
        e.ruta.join("fichero").join("dentro").display().to_string(),
    ] {
        let err = mal(
            e.s().guardar_ajustes(&aj(json!({ "carpetaCopias": mala }))),
            "AJUSTE_INVALIDO",
        );
        assert!(err.mensaje.contains("no sirve"), "{mala}: {}", err.mensaje);
    }
    assert_eq!(
        e.s().leer_ajustes().unwrap().carpeta_copias,
        None,
        "no se guardó nada"
    );
    let c = carpeta.display().to_string();
    assert_eq!(
        e.s()
            .guardar_ajustes(&aj(json!({ "carpetaCopias": c })))
            .unwrap()
            .carpeta_copias
            .as_deref(),
        Some(c.as_str())
    );
    assert_eq!(
        fs::read_dir(&carpeta).unwrap().count(),
        0,
        "la comprobación de escritura no deja rastro"
    );
    // vaciar la carpeta sí se permite
    assert_eq!(
        e.s()
            .guardar_ajustes(&aj(json!({ "carpetaCopias": "" })))
            .unwrap()
            .carpeta_copias,
        None
    );
    for bien in [0, 1, 240] {
        assert_eq!(
            e.s()
                .guardar_ajustes(&aj(json!({ "bloqueoMinutos": bien })))
                .unwrap()
                .bloqueo_minutos,
            f64::from(bien)
        );
    }
    for malo in [json!(-1), json!(241), json!(1.5)] {
        assert!(e
            .s()
            .guardar_ajustes(&aj(json!({ "bloqueoMinutos": malo })))
            .is_err());
    }
    // '5' (texto) no llega: lo rechaza la lectura del argumento.
    assert!(serde_json::from_value::<AjustesParciales>(json!({ "bloqueoMinutos": "5" })).is_err());
}

// ───────────────────────────── endurecimiento.test.ts ─────────────────────────────

fn con_carpeta_y_sesion() -> (Entorno, String) {
    let mut e = entorno();
    let clave = e.s().primer_uso(&primer_uso()).unwrap().clave_recuperacion;
    let c = e.ruta.join("copias");
    fs::create_dir_all(&c).unwrap();
    e.s()
        .guardar_ajustes(&aj(json!({"carpetaCopias": c.display().to_string()})))
        .unwrap();
    (e, clave)
}

#[test]
fn cambiar_la_contrasena_rota_la_clave_de_datos_la_clave_de_recuperacion_de_antes_ya_no_abre() {
    let (mut e, clave_vieja) = con_carpeta_y_sesion();
    let r = e
        .s()
        .cambiar_contrasena(PASS, "mi-contraseña-NUEVA-9")
        .unwrap();
    assert_ne!(r.clave_recuperacion, clave_vieja);
    e.s().bloqueo(None, false).unwrap();
    // Ni la contraseña ni la clave de recuperación de antes abren.
    mal(e.s().desbloqueo(PASS), "CONTRASENA_INCORRECTA");
    e.avanzar_ms(600_000);
    assert_ne!(
        codigo(e.s().recuperacion(&clave_vieja, Some("otra-contraseña-77"))),
        "SIN_ERROR"
    );
    e.avanzar_ms(600_000);
    // La clave nueva recupera de verdad.
    e.s()
        .recuperacion(&r.clave_recuperacion, Some("otra-contraseña-77"))
        .unwrap();
    e.s().bloqueo(None, false).unwrap();
    e.avanzar_ms(600_000);
    e.s().desbloqueo("otra-contraseña-77").unwrap();
}

#[test]
fn copia_anterior_al_cambio_se_restaura_con_su_clave_queda_auditada_y_recifrada_con_la_clave_actual(
) {
    let (mut e, clave_vieja) = con_carpeta_y_sesion();
    e.s()
        .crear_usuario(&nuevo("Ana", "A", RolUsuario::Tecnico, "1111"))
        .unwrap();
    e.s().crear_copia().unwrap();
    let nombre = e.s().listar_copias().unwrap()[0].nombre.clone();
    let r = e
        .s()
        .cambiar_contrasena(PASS, "mi-contraseña-NUEVA-9")
        .unwrap();
    e.avanzar_ms(60_000);
    let res = e
        .s()
        .restaurar_copia(&nombre, "mi-contraseña-NUEVA-9", Some(&clave_vieja))
        .unwrap();
    assert!(
        res.aviso.to_lowercase().contains("restaurada"),
        "{}",
        res.aviso
    );
    let titular = e.s().listar_usuarios().unwrap()[0].id;
    e.s().iniciar_sesion(titular as f64, Some(PIN)).unwrap();
    let aud = e
        .s()
        .listar_auditoria(&FiltroAuditoria {
            entidad: Some("copia".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(aud.iter().any(|a| a
        .motivo
        .as_deref()
        .unwrap_or("")
        .contains("otra clave de datos")));
    // Tras restaurar mandan la contraseña y la clave de recuperación ACTUALES.
    e.reabrir();
    e.s().desbloqueo("mi-contraseña-NUEVA-9").unwrap();
    e.reabrir();
    assert_ne!(
        codigo(e.s().recuperacion(&clave_vieja, Some("otra-contraseña-77"))),
        "SIN_ERROR"
    );
    e.avanzar_ms(600_000);
    e.s()
        .recuperacion(&r.clave_recuperacion, Some("otra-contraseña-77"))
        .unwrap();
}

#[test]
fn marcha_atras_poner_datos_antiguos_avisa_al_desbloquear_queda_auditado_y_se_avisa_una_vez() {
    let (mut e, _) = con_carpeta_y_sesion();
    e.reabrir();
    let viejo_db = fs::read(e.ruta.join("spd.db")).unwrap();
    let viejo_llave = fs::read(e.ruta.join("spd.llave")).unwrap();
    e.s().desbloqueo(PASS).unwrap();
    let titular = e.s().listar_usuarios().unwrap()[0].id;
    e.s().iniciar_sesion(titular as f64, Some(PIN)).unwrap();
    e.s()
        .crear_usuario(&nuevo("Ana", "A", RolUsuario::Tecnico, "1111"))
        .unwrap();
    e.reabrir();
    assert!(e.existe("spd.estado"));
    // sin manipular: sin aviso
    let est = e.s().desbloqueo(PASS).unwrap().estado;
    assert_eq!(est.aviso_seguridad, None);
    e.reabrir();
    // alguien pone el fichero viejo
    fs::write(e.ruta.join("spd.db"), &viejo_db).unwrap();
    fs::write(e.ruta.join("spd.llave"), &viejo_llave).unwrap();
    e.avanzar_ms(600_000);
    let est = e.s().desbloqueo(PASS).unwrap().estado;
    assert!(
        est.aviso_seguridad
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .contains("más antiguos"),
        "{est:?}"
    );
    e.s().iniciar_sesion(titular as f64, Some(PIN)).unwrap();
    assert!(e
        .s()
        .listar_auditoria(&FiltroAuditoria {
            entidad: Some("sistema".into()),
            ..Default::default()
        })
        .unwrap()
        .iter()
        .any(|a| a.accion == "alerta_seguridad"));
    // se avisa una vez: el siguiente desbloqueo ya no
    e.reabrir();
    e.avanzar_ms(600_000);
    assert_eq!(e.s().desbloqueo(PASS).unwrap().estado.aviso_seguridad, None);
}

#[test]
fn marcha_atras_el_fichero_de_estado_manipulado_se_detecta_y_una_restauracion_desde_ajustes_no_avisa(
) {
    let (mut e, _) = con_carpeta_y_sesion();
    e.s()
        .crear_usuario(&nuevo("Ana", "A", RolUsuario::Tecnico, "1111"))
        .unwrap();
    e.s().crear_copia().unwrap();
    let nombre = e.s().listar_copias().unwrap()[0].nombre.clone();
    e.avanzar_ms(60_000);
    e.s()
        .crear_usuario(&nuevo("Berta", "B", RolUsuario::Tecnico, "2222"))
        .unwrap();
    e.avanzar_ms(60_000);
    e.s().restaurar_copia(&nombre, PASS, None).unwrap();
    e.reabrir();
    e.avanzar_ms(600_000);
    assert_eq!(
        e.s().desbloqueo(PASS).unwrap().estado.aviso_seguridad,
        None,
        "restauración legítima: sin falsa alarma"
    );
    e.reabrir();
    let ruta = e.ruta.join("spd.estado");
    let mut j: serde_json::Value = serde_json::from_slice(&fs::read(&ruta).unwrap()).unwrap();
    j["contador"] = 1.into(); // intenta «rebajar» el contador sin la clave
    fs::write(&ruta, serde_json::to_vec(&j).unwrap()).unwrap();
    e.avanzar_ms(600_000);
    let aviso = e.s().desbloqueo(PASS).unwrap().estado.aviso_seguridad;
    assert!(
        aviso.as_deref().unwrap_or("").contains("fichero de estado"),
        "{aviso:?}"
    );
}

// ───────────────────────────── copias-restauracion.test.ts ─────────────────────────────

/// En el TS la prueba seguía con «una de esquema anterior (v0) se restaura y se migra»: el diseño SQLCipher no tiene
/// bases antiguas que migrar (una base sin esquema se rechaza como dañada), así que esa mitad no aplica.
#[test]
fn compatibilidad_una_copia_de_un_esquema_posterior_se_rechaza_con_aviso_y_no_cambia_nada() {
    let (mut e, _) = con_carpeta_y_sesion();
    let carpeta = e.ruta.join("copias");
    e.s().crear_copia().unwrap();
    let primera = e.s().listar_copias().unwrap()[0].nombre.clone();
    // Ficha de una versión más nueva.
    let ficha = carpeta.join(format!("{primera}.json"));
    let mut j: serde_json::Value = serde_json::from_slice(&fs::read(&ficha).unwrap()).unwrap();
    j["esquema"] = (crate::bd::version_esquema() + 5).into();
    fs::write(&ficha, serde_json::to_vec(&j).unwrap()).unwrap();
    let l = e.s().listar_copias().unwrap();
    let futura = l.iter().find(|c| c.nombre == primera).unwrap();
    assert!(!futura.restaurable);
    assert!(futura
        .aviso_restauracion
        .as_deref()
        .unwrap_or("")
        .contains("más nueva"));
    mal(
        e.s().restaurar_copia(&primera, PASS, None),
        "COPIA_MAS_NUEVA",
    );
    // Ficha que miente (dice esquema 1) pero la base es de la 99: lo caza la apertura de la copia.
    e.avanzar_ms(60_000);
    e.s()
        .bd()
        .unwrap()
        .exec("PRAGMA user_version = 99;")
        .unwrap();
    e.s().crear_copia().unwrap();
    let actual = crate::bd::version_esquema();
    e.s()
        .bd()
        .unwrap()
        .exec(&format!("PRAGMA user_version = {actual};"))
        .unwrap();
    let mentirosa = e
        .s()
        .listar_copias()
        .unwrap()
        .into_iter()
        .map(|c| c.nombre)
        .find(|n| *n != primera)
        .unwrap();
    let ficha = carpeta.join(format!("{mentirosa}.json"));
    let mut j: serde_json::Value = serde_json::from_slice(&fs::read(&ficha).unwrap()).unwrap();
    j["esquema"] = 1.into();
    fs::write(&ficha, serde_json::to_vec(&j).unwrap()).unwrap();
    mal(
        e.s().restaurar_copia(&mentirosa, PASS, None),
        "COPIA_MAS_NUEVA",
    );
    assert_eq!(e.s().listar_usuarios().unwrap().len(), 1, "nada cambió");
}

#[test]
fn la_misma_copia_en_las_dos_carpetas_sale_una_sola_vez() {
    let (mut e, _) = con_carpeta_y_sesion();
    let otra = e.ruta.join("elegida");
    fs::create_dir_all(&otra).unwrap();
    e.s().crear_copia().unwrap();
    for f in fs::read_dir(e.ruta.join("copias")).unwrap().flatten() {
        fs::copy(f.path(), otra.join(f.file_name())).unwrap();
    }
    e.s()
        .guardar_ajustes(&aj(json!({"carpetaCopias": otra.display().to_string()})))
        .unwrap();
    assert_eq!(e.s().listar_copias().unwrap().len(), 1);
}
