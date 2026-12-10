//! Almacén: traduce lo de `tests/almacen.test.ts` y `tests/acceso-sin-contrasena.test.ts` (parte de almacenamiento) que
//! sigue aplicando al diseño SQLCipher + `spd.llave`.
use std::fs;
use std::path::Path;
use std::sync::Arc;

use spd_dominio::clave_recuperacion::clave_desde_texto;

use super::llave::KDF;
use crate::almacen::*;
use crate::bd::Bd;
use crate::error::*;
use crate::estado_local::*;
use crate::llave::*;
use crate::protector::doble::ProtectorDoble;
use crate::protector::ProtectorClave;

const PASS: &str = "mi-contraseña-de-prueba";

fn opciones(dir: &Path, protector: Option<ProtectorDoble>) -> OpcionesAlmacen {
    OpcionesAlmacen {
        ruta_datos: dir.to_path_buf(),
        kdf: KDF,
        protector: protector.map(|p| Arc::new(p) as Arc<dyn ProtectorClave>),
        sello: Some(Box::new(|bd: &Bd| {
            Ok(bd
                .query_row(
                    "SELECT id, hash FROM auditoria ORDER BY id DESC LIMIT 1",
                    [],
                    |r| {
                        Ok(Sello {
                            contador: r.get(0)?,
                            hash: r.get(1)?,
                        })
                    },
                )
                .ok())
        })),
    }
}

fn almacen(dir: &Path) -> Almacen {
    Almacen::new(opciones(dir, None))
}

fn con(dir: &Path, p: ProtectorDoble) -> Almacen {
    Almacen::new(opciones(dir, Some(p)))
}

fn poblar(nombre: &'static str) -> impl FnOnce(&Bd) -> ResultadoSpd<()> {
    move |bd| {
        bd.exec(
            "INSERT INTO farmacia(id,nombre,titular) VALUES (1,'Farmacia Luz del Sur','Marta')",
        )?;
        bd.run(
            "INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES (?,?,?,?)",
            (nombre, "X", "titular", "h"),
        )?;
        Ok(())
    }
}

fn anadir(a: &Almacen, nombre: &str) {
    a.bd()
        .unwrap()
        .run(
            "INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES (?,?,?,?)",
            (nombre, "B", "tecnico", "h"),
        )
        .unwrap();
}

fn auditar(a: &mut Almacen, n: i64) {
    a.bd()
        .unwrap()
        .run(
            "INSERT INTO auditoria(accion,entidad,hash_previo,hash) VALUES ('x','y',?,?)",
            (format!("h{}", n - 1), format!("h{n}")),
        )
        .unwrap();
    a.persistir().unwrap();
}

fn nombres(a: &Almacen) -> Vec<String> {
    let bd = a.bd().unwrap();
    let mut st = bd
        .prepare("SELECT nombre FROM usuario ORDER BY id")
        .unwrap();
    st.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn codigo<T>(r: Result<T, ErrorSpd>) -> String {
    r.err()
        .map(|e| e.codigo)
        .unwrap_or_else(|| "SIN_ERROR".into())
}

fn ficheros(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|r| {
            r.map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn crear_deja_la_base_cifrada_y_la_llave_desbloqueado_y_sin_temporales() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    assert!(!a.existe());
    assert!(!a.esta_desbloqueado());
    assert_eq!(a.modo_acceso(), None);
    let r = a.crear(Some(PASS), poblar("Ana")).unwrap();
    assert!(a.existe() && a.esta_desbloqueado());
    assert_eq!(
        ficheros(d.path()),
        ["spd.db", "spd.llave"].map(String::from)
    );
    // la clave de recuperación es la clave de datos y la URI lleva el nombre de la farmacia
    assert_eq!(clave_desde_texto(&r.texto).unwrap(), r.clave.to_vec());
    assert!(r
        .uri
        .starts_with("otpauth://totp/SPD%20Farmacia%20Luz%20del%20Sur?secret="));
    assert_eq!(a.modo_acceso(), Some(Modo::Contrasena));
    assert_eq!(nombres(&a), ["Ana"]);
}

#[test]
fn crear_dos_veces_da_ya_inicializado_y_no_pisa_lo_que_hay() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    a.crear(Some(PASS), poblar("Ana")).unwrap();
    assert_eq!(
        codigo(a.crear(Some(PASS), poblar("Ana"))),
        COD_YA_INICIALIZADO
    );
    a.bloquear();
    let (bd, llave) = (
        fs::read(d.path().join("spd.db")).unwrap(),
        fs::read(d.path().join("spd.llave")).unwrap(),
    );
    assert_eq!(
        codigo(almacen(d.path()).crear(Some("otra-contraseña"), poblar("X"))),
        COD_YA_INICIALIZADO
    );
    assert_eq!(fs::read(d.path().join("spd.db")).unwrap(), bd);
    assert_eq!(fs::read(d.path().join("spd.llave")).unwrap(), llave);
}

#[test]
fn si_poblar_falla_no_se_escribe_nada_y_se_puede_reintentar() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    let e = a
        .crear(Some(PASS), |_| Err(ErrorSpd::simple("boom")))
        .unwrap_err();
    assert_eq!(e.mensaje, "boom");
    assert!(!a.existe() && !a.esta_desbloqueado());
    assert!(ficheros(d.path()).is_empty(), "{:?}", ficheros(d.path()));
    a.crear(Some(PASS), poblar("Ana")).unwrap();
    assert!(a.esta_desbloqueado());
}

#[test]
fn cerrar_y_reabrir_la_contrasena_mala_se_rechaza_sin_desbloquear() {
    let d = tempfile::tempdir().unwrap();
    almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    let mut b = almacen(d.path());
    assert_eq!(codigo(b.desbloquear("mala-mala-mala")), COD_CONTRASENA);
    assert!(!b.esta_desbloqueado());
    b.desbloquear(PASS).unwrap();
    assert_eq!(nombres(&b), ["Ana"]);
}

#[test]
fn los_cambios_quedan_en_disco_sin_guardado_explicito() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    a.crear(Some(PASS), poblar("Ana")).unwrap();
    anadir(&a, "Beto");
    a.bd().unwrap().transaccion(|bd| bd.exec("INSERT INTO usuario(nombre,iniciales,rol,hash_clave) VALUES ('Cris','C','tecnico','h')")).unwrap();
    drop(a); // sin bloquear: lo confirmado ya está en disco
    let mut b = almacen(d.path());
    b.desbloquear(PASS).unwrap();
    assert_eq!(nombres(&b), ["Ana", "Beto", "Cris"]);
}

#[test]
fn bloqueado_bd_da_bloqueado() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    a.crear(Some(PASS), poblar("Ana")).unwrap();
    assert!(a.bd().is_ok());
    assert!(a.bloquear().is_none());
    assert_eq!(codigo(a.bd()), COD_BLOQUEADO);
    assert!(!a.esta_desbloqueado());
    assert!(a.persistir().is_ok()); // no hace nada y no falla
    assert!(!a.verificar_contrasena(PASS).unwrap());
}

#[test]
fn sin_datos_creados_desbloquear_da_no_inicializado() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(
        codigo(almacen(d.path()).desbloquear(PASS)),
        COD_NO_INICIALIZADO
    );
    assert_eq!(
        codigo(almacen(d.path()).recuperar(&[0u8; 32], Some(PASS))),
        COD_NO_INICIALIZADO
    );
}

#[test]
fn falta_la_llave_se_dice_y_la_clave_de_recuperacion_sigue_abriendo() {
    let d = tempfile::tempdir().unwrap();
    let r = almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    fs::remove_file(d.path().join("spd.llave")).unwrap();
    let mut b = almacen(d.path());
    assert_eq!(b.modo_acceso(), Some(Modo::Contrasena));
    let e = b.desbloquear(PASS).unwrap_err();
    assert_eq!(e.codigo, COD_FICHERO);
    assert!(e.mensaje.contains("clave de recuperación"));
    b.recuperar_con_texto(&r.texto, Some("otra-contraseña"))
        .unwrap();
    assert_eq!(nombres(&b), ["Ana"]);
    b.bloquear();
    almacen(d.path()).desbloquear("otra-contraseña").unwrap();
}

#[test]
fn base_danada_da_fichero_corrupto_y_no_desbloquea() {
    let d = tempfile::tempdir().unwrap();
    almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    let p = d.path().join("spd.db");
    let b = fs::read(&p).unwrap();
    fs::write(&p, &b[..50]).unwrap();
    let mut a = almacen(d.path());
    assert_eq!(codigo(a.desbloquear(PASS)), COD_FICHERO);
    assert!(!a.esta_desbloqueado());
}

#[test]
fn una_base_de_otra_instalacion_con_esta_llave_no_abre() {
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    almacen(d1.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    almacen(d2.path())
        .crear(Some(PASS), poblar("Luis"))
        .unwrap();
    fs::copy(d2.path().join("spd.db"), d1.path().join("spd.db")).unwrap();
    let e = almacen(d1.path()).desbloquear(PASS).unwrap_err();
    assert_eq!(e.codigo, COD_FICHERO);
    assert!(
        e.mensaje.contains("no corresponde al fichero de claves"),
        "{}",
        e.mensaje
    );
}

#[test]
fn cambiar_contrasena_rota_la_clave_la_nueva_abre_la_vieja_no_y_exige_la_actual() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    let vieja = a.crear(Some(PASS), poblar("Ana")).unwrap();
    assert_eq!(
        codigo(a.cambiar_contrasena("no-es-esta", "nueva-contraseña")),
        COD_CONTRASENA
    );
    anadir(&a, "Beto");
    let nueva = a.cambiar_contrasena(PASS, "nueva-contraseña").unwrap();
    assert_ne!(*nueva.clave, *vieja.clave);
    assert!(a.verificar_contrasena("nueva-contraseña").unwrap());
    assert!(!a.verificar_contrasena(PASS).unwrap());
    anadir(&a, "Cris"); // la conexión sigue con la clave nueva
    a.bloquear();
    assert!(!d.path().join(NOMBRE_LLAVE_NUEVA).exists());
    assert_eq!(codigo(almacen(d.path()).desbloquear(PASS)), COD_CONTRASENA);
    // la clave de recuperación VIEJA ya no abre; la nueva sí
    assert_eq!(
        codigo(almacen(d.path()).recuperar(&vieja.clave[..], Some("x-x-x-x-x"))),
        COD_FICHERO
    );
    let mut b = almacen(d.path());
    b.desbloquear("nueva-contraseña").unwrap();
    assert_eq!(nombres(&b), ["Ana", "Beto", "Cris"]);
    b.bloquear();
    let mut c = almacen(d.path());
    c.recuperar(&nueva.clave[..], Some("tercera-contraseña"))
        .unwrap();
}

#[test]
fn recuperar_con_la_clave_de_datos_fija_contrasena_nueva_sin_rotar() {
    let d = tempfile::tempdir().unwrap();
    let r = almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    let mut b = almacen(d.path());
    assert_eq!(
        codigo(b.recuperar(&[0u8; 32], Some("otra-contraseña"))),
        COD_FICHERO
    );
    assert_eq!(
        codigo(b.recuperar(&[0u8; 16], Some("otra-contraseña"))),
        COD_CLAVE_INVALIDA
    );
    assert_eq!(
        codigo(b.recuperar_con_texto("AAAA", Some("otra-contraseña"))),
        COD_CLAVE_INVALIDA
    );
    assert!(!b.esta_desbloqueado());
    b.recuperar(&r.clave[..], Some("otra-contraseña")).unwrap();
    assert_eq!(nombres(&b), ["Ana"]);
    assert_eq!(
        codigo(b.recuperar(&r.clave[..], Some("x"))),
        COD_YA_DESBLOQUEADO
    );
    b.bloquear();
    assert_eq!(codigo(almacen(d.path()).desbloquear(PASS)), COD_CONTRASENA);
    almacen(d.path()).desbloquear("otra-contraseña").unwrap();
    // recuperar no rota: la misma clave sigue valiendo
    almacen(d.path())
        .recuperar(&r.clave[..], Some("cuarta-contraseña"))
        .unwrap();
}

#[test]
fn recuperar_sin_contrasena_solo_si_los_datos_eran_sin_contrasena() {
    let d = tempfile::tempdir().unwrap();
    let r = almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    let mut b = con(d.path(), ProtectorDoble::new("ana"));
    assert_eq!(codigo(b.recuperar(&r.clave[..], None)), COD_SIN_CONTRASENA);
    assert!(!b.esta_desbloqueado());
}

#[test]
fn restos_de_un_guardado_interrumpido_se_limpian_al_abrir() {
    let d = tempfile::tempdir().unwrap();
    almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    fs::write(d.path().join("spd.llave.tmp"), "a medias").unwrap();
    fs::write(d.path().join("spd.db.nuevo"), "a medias").unwrap();
    let mut b = almacen(d.path());
    b.desbloquear(PASS).unwrap();
    assert!(!d.path().join("spd.llave.tmp").exists());
    assert!(!d.path().join("spd.db.nuevo").exists());
    assert_eq!(nombres(&b), ["Ana"]);
}

#[test]
fn nada_en_claro_en_disco() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    let r = a
        .crear(Some(PASS), poblar("Paciente-Secreta-Zubiri"))
        .unwrap();
    anadir(&a, "Segunda-Secreta-Ibarra");
    a.bloquear();
    for f in ficheros(d.path()) {
        let b = fs::read(d.path().join(&f)).unwrap();
        let tiene = |x: &[u8]| b.windows(x.len()).any(|w| w == x);
        assert!(!tiene(b"Secreta"), "{f}");
        assert!(!tiene(b"SQLite format"), "{f}");
        assert!(!tiene(&r.clave[..]), "{f}");
        assert!(!tiene(PASS.as_bytes()), "{f}");
    }
}

#[test]
fn desbloquear_migra_una_llave_con_argon2_mas_flojo_sin_cambiar_la_clave() {
    let d = tempfile::tempdir().unwrap();
    let floja = ParametrosKdf { m: 32, t: 1, p: 1 };
    let mut o = opciones(d.path(), None);
    o.kdf = floja;
    let r = Almacen::new(o).crear(Some(PASS), poblar("Ana")).unwrap();
    let antes = Llave::leer(&fs::read(d.path().join("spd.llave")).unwrap()).unwrap();
    assert_eq!(antes.parametros_kdf(), Some(floja));
    almacen(d.path()).desbloquear(PASS).unwrap();
    let despues = Llave::leer(&fs::read(d.path().join("spd.llave")).unwrap()).unwrap();
    assert_eq!(despues.parametros_kdf(), Some(KDF));
    almacen(d.path()).desbloquear(PASS).unwrap();
    almacen(d.path())
        .recuperar(&r.clave[..], Some("otra-contraseña"))
        .unwrap();
}

// ───────────────────────────── rotación interrumpida ─────────────────────────────

#[test]
fn rotacion_cortada_antes_del_rekey_abre_con_la_contrasena_vieja() {
    let d = tempfile::tempdir().unwrap();
    almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    // spd.llave.nueva escrita (clave nueva con la contraseña nueva) pero la base sin rekey
    let l = envolver_con_contrasena(&nueva_clave_datos(), "nueva-contraseña", &KDF).unwrap();
    fs::write(d.path().join(NOMBRE_LLAVE_NUEVA), l.a_bytes()).unwrap();
    // la contraseña nueva abre spd.llave.nueva, pero su clave no abre la base: manda el error de spd.llave
    assert_eq!(
        codigo(almacen(d.path()).desbloquear("nueva-contraseña")),
        COD_CONTRASENA
    );
    assert!(d.path().join(NOMBRE_LLAVE_NUEVA).exists());
    let mut a = almacen(d.path());
    a.desbloquear(PASS).unwrap();
    assert_eq!(nombres(&a), ["Ana"]);
    assert!(!d.path().join(NOMBRE_LLAVE_NUEVA).exists());
}

#[test]
fn rotacion_cortada_despues_del_rekey_se_completa_con_la_contrasena_nueva() {
    let d = tempfile::tempdir().unwrap();
    let r = almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    let k2 = nueva_clave_datos();
    let l = envolver_con_contrasena(&k2, "nueva-contraseña", &KDF).unwrap();
    fs::write(d.path().join(NOMBRE_LLAVE_NUEVA), l.a_bytes()).unwrap();
    let bd = Bd::abrir(&d.path().join("spd.db"), &r.clave).unwrap();
    bd.rekey(&k2).unwrap();
    bd.cerrar().unwrap();
    // la contraseña vieja ya no abre (la base tiene la clave nueva)
    assert_eq!(codigo(almacen(d.path()).desbloquear(PASS)), COD_FICHERO);
    let mut a = almacen(d.path());
    a.desbloquear("nueva-contraseña").unwrap();
    assert_eq!(nombres(&a), ["Ana"]);
    assert!(!d.path().join(NOMBRE_LLAVE_NUEVA).exists());
    a.bloquear();
    almacen(d.path()).desbloquear("nueva-contraseña").unwrap();
}

// ───────────────────────────── sin contraseña de arranque ─────────────────────────────

#[test]
fn primer_uso_sin_contrasena_abre_con_el_sistema_y_con_la_clave_de_recuperacion() {
    let d = tempfile::tempdir().unwrap();
    let mut a = con(d.path(), ProtectorDoble::new("ana"));
    let r = a.crear(None, poblar("Ana")).unwrap();
    assert_eq!(a.modo_acceso(), Some(Modo::Sistema));
    a.bloquear();
    let mut b = con(d.path(), ProtectorDoble::new("ana"));
    b.desbloquear_con_sistema().unwrap();
    assert_eq!(nombres(&b), ["Ana"]);
    assert_eq!(codigo(b.verificar_contrasena(PASS)), COD_SIN_CONTRASENA);
    b.bloquear();
    assert_eq!(
        codigo(con(d.path(), ProtectorDoble::new("ana")).desbloquear(PASS)),
        COD_SIN_CONTRASENA
    );
    // otro usuario de Windows, sin protector, o un protector que devuelve basura
    assert_eq!(
        codigo(con(d.path(), ProtectorDoble::new("luis")).desbloquear_con_sistema()),
        COD_CLAVE_SISTEMA
    );
    assert_eq!(
        codigo(almacen(d.path()).desbloquear_con_sistema()),
        COD_PROTECTOR
    );
    let rompe = ProtectorDoble {
        rompe_al_descifrar: true,
        ..ProtectorDoble::new("ana")
    };
    assert_eq!(
        codigo(con(d.path(), rompe).desbloquear_con_sistema()),
        COD_FICHERO
    );
    // la clave de recuperación vuelve a ligar los datos al usuario de ahora, sin contraseña y sin perder nada
    let mut luis = con(d.path(), ProtectorDoble::new("luis"));
    luis.recuperar(&r.clave[..], None).unwrap();
    assert_eq!(nombres(&luis), ["Ana"]);
    luis.bloquear();
    con(d.path(), ProtectorDoble::new("luis"))
        .desbloquear_con_sistema()
        .unwrap();
    assert_eq!(
        codigo(con(d.path(), ProtectorDoble::new("ana")).desbloquear_con_sistema()),
        COD_CLAVE_SISTEMA
    );
}

#[test]
fn con_contrasena_el_sistema_da_con_contrasena() {
    let d = tempfile::tempdir().unwrap();
    almacen(d.path()).crear(Some(PASS), poblar("Ana")).unwrap();
    assert_eq!(
        codigo(con(d.path(), ProtectorDoble::new("ana")).desbloquear_con_sistema()),
        COD_CON_CONTRASENA
    );
}

#[test]
fn crear_sin_contrasena_con_un_protector_que_falla_no_escribe_nada() {
    let casos: Vec<Option<ProtectorDoble>> = vec![
        None,
        Some(ProtectorDoble {
            disponible: false,
            ..ProtectorDoble::new("a")
        }),
        Some(ProtectorDoble {
            no_cifra: true,
            ..ProtectorDoble::new("a")
        }),
        Some(ProtectorDoble {
            rompe_al_descifrar: true,
            ..ProtectorDoble::new("a")
        }),
    ];
    for p in casos {
        let d = tempfile::tempdir().unwrap();
        let mut a = Almacen::new(opciones(d.path(), p));
        assert_eq!(codigo(a.crear(None, poblar("Ana"))), COD_PROTECTOR);
        assert!(!a.existe());
        assert!(ficheros(d.path()).is_empty());
    }
}

#[test]
fn quitar_contrasena_no_rota_la_clave_y_conserva_los_datos() {
    let d = tempfile::tempdir().unwrap();
    let mut a = con(d.path(), ProtectorDoble::new("ana"));
    let r = a.crear(Some(PASS), poblar("Ana")).unwrap();
    assert_eq!(codigo(a.quitar_contrasena("no-es-esta")), COD_CONTRASENA);
    a.quitar_contrasena(PASS).unwrap();
    assert_eq!(a.modo_acceso(), Some(Modo::Sistema));
    assert_eq!(codigo(a.quitar_contrasena(PASS)), COD_YA_SIN_CONTRASENA);
    anadir(&a, "Beto");
    a.bloquear();
    let mut b = con(d.path(), ProtectorDoble::new("ana"));
    b.desbloquear_con_sistema().unwrap();
    assert_eq!(nombres(&b), ["Ana", "Beto"]);
    b.bloquear();
    // la clave de recuperación de siempre sigue valiendo
    con(d.path(), ProtectorDoble::new("ana"))
        .recuperar(&r.clave[..], None)
        .unwrap();
}

#[test]
fn quitar_contrasena_con_un_protector_que_no_recupera_no_cambia_nada() {
    let d = tempfile::tempdir().unwrap();
    let rompe = ProtectorDoble {
        rompe_al_descifrar: true,
        ..ProtectorDoble::new("ana")
    };
    let mut a = con(d.path(), rompe);
    a.crear(Some(PASS), poblar("Ana")).unwrap();
    let antes = fs::read(d.path().join("spd.llave")).unwrap();
    assert_eq!(codigo(a.quitar_contrasena(PASS)), COD_PROTECTOR);
    assert_eq!(fs::read(d.path().join("spd.llave")).unwrap(), antes);
    let mut sin = almacen(d.path());
    sin.desbloquear(PASS).unwrap();
    assert_eq!(codigo(sin.quitar_contrasena(PASS)), COD_PROTECTOR);
}

#[test]
fn poner_contrasena_rota_la_clave_y_conserva_los_datos() {
    let d = tempfile::tempdir().unwrap();
    let mut a = con(d.path(), ProtectorDoble::new("ana"));
    let vieja = a.crear(None, poblar("Ana")).unwrap();
    let nueva = a.poner_contrasena("nueva-contraseña").unwrap();
    assert_ne!(*nueva.clave, *vieja.clave);
    assert_eq!(a.modo_acceso(), Some(Modo::Contrasena));
    assert_eq!(codigo(a.poner_contrasena("otra")), COD_YA_CON_CONTRASENA);
    a.bloquear();
    assert_eq!(
        codigo(
            con(d.path(), ProtectorDoble::new("ana")).recuperar(&vieja.clave[..], Some("x-x-x-x"))
        ),
        COD_FICHERO
    );
    let mut b = almacen(d.path());
    b.desbloquear("nueva-contraseña").unwrap();
    assert_eq!(nombres(&b), ["Ana"]);
}

// ───────────────────────────── marcha atrás ─────────────────────────────

#[test]
fn restaurar_a_mano_una_base_antigua_se_detecta() {
    let d = tempfile::tempdir().unwrap();
    let mut a = con(d.path(), ProtectorDoble::new("ana"));
    a.crear(None, poblar("Ana")).unwrap();
    auditar(&mut a, 1);
    a.bloquear();
    let vieja = fs::read(d.path().join("spd.db")).unwrap();
    let mut b = con(d.path(), ProtectorDoble::new("ana"));
    b.desbloquear_con_sistema().unwrap();
    assert_eq!(b.comprobar_estado().unwrap(), EstadoRollback::Ok);
    auditar(&mut b, 2);
    auditar(&mut b, 3);
    b.bloquear();
    fs::write(d.path().join("spd.db"), vieja).unwrap();
    let mut c = con(d.path(), ProtectorDoble::new("ana"));
    c.desbloquear_con_sistema().unwrap();
    let EstadoRollback::Retroceso { guardado, actual } = c.comprobar_estado().unwrap() else {
        panic!("se esperaba retroceso")
    };
    assert_eq!((guardado.contador, actual.contador), (3, 1));
    // anotar sin permiso no baja el contador; con permiso, sí
    c.fijar_estado(false).unwrap();
    assert!(matches!(
        c.comprobar_estado().unwrap(),
        EstadoRollback::Retroceso { .. }
    ));
    c.fijar_estado(true).unwrap();
    assert_eq!(c.comprobar_estado().unwrap(), EstadoRollback::Ok);
}

#[test]
fn fichero_de_estado_manipulado_se_dice() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    a.crear(Some(PASS), poblar("Ana")).unwrap();
    auditar(&mut a, 1);
    a.bloquear();
    let ruta = d.path().join(NOMBRE_ESTADO);
    let mut j: serde_json::Value = serde_json::from_slice(&fs::read(&ruta).unwrap()).unwrap();
    j["contador"] = 0.into();
    fs::write(&ruta, serde_json::to_vec(&j).unwrap()).unwrap();
    let mut b = almacen(d.path());
    b.desbloquear(PASS).unwrap();
    assert!(matches!(
        b.comprobar_estado().unwrap(),
        EstadoRollback::Manipulado { .. }
    ));
}

#[test]
fn el_estado_sigue_valiendo_tras_cambiar_la_contrasena() {
    let d = tempfile::tempdir().unwrap();
    let mut a = almacen(d.path());
    a.crear(Some(PASS), poblar("Ana")).unwrap();
    auditar(&mut a, 1);
    auditar(&mut a, 2);
    a.cambiar_contrasena(PASS, "nueva-contraseña").unwrap();
    a.bloquear();
    let mut b = almacen(d.path());
    b.desbloquear("nueva-contraseña").unwrap();
    assert_eq!(b.comprobar_estado().unwrap(), EstadoRollback::Ok);
}
