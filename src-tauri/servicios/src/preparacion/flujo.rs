//! Consultas del flujo de trabajo: `buscarPorLote`, `listarAlertasCalidad`, `consultarBlisteres`, `colaRevision`,
//! `ultimosDatosCaja`, `opcionesSustitucion`, `listarAlbaranes` y `vistaAlbaranEntrega`.
//!
//! Son LECTURAS: no cambian ningún blíster. Lo que se decide con ellas (omitir, sustituir, reutilizar los datos de
//! una caja, validar) pasa por las funciones de siempre (`ciclo`), con sus comprobaciones y su auditoría.
//! La búsqueda por lote SÍ se audita (quién buscó y qué lote): es una consulta transversal de datos de salud.

use rusqlite::types::Value as SqlValor;
use spd_dominio::alertas_calidad::clave_cn;
use spd_dominio::cambios_blister::{
    comparar_equivalencia, comprobar_reutilizacion, CajaReutilizable,
};
use spd_dominio::consulta_blisteres::{normalizar_consulta, paginas, ColumnaOrden};
use spd_dominio::etiquetas::escapar_html as esc;
use spd_dominio::gs1::normalizar_cn;
use spd_dominio::js::trim_js;
use spd_dominio::trazabilidad_lote::{alerta_afecta, casa, preparar_busqueda};

use super::carga::{cn_referencia, datos_equivalencia, leer_momentos};
use super::entrega::{fecha_hora_local, html_firma, linea_farmacia, CSS_JUSTIFICANTE};
use super::util::*;
use crate::cima::url_aemps;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    AlbaranResumen, AlertaCalidadDto, BlisterConLote, BlisterEnCola, CajaConLote,
    EstadoPreparacion, FilaBlister, FiltroBlisteres, OpcionSustitucion, OpcionesSustitucionDto,
    PaginaBlisteres, PeticionBuscarLote, PeticionCola, PeticionUltimosDatos, ResultadoBuscarLote,
    TarjetaCola, UltimosDatosCaja, VistaImprimible,
};
use crate::error::ResultadoSpd;

fn estado_de(r: &R) -> EstadoPreparacion {
    serde_json::from_value(campo(r, "estado").clone()).unwrap_or(EstadoPreparacion::Anulado)
}

fn opt_id(v: &serde_json::Value) -> Option<i64> {
    opt_num(v).map(|x| x as i64)
}

// ───────────────────────────── Buscar por lote ─────────────────────────────

/// `buscarPorLote`: blísteres en los que se usó el lote (con su paciente, centro, periodo y estado) y cajas de ese
/// lote. Sin CN, casa el lote de CUALQUIER medicamento: en una retirada es mejor ver de más.
pub fn buscar_por_lote(
    ctx: &dyn Contexto,
    p: Option<&PeticionBuscarLote>,
) -> ResultadoSpd<ResultadoBuscarLote> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = p.cloned().unwrap_or_default();
    let b = preparar_busqueda(&p.lote, p.cn.as_deref()).map_err(invalido)?;
    // Se auditan ANTES de leer: quién buscó qué lote (y con qué CN).
    ctx.auditar(
        DatosAuditoria::new("buscar", "lote").con_motivo(match &b.cn {
            Some(cn) => format!("lote «{}» del CN {cn}", b.lote),
            None => format!("lote «{}» (cualquier medicamento)", b.lote),
        }),
    )?;
    // El cruce no se puede hacer en SQL (la clave quita separadores y ceros): se leen CN y lote de todas las cajas
    // y se filtran aquí con la regla del dominio.
    let todas_cajas = todas(
        bd,
        "SELECT e.id, e.paciente_id, e.cn, e.lote, e.caducidad, e.estado, e.unidades_restantes,
                COALESCE(m.nombre, 'CN ' || e.cn) AS medicamento, pa.nombre, pa.apellido1, pa.apellido2
           FROM envase e JOIN paciente pa ON pa.id = e.paciente_id LEFT JOIN medicamento m ON m.cn = e.cn
          ORDER BY e.id",
        [],
    )?;
    let afectadas: Vec<&R> = todas_cajas
        .iter()
        .filter(|r| casa(&b, &js_texto(campo(r, "cn")), &js_texto(campo(r, "lote"))))
        .collect();
    let cajas: Vec<CajaConLote> = afectadas
        .iter()
        .filter(|r| js_texto(campo(r, "estado")) == "en_uso")
        .map(|r| CajaConLote {
            envase_id: js_num(campo(r, "id")) as i64,
            paciente_id: js_num(campo(r, "paciente_id")) as i64,
            paciente_nombre: nombre_completo(r),
            cn: js_texto(campo(r, "cn")),
            medicamento: js_texto(campo(r, "medicamento")),
            lote: js_texto(campo(r, "lote")),
            caducidad: js_texto(campo(r, "caducidad")),
            estado: js_texto(campo(r, "estado")),
            unidades_restantes: js_num(campo(r, "unidades_restantes")),
        })
        .collect();
    let cajas_cn: Vec<String> = afectadas.iter().map(|r| js_texto(campo(r, "cn"))).collect();
    let mut blisteres = Vec::new();
    for caja in &afectadas {
        let eid = js_num(campo(caja, "id")) as i64;
        for r in todas(
            bd,
            "SELECT p.id, p.id_publico, p.paciente_id, p.fecha_inicio, p.fecha_fin, p.estado, p.preparado_en,
                    pa.nombre, pa.apellido1, pa.apellido2, c.nombre AS centro_nombre,
                    (SELECT MAX(en.entregado_en) FROM entrega en WHERE en.preparacion_id = p.id) AS entregado_en,
                    SUM(l.unidades) AS unidades
               FROM preparacion_linea l JOIN preparacion p ON p.id = l.preparacion_id
               JOIN paciente pa ON pa.id = p.paciente_id LEFT JOIN centro c ON c.id = pa.centro_id
              WHERE l.envase_id = ? GROUP BY p.id ORDER BY p.fecha_inicio DESC, p.id DESC",
            [eid],
        )? {
            blisteres.push(BlisterConLote {
                preparacion_id: js_num(campo(&r, "id")) as i64,
                id_publico: js_texto(campo(&r, "id_publico")),
                paciente_id: js_num(campo(&r, "paciente_id")) as i64,
                paciente_nombre: nombre_completo(&r),
                centro_nombre: opt_texto(campo(&r, "centro_nombre")),
                fecha_inicio: js_texto(campo(&r, "fecha_inicio")),
                fecha_fin: js_texto(campo(&r, "fecha_fin")),
                estado: estado_de(&r),
                preparado_en: opt_texto(campo(&r, "preparado_en")),
                entregado_en: opt_texto(campo(&r, "entregado_en")),
                cn: js_texto(campo(caja, "cn")),
                medicamento: js_texto(campo(caja, "medicamento")),
                lote: js_texto(campo(caja, "lote")),
                caducidad: js_texto(campo(caja, "caducidad")),
                unidades: js_num(campo(&r, "unidades")),
            });
        }
    }
    blisteres.sort_by(|a, b| {
        b.fecha_inicio
            .cmp(&a.fecha_inicio)
            .then(b.preparacion_id.cmp(&a.preparacion_id))
    });
    let cns: Vec<&str> = cajas_cn.iter().map(String::as_str).collect();
    let alertas = leer_alertas(bd)?
        .into_iter()
        .filter(|a| alerta_afecta(&b, a.cn.as_deref(), a.lote.as_deref(), &cns))
        .collect();
    Ok(ResultadoBuscarLote {
        busqueda: b,
        blisteres,
        cajas,
        alertas,
    })
}

fn leer_alertas(bd: &crate::bd::Bd) -> ResultadoSpd<Vec<AlertaCalidadDto>> {
    Ok(todas(
        bd,
        "SELECT id, referencia, cn, lote, fecha, descripcion, url FROM alerta_calidad ORDER BY id DESC",
        [],
    )?
    .iter()
    .map(|r| AlertaCalidadDto {
        id: js_num(campo(r, "id")) as i64,
        referencia: js_texto(campo(r, "referencia")),
        cn: opt_texto(campo(r, "cn")),
        lote: opt_texto(campo(r, "lote")),
        fecha: opt_texto(campo(r, "fecha")),
        descripcion: opt_texto(campo(r, "descripcion")),
        url: url_aemps(Some(campo(r, "url"))),
    })
    .collect())
}

/// `listarAlertasCalidad`: las alertas importadas, la más reciente primero (para enlazar con «Buscar por lote»).
pub fn listar_alertas_calidad(ctx: &dyn Contexto) -> ResultadoSpd<Vec<AlertaCalidadDto>> {
    exigir_sesion(ctx)?;
    leer_alertas(bd(ctx)?)
}

// ───────────────────────────── Consulta de blísteres ─────────────────────────────

const SQL_FILA: &str = "SELECT p.id, p.id_publico, p.paciente_id, p.estado, p.fecha_inicio, p.fecha_fin,
        p.preparado_en, p.corrige_preparacion_id, pa.nombre, pa.apellido1, pa.apellido2, pa.centro_id,
        c.nombre AS centro_nombre,
        (SELECT o.id_publico FROM preparacion o WHERE o.id = p.corrige_preparacion_id) AS corrige_id_publico,
        (SELECT n.id FROM preparacion n WHERE n.corrige_preparacion_id = p.id ORDER BY n.estado = 'anulado', n.id DESC LIMIT 1) AS corregido_por,
        (SELECT n.id_publico FROM preparacion n WHERE n.corrige_preparacion_id = p.id ORDER BY n.estado = 'anulado', n.id DESC LIMIT 1) AS corregido_por_id_publico
   FROM preparacion p JOIN paciente pa ON pa.id = p.paciente_id LEFT JOIN centro c ON c.id = pa.centro_id";

fn fila_blister(r: &R) -> FilaBlister {
    FilaBlister {
        id: js_num(campo(r, "id")) as i64,
        id_publico: js_texto(campo(r, "id_publico")),
        paciente_id: js_num(campo(r, "paciente_id")) as i64,
        paciente_nombre: nombre_completo(r),
        centro_id: opt_id(campo(r, "centro_id")),
        centro_nombre: opt_texto(campo(r, "centro_nombre")),
        estado: estado_de(r),
        fecha_inicio: js_texto(campo(r, "fecha_inicio")),
        fecha_fin: js_texto(campo(r, "fecha_fin")),
        preparado_en: opt_texto(campo(r, "preparado_en")),
        corrige_a: opt_id(campo(r, "corrige_preparacion_id")),
        corregido_por: opt_id(campo(r, "corregido_por")),
        corrige_a_id_publico: opt_texto(campo(r, "corrige_id_publico")),
        corregido_por_id_publico: opt_texto(campo(r, "corregido_por_id_publico")),
    }
}

/// `consultarBlisteres`: tabla paginada con filtros y orden. Las columnas de orden salen de una lista cerrada; lo
/// que escribe el usuario sólo llega como parámetro.
pub fn consultar_blisteres(
    ctx: &dyn Contexto,
    f: Option<&FiltroBlisteres>,
) -> ResultadoSpd<PaginaBlisteres> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let q = normalizar_consulta(&f.cloned().unwrap_or_default()).map_err(invalido)?;
    let mut donde = vec![format!("p.estado IN ({})", marcadores(q.estados.len()))];
    let mut valores: Vec<SqlValor> = q
        .estados
        .iter()
        .map(|e| SqlValor::Text(e.to_string()))
        .collect();
    match q.centro_id {
        Some(0) => donde.push("pa.centro_id IS NULL".into()),
        Some(c) => {
            donde.push("pa.centro_id = ?".into());
            valores.push(SqlValor::Integer(c));
        }
        None => {}
    }
    // Fechas: blísteres cuyo periodo toca el intervalo.
    if let Some(d) = &q.desde {
        donde.push("p.fecha_fin >= ?".into());
        valores.push(SqlValor::Text(d.clone()));
    }
    if let Some(h) = &q.hasta {
        donde.push("p.fecha_inicio <= ?".into());
        valores.push(SqlValor::Text(h.clone()));
    }
    if let Some(t) = &q.texto {
        donde.push(
            "(lower(pa.nombre || ' ' || pa.apellido1 || ' ' || COALESCE(pa.apellido2, '')) LIKE ? ESCAPE '\\'
              OR lower(COALESCE(c.nombre, '')) LIKE ? ESCAPE '\\' OR lower(p.id_publico) LIKE ? ESCAPE '\\')"
                .into(),
        );
        let patron = format!(
            "%{}%",
            t.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        for _ in 0..3 {
            valores.push(SqlValor::Text(patron.clone()));
        }
    }
    let donde = donde.join(" AND ");
    let total: i64 = bd.query_row(
        &format!("SELECT COUNT(*) FROM preparacion p JOIN paciente pa ON pa.id = p.paciente_id LEFT JOIN centro c ON c.id = pa.centro_id WHERE {donde}"),
        rusqlite::params_from_iter(valores.iter()),
        |r| r.get(0),
    )?;
    let columna = match q.orden {
        ColumnaOrden::Paciente => "pa.apellido1 COLLATE NOCASE {d}, pa.apellido2 COLLATE NOCASE {d}, pa.nombre COLLATE NOCASE {d}",
        ColumnaOrden::Centro => "c.nombre IS NULL, c.nombre COLLATE NOCASE {d}",
        ColumnaOrden::Id => "p.id_publico {d}",
        ColumnaOrden::Estado => "p.estado {d}",
        ColumnaOrden::FechaInicio => "p.fecha_inicio {d}",
        ColumnaOrden::FechaFin => "p.fecha_fin {d}",
        ColumnaOrden::FechaPreparacion => "p.preparado_en IS NULL, p.preparado_en {d}",
    }
    .replace("{d}", if q.descendente { "DESC" } else { "ASC" });
    let mut con_pagina = valores.clone();
    con_pagina.push(SqlValor::Integer(q.por_pagina));
    con_pagina.push(SqlValor::Integer(q.desplazamiento));
    let filas = todas(
        bd,
        &format!("{SQL_FILA} WHERE {donde} ORDER BY {columna}, p.id DESC LIMIT ? OFFSET ?"),
        rusqlite::params_from_iter(con_pagina.iter()),
    )?
    .iter()
    .map(fila_blister)
    .collect();
    Ok(PaginaBlisteres {
        filas,
        total,
        pagina: q.pagina,
        paginas: paginas(total, q.por_pagina),
        por_pagina: q.por_pagina,
    })
}

// ───────────────────────────── Cola de revisión ─────────────────────────────

/// `colaRevision`: blísteres PREPARADOS (pendientes de validar) agrupados por paciente. Sólo lee: la validación se
/// hace en Preparar, blíster a blíster y alvéolo a alvéolo.
pub fn cola_revision(
    ctx: &dyn Contexto,
    p: Option<&PeticionCola>,
) -> ResultadoSpd<Vec<TarjetaCola>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = p.cloned().unwrap_or_default();
    let texto = p
        .texto
        .as_deref()
        .map(|t| trim_js(t).to_lowercase())
        .filter(|t| !t.is_empty());
    let momentos = leer_momentos(bd, true)?;
    let ajustes = leer_ajustes_prep(bd)?;
    let filas = todas(
        bd,
        "SELECT p.id, p.id_publico, p.paciente_id, p.fecha_inicio, p.fecha_fin, p.preparado_en,
                up.nombre AS preparado_por, pa.nombre, pa.apellido1, pa.apellido2, pa.centro_id, pa.habitacion,
                c.nombre AS centro_nombre,
                (SELECT COUNT(DISTINCT l.tratamiento_id) FROM preparacion_linea l WHERE l.preparacion_id = p.id) AS medicamentos,
                (SELECT COUNT(*) FROM preparacion_omision o WHERE o.preparacion_id = p.id) AS omitidos,
                (SELECT COUNT(*) FROM preparacion_sustitucion s WHERE s.preparacion_id = p.id) AS sustituciones,
                (SELECT COUNT(*) FROM preparacion_verificacion v WHERE v.preparacion_id = p.id AND v.origen = 'datos_reutilizados') AS reutilizados
           FROM preparacion p JOIN paciente pa ON pa.id = p.paciente_id
           LEFT JOIN centro c ON c.id = pa.centro_id LEFT JOIN usuario up ON up.id = p.preparado_por
          WHERE p.estado = 'preparado'
          ORDER BY c.nombre IS NULL, c.nombre COLLATE NOCASE, pa.apellido1 COLLATE NOCASE, pa.nombre COLLATE NOCASE, p.fecha_inicio, p.id",
        [],
    )?;
    let mut out: Vec<TarjetaCola> = Vec::new();
    for r in &filas {
        let centro_id = opt_id(campo(r, "centro_id"));
        match p.centro_id {
            Some(0) if centro_id.is_some() => continue,
            Some(c) if c != 0 && centro_id != Some(c) => continue,
            _ => {}
        }
        let nombre = nombre_completo(r);
        let centro_nombre = opt_texto(campo(r, "centro_nombre"));
        if let Some(t) = &texto {
            let donde = format!(
                "{} {} {}",
                nombre.to_lowercase(),
                centro_nombre.as_deref().unwrap_or("").to_lowercase(),
                js_texto(campo(r, "id_publico")).to_lowercase()
            );
            if !donde.contains(t.as_str()) {
                continue;
            }
        }
        let inicio = js_texto(campo(r, "fecha_inicio"));
        let fin = js_texto(campo(r, "fecha_fin"));
        let dias = spd_dominio::js::round_js(dias_entre(&inicio, &fin)) + 1.0;
        let tarjetas = spd_dominio::disposicion_blister::construir_mapas(
            &inicio,
            dias,
            &momentos,
            ajustes.disposicion,
        )
        .map_or(0, |m| m.len() as i64);
        let blister = BlisterEnCola {
            preparacion_id: js_num(campo(r, "id")) as i64,
            id_publico: js_texto(campo(r, "id_publico")),
            fecha_inicio: inicio,
            fecha_fin: fin,
            preparado_por: opt_texto(campo(r, "preparado_por")),
            preparado_en: opt_texto(campo(r, "preparado_en")),
            tarjetas,
            medicamentos: js_num(campo(r, "medicamentos")) as i64,
            omitidos: js_num(campo(r, "omitidos")) as i64,
            sustituciones: js_num(campo(r, "sustituciones")) as i64,
            datos_reutilizados: js_num(campo(r, "reutilizados")) as i64,
        };
        let pid = js_num(campo(r, "paciente_id")) as i64;
        match out.iter_mut().find(|t| t.paciente_id == pid) {
            Some(t) => t.blisteres.push(blister),
            None => out.push(TarjetaCola {
                paciente_id: pid,
                paciente_nombre: nombre,
                centro_id,
                centro_nombre,
                habitacion: opt_texto(campo(r, "habitacion")),
                blisteres: vec![blister],
            }),
        }
    }
    Ok(out)
}

// ───────────────────────────── Cargar últimos datos ─────────────────────────────

/// `ultimosDatosCaja`: la última caja de ese CN usada para ese paciente (en un blíster no anulado), con el motivo por
/// el que NO se podría reutilizar. No registra nada: reutilizarla exige confirmarlo al marcar el blíster como
/// preparado, que vuelve a comprobarlo todo y lo audita como «datos reutilizados».
pub fn ultimos_datos_caja(
    ctx: &dyn Contexto,
    p: Option<&PeticionUltimosDatos>,
) -> ResultadoSpd<Option<UltimosDatosCaja>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = p.cloned().unwrap_or_default();
    let cn = normalizar_cn(&p.cn).ok_or_else(|| invalido("Falta el CN del medicamento."))?;
    if p.paciente_id <= 0 {
        return Err(invalido("Falta el paciente."));
    }
    let Some(r) = una(
        bd,
        "SELECT e.id, e.cn, e.lote, e.caducidad, e.numero_serie, e.estado, e.unidades_restantes, p.id_publico
           FROM preparacion_linea l JOIN envase e ON e.id = l.envase_id JOIN preparacion p ON p.id = l.preparacion_id
          WHERE e.paciente_id = ? AND e.cn = ? AND p.estado <> 'anulado'
          ORDER BY p.id DESC, l.id DESC LIMIT 1",
        rusqlite::params![p.paciente_id, cn],
    )?
    else {
        return Ok(None);
    };
    let envase_id = js_num(campo(&r, "id")) as i64;
    let caja = CajaReutilizable {
        envase_id,
        lote: js_texto(campo(&r, "lote")),
        caducidad: js_texto(campo(&r, "caducidad")),
        numero_serie: opt_texto(campo(&r, "numero_serie")),
        estado: js_texto(campo(&r, "estado")),
        unidades_restantes: js_num(campo(&r, "unidades_restantes")),
        en_reparto: p.envases_reparto.contains(&envase_id),
    };
    // Sin la confirmación: si lo único que falta es confirmar, no hay problema.
    let problema = comprobar_reutilizacion(&caja, &hoy_iso(ctx), true).err();
    Ok(Some(UltimosDatosCaja {
        envase_id,
        cn: js_texto(campo(&r, "cn")),
        lote: caja.lote,
        caducidad: caja.caducidad,
        numero_serie: caja.numero_serie,
        unidades_restantes: caja.unidades_restantes,
        usada_en: js_texto(campo(&r, "id_publico")),
        problema,
    }))
}

// ───────────────────────────── Sustituir medicamento ─────────────────────────────

/// `opcionesSustitucion`: CN de las cajas en custodia del tratamiento distintos del de referencia, cada uno con su
/// comparación (mismo principio activo, dosis y forma). Si falta un dato para comparar, sale como NO equivalente.
pub fn opciones_sustitucion(
    ctx: &dyn Contexto,
    tratamiento_id: f64,
) -> ResultadoSpd<OpcionesSustitucionDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    if !(tratamiento_id.is_finite() && tratamiento_id.fract() == 0.0 && tratamiento_id > 0.0) {
        return Err(invalido("Falta el tratamiento."));
    }
    let tid = tratamiento_id as i64;
    let t = una(
        bd,
        "SELECT cn_preferente FROM tratamiento WHERE id = ?",
        [tid],
    )?
    .ok_or_else(|| no_encontrado("Ese tratamiento no existe."))?;
    let referencia = cn_referencia(bd, tid, opt_texto(campo(&t, "cn_preferente")).as_deref())?;
    let original = match &referencia {
        Some(c) => Some(datos_equivalencia(bd, c)?),
        None => None,
    };
    let mut opciones = Vec::new();
    for r in todas(
        bd,
        "SELECT cn, COUNT(*) AS cajas FROM envase WHERE tratamiento_id = ? AND estado = 'en_uso' GROUP BY cn ORDER BY cn",
        [tid],
    )? {
        let cn = js_texto(campo(&r, "cn"));
        if referencia
            .as_deref()
            .is_some_and(|c| clave_cn(Some(c)) == clave_cn(Some(&cn)))
        {
            continue;
        }
        let sustituto = datos_equivalencia(bd, &cn)?;
        let equivalencia = match &original {
            Some(o) => comparar_equivalencia(o, &sustituto),
            None => spd_dominio::cambios_blister::Equivalencia {
                equivalente: false,
                motivos: vec![
                    "El tratamiento no tiene un medicamento de referencia con el que comparar.".into(),
                ],
                apariencia_cambia: true,
            },
        };
        opciones.push(OpcionSustitucion {
            nombre: sustituto.nombre.clone(),
            descripcion: sustituto.descripcion.clone(),
            cn,
            equivalencia,
            cajas: js_num(campo(&r, "cajas")) as i64,
        });
    }
    Ok(OpcionesSustitucionDto {
        nombre_referencia: original.map(|o| o.nombre),
        cn_referencia: referencia,
        opciones,
    })
}

// ───────────────────────────── Albaranes ─────────────────────────────

/// `listarAlbaranes`: entregas por lotes, la más reciente primero (de un centro o de todos).
pub fn listar_albaranes(
    ctx: &dyn Contexto,
    centro_id: Option<f64>,
) -> ResultadoSpd<Vec<AlbaranResumen>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let c = centro_id
        .filter(|c| c.is_finite() && *c > 0.0)
        .map(|c| c as i64);
    Ok(todas(
        bd,
        "SELECT a.id, a.id_publico, a.centro_id, c.nombre AS centro_nombre, a.fecha, a.recibido_por,
                (SELECT COUNT(*) FROM albaran_linea l WHERE l.albaran_id = a.id) AS blisteres
           FROM albaran_entrega a JOIN centro c ON c.id = a.centro_id
          WHERE ?1 IS NULL OR a.centro_id = ?1 ORDER BY a.fecha DESC, a.id DESC LIMIT 200",
        [c],
    )?
    .iter()
    .map(|r| AlbaranResumen {
        id: js_num(campo(r, "id")) as i64,
        id_publico: js_texto(campo(r, "id_publico")),
        centro_id: js_num(campo(r, "centro_id")) as i64,
        centro_nombre: js_texto(campo(r, "centro_nombre")),
        fecha: js_texto(campo(r, "fecha")),
        recibido_por: opt_texto(campo(r, "recibido_por")),
        blisteres: js_num(campo(r, "blisteres")) as i64,
    })
    .collect())
}

/// `vistaAlbaranEntrega`: albarán imprimible de una entrega por lotes al centro: blísteres entregados (paciente,
/// identificador y periodo), quién recoge y huecos para la firma y el sello del centro. Texto genérico, sin la
/// marca del programa.
pub fn vista_albaran_entrega(ctx: &dyn Contexto, albaran_id: f64) -> ResultadoSpd<VistaImprimible> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    if !(albaran_id.is_finite() && albaran_id.fract() == 0.0 && albaran_id > 0.0) {
        return Err(invalido("Falta la entrega."));
    }
    let id = albaran_id as i64;
    let a = una(
        bd,
        "SELECT a.*, c.nombre AS centro_nombre, c.direccion AS centro_direccion, COALESCE(u.nombre, '—') AS usuario_nombre
           FROM albaran_entrega a JOIN centro c ON c.id = a.centro_id LEFT JOIN usuario u ON u.id = a.entregado_por
          WHERE a.id = ?",
        [id],
    )?
    .ok_or_else(|| no_encontrado("Esa entrega no existe."))?;
    let firma: Option<Vec<u8>> = bd.query_row(
        "SELECT firma FROM albaran_entrega WHERE id = ?",
        [id],
        |f| f.get(0),
    )?;
    let lineas = todas(
        bd,
        "SELECT p.id_publico, p.fecha_inicio, p.fecha_fin, pa.nombre, pa.apellido1, pa.apellido2, pa.habitacion
           FROM albaran_linea l JOIN entrega e ON e.id = l.entrega_id JOIN preparacion p ON p.id = e.preparacion_id
           JOIN paciente pa ON pa.id = p.paciente_id WHERE l.albaran_id = ?
          ORDER BY pa.apellido1 COLLATE NOCASE, pa.nombre COLLATE NOCASE, p.fecha_inicio",
        [id],
    )?;
    ctx.auditar(
        DatosAuditoria::new("ver", "centro")
            .con_id(js_texto(campo(&a, "centro_id")))
            .con_motivo(format!("albarán de la entrega por lotes {id}")),
    )?;
    let (farmacia, con_nombre) = linea_farmacia(bd)?;
    let numero = js_texto(campo(&a, "id_publico"))
        .replace('-', "")
        .chars()
        .take(8)
        .collect::<String>()
        .to_uppercase();
    let filas: String = lineas
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let codigo = js_texto(campo(l, "id_publico"))
                .replace('-', "")
                .chars()
                .take(8)
                .collect::<String>()
                .to_uppercase();
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} – {}</td></tr>",
                i + 1,
                esc(&nombre_completo(l)),
                esc(&opt_texto(campo(l, "habitacion")).unwrap_or_else(|| "—".into())),
                esc(&codigo),
                esc(&formato_fecha_v(campo(l, "fecha_inicio"))),
                esc(&formato_fecha_v(campo(l, "fecha_fin"))),
            )
        })
        .collect();
    let firma_html = if firma.is_some() {
        html_firma(firma.as_deref())
    } else {
        "<div class=\"hueco\"></div>".to_string()
    };
    let css = format!(
        "{CSS_JUSTIFICANTE} .firmas{{display:flex;gap:24px;margin-top:16px}} .firmas>div{{flex:1}} .hueco{{border:1px solid #444;height:90px;border-radius:4px}}"
    );
    let html = format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>Albarán de entrega</title><style>{css}</style></head><body><main>\
<h1>Albarán de entrega de medicación en sistema personalizado de dosificación</h1><p>{farmacia}</p>\
<table><tbody>\
<tr><th>Albarán</th><td>{}</td></tr>\
<tr><th>Centro</th><td>{}</td></tr>\
<tr><th>Dirección</th><td>{}</td></tr>\
<tr><th>Fecha y hora</th><td>{}</td></tr>\
<tr><th>Entrega</th><td>{}</td></tr>\
<tr><th>Recoge</th><td>{}</td></tr>\
</tbody></table>\
<h2>Blísteres entregados ({})</h2>\
<table><thead><tr><th>#</th><th>Paciente</th><th>Habitación</th><th>Blíster</th><th>Periodo</th></tr></thead><tbody>{filas}</tbody></table>\
<div class=\"firmas\"><div><h2>Firma de quien recoge</h2>{firma_html}</div><div><h2>Sello del centro</h2><div class=\"hueco\"></div></div></div>\
<p class=\"pie\">Quien firma deja constancia de haber recibido los blísteres relacionados.</p>\
</main></body></html>",
        esc(&numero),
        esc(&js_texto(campo(&a, "centro_nombre"))),
        esc(&opt_texto(campo(&a, "centro_direccion")).unwrap_or_else(|| "—".into())),
        esc(&fecha_hora_local(&js_texto(campo(&a, "fecha")))),
        esc(&js_texto(campo(&a, "usuario_nombre"))),
        esc(&opt_texto(campo(&a, "recibido_por")).unwrap_or_else(|| "—".into())),
        lineas.len(),
    );
    let faltan: Vec<String> = if con_nombre {
        vec![]
    } else {
        vec!["farmacia.nombre".into()]
    };
    Ok(VistaImprimible {
        html,
        imprimible: faltan.is_empty(),
        problemas: faltan
            .iter()
            .map(|f| format!("falta el dato «{f}»"))
            .collect(),
        faltan,
    })
}
