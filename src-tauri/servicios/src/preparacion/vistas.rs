//! Port del antiguo `src/servicios/preparacion/vistas.ts`: HTML imprimible de una preparación (etiqueta con el motor de
//! etiquetas del dominio y hoja A4 del paciente) y los métodos `vistaEtiqueta` / `vistaHojaPaciente`.
//!
//! Reglas (regla 1): nada se imprime «a medias»; sólo una preparación VALIDADA (o entregada) es imprimible, las
//! demás llevan marca de agua; todo valor que entra en el HTML se escapa.

use serde_json::{json, Value};
use spd_dominio::correccion_blister::{
    anotar_en_plantilla, codigo_blister, nota_corrige, problema_sustituido, MARCA_SUSTITUIDO,
};
use spd_dominio::etiquetas::{
    escapar_html as esc, formatear_unidades, plantilla_doc07_resumible, renderizar_etiqueta,
    MedicamentoToma, Plantilla, TomaEntrada,
};
use spd_dominio::etiquetas_hoja::plantilla_para_tamano;
use spd_dominio::js::{cmp_utf16, cortar_utf16, trim_js};

use super::carga::Cargado;
use super::ciclo::{cargado_de, ids_cajas, leer_prep, quien_de};
use super::util::*;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{TamanoMm, VistaImprimible};
use crate::error::ResultadoSpd;

const PENDIENTE: &str = "——";

pub(super) fn imprimible_estado(estado: &str) -> bool {
    estado == "validado" || estado == "entregado"
}

pub(super) fn marca_agua(estado: &str) -> Option<&'static str> {
    if estado == "anulado" {
        return Some("ANULADA");
    }
    if imprimible_estado(estado) {
        None
    } else {
        Some("SIN VALIDAR")
    }
}

/// Lo que una corrección añade a los documentos de un blíster: el código del blíster al que corrige (si es una
/// corrección) y el del que lo sustituye (si es un original anulado por una corrección).
pub(super) struct MarcaCorreccion {
    pub corrige: Option<String>,
    pub sustituido_por: Option<String>,
}

pub(super) fn marca_correccion(prep: &R) -> MarcaCorreccion {
    let estado = js_texto(campo(prep, "estado"));
    MarcaCorreccion {
        corrige: opt_texto(campo(prep, "corrige_id_publico")).map(|x| codigo_blister(&x)),
        sustituido_por: opt_texto(campo(prep, "corregido_por_id_publico"))
            .filter(|_| estado == "anulado")
            .map(|x| codigo_blister(&x)),
    }
}

/// Lo que el ESTADO del blíster hace con un documento ya compuesto: si no está validado (o entregado), no es
/// imprimible, se dice por qué y lleva marca de agua («SIN VALIDAR», «ANULADA» o, si lo sustituye una corrección,
/// «ANULADA · SUSTITUIDA»). Única copia para la etiqueta, la hoja y la etiqueta de la tarjeta.
pub(super) fn aplicar_estado(
    prep: &R,
    html: String,
    imprimible: &mut bool,
    problemas: &mut Vec<String>,
) -> String {
    let estado = js_texto(campo(prep, "estado"));
    let sustituido = marca_correccion(prep).sustituido_por;
    if !imprimible_estado(&estado) {
        *imprimible = false;
        problemas.insert(
            0,
            match (&sustituido, estado.as_str()) {
                (Some(c), _) => problema_sustituido(c),
                (None, "anulado") => "La preparación está anulada: no se imprime.".to_string(),
                _ => "La preparación no está validada: sólo es un borrador (SIN VALIDAR)."
                    .to_string(),
            },
        );
    }
    if html.is_empty() {
        return html;
    }
    match (sustituido.is_some(), marca_agua(&estado)) {
        (true, Some(_)) => con_marca_agua(&html, MARCA_SUSTITUIDO),
        (_, Some(m)) => con_marca_agua(&html, m),
        _ => html,
    }
}

/// Inserta la marca de agua (texto grande en diagonal) en el documento.
pub(super) fn con_marca_agua(html: &str, texto: &str) -> String {
    let css = "<style>.marca-agua{position:fixed;left:0;top:0;right:0;bottom:0;display:flex;align-items:center;justify-content:center;\
font:bold 22mm Arial,Helvetica,sans-serif;color:rgba(200,0,0,.28);transform:rotate(-30deg);pointer-events:none;z-index:99;text-align:center}</style>";
    html.replacen("</head>", &format!("{css}</head>"), 1)
        .replacen(
            "</body>",
            &format!("<div class=\"marca-agua\">{}</div></body>", esc(texto)),
            1,
        )
}

fn iniciales(u: Option<&R>) -> String {
    match u.and_then(|u| texto_no_vacio(campo(u, "iniciales"))) {
        Some(s) => trim_js(s).to_string(),
        None => PENDIENTE.to_string(),
    }
}

// ───────────────────────── etiqueta ─────────────────────────

/// Plantilla por defecto: la del doc 07 (100×150 mm). Sin teléfono de farmacia, no se pide ese dato.
pub fn plantilla_etiqueta_por_defecto(
    tiene_telefono: bool,
    tamano: Option<&TamanoMm>,
) -> Plantilla {
    let mut p = match tamano {
        Some(t) => plantilla_para_tamano(t.ancho_mm, t.alto_mm),
        None => plantilla_doc07_resumible(),
    };
    p.formato_es = Some(true);
    p.exigir_descripcion = Some(false);
    if !tiene_telefono {
        if let Some(b) = p.bloques.first_mut() {
            b.contenido = Some("{{farmacia.nombre}}".to_string());
        }
    }
    p
}

/// Tomas de la etiqueta: una entrada por fecha y momento, con todos los medicamentos y lotes.
pub fn tomas_para_etiqueta(c: &Cargado) -> Vec<TomaEntrada> {
    let momento = |id: i64| c.aux.momentos.iter().find(|m| m.id == id);
    let mut lineas = c.res.lineas_reparto.clone();
    lineas.sort_by(|a, b| {
        cmp_utf16(&a.fecha, &b.fecha)
            .then_with(|| {
                let oa = momento(a.momento_id).map_or(0.0, |m| m.orden);
                let ob = momento(b.momento_id).map_or(0.0, |m| m.orden);
                oa.partial_cmp(&ob).unwrap_or(std::cmp::Ordering::Equal)
            })
            .then(a.momento_id.cmp(&b.momento_id))
            .then(a.tratamiento_id.cmp(&b.tratamiento_id))
    });
    let mut grupos: Vec<((String, i64), TomaEntrada)> = Vec::new();
    for l in &lineas {
        let k = (l.fecha.clone(), l.momento_id);
        let i = match grupos.iter().position(|(g, _)| *g == k) {
            Some(i) => i,
            None => {
                let nombre = momento(l.momento_id)
                    .map_or_else(|| format!("momento {}", l.momento_id), |m| m.nombre.clone());
                grupos.push((
                    k,
                    TomaEntrada {
                        fecha: l.fecha.clone(),
                        momento_nombre: nombre,
                        medicamentos: Vec::new(),
                    },
                ));
                grupos.len() - 1
            }
        };
        let desc = c
            .aux
            .envase(l.envase_id)
            .and_then(|e| e.descripcion.clone())
            .filter(|d| !d.is_empty());
        grupos[i].1.medicamentos.push(MedicamentoToma {
            nombre: l.nombre.clone(),
            unidades: l.unidades,
            lote: l.lote.clone(),
            caducidad: l.caducidad.clone(),
            descripcion: desc,
        });
    }
    grupos.into_iter().map(|(_, g)| g).collect()
}

fn o_vacio(f: Option<&R>, k: &str) -> Value {
    match f.map(|f| campo(f, k)) {
        Some(v) if !v.is_null() => v.clone(),
        _ => json!(""),
    }
}

pub fn etiqueta_html(
    prep: &R,
    c: &Cargado,
    quien: &(Option<R>, Option<R>),
    alertas: &[String],
    tamano: Option<&TamanoMm>,
) -> VistaImprimible {
    let f = c.aux.farmacia.as_ref();
    let telefono = f
        .and_then(|f| texto_no_vacio(campo(f, "telefono")))
        .map(str::to_string);
    let mut plantilla = plantilla_etiqueta_por_defecto(telefono.is_some(), tamano);
    // Una corrección lo dice en la etiqueta, en la línea del periodo. Si la plantilla no tiene esa línea, no se
    // imprime (no sale una corrección sin decirlo).
    let corrige = marca_correccion(prep).corrige.map(|c| nota_corrige(&c));
    let sin_hueco = corrige.is_some() && !anotar_en_plantilla(&mut plantilla, "{{periodo.inicio}}");
    let mut datos = json!({
        "farmacia": { "nombre": o_vacio(f, "nombre"), "direccion": o_vacio(f, "direccion"), "telefono": telefono.clone().unwrap_or_default() },
        "paciente": {
            "nombre_completo": c.paciente.nombre_completo,
            "id_corto": cortar_utf16(&js_texto_o_vacio(campo(&c.aux.paciente, "id_publico")), 8),
        },
        "preparacion": { "id_publico": js_texto(campo(prep, "id_publico")), "caducidad": js_texto(campo(prep, "caducidad_spd")) },
        "periodo": { "inicio": js_texto(campo(prep, "fecha_inicio")), "fin": js_texto(campo(prep, "fecha_fin")) },
        "prep": { "iniciales": iniciales(quien.0.as_ref()) },
        "val": { "iniciales": iniciales(quien.1.as_ref()) },
        "tomas": serde_json::to_value(tomas_para_etiqueta(c)).unwrap_or(Value::Null),
        "aparte": c.res.aparte.iter().map(|a| c.aux.aparte_textos.get(&a.tratamiento_id).cloned().unwrap_or_else(|| a.nombre.clone()))
            .chain(c.res.omitidos.iter().map(texto_saltado)).collect::<Vec<_>>(),
        // Siempre: sin las unidades que pide la pauta el dominio no da la etiqueta por imprimible.
        "unidadesEsperadas": c.res.unidades_esperadas,
    });
    if let Some(n) = &corrige {
        datos["correccion"] = json!({ "nota": n });
    }
    let r = renderizar_etiqueta(&plantilla, &datos);
    let mut problemas = r.problemas.clone();
    let mut imprimible = r.imprimible;
    for a in alertas {
        problemas.push(a.clone());
        imprimible = false;
    }
    if sin_hueco {
        imprimible = false;
        problemas.push(format!(
            "La plantilla de la etiqueta no tiene la línea del periodo, donde se indica «{}»: no se imprime.",
            corrige.clone().unwrap_or_default()
        ));
    }
    if r.html.is_empty() {
        imprimible = false;
    }
    let html = aplicar_estado(prep, r.html.clone(), &mut imprimible, &mut problemas);
    VistaImprimible {
        html,
        imprimible,
        problemas,
        faltan: r.faltan,
    }
}

// ───────────────────────── hoja A4 ─────────────────────────

const DIAS: [&str; 7] = [
    "Lunes",
    "Martes",
    "Miércoles",
    "Jueves",
    "Viernes",
    "Sábado",
    "Domingo",
];

const CSS_HOJA: &str = "@page{size:210mm 297mm;margin:10mm}html,body{margin:0;padding:0}body{font-family:Arial,Helvetica,sans-serif;font-size:9pt;color:#000}\
h1{font-size:14pt;margin:0 0 2mm}h2{font-size:10.5pt;margin:4mm 0 1.5mm}p{margin:0 0 1.5mm}\
table{border-collapse:collapse;width:100%;margin-bottom:2mm}th,td{border:0.3mm solid #000;padding:1mm 1.5mm;vertical-align:top;text-align:left}\
th{background:#eee}td.vacia{background:#f3f3f3;color:#777}td.celda b{font-size:10pt}.fila-dia{white-space:nowrap;font-weight:bold}\
.aviso{border:0.5mm solid #b45309;padding:1.5mm;margin:2mm 0;font-weight:bold}.cabecera{display:flex;justify-content:space-between;align-items:flex-start}\
.codigo{width:24mm;height:24mm}.pie{margin-top:4mm;font-size:8pt}\
tr,li{break-inside:avoid}thead{display:table-header-group}li{white-space:pre-line;overflow-wrap:anywhere;margin-bottom:1mm}\
.como{margin-top:1mm;font-weight:bold;white-space:pre-line;overflow-wrap:anywhere}.sin-caja{color:#b00;font-weight:bold}";

fn persona(u: Option<&R>, en: &Value) -> String {
    match u {
        Some(u) => format!(
            "{} ({}){}",
            esc(&js_texto(campo(u, "nombre"))),
            esc(&iniciales(Some(u))),
            if veraz(en) {
                format!(" el {}", esc(&formato_fecha(&js_texto(en))))
            } else {
                String::new()
            }
        ),
        None => PENDIENTE.to_string(),
    }
}

pub fn hoja_html(
    prep: &R,
    c: &Cargado,
    quien: &(Option<R>, Option<R>),
    alertas: &[String],
) -> VistaImprimible {
    let f = c.aux.farmacia.as_ref();
    let mut faltan: Vec<String> = Vec::new();
    let mut problemas: Vec<String> = Vec::new();

    // Cajas usadas (todas, con su lote y caducidad): sin lote o caducidad no se imprime la definitiva.
    let mut cajas: Vec<(i64, i64)> = Vec::new(); // (envase, tratamiento) en orden de aparición
    for l in &c.res.lineas_reparto {
        if !cajas.iter().any(|x| x.0 == l.envase_id) {
            cajas.push((l.envase_id, l.tratamiento_id));
        }
    }
    for (id, _) in &cajas {
        let e = c.aux.envase(*id);
        if e.is_none_or(|e| trim_js(&e.lote).is_empty()) {
            faltan.push(format!("caja {id}.lote"));
        }
        if e.is_none_or(|e| trim_js(&e.caducidad).is_empty()) {
            faltan.push(format!("caja {id}.caducidad"));
        }
    }
    if c.res.lineas_reparto.is_empty() {
        faltan.push("tomas".to_string());
    }

    let n_mapas = c.res.mapas.len();
    let mapas_html: String = c
        .res
        .mapas
        .iter()
        .map(|mapa| {
            let celdas: Vec<_> = c.alveolos.iter().filter(|a| a.mapa == mapa.indice as i64).collect();
            let cab: String = mapa
                .columnas
                .iter()
                .map(|m| {
                    let hora = m.hora.as_deref().filter(|h| !h.is_empty()).map(|h| format!("<br><small>{}</small>", esc(h))).unwrap_or_default();
                    format!("<th>{}{hora}</th>", esc(&m.nombre))
                })
                .collect();
            let filas: String = mapa
                .filas
                .iter()
                .enumerate()
                .map(|(r, fila)| {
                    let etiqueta = match &fila.fecha {
                        None => "—".to_string(),
                        Some(fe) => {
                            let d = fila.dia_semana.unwrap_or(1) - 1;
                            let dia = if (0..7).contains(&d) { DIAS[d as usize] } else { "" };
                            format!("{} {}", esc(dia), esc(&formato_fecha(fe).chars().take(5).collect::<String>()))
                        }
                    };
                    let tds: String = (0..mapa.columnas.len())
                        .map(|col| {
                            let a = celdas.iter().find(|a| a.fila == r as i64 && a.columna == col as i64);
                            match a {
                                None => "<td class=\"vacia\">—</td>".to_string(),
                                Some(a) if a.fecha.is_none() => "<td class=\"vacia\">—</td>".to_string(),
                                Some(a) if a.contenido.is_empty() => "<td class=\"celda\">—</td>".to_string(),
                                Some(a) => {
                                    let partes: Vec<String> = a
                                        .contenido
                                        .iter()
                                        .map(|x| {
                                            let letra = c.leyenda.iter().find(|l| l.tratamiento_id == x.tratamiento_id).map_or("?", |l| l.letra.as_str());
                                            let base = format!("<b>{}</b> ×{}", esc(letra), esc(&formatear_unidades(x.unidades)));
                                            if x.envase_id.is_none() {
                                                format!("<span class=\"sin-caja\">{base} (sin caja)</span>")
                                            } else {
                                                base
                                            }
                                        })
                                        .collect();
                                    format!("<td class=\"celda\">{}</td>", partes.join("<br>"))
                                }
                            }
                        })
                        .collect();
                    format!("<tr><td class=\"fila-dia\">{etiqueta}</td>{tds}</tr>")
                })
                .collect();
            format!(
                "<h2>Blíster {} de {n_mapas} · del {} al {}</h2><table><thead><tr><th>Día</th>{cab}</tr></thead><tbody>{filas}</tbody></table>",
                mapa.indice + 1,
                esc(&formato_fecha(&mapa.desde)),
                esc(&formato_fecha(&mapa.hasta))
            )
        })
        .collect();

    let leyenda_filas: String = c
        .leyenda
        .iter()
        .filter(|l| c.res.lineas_reparto.iter().any(|x| x.tratamiento_id == l.tratamiento_id))
        .map(|l| {
            let lotes = cajas
                .iter()
                .filter(|(_, t)| *t == l.tratamiento_id)
                .filter_map(|(id, _)| c.aux.envase(*id))
                .map(|e| {
                    format!(
                        "Lote {} · cad. {} · CN {}",
                        esc(if e.lote.is_empty() { "⟦lote⟧" } else { &e.lote }),
                        esc(&if e.caducidad.is_empty() { "⟦caducidad⟧".to_string() } else { formato_fecha(&e.caducidad) }),
                        esc(&e.cn)
                    )
                })
                .collect::<Vec<_>>()
                .join("<br>");
            let desc = match l.descripcion.as_deref().filter(|d| !d.is_empty()) {
                Some(d) => esc(d),
                None => "sin descripción física".to_string(),
            };
            // Las «Instrucciones para la toma» de la pauta de estos días, junto a su medicamento y tal como se escribieron.
            let como: String = l
                .instrucciones
                .iter()
                .map(|i| format!("<div class=\"como\" data-instrucciones>{}</div>", esc(i)))
                .collect();
            format!(
                "<tr><td><b>{}</b></td><td>{}<br><small>{}</small>{como}</td><td>{desc}</td><td>{lotes}</td></tr>",
                esc(&l.letra),
                esc(&l.nombre),
                esc(&l.abreviatura)
            )
        })
        .collect();

    let aparte: String = c
        .res
        .aparte
        .iter()
        .map(|a| {
            format!(
                "<li>{}</li>",
                esc(&c
                    .aux
                    .aparte_textos
                    .get(&a.tratamiento_id)
                    .cloned()
                    .unwrap_or_else(|| a.nombre.clone()))
            )
        })
        .chain(
            c.res
                .omitidos
                .iter()
                .map(|o| format!("<li>{}</li>", esc(&texto_saltado(o)))),
        )
        .collect();
    let fuera = if js_num(campo(prep, "fuera_de_estandar")) == 1.0 {
        format!(
            "<p class=\"aviso\">Validez de {} días: supera los 14 de los documentos de referencia (desviación registrada).</p>",
            esc(&js_texto(campo(prep, "validez_dias")))
        )
    } else {
        String::new()
    };
    let prep_por = persona(quien.0.as_ref(), campo(prep, "preparado_en"));
    let val_por = persona(quien.1.as_ref(), campo(prep, "validado_en"));
    let farmacia_linea = ["nombre", "direccion", "telefono"]
        .iter()
        .filter_map(|k| f.and_then(|f| texto_no_vacio(campo(f, k))))
        .map(esc)
        .collect::<Vec<_>>()
        .join(" · ");
    if f.and_then(|f| texto_no_vacio(campo(f, "nombre"))).is_none() {
        faltan.push("farmacia.nombre".to_string());
    }

    let id_publico = js_texto(campo(prep, "id_publico"));
    let mc = marca_correccion(prep);
    let correccion = [
        mc.corrige.as_deref().map(|c| {
            format!(
                "<p class=\"aviso\" data-correccion=\"corrige\">{}. Sustituye a ese blíster, que queda anulado: no use el anterior.</p>",
                esc(&nota_corrige(c))
            )
        }),
        mc.sustituido_por.as_deref().map(|c| {
            format!(
                "<p class=\"aviso\" data-correccion=\"sustituido\">ANULADO. {}: no use este blíster.</p>",
                esc(&spd_dominio::correccion_blister::nota_sustituido(c))
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect::<String>();
    let html = format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>Plan de administración</title><style>{CSS_HOJA}</style></head><body><main>\
<div class=\"cabecera\"><div><h1>Plan de administración del SPD</h1><p>{farmacia_linea}</p>\
<p><b>Paciente:</b> {}</p>\
<p><b>Periodo:</b> del {} al {} · <b>Caduca el SPD:</b> {}</p>\
<p><b>Preparado por:</b> {prep_por} · <b>Validado por:</b> {val_por}</p></div>\
<div class=\"codigo\" data-codigo=\"{}\" data-simbologia=\"qrcode\"></div></div>\
{correccion}{fuera}{mapas_html}\
<h2>Medicamentos</h2><table><thead><tr><th>Letra</th><th>Medicamento</th><th>Descripción física</th><th>Lotes y caducidades</th></tr></thead><tbody>{leyenda_filas}</tbody></table>\
{}\
<p class=\"pie\">Identificador del SPD: {}. Consérvelo en lugar seco, protegido de la luz y la humedad, y no lo use pasada la fecha de caducidad del SPD.</p>\
</main></body></html>",
        esc(&c.paciente.nombre_completo),
        esc(&formato_fecha_v(campo(prep, "fecha_inicio"))),
        esc(&formato_fecha_v(campo(prep, "fecha_fin"))),
        esc(&formato_fecha_v(campo(prep, "caducidad_spd"))),
        esc(&id_publico),
        if aparte.is_empty() { String::new() } else { format!("<h2>Administrar aparte (no va en el blíster)</h2><ul>{aparte}</ul>") },
        esc(&cortar_utf16(&id_publico, 8)),
    );

    for f2 in &faltan {
        problemas.push(format!("falta el dato «{f2}»"));
    }
    let mut imprimible = faltan.is_empty();
    for a in alertas {
        problemas.push(a.clone());
        imprimible = false;
    }
    let html = aplicar_estado(prep, html, &mut imprimible, &mut problemas);
    VistaImprimible {
        html,
        imprimible,
        problemas,
        faltan,
    }
}

// ───────────────────────── API ─────────────────────────

/// Cómo sale un medicamento saltado (omitido en este blíster) en la etiqueta y en la hoja: con «(*)» y el motivo.
fn texto_saltado(o: &spd_dominio::cambios_blister::Omitido) -> String {
    format!(
        "{} — {}: {}",
        o.nombre,
        spd_dominio::cambios_blister::MARCA_SALTADO,
        o.motivo
    )
}

pub fn vista_etiqueta(
    ctx: &dyn Contexto,
    id: f64,
    tamano: Option<&TamanoMm>,
) -> ResultadoSpd<VistaImprimible> {
    if let Some(t) = tamano {
        let fuera = |x: f64| !x.is_finite() || !(20.0..=300.0).contains(&x);
        if fuera(t.ancho_mm) || fuera(t.alto_mm) {
            return Err(invalido(
                "El tamaño de la etiqueta debe estar entre 20 y 300 mm.",
            ));
        }
    }
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let c = cargado_de(ctx, bd, &prep, &u)?;
    ctx.auditar(
        DatosAuditoria::new("ver", "preparacion")
            .con_id(js_num(campo(&prep, "id")) as i64)
            .con_motivo("vista de la etiqueta"),
    )?;
    let alertas = super::carga::alertas_sobre_cajas(bd, &ids_cajas(&c))?;
    Ok(etiqueta_html(
        &prep,
        &c,
        &quien_de(bd, &prep)?,
        &alertas,
        tamano,
    ))
}

pub fn vista_hoja_paciente(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<VistaImprimible> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let prep = leer_prep(bd, id)?;
    let c = cargado_de(ctx, bd, &prep, &u)?;
    ctx.auditar(
        DatosAuditoria::new("ver", "preparacion")
            .con_id(js_num(campo(&prep, "id")) as i64)
            .con_motivo("vista de la hoja del paciente"),
    )?;
    let alertas = super::carga::alertas_sobre_cajas(bd, &ids_cajas(&c))?;
    Ok(hoja_html(&prep, &c, &quien_de(bd, &prep)?, &alertas))
}
