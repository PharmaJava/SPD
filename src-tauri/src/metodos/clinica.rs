//! Grupo «Clínica base» del contrato: `ApiClinica` hasta `importarAlertaCalidad`: panel, pacientes, centros, contactos,
//! salud, medicamentos, tratamientos, pautas y envases.
//!
//! Los métodos están portados: cada uno lee sus argumentos y llama al servicio de `spd_servicios::clinica`. Este
//! fichero es sólo de este grupo.

use std::sync::Arc;

use serde_json::Value;
use spd_servicios::clinica::{
    afectados, envases, medicamentos, pacientes, panel, pedido, situacion, tratamientos,
};
use spd_servicios::contrato::{
    AlertaCalidadEntrada, AtcEntrada, CentroEntrada, CentroNombreTipo, ContactoEntrada,
    EntradaEnvaseParams, EstadoBajaPaciente, EstadoCierreEnvase, FiltroPacientes,
    MedicamentoParcial, NuevoPaciente, PautaDto, RevisionHecha, SaludEntrada, TratamientoEntrada,
};

use super::{arg, arg_opcional, con_contexto, responder};
use crate::estado::EstadoApp;

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "panelHoy",
    "sugerirInicio",
    "listarPacientes",
    "obtenerPaciente",
    "guardarPaciente",
    "darDeBajaPaciente",
    "reactivarPaciente",
    "registrarRevision",
    "listarCentros",
    "guardarCentro",
    "obtenerOCrearCentro",
    "resumenOrigen",
    "listarContactos",
    "guardarContacto",
    "listarSalud",
    "guardarSalud",
    "buscarMedicamentos",
    "obtenerMedicamento",
    "guardarMedicamento",
    "analizarFichaTecnica",
    "fichasIncompletas",
    "listarTratamientos",
    "guardarTratamiento",
    "guardarPauta",
    "finalizarTratamiento",
    "blisteresAfectados",
    "listarEnvases",
    "comprobarEntradaEnvase",
    "registrarEnvase",
    "cerrarEnvase",
    "ajustarUnidadesEnvase",
    "importarAlertaCalidad",
    "guardarAtcMedicamento",
    "nombreGrupoAtc",
    "necesidadesPedido",
];

/// Estado propio del grupo: cuándo se auditó por última vez un listado de pacientes de cada sesión (una vez por
/// minuto y tipo, como el TS).
#[derive(Default)]
pub struct EstadoGrupo {
    pub listado: Arc<pacientes::EstadoListado>,
}

/// `finPrevistoPeriodo` que puede traer el objeto de entrada de envase (no está en el contrato; el TS lo lee).
fn fin_previsto(args: &[Value]) -> Option<String> {
    args.first()
        .and_then(|v| v.get("finPrevistoPeriodo"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// `estado` que trae el objeto de `guardarPaciente` (no está en `NuevoPaciente`, pero el TS lo lee para reactivar).
fn estado_pedido(args: &[Value]) -> Option<String> {
    args.first()
        .and_then(|v| v.get("estado"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Atiende `metodo` si es de este grupo (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    Some(match metodo {
        // panelHoy() → PanelHoy
        "panelHoy" => responder(|| con_contexto(estado, panel::panel_hoy)),
        // sugerirInicio(pacienteId: number) → PlanAgenda
        "sugerirInicio" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| panel::sugerir_inicio(ctx, id))
        }),
        // listarPacientes(filtro?: { texto?: string; estado?: EstadoPaciente | 'todos'; centroId?: number; origen?: OrigenPaciente; centroTipo?: TipoCentro }) → PacienteResumen[]
        "listarPacientes" => responder(|| {
            let f: Option<FiltroPacientes> = arg_opcional(args, 0)?;
            let listado = estado.nucleo().clinica.listado.clone();
            con_contexto(estado, |ctx| {
                pacientes::listar_pacientes(ctx, &listado, f.as_ref())
            })
        }),
        // obtenerPaciente(id: number) → PacienteDto
        "obtenerPaciente" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| pacientes::obtener_paciente(ctx, id))
        }),
        // guardarPaciente(p: NuevoPaciente) → PacienteDto
        "guardarPaciente" => responder(|| {
            let p: NuevoPaciente = arg(args, 0)?;
            let e = estado_pedido(args);
            con_contexto(estado, |ctx| {
                pacientes::guardar_paciente(ctx, &p, e.as_deref())
            })
        }),
        // darDeBajaPaciente(id: number, motivo: string, estado: Exclude<EstadoPaciente, 'activo'>) → PacienteDto
        "darDeBajaPaciente" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            let e: EstadoBajaPaciente = arg(args, 2)?;
            con_contexto(estado, |ctx| {
                pacientes::dar_de_baja_paciente(ctx, id, motivo.as_deref(), e)
            })
        }),
        // reactivarPaciente(id: number, motivo: string, fueUnError?: boolean) → PacienteDto
        "reactivarPaciente" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            let error: Option<bool> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| {
                situacion::reactivar_paciente(ctx, id, motivo.as_deref(), error == Some(true))
            })
        }),
        // registrarRevision(r: { pacienteId: number; proxima: string; nota?: string }) → PacienteDto
        "registrarRevision" => responder(|| {
            let r: RevisionHecha = arg(args, 0)?;
            con_contexto(estado, |ctx| situacion::registrar_revision(ctx, &r))
        }),
        // listarCentros() → CentroDto[]
        "listarCentros" => responder(|| con_contexto(estado, pacientes::listar_centros)),
        // guardarCentro(c: Omit<CentroDto, 'id' | 'tipo' | 'activo'> & { id?: number; tipo?: TipoCentro; activo?: boolean }) → CentroDto
        "guardarCentro" => responder(|| {
            let c: CentroEntrada = arg(args, 0)?;
            con_contexto(estado, |ctx| pacientes::guardar_centro(ctx, &c))
        }),
        // obtenerOCrearCentro(c: { nombre: string; tipo: TipoCentro }) → { centro: CentroDto; creado: boolean }
        "obtenerOCrearCentro" => responder(|| {
            let c: CentroNombreTipo = arg(args, 0)?;
            con_contexto(estado, |ctx| pacientes::obtener_o_crear_centro(ctx, &c))
        }),
        // resumenOrigen() → ResumenOrigen
        "resumenOrigen" => responder(|| con_contexto(estado, pacientes::resumen_origen)),
        // listarContactos(pacienteId: number) → ContactoDto[]
        "listarContactos" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| pacientes::listar_contactos(ctx, id))
        }),
        // guardarContacto(c: Omit<ContactoDto, 'id'> & { id?: number }) → ContactoDto
        "guardarContacto" => responder(|| {
            let c: ContactoEntrada = arg(args, 0)?;
            con_contexto(estado, |ctx| pacientes::guardar_contacto(ctx, &c))
        }),
        // listarSalud(pacienteId: number) → SaludDatoDto[]
        "listarSalud" => responder(|| {
            let id: f64 = arg(args, 0)?;
            con_contexto(estado, |ctx| pacientes::listar_salud(ctx, id))
        }),
        // guardarSalud(s: Omit<SaludDatoDto, 'id'> & { id?: number }) → SaludDatoDto
        "guardarSalud" => responder(|| {
            let s: SaludEntrada = arg(args, 0)?;
            con_contexto(estado, |ctx| pacientes::guardar_salud(ctx, &s))
        }),
        // buscarMedicamentos(texto: string) → MedicamentoDto[]
        "buscarMedicamentos" => responder(|| {
            let t: Option<String> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| {
                medicamentos::buscar_medicamentos(ctx, t.as_deref())
            })
        }),
        // obtenerMedicamento(cn: string) → MedicamentoDto | null
        "obtenerMedicamento" => responder(|| {
            let cn: String = arg(args, 0)?;
            con_contexto(estado, |ctx| medicamentos::obtener_medicamento(ctx, &cn))
        }),
        // guardarMedicamento(m: Partial<MedicamentoDto> & { cn: string; nombre: string }, confirmarDescripcion?: boolean) → MedicamentoDto
        "guardarMedicamento" => responder(|| {
            let m: MedicamentoParcial = arg(args, 0)?;
            let confirmar: Option<bool> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                medicamentos::guardar_medicamento(ctx, &m, confirmar.unwrap_or(false))
            })
        }),
        // analizarFichaTecnica(textoSeccion3: string, nombre?: string, formaFarmaceutica?: string) → { descripcion: PropuestaDescripcion; aptitud: Clasificacion | null }
        "analizarFichaTecnica" => responder(|| {
            let t: String = arg(args, 0)?;
            let n: Option<String> = arg_opcional(args, 1)?;
            let f: Option<String> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| {
                medicamentos::analizar_ficha_tecnica(ctx, &t, n.as_deref(), f.as_deref())
            })
        }),
        // fichasIncompletas() → MedicamentoDto[]
        "fichasIncompletas" => responder(|| con_contexto(estado, medicamentos::fichas_incompletas)),
        // listarTratamientos(pacienteId: number, incluirFinalizados?: boolean) → TratamientoDto[]
        "listarTratamientos" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let fin: Option<bool> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                tratamientos::listar_tratamientos(ctx, id, fin.unwrap_or(false))
            })
        }),
        // guardarTratamiento(t: { id?: number; pacienteId: number; principioActivo: string; dosisTexto?: string; cnPreferente?: string; indicacion?: string; emblistable: boolean; motivoNoEmblistable?: string; notaFarmaceutico?: string }) → TratamientoDto
        "guardarTratamiento" => responder(|| {
            let t: TratamientoEntrada = arg(args, 0)?;
            con_contexto(estado, |ctx| tratamientos::guardar_tratamiento(ctx, &t))
        }),
        // guardarPauta(tratamientoId: number, pauta: PautaDto) → TratamientoDto
        "guardarPauta" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let p: PautaDto = arg(args, 1)?;
            con_contexto(estado, |ctx| tratamientos::guardar_pauta(ctx, id, &p))
        }),
        // finalizarTratamiento(id: number, motivo: string) → TratamientoDto
        "finalizarTratamiento" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let m: Option<String> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                tratamientos::finalizar_tratamiento(ctx, id, m.as_deref())
            })
        }),
        // blisteresAfectados(pacienteId?: number) → BlisterAfectadoDto[]
        "blisteresAfectados" => responder(|| {
            let id: Option<f64> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| afectados::listar_blisteres_afectados(ctx, id))
        }),
        // listarEnvases(pacienteId: number, incluirCerrados?: boolean) → EnvaseDto[]
        "listarEnvases" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let c: Option<bool> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| {
                envases::listar_envases(ctx, id, c.unwrap_or(false))
            })
        }),
        // comprobarEntradaEnvase(e: EntradaEnvaseParams) → ResultadoEntradaEnvase
        "comprobarEntradaEnvase" => responder(|| {
            let e: EntradaEnvaseParams = arg(args, 0)?;
            let fin = fin_previsto(args);
            con_contexto(estado, |ctx| {
                envases::comprobar_entrada_envase(ctx, &e, fin.as_deref())
            })
        }),
        // registrarEnvase(e: EntradaEnvaseParams) → ResultadoEntradaEnvase
        "registrarEnvase" => responder(|| {
            let e: EntradaEnvaseParams = arg(args, 0)?;
            let fin = fin_previsto(args);
            con_contexto(estado, |ctx| {
                envases::registrar_envase(ctx, &e, fin.as_deref())
            })
        }),
        // cerrarEnvase(id: number, estado: 'devuelto' | 'retirado' | 'desechado', motivo: string) → EnvaseDto
        "cerrarEnvase" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let e: EstadoCierreEnvase = arg(args, 1)?;
            let m: Option<String> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| {
                envases::cerrar_envase(ctx, id, e, m.as_deref())
            })
        }),
        // ajustarUnidadesEnvase(id: number, unidades: number, motivo: string) → EnvaseDto
        "ajustarUnidadesEnvase" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let u: f64 = arg(args, 1)?;
            let m: Option<String> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| {
                envases::ajustar_unidades_envase(ctx, id, u, m.as_deref())
            })
        }),
        // importarAlertaCalidad(a: { referencia: string; cn?: string; lote?: string; fecha?: string; descripcion?: string; url?: string }) → TrazabilidadAlerta
        // guardarAtcMedicamento(cn: string, atc: { codigos; origen; niveles? }, confirmar?: boolean) → MedicamentoDto
        "guardarAtcMedicamento" => responder(|| {
            let cn: String = arg(args, 0)?;
            let a: AtcEntrada = arg(args, 1)?;
            let confirmar: Option<bool> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| {
                medicamentos::guardar_atc_medicamento(ctx, &cn, &a, confirmar.unwrap_or(false))
            })
        }),
        // nombreGrupoAtc(prefijo: string) → NombreGrupoAtc | null
        "nombreGrupoAtc" => responder(|| {
            let p: String = arg(args, 0)?;
            con_contexto(estado, |ctx| medicamentos::nombre_grupo_atc(ctx, &p))
        }),
        // necesidadesPedido(dias?: number) → PedidoSemanal
        "necesidadesPedido" => responder(|| {
            let d: Option<f64> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| pedido::necesidades_pedido(ctx, d))
        }),
        "importarAlertaCalidad" => responder(|| {
            let a: AlertaCalidadEntrada = arg(args, 0)?;
            con_contexto(estado, |ctx| envases::importar_alerta_calidad(ctx, &a))
        }),
        _ => return None,
    })
}
