//! `spd.llave`: traduce lo de `tests/seguridad.test.ts` y `tests/acceso-sin-contrasena.test.ts` que sigue aplicando
//! a la envoltura de la clave (la carga ya no va en este fichero: la autentica SQLCipher, ver `pruebas/bd.rs`).
use std::time::Instant;

use crate::error::*;
use crate::llave::*;
use crate::protector::doble::ProtectorDoble;
use crate::protector::ProtectorClave;

pub const KDF: ParametrosKdf = ParametrosKdf { m: 64, t: 1, p: 1 };

fn codigo<T>(r: Result<T, ErrorSpd>) -> String {
    match r {
        Ok(_) => "SIN_ERROR".into(),
        Err(e) => e.codigo,
    }
}

fn crear(pass: &str) -> (Vec<u8>, ClaveDatos) {
    let k = nueva_clave_datos();
    let l = envolver_con_contrasena(&k, pass, &KDF).unwrap();
    (l.a_bytes(), k)
}

fn abrir(bytes: &[u8], pass: &str) -> ResultadoSpd<ClaveDatos> {
    abrir_con_contrasena(&Llave::leer(bytes)?, pass)
}

fn editar(bytes: &[u8], f: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    f(&mut v);
    serde_json::to_vec(&v).unwrap()
}

#[test]
fn ida_y_vuelta_con_contrasena() {
    let (f, k) = crear("contraseña correcta");
    assert_eq!(*abrir(&f, "contraseña correcta").unwrap(), *k);
    assert_eq!(Llave::leer(&f).unwrap().modo(), Modo::Contrasena);
}

#[test]
fn la_clave_de_datos_es_aleatoria_dos_almacenes_no_comparten_clave() {
    let (a, ka) = crear("x1234567");
    let (b, kb) = crear("x1234567");
    assert_ne!(*ka, *kb);
    assert_ne!(a, b);
}

#[test]
fn contrasena_incorrecta_da_contrasena_incorrecta() {
    let (f, _) = crear("buena-buena");
    assert_eq!(codigo(abrir(&f, "mala-mala")), COD_CONTRASENA);
    assert_eq!(codigo(abrir(&f, "")), COD_CONTRASENA);
    assert_eq!(codigo(abrir(&f, "BUENA-BUENA")), COD_CONTRASENA);
}

#[test]
fn no_se_crea_una_llave_con_contrasena_vacia() {
    assert_eq!(
        codigo(envolver_con_contrasena(&nueva_clave_datos(), "", &KDF)),
        COD_CONTRASENA_VACIA
    );
}

#[test]
fn la_contrasena_se_normaliza_nfkc() {
    // «é» compuesta (U+00E9) y descompuesta (e + U+0301) abren lo mismo; también la anchura completa.
    let (f, k) = crear("caf\u{e9}-cafe");
    assert_eq!(*abrir(&f, "cafe\u{301}-cafe").unwrap(), *k);
    assert_eq!(
        *abrir(&f, "\u{ff43}\u{ff41}\u{ff46}\u{e9}-cafe").unwrap(),
        *k
    );
    assert_eq!(codigo(abrir(&f, "cafe-cafe")), COD_CONTRASENA);
}

#[test]
fn nada_en_claro_ni_la_clave_ni_la_contrasena() {
    let (f, k) = crear("secreto-1234");
    let contiene = |aguja: &[u8]| f.windows(aguja.len()).any(|w| w == aguja);
    assert!(!contiene(&k[..]));
    assert!(!contiene(b"secreto-1234"));
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&k[..]);
    assert!(!contiene(&b64.as_bytes()[..20]));
}

#[test]
fn un_solo_bit_cambiado_en_cualquier_byte_hace_fallar_la_apertura() {
    let (f, _) = crear("mi-contraseña-1");
    for i in 0..f.len() {
        let mut mal = f.clone();
        mal[i] ^= 0x01;
        assert_ne!(
            codigo(abrir(&mal, "mi-contraseña-1")),
            "SIN_ERROR",
            "byte {i}"
        );
    }
}

#[test]
fn un_fichero_truncado_en_cualquier_longitud_no_abre() {
    let (f, _) = crear("mi-contraseña-1");
    for n in 0..f.len() {
        assert_ne!(
            codigo(abrir(&f[..n], "mi-contraseña-1")),
            "SIN_ERROR",
            "longitud {n}"
        );
    }
}

#[test]
fn bytes_anadidos_al_final_tampoco_pasan() {
    let (mut f, _) = crear("mi-contraseña-1");
    f.push(0);
    assert_eq!(codigo(abrir(&f, "mi-contraseña-1")), COD_FICHERO);
}

#[test]
fn cabecera_reescrita_va_autenticada() {
    let (f, _) = crear("mi-contraseña-1");
    // parámetro cambiado (dentro de lo aceptable): la AAD ya no cuadra
    let otro = editar(&f, |v| v["kdf"]["m"] = 128.into());
    assert_eq!(codigo(abrir(&otro, "mi-contraseña-1")), COD_CONTRASENA);
    // otra sal válida
    let sal = editar(&f, |v| v["kdf"]["sal"] = "AAAAAAAAAAAAAAAAAAAAAA==".into());
    assert_eq!(codigo(abrir(&sal, "mi-contraseña-1")), COD_CONTRASENA);
    // modo cambiado: falta lo del sistema
    let modo = editar(&f, |v| v["modo"] = "sistema".into());
    assert_eq!(codigo(abrir(&modo, "mi-contraseña-1")), COD_FICHERO);
}

#[test]
fn parametros_hostiles_se_rechazan_sin_calcularlos() {
    let (f, _) = crear("mi-contraseña-1");
    for (campo, valor) in [
        ("m", 1u64 << 30),
        ("t", 1000),
        ("p", 64),
        ("m", 4),
        ("t", 0),
    ] {
        let x = editar(&f, |v| v["kdf"][campo] = valor.into());
        let t0 = Instant::now();
        assert_eq!(
            codigo(abrir(&x, "mi-contraseña-1")),
            COD_FICHERO,
            "{campo}={valor}"
        );
        assert!(t0.elapsed().as_millis() < 500);
    }
    // memoria × pasadas por encima del tope, aunque cada uno por separado pase
    let x = editar(&f, |v| {
        v["kdf"]["m"] = 262_144.into();
        v["kdf"]["t"] = 10.into();
    });
    assert_eq!(codigo(abrir(&x, "mi-contraseña-1")), COD_FICHERO);
    assert!(!kdf_aceptable(&ParametrosKdf {
        m: 262_144,
        t: 10,
        p: 1
    }));
    assert!(kdf_aceptable(&KDF_POR_DEFECTO));
}

#[test]
fn lo_que_no_es_un_fichero_de_claves_se_rechaza_con_un_error_claro() {
    assert_eq!(codigo(Llave::leer(&[0u8; 100])), COD_FICHERO);
    assert_eq!(codigo(Llave::leer(&[])), COD_FICHERO);
    assert_eq!(codigo(Llave::leer(b"{}")), COD_FICHERO);
    assert_eq!(
        codigo(Llave::leer(&vec![b' '; LLAVE_MAX_B + 1])),
        COD_FICHERO
    );
    let (f, _) = crear("mi-contraseña-1");
    let v9 = editar(&f, |v| v["version"] = 9.into());
    assert_eq!(codigo(Llave::leer(&v9)), COD_VERSION_FICHERO);
    let ajeno = editar(&f, |v| v["formato"] = "otra.cosa".into());
    assert_eq!(codigo(Llave::leer(&ajeno)), COD_FICHERO);
    let de_mas = editar(&f, |v| v["extra"] = 1.into());
    assert_eq!(codigo(Llave::leer(&de_mas)), COD_FICHERO);
    let corto = editar(&f, |v| v["nonce"] = "AAAA".into());
    assert_eq!(codigo(Llave::leer(&corto)), COD_FICHERO);
    let mal_b64 = editar(&f, |v| v["cifrado"] = "@@@".into());
    assert_eq!(codigo(Llave::leer(&mal_b64)), COD_FICHERO);
}

#[test]
fn cada_envoltura_usa_sal_y_nonce_nuevos() {
    let k = nueva_clave_datos();
    let a = envolver_con_contrasena(&k, "mi-contraseña-1", &KDF).unwrap();
    let b = envolver_con_contrasena(&k, "mi-contraseña-1", &KDF).unwrap();
    let (
        Llave::Contrasena {
            sal: sa, nonce: na, ..
        },
        Llave::Contrasena {
            sal: sb, nonce: nb, ..
        },
    ) = (&a, &b)
    else {
        panic!()
    };
    assert_ne!(sa, sb);
    assert_ne!(na, nb);
    assert_ne!(a.a_bytes(), b.a_bytes());
}

#[test]
fn los_parametros_por_defecto_son_argon2id_64_mib_3_1_y_quedan_escritos() {
    assert_eq!(
        KDF_POR_DEFECTO,
        ParametrosKdf {
            m: 65_536,
            t: 3,
            p: 1
        }
    );
    let k = nueva_clave_datos();
    let f = envolver_con_contrasena(&k, "mi-contraseña-1", &KDF_POR_DEFECTO)
        .unwrap()
        .a_bytes();
    let v: serde_json::Value = serde_json::from_slice(&f).unwrap();
    assert_eq!(v["formato"], "spd.llave");
    assert_eq!(v["version"], 1);
    assert_eq!(v["kdf"]["alg"], "argon2id");
    assert_eq!(v["kdf"]["v"], 19);
    assert_eq!(v["kdf"]["m"], 65_536);
    assert_eq!(v["kdf"]["t"], 3);
    assert_eq!(v["kdf"]["p"], 1);
    assert_eq!(*abrir(&f, "mi-contraseña-1").unwrap(), *k);
    assert_eq!(codigo(abrir(&f, "mi-contraseña-2")), COD_CONTRASENA);
}

#[test]
fn kdf_por_migrar_compara_con_el_objetivo() {
    let (f, _) = crear("x");
    let l = Llave::leer(&f).unwrap();
    assert!(l.kdf_por_migrar(&KDF_POR_DEFECTO));
    assert!(!l.kdf_por_migrar(&KDF));
    let s =
        envolver_con_protector(&nueva_clave_datos(), Some(&ProtectorDoble::new("ana"))).unwrap();
    assert!(!s.kdf_por_migrar(&KDF_POR_DEFECTO));
}

// ───────────────────────────── modo sistema ─────────────────────────────

#[test]
fn sistema_ida_y_vuelta_con_el_protector_y_sin_la_clave_en_claro() {
    let p = ProtectorDoble::new("ana");
    let k = nueva_clave_datos();
    let f = envolver_con_protector(&k, Some(&p)).unwrap().a_bytes();
    let l = Llave::leer(&f).unwrap();
    assert_eq!(l.modo(), Modo::Sistema);
    assert_eq!(*abrir_con_protector(&l, Some(&p)).unwrap(), *k);
    assert!(!f.windows(32).any(|w| w == &k[..]));
    let v: serde_json::Value = serde_json::from_slice(&f).unwrap();
    assert_eq!(v["modo"], "sistema");
    assert_eq!(v["sistema"]["alg"], "dpapi");
}

#[test]
fn sistema_otro_usuario_sin_protector_y_modos_cruzados() {
    let f =
        envolver_con_protector(&nueva_clave_datos(), Some(&ProtectorDoble::new("ana"))).unwrap();
    assert_eq!(
        codigo(abrir_con_protector(&f, Some(&ProtectorDoble::new("luis")))),
        COD_CLAVE_SISTEMA
    );
    assert_eq!(codigo(abrir_con_protector(&f, None)), COD_PROTECTOR);
    assert_eq!(
        codigo(abrir_con_contrasena(&f, "mi-contraseña")),
        COD_SIN_CONTRASENA
    );
    let (c, _) = crear("mi-contraseña");
    let c = Llave::leer(&c).unwrap();
    assert_eq!(
        codigo(abrir_con_protector(&c, Some(&ProtectorDoble::new("ana")))),
        COD_CON_CONTRASENA
    );
}

#[test]
fn sistema_cualquier_byte_tocado_falla() {
    let p = ProtectorDoble::new("ana");
    let k = nueva_clave_datos();
    let f = envolver_con_protector(&k, Some(&p)).unwrap().a_bytes();
    for i in 0..f.len() {
        let mut x = f.clone();
        x[i] ^= 1;
        let r = Llave::leer(&x).and_then(|l| abrir_con_protector(&l, Some(&p)));
        // Si la llave tocada aún se lee y descifra, no puede dar la clave buena: SQLCipher la rechazará.
        if let Ok(otra) = r {
            assert_ne!(*otra, *k, "byte {i}");
        }
    }
}

#[test]
fn envolver_con_un_protector_que_falla_no_da_llave() {
    let k = nueva_clave_datos();
    let no_disp = ProtectorDoble {
        disponible: false,
        ..ProtectorDoble::new("a")
    };
    let no_cifra = ProtectorDoble {
        no_cifra: true,
        ..ProtectorDoble::new("a")
    };
    let rompe = ProtectorDoble {
        rompe_al_descifrar: true,
        ..ProtectorDoble::new("a")
    };
    assert_eq!(codigo(envolver_con_protector(&k, None)), COD_PROTECTOR);
    for p in [&no_disp, &no_cifra, &rompe] {
        assert_eq!(
            codigo(envolver_con_protector(&k, Some(p as &dyn ProtectorClave))),
            COD_PROTECTOR
        );
    }
    let e = envolver_con_protector(&k, Some(&no_disp)).unwrap_err();
    assert!(
        e.mensaje.contains("Windows no ofrece su almacén"),
        "{}",
        e.mensaje
    );
}

#[test]
fn clave_de_longitud_distinta_de_32_es_clave_invalida() {
    assert_eq!(codigo(clave_desde_bytes(&[0u8; 16])), COD_CLAVE_INVALIDA);
}

#[test]
fn la_envoltura_lleva_la_cabecera_como_aad() {
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    use aes_gcm::{Aes256Gcm, Nonce};
    use base64::Engine;
    let k = nueva_clave_datos();
    let sal = vec![7u8; 16];
    let sal_b64 = base64::engine::general_purpose::STANDARD.encode(&sal);
    let derivada = derivar("mi-contraseña-1", &sal, &KDF).unwrap();
    let cifrar = |aad: &[u8]| {
        Aes256Gcm::new_from_slice(&derivada[..])
            .unwrap()
            .encrypt(Nonce::from_slice(&[1u8; 12]), Payload { msg: &k[..], aad })
            .unwrap()
    };
    let llave = |cifrado| Llave::Contrasena {
        kdf: KDF,
        sal_b64: sal_b64.clone(),
        sal: sal.clone(),
        nonce: [1u8; 12],
        cifrado,
    };
    // misma contraseña y misma clave derivada, pero sin la cabecera autenticada: no abre
    assert_eq!(
        codigo(abrir_con_contrasena(&llave(cifrar(b"")), "mi-contraseña-1")),
        COD_CONTRASENA
    );
    // la cabecera canónica es exactamente ésta
    let canonica = format!("SPD-llave|1|contrasena|argon2id|19|64|1|1|{sal_b64}");
    assert_eq!(aad(&KDF, &sal_b64), canonica.as_bytes());
    let buena = llave(cifrar(canonica.as_bytes()));
    assert_eq!(
        *abrir_con_contrasena(&buena, "mi-contraseña-1").unwrap(),
        *k
    );
    let releida = Llave::leer(&buena.a_bytes()).unwrap();
    assert_eq!(
        *abrir_con_contrasena(&releida, "mi-contraseña-1").unwrap(),
        *k
    );
}

#[cfg(not(windows))]
#[test]
fn fuera_de_windows_el_protector_del_sistema_no_esta_disponible_y_lo_dice() {
    let p = crate::protector::protector_del_sistema();
    assert!(!p.disponible());
    assert!(p.motivo_no_disponible().contains("almacén de claves"));
    let e = envolver_con_protector(&nueva_clave_datos(), Some(p.as_ref())).unwrap_err();
    assert_eq!(e.codigo, COD_PROTECTOR);
}
