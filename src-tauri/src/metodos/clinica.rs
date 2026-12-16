//! Grupo «Clínica base» del contrato: `ApiClinica` hasta `importarAlertaCalidad`: panel, pacientes, centros, contactos,
//! salud, medicamentos, tratamientos, pautas y envases.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use std::sync::Arc;

use serde_json::Value;
use spd_servicios::clinica::{envases, medicamentos, pacientes, tratamientos};
use spd_servicios::contrato::{
    AlertaCalidadEntrada, CentroEntrada, CentroNombreTipo, EntradaEnvaseParams, EstadoCierreEnvase, EstadoBajaPaciente, FiltroPacientes, MedicamentoParcial,
    NuevoPaciente, PautaDto, TratamientoEntrada,
};

use super::{arg, arg_opcional, con_contexto, no_implementado, responder};
use crate::estado::EstadoApp;

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "panelHoy",
    "listarPacientes",
    "obtenerPaciente",
    "guardarPaciente",
    "darDeBajaPaciente",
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
    "listarEnvases",
    "comprobarEntradaEnvase",
    "registrarEnvase",
    "cerrarEnvase",
    "importarAlertaCalidad",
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
        "panelHoy" => no_implementado(),
        // listarPacientes(filtro?: { texto?: string; estado?: EstadoPaciente | 'todos'; centroId?: number; origen?: OrigenPaciente; centroTipo?: TipoCentro }) → PacienteResumen[]
        "listarPacientes" => responder(|| {
            let f: Option<FiltroPacientes> = arg_opcional(args, 0)?;
            let listado = estado.nucleo().clinica.listado.clone();
            con_contexto(estado, |ctx| pacientes::listar_pacientes(ctx, &listado, f.as_ref()))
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
            con_contexto(estado, |ctx| pacientes::guardar_paciente(ctx, &p, e.as_deref()))
        }),
        // darDeBajaPaciente(id: number, motivo: string, estado: Exclude<EstadoPaciente, 'activo'>) → PacienteDto
        "darDeBajaPaciente" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let motivo: Option<String> = arg_opcional(args, 1)?;
            let e: EstadoBajaPaciente = arg(args, 2)?;
            con_contexto(estado, |ctx| pacientes::dar_de_baja_paciente(ctx, id, motivo.as_deref(), e))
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
        "resumenOrigen" => no_implementado(),
        // listarContactos(pacienteId: number) → ContactoDto[]
        "listarContactos" => no_implementado(),
        // guardarContacto(c: Omit<ContactoDto, 'id'> & { id?: number }) → ContactoDto
        "guardarContacto" => no_implementado(),
        // listarSalud(pacienteId: number) → SaludDatoDto[]
        "listarSalud" => no_implementado(),
        // guardarSalud(s: Omit<SaludDatoDto, 'id'> & { id?: number }) → SaludDatoDto
        "guardarSalud" => no_implementado(),
        // buscarMedicamentos(texto: string) → MedicamentoDto[]
        "buscarMedicamentos" => responder(|| {
            let t: Option<String> = arg_opcional(args, 0)?;
            con_contexto(estado, |ctx| medicamentos::buscar_medicamentos(ctx, t.as_deref()))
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
        "analizarFichaTecnica" => no_implementado(),
        // fichasIncompletas() → MedicamentoDto[]
        "fichasIncompletas" => responder(|| con_contexto(estado, medicamentos::fichas_incompletas)),
        // listarTratamientos(pacienteId: number, incluirFinalizados?: boolean) → TratamientoDto[]
        "listarTratamientos" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let fin: Option<bool> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| tratamientos::listar_tratamientos(ctx, id, fin.unwrap_or(false)))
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
            con_contexto(estado, |ctx| tratamientos::finalizar_tratamiento(ctx, id, m.as_deref()))
        }),
        // listarEnvases(pacienteId: number, incluirCerrados?: boolean) → EnvaseDto[]
        "listarEnvases" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let c: Option<bool> = arg_opcional(args, 1)?;
            con_contexto(estado, |ctx| envases::listar_envases(ctx, id, c.unwrap_or(false)))
        }),
        // comprobarEntradaEnvase(e: EntradaEnvaseParams) → ResultadoEntradaEnvase
        "comprobarEntradaEnvase" => responder(|| {
            let e: EntradaEnvaseParams = arg(args, 0)?;
            let fin = fin_previsto(args);
            con_contexto(estado, |ctx| envases::comprobar_entrada_envase(ctx, &e, fin.as_deref()))
        }),
        // registrarEnvase(e: EntradaEnvaseParams) → ResultadoEntradaEnvase
        "registrarEnvase" => responder(|| {
            let e: EntradaEnvaseParams = arg(args, 0)?;
            let fin = fin_previsto(args);
            con_contexto(estado, |ctx| envases::registrar_envase(ctx, &e, fin.as_deref()))
        }),
        // cerrarEnvase(id: number, estado: 'devuelto' | 'retirado' | 'desechado', motivo: string) → EnvaseDto
        "cerrarEnvase" => responder(|| {
            let id: f64 = arg(args, 0)?;
            let e: EstadoCierreEnvase = arg(args, 1)?;
            let m: Option<String> = arg_opcional(args, 2)?;
            con_contexto(estado, |ctx| envases::cerrar_envase(ctx, id, e, m.as_deref()))
        }),
        // importarAlertaCalidad(a: { referencia: string; cn?: string; lote?: string; fecha?: string; descripcion?: string; url?: string }) → TrazabilidadAlerta
        "importarAlertaCalidad" => responder(|| {
            let a: AlertaCalidadEntrada = arg(args, 0)?;
            con_contexto(estado, |ctx| envases::importar_alerta_calidad(ctx, &a))
        }),
        _ => return None,
    })
}
