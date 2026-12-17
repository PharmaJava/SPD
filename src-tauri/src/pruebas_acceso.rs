//! Pruebas que en el TS iban contra el sistema entero (`crearSistema` + `crearClinicaPreparacion`) y que aquí van por
//! el mismo despacho que usa la interfaz (`invocar_en`):
//!  - `tests/sistema.test.ts`: «ningún método lanza» (barrido de todo el contrato con argumentos basura).
//!  - `tests/acceso-sin-contrasena.test.ts`: límite de intentos, otro usuario de Windows, copia sin contraseña en otro
//!    usuario, ida y vuelta de modos, marcha atrás en modo sistema, bloquear, pedir PIN, no pedir usuario al arrancar y
//!    validar con y sin PIN.
//!  - `tests/correcciones-funcionales.test.ts` 15: la copia que se restaura no se rota.
//!
//! El «almacén de claves de Windows» es el doble de `spd_servicios::protector::doble` (el mismo del TS).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use spd_servicios::almacen::OpcionesAlmacen;
use spd_servicios::contexto::sello_auditoria;
use spd_servicios::llave::ParametrosKdf;
use spd_servicios::protector::doble::ProtectorDoble;

use crate::comandos::invocar_en;
use crate::estado::EstadoApp;
use crate::metodos::{self, sistema};

const PASS: &str = "mi-contraseña-farmacia";
const PIN: &str = "4821";
const MOTIVO: &str = "El equipo del mostrador es de uso exclusivo";

/// Carpeta de datos, reloj que se puede adelantar y el programa «abierto» ahora.
struct Entorno {
    _dir: tempfile::TempDir,
    datos: PathBuf,
    copias: PathBuf,
    reloj: Arc<AtomicI64>,
    base: DateTime<Utc>,
    e: EstadoApp,
}

fn abrir_en(
    datos: &Path,
    reloj: &Arc<AtomicI64>,
    base: DateTime<Utc>,
    usuario: Option<&str>,
) -> EstadoApp {
    let mut op = OpcionesAlmacen::new(datos);
    op.kdf = ParametrosKdf { m: 64, t: 1, p: 1 };
    op.sello = Some(Box::new(sello_auditoria));
    op.protector = usuario.map(|u| {
        Arc::new(ProtectorDoble::new(u)) as Arc<dyn spd_servicios::protector::ProtectorClave>
    });
    let r = reloj.clone();
    let ahora = move || base + Duration::milliseconds(r.load(Ordering::SeqCst));
    EstadoApp::con(op, "2.0.0", Box::new(ahora))
}

/// `usuario`: el «usuario de Windows» del almacén de claves (`None` = no hay almacén).
fn entorno_en(usuario: Option<&str>, base: &str) -> Entorno {
    let dir = tempfile::tempdir().unwrap();
    let datos = dir.path().join("datos");
    let copias = dir.path().join("copias-fuera");
    std::fs::create_dir_all(&copias).unwrap();
    let reloj = Arc::new(AtomicI64::new(0));
    let base: DateTime<Utc> = base.parse().unwrap();
    let e = abrir_en(&datos, &reloj, base, usuario);
    Entorno {
        _dir: dir,
        datos,
        copias,
        reloj,
        base,
        e,
    }
}

fn entorno(usuario: Option<&str>) -> Entorno {
    entorno_en(usuario, "2026-11-02T09:00:00Z")
}

impl Entorno {
    fn llamar(&self, metodo: &str, args: Value) -> Value {
        invocar_en(&self.e, &json!(metodo), Some(&args))
    }
    fn ok(&self, metodo: &str, args: Value) -> Value {
        let r = self.llamar(metodo, args);
        assert_eq!(r["ok"], true, "{metodo}: {r}");
        r["datos"].clone()
    }
    fn mal(&self, metodo: &str, args: Value, codigo: &str) -> Value {
        let r = self.llamar(metodo, args);
        assert_eq!(r["ok"], false, "{metodo}: se esperaba un fallo: {r}");
        assert_eq!(r["codigo"], codigo, "{metodo}: {r}");
        r
    }
    fn avanzar(&self, ms: i64) {
        self.reloj.fetch_add(ms, Ordering::SeqCst);
    }
    /// `s.cerrar()`: cerrar el programa SÍ lo cierra todo (también sin contraseña de arranque).
    fn cerrar(&self) {
        sistema::con_sistema(&self.e, |s| s.bloqueo(Some("cierre del programa"), true)).unwrap();
    }
    /// `e.abrir(doble(usuario))`: el programa vuelve a arrancar sobre la misma carpeta.
    fn abrir(&mut self, usuario: Option<&str>) {
        self.cerrar();
        self.e = abrir_en(&self.datos, &self.reloj, self.base, usuario);
    }
    fn bd_exec(&self, sql: &str) {
        self.e.nucleo().almacen.bd().unwrap().exec(sql).unwrap();
    }
    fn auditoria(&self) -> Vec<(String, String, Option<String>, Option<i64>)> {
        let n = self.e.nucleo();
        let bd = n.almacen.bd().unwrap();
        let mut st = bd
            .prepare("SELECT accion, entidad, motivo, usuario_id FROM auditoria ORDER BY id")
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
    fn modo_llave(&self) -> String {
        let j: Value =
            serde_json::from_slice(&std::fs::read(self.datos.join("spd.llave")).unwrap()).unwrap();
        j["modo"].as_str().unwrap().to_string()
    }
}

fn primer_uso(contrasena: bool) -> Value {
    let mut p = json!({
        "farmacia": { "nombre": "Farmacia Luz del Sur", "titular": "Marta Etxeberria", "municipio": "Vitoria-Gasteiz", "provincia": "Álava" },
        "titular": { "nombre": "Marta Etxeberria", "iniciales": "ME", "pin": PIN },
        "momentos": [{ "nombre": "Desayuno", "hora": "08:00" }, { "nombre": "Comida", "hora": "14:00" }, { "nombre": "Cena", "hora": "21:00" }, { "nombre": "Acostarse" }],
    });
    if contrasena {
        p["contrasena"] = json!(PASS);
    } else {
        p["sinContrasena"] = json!(true);
        p["reconoceRiesgoSinContrasena"] = json!(true);
    }
    p
}

fn con_contrasena_y_datos() -> (Entorno, String) {
    let e = entorno(Some("ana"));
    let r = e.ok("primerUso", json!([primer_uso(true)]));
    e.ok(
        "guardarAjustes",
        json!([{ "carpetaCopias": e.copias.display().to_string() }]),
    );
    e.ok(
        "crearUsuario",
        json!([{ "nombre": "Lucía Pérez", "iniciales": "LP", "rol": "farmaceutico", "pin": "7777" }]),
    );
    let clave = r["claveRecuperacion"].as_str().unwrap().to_string();
    (e, clave)
}

// ───────────────────────────── sistema.test.ts ─────────────────────────────

#[test]
fn ningun_metodo_lanza_todos_devuelven_resultado_con_argumentos_basura_bloqueado_y_desbloqueado() {
    let e = entorno(None);
    e.ok("primerUso", json!([primer_uso(true)]));
    let basura = [
        json!([]),
        json!([null]),
        json!([42]),
        json!(["x"]),
        json!([{}]),
        json!([[]]),
        json!([{ "nombre": 5 }]),
        json!(["x", "y"]),
        json!([null, {}]),
    ];
    let metodos: Vec<&str> = metodos::todos_los_metodos().collect();
    assert!(metodos.len() >= 80, "{}", metodos.len());
    let barrer = |e: &Entorno| {
        for m in &metodos {
            if ["primerUso", "bloquear", "cerrarSesion"].contains(m) {
                continue;
            }
            for args in &basura {
                let r = e.llamar(m, args.clone());
                assert!(r["ok"].is_boolean(), "{m}({args}): {r}");
                if r["ok"] == false {
                    assert!(r["error"].is_string(), "{m}({args}): {r}");
                }
            }
        }
    };
    barrer(&e); // desbloqueado, con sesión
    e.ok("cerrarSesion", json!([]));
    barrer(&e); // sin sesión
    e.ok("bloquear", json!([]));
    e.avanzar(3_600_000);
    barrer(&e); // bloqueado
    for args in &basura {
        assert!(e.llamar("primerUso", args.clone())["ok"].is_boolean());
    }
    assert_eq!(e.llamar("estado", json!([]))["ok"], true);
}

// ───────────────────────────── acceso-sin-contrasena.test.ts ─────────────────────────────

#[test]
fn limite_de_intentos_solo_existe_en_modo_contrasena_el_fallo_del_sistema_no_espera_ni_acumula() {
    let mut e = entorno(Some("ana"));
    e.ok("primerUso", json!([primer_uso(false)]));
    e.abrir(Some("luis"));
    for _ in 0..4 {
        e.mal("desbloquearConSistema", json!([]), "CLAVE_SISTEMA_ILEGIBLE");
        assert_eq!(e.ok("estado", json!([]))["esperaIntento"], 0);
    }
    assert_eq!(e.ok("estado", json!([]))["desbloqueado"], false);

    let mut c = entorno(Some("ana"));
    c.ok("primerUso", json!([primer_uso(true)]));
    c.abrir(Some("ana"));
    c.mal(
        "desbloquear",
        json!(["mala-contraseña-1"]),
        "CONTRASENA_INCORRECTA",
    );
    c.mal("desbloquear", json!([PASS]), "ESPERA_ACTIVA");
}

#[test]
fn otro_usuario_de_windows_se_explica_y_la_clave_de_recuperacion_vuelve_a_ligar_los_datos_sin_contrasena(
) {
    let mut e = entorno(Some("ana"));
    let r = e.ok("primerUso", json!([primer_uso(false)]));
    let clave = r["claveRecuperacion"].as_str().unwrap().to_string();
    e.ok(
        "guardarAjustes",
        json!([{ "carpetaCopias": e.copias.display().to_string() }]),
    );
    e.ok(
        "crearUsuario",
        json!([{ "nombre": "Lucía Pérez", "iniciales": "LP", "rol": "farmaceutico", "pin": "7777" }]),
    );
    e.abrir(Some("luis"));
    let m = e.mal("desbloquearConSistema", json!([]), "CLAVE_SISTEMA_ILEGIBLE");
    assert!(
        m["error"]
            .as_str()
            .unwrap()
            .contains("clave de recuperación"),
        "{m}"
    );
    e.mal(
        "recuperar",
        json!(["AAAA-AAAA-AAAA", null]),
        "CLAVE_RECUPERACION_INVALIDA",
    );
    e.ok("recuperar", json!([clave])); // sin contraseña nueva
    assert_eq!(e.ok("estado", json!([]))["modoAcceso"], "sistema");
    assert_eq!(
        e.ok("listarUsuarios", json!([])).as_array().unwrap().len(),
        2
    );
    // ahora lo abre luis y ya no ana
    e.abrir(Some("ana"));
    e.mal("desbloquearConSistema", json!([]), "CLAVE_SISTEMA_ILEGIBLE");
    e.abrir(Some("luis"));
    e.ok("desbloquearConSistema", json!([]));
    // en modo sistema, recuperar con contraseña nueva pasa a modo contraseña
    e.abrir(Some("maria"));
    e.mal("recuperar", json!([clave, "corta"]), "CONTRASENA_DEBIL");
    e.ok("recuperar", json!([clave, "una-contraseña-larga-88"]));
    assert_eq!(e.ok("estado", json!([]))["modoAcceso"], "contrasena");
}

#[test]
fn copia_hecha_sin_contrasena_en_otro_usuario_de_windows_solo_se_restaura_con_la_clave_de_recuperacion(
) {
    let mut e = entorno(Some("ana"));
    let r = e.ok("primerUso", json!([primer_uso(false)]));
    let clave = r["claveRecuperacion"].as_str().unwrap().to_string();
    e.ok(
        "guardarAjustes",
        json!([{ "carpetaCopias": e.copias.display().to_string() }]),
    );
    let ruta = e.ok("crearCopia", json!([]))["ruta"]
        .as_str()
        .unwrap()
        .to_string();
    let nombre = Path::new(&ruta)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    e.ok(
        "crearUsuario",
        json!([{ "nombre": "Posterior", "iniciales": "PO", "rol": "tecnico", "pin": "2468" }]),
    );
    e.abrir(Some("luis"));
    e.ok("recuperar", json!([clave]));
    e.ok("iniciarSesion", json!([1, PIN]));
    let sin_clave = e.mal(
        "restaurarCopia",
        json!([nombre, "", null]),
        "COPIA_SISTEMA_AJENA",
    );
    assert!(sin_clave["error"]
        .as_str()
        .unwrap()
        .contains("clave de recuperación"));
    e.mal(
        "restaurarCopia",
        json!([nombre, "", "AAAA-AAAA"]),
        "COPIA_SISTEMA_AJENA",
    );
    e.avanzar(1000);
    let rr = e.ok("restaurarCopia", json!([nombre, "", clave]));
    assert!(rr["aviso"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("restaurada"));
    assert_eq!(
        e.modo_llave(),
        "sistema",
        "el fichero actual sigue en modo sistema, ligado a luis"
    );
    let nombres: Vec<Value> = e
        .ok("listarUsuarios", json!([]))
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["nombre"].clone())
        .collect();
    assert_eq!(nombres, [json!("Marta Etxeberria")]);
    // y en el mismo usuario de Windows basta con el sistema (sin teclear nada)
    e.ok("iniciarSesion", json!([1, PIN]));
    e.avanzar(1000);
    let r2 = e.ok("crearCopia", json!([]))["ruta"]
        .as_str()
        .unwrap()
        .to_string();
    let n2 = Path::new(&r2)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    e.avanzar(1000);
    e.ok("restaurarCopia", json!([n2, "", null]));
}

#[test]
fn ida_y_vuelta_completa_conserva_los_datos_y_el_fichero_de_estado_sin_aviso_de_marcha_atras() {
    let (mut e, _) = con_contrasena_y_datos();
    e.ok("quitarContrasenaArranque", json!([PASS, MOTIVO, true]));
    e.ok(
        "ponerContrasenaArranque",
        json!(["otra-contraseña-77", "Se comparte el equipo"]),
    );
    e.ok(
        "crearUsuario",
        json!([{ "nombre": "Después", "iniciales": "DE", "rol": "tecnico", "pin": "2468" }]),
    );
    e.abrir(Some("ana"));
    let d = e.ok("desbloquear", json!(["otra-contraseña-77"]));
    assert!(d.get("avisoSeguridad").is_none(), "{d}");
    let nombres: Vec<String> = e
        .ok("listarUsuarios", json!([]))
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["nombre"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(nombres, ["Marta Etxeberria", "Lucía Pérez", "Después"]);
    let modos = e.auditoria().iter().filter(|a| a.1 == "acceso").count();
    assert_eq!(modos, 2);
}

#[test]
fn marcha_atras_restaurar_a_mano_un_fichero_antiguo_en_modo_sistema_se_detecta() {
    let mut e = entorno(Some("ana"));
    e.ok("primerUso", json!([primer_uso(false)]));
    e.cerrar();
    let viejo_db = std::fs::read(e.datos.join("spd.db")).unwrap();
    let viejo_llave = std::fs::read(e.datos.join("spd.llave")).unwrap();
    e.abrir(Some("ana"));
    e.ok("desbloquearConSistema", json!([]));
    for _ in 0..3 {
        e.ok("iniciarSesion", json!([1, PIN]));
        e.ok("cerrarSesion", json!([]));
    }
    e.cerrar();
    std::fs::write(e.datos.join("spd.db"), viejo_db).unwrap();
    std::fs::write(e.datos.join("spd.llave"), viejo_llave).unwrap();
    e.abrir(Some("ana"));
    let d = e.ok("desbloquearConSistema", json!([]));
    let aviso = d["avisoSeguridad"].as_str().unwrap_or("");
    assert!(
        aviso.contains("MÁS ANTIGUOS") || aviso.contains("no coincide"),
        "{d}"
    );
    assert!(e.auditoria().iter().any(|a| a.0 == "alerta_seguridad"));
}

#[test]
fn bloquear_con_contrasena_cierra_los_datos_sin_contrasena_solo_cierra_la_sesion_y_por_inactividad_igual(
) {
    let e = entorno(Some("ana"));
    e.ok("primerUso", json!([primer_uso(false)]));
    let b = e.ok("bloquear", json!([]));
    assert_eq!(
        (b["desbloqueado"].clone(), b["sesion"].clone()),
        (json!(true), Value::Null)
    );
    e.ok("iniciarSesion", json!([1, PIN]));
    let bi = sistema::bloquear_por_inactividad(&e.e).unwrap();
    assert!(bi.desbloqueado && bi.sesion.is_none());
    assert!(e.auditoria().iter().any(|a| a.0 == "bloquear"));
    e.cerrar(); // cerrar el programa SÍ lo cierra todo
    assert!(!e.e.nucleo().almacen.esta_desbloqueado());

    let c = entorno(Some("ana"));
    c.ok("primerUso", json!([primer_uso(true)]));
    assert_eq!(c.ok("bloquear", json!([]))["desbloqueado"], false);
}

#[test]
fn pedir_pin_solo_el_titular_y_con_motivo_sin_pin_se_entra_eligiendo_usuario_y_queda_auditado() {
    let (e, _) = con_contrasena_y_datos();
    e.mal("iniciarSesion", json!([2]), "PIN_INCORRECTO");
    e.ok("cerrarSesion", json!([]));
    e.ok("iniciarSesion", json!([2, "7777"]));
    e.mal(
        "guardarAjustes",
        json!([{ "pedirPin": false, "motivo": MOTIVO }]),
        "SIN_PERMISO",
    );
    e.ok("cerrarSesion", json!([]));
    e.ok("iniciarSesion", json!([1, PIN]));
    e.mal(
        "guardarAjustes",
        json!([{ "pedirPin": false }]),
        "MOTIVO_OBLIGATORIO",
    );
    assert_eq!(
        e.ok(
            "guardarAjustes",
            json!([{ "pedirPin": false, "motivo": MOTIVO }])
        )["pedirPin"],
        false
    );
    e.ok("cerrarSesion", json!([]));
    assert_eq!(e.ok("iniciarSesion", json!([2]))["nombre"], "Lucía Pérez");
    assert!(e
        .auditoria()
        .iter()
        .any(|a| a.0 == "login" && a.2.as_deref().unwrap_or("").contains("sin PIN")));
    e.mal("iniciarSesion", json!([99]), "USUARIO_NO_ENCONTRADO");
    // reactivar
    e.ok("cerrarSesion", json!([]));
    e.ok("iniciarSesion", json!([1]));
    e.ok(
        "guardarAjustes",
        json!([{ "pedirPin": true, "motivo": "Vuelve a haber más gente" }]),
    );
    e.ok("cerrarSesion", json!([]));
    e.mal("iniciarSesion", json!([2, "mal"]), "PIN_INCORRECTO");
    e.mal("iniciarSesion", json!([2]), "PIN_INCORRECTO");
}

#[test]
fn no_pedir_usuario_al_arrancar_exige_pin_desactivado_y_usuario_predeterminado_entra_solo_al_abrir()
{
    let mut e = entorno(Some("ana"));
    e.ok("primerUso", json!([primer_uso(false)]));
    e.ok(
        "crearUsuario",
        json!([{ "nombre": "Lucía Pérez", "iniciales": "LP", "rol": "farmaceutico", "pin": "7777" }]),
    );
    // el PIN sigue activo
    e.mal(
        "guardarAjustes",
        json!([{ "pedirUsuarioAlArrancar": false, "motivo": MOTIVO }]),
        "AJUSTE_INCOHERENTE",
    );
    // falta usuario
    e.mal(
        "guardarAjustes",
        json!([{ "pedirPin": false, "pedirUsuarioAlArrancar": false, "motivo": MOTIVO }]),
        "AJUSTE_INVALIDO",
    );
    e.mal(
        "guardarAjustes",
        json!([{ "pedirPin": false, "pedirUsuarioAlArrancar": false, "usuarioPredeterminadoId": 77, "motivo": MOTIVO }]),
        "AJUSTE_INVALIDO",
    );
    e.mal(
        "guardarAjustes",
        json!([{ "pedirPin": true, "pedirUsuarioAlArrancar": false, "usuarioPredeterminadoId": 2, "motivo": MOTIVO }]),
        "AJUSTE_INCOHERENTE",
    );
    let a = e.ok(
        "guardarAjustes",
        json!([{ "pedirPin": false, "pedirUsuarioAlArrancar": false, "usuarioPredeterminadoId": 2, "motivo": MOTIVO }]),
    );
    assert_eq!(
        (
            a["pedirPin"].clone(),
            a["pedirUsuarioAlArrancar"].clone(),
            a["usuarioPredeterminadoId"].clone()
        ),
        (json!(false), json!(false), json!(2))
    );
    // activar el PIN con el arranque automático puesto es incoherente
    e.mal(
        "guardarAjustes",
        json!([{ "pedirPin": true, "motivo": MOTIVO }]),
        "AJUSTE_INCOHERENTE",
    );
    e.abrir(Some("ana"));
    let d = e.ok("desbloquearConSistema", json!([]));
    assert_eq!(
        d["sesion"]["nombre"], "Lucía Pérez",
        "entra el usuario predeterminado"
    );
    assert!(e
        .auditoria()
        .iter()
        .any(|x| x.0 == "login" && x.2.as_deref().unwrap_or("").contains("Inicio automático")));
    let b = e.ok("bloquear", json!([]));
    assert_eq!(
        b["sesion"],
        Value::Null,
        "tras bloquear se vuelve a elegir usuario"
    );
}

/// Primer uso con contraseña, consentimientos no exigidos, una farmacéutica y un técnico, y una preparación ya
/// marcada como preparada (`conPreparacion` del TS).
fn con_preparacion() -> (Entorno, i64, i64, i64) {
    let e = entorno(Some("ana"));
    e.ok("primerUso", json!([primer_uso(true)]));
    e.ok(
        "guardarAjustes",
        json!([{ "exigirConsentimientos": false, "motivo": "Consentimientos gestionados fuera del programa" }]),
    );
    let farma = e.ok(
        "crearUsuario",
        json!([{ "nombre": "Lucía Pérez", "iniciales": "LP", "rol": "farmaceutico", "pin": "7777" }]),
    )["id"]
        .as_i64()
        .unwrap();
    let tec = e.ok(
        "crearUsuario",
        json!([{ "nombre": "Tomás Técnico", "iniciales": "TT", "rol": "tecnico", "pin": "8888" }]),
    )["id"]
        .as_i64()
        .unwrap();
    e.bd_exec("INSERT INTO paciente(id,id_publico,nombre,apellido1,dni_nie,fecha_nacimiento,direccion,municipio,estado) VALUES (1,'aaaaaaaa-0000-4000-8000-000000000001','Ana','Prueba','12345671Z','1940-01-01','Calle Luna 2','Sevilla','activo')");
    e.bd_exec(&format!("INSERT INTO medicamento(cn,nombre,descripcion_fisica,descripcion_estado,descripcion_confirmada_por) VALUES ('654321','Metformina Test 850 mg 28 comp','comprimido blanco, oblongo','confirmada',{farma})"));
    e.bd_exec("INSERT INTO tratamiento(id, paciente_id, principio_activo, dosis_texto, cn_preferente, emblistable) VALUES (1,1,'Metformina','850 mg','654321',1)");
    e.bd_exec(&format!("INSERT INTO pauta_version(id, tratamiento_id, version, vigente_desde, vigente_hasta, patron, origen, creado_por) VALUES (1,1,1,'2026-01-01',NULL,'diario','receta',{farma})"));
    e.bd_exec("INSERT INTO pauta_dosis(pauta_version_id, momento_id, unidades) VALUES (1,1,1)");
    e.bd_exec(&format!("INSERT INTO envase(paciente_id, tratamiento_id, cn, lote, caducidad, origen_lectura, unidades_inicio, unidades_restantes, recibido_por) VALUES (1,1,'654321','MET1','2028-05-31','manual',28,28,{farma})"));
    e.ok("listarPlantillasDocumento", json!([]));
    let p = e.ok(
        "crearPreparacion",
        json!([{ "pacienteId": 1, "desde": "2026-11-03", "dias": 7, "fechaPreparacion": "2026-11-02" }]),
    )["id"]
        .clone();
    let p = e.ok("marcarPreparada", json!([p]))["id"].as_i64().unwrap();
    (e, farma, tec, p)
}

#[test]
fn validar_sin_pin_hay_que_elegir_a_un_farmaceutico_y_la_validacion_y_la_auditoria_quedan_a_su_nombre(
) {
    let (e, farma, tec, p) = con_preparacion();
    // entra el técnico (sin PIN no hay forma de saber quién es: se elige) y quiere validar
    e.ok(
        "guardarAjustes",
        json!([{ "pedirPin": false, "motivo": MOTIVO }]),
    );
    e.ok("cerrarSesion", json!([]));
    e.ok("iniciarSesion", json!([tec]));
    e.mal("validarPreparacion", json!([p]), "VALIDADOR_REQUERIDO");
    e.mal(
        "validarPreparacion",
        json!([p, { "validadorId": tec }]),
        "ROL_NO_PUEDE_VALIDAR",
    );
    e.mal(
        "validarPreparacion",
        json!([p, { "validadorId": 999 }]),
        "USUARIO_NO_ENCONTRADO",
    );
    assert_eq!(
        e.ok("obtenerPreparacion", json!([p]))["preparacion"]["estado"],
        "preparado"
    );
    let v = e.ok("validarPreparacion", json!([p, { "validadorId": farma }]));
    assert_eq!(v["estado"], "validado");
    assert_eq!(v["validadoPor"], "Lucía Pérez");
    let aud = e.auditoria();
    let validar = aud.iter().rev().find(|a| a.0 == "validar").unwrap();
    assert_eq!(
        validar.3,
        Some(farma),
        "la auditoría guarda al validador, no al de la sesión"
    );
    let motivo = validar.2.clone().unwrap_or_default();
    let i = motivo.find("sin PIN").expect(&motivo);
    assert!(motivo[i..].contains("Tomás Técnico"), "{motivo}");
    let consumo = aud
        .iter()
        .rev()
        .find(|a| a.0 == "modificar" && a.1 == "envase")
        .unwrap();
    assert_eq!(consumo.3, Some(farma));
}

#[test]
fn validar_con_pin_valida_la_sesion_abierta_y_un_validador_id_que_se_cuele_se_ignora() {
    let (e, farma, tec, p) = con_preparacion();
    e.ok("cerrarSesion", json!([]));
    e.ok("iniciarSesion", json!([tec, "8888"]));
    // el técnico no puede hacerse pasar por la farmacéutica
    e.mal(
        "validarPreparacion",
        json!([p, { "validadorId": farma }]),
        "ROL_NO_PUEDE_VALIDAR",
    );
    e.ok("cerrarSesion", json!([]));
    e.ok("iniciarSesion", json!([farma, "7777"]));
    let v = e.ok("validarPreparacion", json!([p, { "validadorId": 1 }]));
    assert_eq!(v["validadoPor"], "Lucía Pérez");
}

// ───────────────────────────── correcciones-funcionales.test.ts ─────────────────────────────

#[test]
fn c15_la_copia_que_se_esta_restaurando_no_se_rota_al_crear_la_de_antes_de_restaurar_y_sigue_en_la_lista(
) {
    let e = entorno_en(None, "2026-11-02T08:00:00Z");
    e.ok("primerUso", json!([primer_uso(true)]));
    let copias = e.copias.join("propias");
    std::fs::create_dir_all(&copias).unwrap();
    e.ok(
        "guardarAjustes",
        json!([{ "carpetaCopias": copias.display().to_string() }]),
    );
    let automatica = sistema::crear_copia_automatica(&e.e).unwrap(); // a las 08:00
    e.avanzar(3_600_000);
    let nombre = Path::new(&automatica)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    // crea la «antes de restaurar» a las 09:00 del mismo día
    e.ok("restaurarCopia", json!([nombre, PASS]));
    let id = e.ok("listarUsuarios", json!([]))[0]["id"].clone();
    e.ok("iniciarSesion", json!([id, "4821"])); // la restauración cierra la sesión
    let lista = e.ok("listarCopias", json!([]));
    let lista = lista.as_array().unwrap();
    assert!(
        lista.iter().any(|c| c["nombre"] == nombre.as_str()),
        "la restaurada sigue en la lista"
    );
    assert!(lista.iter().any(|c| c["origen"] == "antes_restaurar"));
}
