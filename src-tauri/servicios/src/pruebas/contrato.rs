//! Contrato (api.ts): ida y vuelta de los tipos más usados con JSON escrito a mano en el formato del TS.
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use crate::contrato::*;
use crate::error::{ErrorSpd, ResultadoSpd};

/// Lee `texto` como `T`, lo vuelve a escribir y exige el MISMO JSON (también el orden de las claves y `1` frente a `1.0`).
fn ida_y_vuelta<T: Serialize + DeserializeOwned>(texto: &str) -> T {
    let valor: T = serde_json::from_str(texto).unwrap_or_else(|e| panic!("no se lee {texto}: {e}"));
    let compacto = serde_json::to_string(&serde_json::from_str::<Value>(texto).unwrap()).unwrap();
    assert_eq!(serde_json::to_string(&valor).unwrap(), compacto);
    valor
}

#[test]
fn resultado_ok_y_fallo_como_el_ts() {
    let r: ResultadoSpd<UsuarioPublico> = Ok(UsuarioPublico {
        id: 3,
        nombre: "Ana".into(),
        iniciales: "AN".into(),
        rol: RolUsuario::Farmaceutico,
    });
    assert_eq!(
        serde_json::to_string(&a_resultado(r)).unwrap(),
        r#"{"ok":true,"datos":{"id":3,"nombre":"Ana","iniciales":"AN","rol":"farmaceutico"}}"#
    );
    let f: ResultadoSpd<()> = Err(ErrorSpd::new(
        "Tu rol no permite hacer esto.",
        "SIN_PERMISO",
    ));
    assert_eq!(
        a_resultado(f),
        json!({"ok": false, "error": "Tu rol no permite hacer esto.", "codigo": "SIN_PERMISO"})
    );
    // Sin código, `codigo` no aparece (como `fallo(error)`).
    let sin: ResultadoSpd<()> = Err(ErrorSpd::new("x", ""));
    assert_eq!(
        serde_json::to_string(&a_resultado(sin)).unwrap(),
        r#"{"ok":false,"error":"x"}"#
    );
    // `null` como datos (cerrarSesion, revocarDocumento).
    assert_eq!(
        a_resultado::<()>(Ok(())),
        json!({"ok": true, "datos": null})
    );
    assert_eq!(
        a_resultado::<Option<String>>(Ok(None)),
        json!({"ok": true, "datos": null})
    );
}

#[test]
fn enumeraciones_con_el_literal_exacto() {
    for (v, t) in [
        (RolUsuario::Titular, "titular"),
        (RolUsuario::Farmaceutico, "farmaceutico"),
        (RolUsuario::Tecnico, "tecnico"),
        (RolUsuario::Administrativo, "administrativo"),
    ] {
        assert_eq!(serde_json::to_value(v).unwrap(), json!(t));
        assert_eq!(RolUsuario::desde_str(t), Some(v));
        assert_eq!(v.como_str(), t);
    }
    assert_eq!(
        serde_json::to_value(OrigenCopia::AntesCambioAcceso).unwrap(),
        json!("antes_cambio_acceso")
    );
    assert_eq!(
        serde_json::to_value(EstadoEnvase::EnUso).unwrap(),
        json!("en_uso")
    );
    assert_eq!(
        serde_json::to_value(PatronPauta::CadaNDias).unwrap(),
        json!("cada_n_dias")
    );
    assert_eq!(serde_json::to_value(Sexo::M).unwrap(), json!("M"));
    assert_eq!(
        serde_json::to_value(CalidadFirmante::GuardadorDeHecho).unwrap(),
        json!("guardador_de_hecho")
    );
    assert_eq!(
        serde_json::to_value(OrigenDocumentoDto::GestionadoSinFirma).unwrap(),
        json!("gestionado_sin_firma")
    );
    assert_eq!(
        serde_json::to_value(EstadoBusquedaActualizacion::SinInstalador).unwrap(),
        json!("sin_instalador")
    );
    assert_eq!(
        serde_json::to_value(FiltroEstadoPaciente::Todos).unwrap(),
        json!("todos")
    );
    assert_eq!(
        serde_json::to_value(FiltroEstadoPreparacion::Todas).unwrap(),
        json!("todas")
    );
    assert_eq!(
        serde_json::to_value(Simbologia::Qrcode).unwrap(),
        json!("qrcode")
    );
    // Un literal que no existe no entra.
    assert!(serde_json::from_value::<RolUsuario>(json!("Titular")).is_err());
    assert!(serde_json::from_value::<EstadoPaciente>(json!("todos")).is_err());
}

#[test]
fn estado_sistema_con_y_sin_aviso() {
    ida_y_vuelta::<EstadoSistema>(
        r#"{"inicializado":false,"desbloqueado":false,"sesion":null,"version":"1.0.5","rutaDatos":"C:\\SPD","esperaIntento":0,"modoAcceso":null,"accesoSistemaDisponible":false,"motivoSistemaNoDisponible":"Sólo en Windows."}"#,
    );
    let e = ida_y_vuelta::<EstadoSistema>(
        r#"{"inicializado":true,"desbloqueado":true,"sesion":{"id":1,"nombre":"Titular","iniciales":"TI","rol":"titular"},"version":"1.0.5","avisoSeguridad":"Posible copia antigua.","rutaDatos":"/d","esperaIntento":2.5,"modoAcceso":"contrasena","accesoSistemaDisponible":true}"#,
    );
    assert_eq!(e.modo_acceso, Some(ModoAcceso::Contrasena));
    let c = ida_y_vuelta::<EstadoSistemaConAviso>(
        r#"{"inicializado":true,"desbloqueado":true,"sesion":null,"version":"1.0.5","rutaDatos":"/d","esperaIntento":0,"modoAcceso":"sistema","accesoSistemaDisponible":true,"aviso":"Se restauró la copia."}"#,
    );
    assert_eq!(c.aviso, "Se restauró la copia.");
    let u = ida_y_vuelta::<UsuarioCreado>(
        r#"{"id":5,"nombre":"Ana","iniciales":"AN","rol":"tecnico","avisos":["Mismas iniciales que otro usuario."]}"#,
    );
    assert_eq!(u.usuario.id, 5);
    ida_y_vuelta::<UsuarioCreado>(r#"{"id":5,"nombre":"Ana","iniciales":"AN","rol":"tecnico"}"#);
}

#[test]
fn paciente_dto_sale_con_null_y_admite_ausente() {
    let p = ida_y_vuelta::<PacienteDto>(
        r#"{"id":7,"idPublico":"b1c2","nombre":"Rosa","apellido1":"Pérez","apellido2":null,"fechaNacimiento":"1940-02-03","sexo":"M","dniNie":null,"cipAutonomico":null,"cipSns":null,"nass":null,"tsiCcaa":null,"aseguradora":null,"direccion":null,"codigoPostal":null,"municipio":null,"telefono":null,"telefono2":null,"email":null,"centroId":2,"planta":"1","habitacion":"12B","necesitaBraille":false,"letraGrande":true,"estado":"activo","motivoEstado":null,"altaEn":"2026-10-01","bajaEn":null,"proximaRevision":null,"notas":null}"#,
    );
    assert_eq!(p.centro_id, Some(2));
    // Un `x?: T | null` puede faltar: se lee como None (y sale `null`).
    let corto: PacienteDto = serde_json::from_value(json!({
        "id": 1, "idPublico": "a", "nombre": "N", "apellido1": "A", "necesitaBraille": false, "letraGrande": false,
        "estado": "baja", "altaEn": "2026-01-01"
    }))
    .unwrap();
    assert_eq!(corto.apellido2, None);
    assert_eq!(
        serde_json::to_value(&corto).unwrap()["apellido2"],
        Value::Null
    );
    // Con avisos al guardar.
    let mut con = corto.clone();
    con.avisos = Some(vec!["Posible duplicado.".into()]);
    assert_eq!(
        serde_json::to_value(&con).unwrap()["avisos"],
        json!(["Posible duplicado."])
    );
    assert!(serde_json::to_value(&corto)
        .unwrap()
        .get("avisos")
        .is_none());
}

#[test]
fn nuevo_paciente_de_la_interfaz() {
    let n: NuevoPaciente = serde_json::from_str(
        r#"{"nombre":"Rosa","apellido1":"Pérez","apellido2":null,"centroId":2.5,"necesitaBraille":false,"letraGrande":false}"#,
    )
    .unwrap();
    // Un número que el servicio valida llega como f64: el 2,5 recibe su mensaje en el servicio, no un error de lectura.
    assert_eq!(n.centro_id, Some(2.5));
    assert_eq!(n.id, None);
    assert_eq!(n.apellido2, None);
    let n2: NuevoPaciente = serde_json::from_str(
        r#"{"id":4,"nombre":"R","apellido1":"P","necesitaBraille":true,"letraGrande":false}"#,
    )
    .unwrap();
    assert_eq!(n2.id, Some(4.0));
    assert_eq!(serde_json::to_value(&n2).unwrap()["id"], json!(4));
}

#[test]
fn pauta_con_numeros_como_js() {
    let p = ida_y_vuelta::<PautaDto>(
        r#"{"id":12,"version":2,"vigenteDesde":"2026-11-01","vigenteHasta":null,"patron":"dias_semana","diasSemana":[1,3,5],"instrucciones":"en ayunas","origen":"receta","origenDetalle":null,"dosis":[{"momentoId":1,"unidades":0.5},{"momentoId":3,"unidades":1}]}"#,
    );
    assert_eq!(p.dosis[0].unidades, 0.5);
    // La que manda la interfaz: sin id ni versión, ni campos de otros patrones.
    ida_y_vuelta::<PautaDto>(
        r#"{"vigenteDesde":"2026-11-01","vigenteHasta":null,"patron":"ciclo","cicloOn":21,"cicloOff":7,"fechaAncla":"2026-11-01","instrucciones":null,"origen":"informe_medico","origenDetalle":"Dr. X","dosis":[{"momentoId":2,"unidades":0.25}]}"#,
    );
}

#[test]
fn tratamiento_y_envase() {
    ida_y_vuelta::<TratamientoDto>(
        r#"{"id":3,"pacienteId":7,"principioActivo":"metformina","dosisTexto":"850 mg","cnPreferente":null,"indicacion":null,"emblistable":true,"motivoNoEmblistable":null,"notaFarmaceutico":null,"creadoEn":"2026-10-01 10:00:00","finalizadoEn":null,"motivoFin":null,"pautas":[],"pautaVigenteTexto":"1 desayuno, a diario","coberturaDias":null,"medicamento":null,"avisos":[]}"#,
    );
    ida_y_vuelta::<EnvaseDto>(
        r#"{"id":9,"pacienteId":7,"tratamientoId":null,"cn":"654321","medicamentoNombre":"Metformina 850","lote":"L1","caducidad":"2027-04-30","numeroSerie":null,"origenLectura":"datamatrix","unidadesInicio":60,"unidadesRestantes":59.5,"estado":"en_uso","recibidoEn":"2026-10-01 10:00:00","caducaPronto":false,"caducada":false}"#,
    );
    let e: EntradaEnvaseParams = serde_json::from_str(
        r#"{"pacienteId":7,"tratamientoId":null,"cn":"654321","lote":"L1","unidades":30}"#,
    )
    .unwrap();
    assert_eq!(e.tratamiento_id, None);
    assert_eq!(e.unidades, Some(30.0));
    assert_eq!(e.confirmar_duplicado, None);
}

#[test]
fn medicamento_y_su_parcial_distinguen_ausente_de_null() {
    ida_y_vuelta::<MedicamentoDto>(
        r#"{"cn":"654321","nombre":"Metformina 850","nregistro":null,"principiosActivos":"metformina 850 mg","laboratorio":null,"formaFarmaceutica":"comprimido","unidadesEnvase":60,"receta":true,"estupefaciente":false,"psicotropo":false,"descripcionFisica":null,"color":null,"forma":null,"marcasGrabado":null,"ranurado":null,"descripcionEstado":"sin_datos","spdAptitud":null,"spdMotivo":null,"urlFichaTecnica":null,"urlProspecto":null,"creadoManual":false,"atc":null,"atcNiveles":null,"atcOrigen":null,"atcEstado":"sin_datos","atcConfirmadoEn":null}"#,
    );
    ida_y_vuelta::<MedicamentoDto>(
        r#"{"cn":"600001","nombre":"Amoxicilina Ejemplo","nregistro":null,"principiosActivos":null,"laboratorio":null,"formaFarmaceutica":null,"unidadesEnvase":null,"receta":null,"estupefaciente":false,"psicotropo":false,"descripcionFisica":null,"color":null,"forma":null,"marcasGrabado":null,"ranurado":null,"descripcionEstado":"sin_datos","spdAptitud":null,"spdMotivo":null,"urlFichaTecnica":null,"urlProspecto":null,"creadoManual":true,"atc":"J01CA04","atcNiveles":[{"codigo":"J01C","nombre":"Grupo de prueba","nivel":3},{"codigo":"J01CA04","nombre":null,"nivel":null}],"atcOrigen":"cima","atcEstado":"propuesta","atcConfirmadoEn":null}"#,
    );
    // Un DTO antiguo, sin los campos ATC, se lee como «sin ATC».
    let viejo: MedicamentoDto = serde_json::from_str(
        r#"{"cn":"654321","nombre":"X","estupefaciente":false,"psicotropo":false,"descripcionEstado":"sin_datos","creadoManual":false}"#,
    )
    .unwrap();
    assert_eq!(viejo.atc_estado, DescripcionEstado::SinDatos);
    assert_eq!(viejo.atc, None);
    let m: MedicamentoParcial = serde_json::from_str(
        r#"{"cn":"654321","nombre":"X","color":null,"forma":"redondo","spdAptitud":"no_apto"}"#,
    )
    .unwrap();
    assert_eq!(m.color, Some(None), "null = borrar");
    assert_eq!(m.forma, Some(Some("redondo".into())));
    assert_eq!(m.laboratorio, None, "ausente = no tocar");
    assert_eq!(m.spd_aptitud, Some(Some(SpdAptitud::NoApto)));
    assert_eq!(
        serde_json::to_string(&m).unwrap(),
        r#"{"cn":"654321","nombre":"X","color":null,"forma":"redondo","spdAptitud":"no_apto"}"#
    );
}

#[test]
fn ajustes_parciales_distinguen_ausente_de_null() {
    let a: AjustesParciales =
        serde_json::from_str(r#"{"impresoraEtiquetas":null,"carpetaCopias":"D:\\copias","diasValidezSpd":21,"motivo":"Residencia"}"#)
            .unwrap();
    assert_eq!(a.impresora_etiquetas, Some(None));
    assert_eq!(a.impresora_documentos, None);
    assert_eq!(a.carpeta_copias, Some(Some("D:\\copias".into())));
    assert_eq!(a.dias_validez_spd, Some(21.0));
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        r#"{"diasValidezSpd":21,"impresoraEtiquetas":null,"carpetaCopias":"D:\\copias","motivo":"Residencia"}"#
    );
    let u: AjustesParciales = serde_json::from_str(r#"{"usuarioPredeterminadoId":null}"#).unwrap();
    assert_eq!(u.usuario_predeterminado_id, Some(None));
    // `impresionEtiquetas` llega crudo: lo valida el dominio con sus mensajes.
    let i: AjustesParciales =
        serde_json::from_str(r#"{"impresionEtiquetas":{"modo":"rarisimo"}}"#).unwrap();
    assert_eq!(i.impresion_etiquetas, Some(json!({"modo":"rarisimo"})));
}

#[test]
fn respuesta_cima_aptitud_ausente_o_null() {
    let sin_red =
        ida_y_vuelta::<RespuestaCima>(r#"{"disponible":false,"aviso":"Sin conexión con CIMA."}"#);
    assert_eq!(sin_red.aptitud, None);
    let con_null: RespuestaCima =
        serde_json::from_str(r#"{"disponible":true,"aptitud":null}"#).unwrap();
    assert_eq!(con_null.aptitud, Some(None));
    assert_eq!(
        serde_json::to_string(&con_null).unwrap(),
        r#"{"disponible":true,"aptitud":null}"#
    );
}

#[test]
fn evaluacion_extiende_el_resultado_del_dominio() {
    let e = ida_y_vuelta::<EvaluacionPreparacion>(
        r#"{"ok":false,"bloqueos":[{"codigo":"SIN_ENVASE","texto":"Falta caja."}],"avisos":[],"paciente":{"id":7,"nombreCompleto":"Pérez, Rosa"},"leyenda":[{"tratamientoId":3,"cn":null,"nombre":"Metformina","abreviatura":"MET","color":"var(--med-1)","letra":"A"}],"alveolos":[{"mapa":0,"fila":0,"columna":0,"fecha":"2026-11-02","momentoId":1,"contenido":[{"tratamientoId":3,"unidades":0.5,"envaseId":9,"lote":"L1"},{"tratamientoId":3,"unidades":0.25}]}]}"#,
    );
    assert_eq!(e.resultado.get("ok"), Some(&json!(false)));
    assert!(
        e.resultado.get("paciente").is_none(),
        "los campos propios no se cuelan en el mapa del dominio"
    );
    let c: CrearPreparacionParams = serde_json::from_str(
        r#"{"pacienteId":7,"desde":"2026-11-02","dias":7,"fechaPreparacion":"2026-11-01","temperatura":21.5,"observaciones":"ok"}"#,
    )
    .unwrap();
    assert_eq!(c.evaluacion.dias, 7.0);
    assert_eq!(c.temperatura, Some(21.5));
    assert_eq!(
        serde_json::to_string(&c).unwrap(),
        r#"{"pacienteId":7,"desde":"2026-11-02","dias":7,"fechaPreparacion":"2026-11-01","temperatura":21.5,"observaciones":"ok"}"#
    );
}

#[test]
fn preparacion_panel_y_documentos() {
    ida_y_vuelta::<PreparacionDto>(
        r#"{"id":1,"idPublico":"uuid","pacienteId":7,"pacienteNombre":"Pérez, Rosa","fechaInicio":"2026-11-02","fechaFin":"2026-11-08","caducidadSpd":"2026-11-15","validezDias":14,"fueraDeEstandar":false,"justificacionValidez":null,"estado":"borrador","preparadoPor":null,"preparadoEn":null,"validadoPor":null,"validadoEn":null,"temperatura":null,"humedad":null,"observaciones":null,"anuladoEn":null,"motivoAnulacion":null,"corrigeA":3,"corrigeAIdPublico":"uuid-3","corregidoPor":null,"corregidoPorIdPublico":null}"#,
    );
    let c = ida_y_vuelta::<OpcionesCorreccion>(
        r#"{"motivo":"Alvéolo mal llenado","confirmarRetirada":true}"#,
    );
    assert_eq!(c.confirmar_retirada, Some(true));
    let sin: OpcionesCorreccion = serde_json::from_str(r#"{"motivo":"x"}"#).unwrap();
    assert_eq!(sin.confirmar_retirada, None);
    ida_y_vuelta::<PanelHoy>(
        r#"{"fecha":"2026-11-02","tareas":[{"tipo":"caducidad","gravedad":"atencion","texto":"Caja que caduca","pacienteId":7,"accion":"envases"},{"tipo":"copias","gravedad":"bloqueo","texto":"Sin copia"}],"cifras":{"pacientesActivos":3,"preparacionesPendientes":1,"cajasQueCaducan":2,"pacientesSinCobertura":0,"fichasIncompletas":4},"copias":{"ultima":null,"atrasada":true,"carpeta":null,"total":0},"agenda":[{"pacienteId":7,"paciente":"Ana López Ruiz","centroId":null,"centro":null,"planta":null,"habitacion":null,"situacion":"pronto","ultimoFin":"2026-11-04","desdeSugerido":"2026-11-05","dias":3,"sinEntregar":false,"coberturaDias":12,"faltaConsentimiento":false}]}"#,
    );
    ida_y_vuelta::<VistaDocumento>(
        r#"{"texto":"…","faltan":["paciente.dniNie"],"imprimibleDefinitivo":false,"hash":"ab","avisos":[],"faltanDetalle":[{"ruta":"paciente.dniNie","entidad":"paciente","campo":"dniNie","etiqueta":"DNI/NIE"}]}"#,
    );
    ida_y_vuelta::<EstadoConsentimientosDto>(
        r#"{"completo":false,"faltan":["info_rgpd"],"desactualizados":[],"revocados":[],"gestionados":["consentimiento_spd"],"exigido":true,"firmados":[{"id":1,"codigo":"consentimiento_spd","version":1,"firmadoEn":"2026-10-01","firmante":"(sin firma individual)","revocado":false,"origen":"gestionado_sin_firma","motivoGestion":"Lo recogió la residencia","registradoPor":"Farma Prueba"}]}"#,
    );
    let f: FirmanteEntrada =
        serde_json::from_str(r#"{"nombre":"Hija","calidad":"representante_legal","contactoId":4}"#)
            .unwrap();
    assert_eq!(f.calidad, CalidadFirmante::RepresentanteLegal);
    assert!(
        serde_json::from_str::<FirmanteEntrada>(r#"{"nombre":"X","calidad":"sin_firma"}"#).is_err()
    );
}

#[test]
fn sistema_copias_y_primer_uso() {
    ida_y_vuelta::<Ajustes>(
        r#"{"diasValidezSpd":14,"validezExtendidaPermitida":false,"exigirConsentimientos":true,"conservacionAniosTrasBaja":2,"bloqueoMinutos":5,"inicioDia":"convencional","rotar180":false,"sentidoTomas":"izquierda_derecha","posicionInicial":"izquierda","lector":{"modo":"teclado","separadorGs":""},"impresoraEtiquetas":null,"impresoraDocumentos":null,"carpetaCopias":null,"pedirPin":true,"pedirUsuarioAlArrancar":true,"usuarioPredeterminadoId":null,"diasPedido":14,"documentoOpcionalSiRecogePaciente":false,"admiteDocumentoExtranjero":true,"tipoBlister":null,"calibracionTarjeta":{},"plantillaEtiqueta":"estandar"}"#,
    );
    ida_y_vuelta::<CopiaDto>(
        r#"{"nombre":"spd-2026.spdcopia","fecha":"2026-11-02T09:00:00.000Z","tamano":40960,"origen":"antes_restaurar","motivo":null,"versionApp":"1.0.5","esquema":3,"restaurable":true,"avisoRestauracion":null}"#,
    );
    let p: PrimerUso = serde_json::from_str(
        r#"{"farmacia":{"nombre":"F","titular":"T"},"titular":{"nombre":"T","iniciales":"TT","pin":"1234"},"sinContrasena":true,"reconoceRiesgoSinContrasena":true,"momentos":[{"nombre":"Desayuno","hora":"08:00"},{"nombre":"Cena"}]}"#,
    )
    .unwrap();
    assert_eq!(p.contrasena, None);
    assert_eq!(p.farmacia.nif, None);
    ida_y_vuelta::<VerificacionAuditoria>(r#"{"ok":true,"entradas":12}"#);
    ida_y_vuelta::<VerificacionAuditoria>(
        r#"{"ok":false,"entradas":12,"primerError":"Entrada 3: cadena rota"}"#,
    );
    let pref: PreferenciasActualizacionesParciales =
        serde_json::from_str(r#"{"versionIgnorada":null}"#).unwrap();
    assert_eq!(pref.version_ignorada, Some(None));
    assert_eq!(pref.comprobar_al_arrancar, None);
}

#[test]
fn numeros_de_salida_se_escriben_como_js() {
    let d = DosisPautaDto {
        momento_id: 1.0,
        unidades: 2.0,
    };
    assert_eq!(
        serde_json::to_string(&d).unwrap(),
        r#"{"momentoId":1,"unidades":2}"#
    );
    let d = DosisPautaDto {
        momento_id: -0.0,
        unidades: 0.1 + 0.2,
    };
    assert_eq!(
        serde_json::to_string(&d).unwrap(),
        r#"{"momentoId":0,"unidades":0.30000000000000004}"#
    );
}
