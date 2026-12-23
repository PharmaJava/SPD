/**
 * Lista de los métodos del contrato (api.ts) con el grupo al que pertenecen.
 *
 * Es la lista de referencia del contrato: el despacho de Rust (src-tauri/src/metodos) tiene que
 * atender exactamente estos métodos, cada uno en su grupo.
 *
 * ⚠️ Se mantiene a mano, pero no puede desincronizarse sin que se note:
 *  - en compilación, `Record<NombreMetodo, …>` exige TODAS las claves y prohíbe las sobrantes
 *    (`npm run typecheck`);
 *  - en pruebas, src-tauri/src/pruebas.rs compara esta lista con el texto de api.ts y con los
 *    grupos del despacho de Rust (`cargo test -p spd`).
 */
import type { NombreMetodo } from './api.ts';

export type GrupoMetodo = 'sistema' | 'clinica' | 'externa' | 'dominio';

export const GRUPO_DE_METODO: Record<NombreMetodo, GrupoMetodo> = {
  // ApiSistema
  estado: 'sistema', primerUso: 'sistema', desbloquear: 'sistema', desbloquearConSistema: 'sistema', quitarContrasenaArranque: 'sistema', ponerContrasenaArranque: 'sistema', recuperar: 'sistema', bloquear: 'sistema',
  cambiarContrasena: 'sistema', listarUsuarios: 'sistema', iniciarSesion: 'sistema', cerrarSesion: 'sistema',
  crearUsuario: 'sistema', listarUsuariosGestion: 'sistema', desactivarUsuario: 'sistema', reactivarUsuario: 'sistema', cambiarRolUsuario: 'sistema', restablecerPin: 'sistema', cambiarMiPin: 'sistema',
  obtenerFarmacia: 'sistema', guardarFarmacia: 'sistema', obtenerLogoFarmacia: 'sistema', guardarLogoFarmacia: 'sistema', obtenerAjustes: 'sistema',
  guardarAjustes: 'sistema', listarMomentos: 'sistema', guardarMomentos: 'sistema', listarAuditoria: 'sistema',
  verificarAuditoria: 'sistema', estadoCopias: 'sistema', crearCopia: 'sistema', desbloquearConCopia: 'sistema',
  listarCopias: 'sistema', restaurarCopia: 'sistema',
  // ApiClinica
  panelHoy: 'clinica', sugerirInicio: 'clinica', listarPacientes: 'clinica', obtenerPaciente: 'clinica', guardarPaciente: 'clinica',
  darDeBajaPaciente: 'clinica', reactivarPaciente: 'clinica', registrarRevision: 'clinica', listarCentros: 'clinica', guardarCentro: 'clinica', obtenerOCrearCentro: 'clinica', resumenOrigen: 'clinica', listarContactos: 'clinica',
  guardarContacto: 'clinica', listarSalud: 'clinica', guardarSalud: 'clinica', buscarMedicamentos: 'clinica',
  obtenerMedicamento: 'clinica', guardarMedicamento: 'clinica', analizarFichaTecnica: 'clinica',
  fichasIncompletas: 'clinica', listarTratamientos: 'clinica', guardarTratamiento: 'clinica', guardarPauta: 'clinica',
  finalizarTratamiento: 'clinica', blisteresAfectados: 'clinica', listarEnvases: 'clinica', comprobarEntradaEnvase: 'clinica',
  registrarEnvase: 'clinica', cerrarEnvase: 'clinica', ajustarUnidadesEnvase: 'clinica', importarAlertaCalidad: 'clinica',
  guardarAtcMedicamento: 'clinica', nombreGrupoAtc: 'clinica', necesidadesPedido: 'clinica', evaluarPreparacion: 'clinica',
  crearPreparacion: 'clinica', marcarPreparada: 'clinica', validarPreparacion: 'clinica', registrarEntrega: 'clinica',
  anularPreparacion: 'clinica', rehacerRepartoBorrador: 'clinica', corregirPreparacion: 'clinica',
  guardarLlenado: 'clinica', obtenerLlenado: 'clinica', retomarLlenado: 'clinica', descartarLlenado: 'clinica', listarLlenados: 'clinica',
  listarPreparaciones: 'clinica', obtenerPreparacion: 'clinica', vistaEtiqueta: 'clinica', vistaEtiquetaTarjeta: 'clinica',
  vistaHojaPaciente: 'clinica', listarPlantillasDocumento: 'clinica', vistaDocumento: 'clinica',
  registrarDocumentoFirmado: 'clinica', revocarDocumento: 'clinica', estadoConsentimientos: 'clinica', gestionarDocumentosSinFirma: 'clinica',
  obtenerEntrega: 'clinica', comprobarEntrega: 'clinica', vistaJustificanteEntrega: 'clinica', loteResidencia: 'clinica', entregarLoteResidencia: 'clinica',
  vistaHojaLote: 'clinica', vistaJustificanteLote: 'clinica', buscarPorLote: 'clinica', listarAlertasCalidad: 'clinica',
  previsualizarAlertaCalidad: 'clinica', afectadosAlertaCalidad: 'clinica', vistaAfectadosAlerta: 'clinica',
  consultarBlisteres: 'clinica', colaRevision: 'clinica', ultimosDatosCaja: 'clinica', opcionesSustitucion: 'clinica',
  listarAlbaranes: 'clinica', vistaAlbaranEntrega: 'clinica',
  // ApiExterna (escritorio, impresión, CIMA y actualizaciones: sólo el programa)
  consultarCima: 'externa', listarImpresoras: 'externa', imprimirHtml: 'externa', exportarPdf: 'externa',
  elegirCarpeta: 'externa', codigoSvg: 'externa', copiarAlPortapapeles: 'externa', guardarCsv: 'externa', abrirMesaLuz: 'externa',
  estadoActualizaciones: 'externa', guardarPreferenciasActualizaciones: 'externa', buscarActualizaciones: 'externa', listarVersiones: 'externa',
  // ApiDominio (reglas puras: en Tauri las sirve spd_dominio)
  constantesDominio: 'dominio', parsearGS1: 'dominio', normalizarCN: 'dominio', tomasDelPeriodo: 'dominio', avisosPauta: 'dominio', explicarPauta: 'dominio',
  normalizarConfigImpresion: 'dominio', tamanoDeEtiqueta: 'dominio', componerImpresion: 'dominio', hojaDePrueba: 'dominio',
  bloqueosParaMostrar: 'dominio', ordenLlenado: 'dominio', sugerirCentros: 'dominio', buscarCentroIgual: 'dominio', resumenDescripcion: 'dominio',
  validarRejilla: 'dominio', validarPosicionLibre: 'dominio', validarRollo: 'dominio', validarAjustable: 'dominio', libresDesde: 'dominio',
  comprobarCajaLlenado: 'dominio', conciliarLlenado: 'dominio',
  validarTipoBlister: 'dominio', componerEnTarjeta: 'dominio', hojaCalibracion: 'dominio', dibujoMesaLuz: 'dominio', proponerRevision: 'dominio',
};

/** Nombres de todos los métodos del contrato. */
export const METODOS: readonly NombreMetodo[] = Object.keys(GRUPO_DE_METODO) as NombreMetodo[];

const CONJUNTO = new Set<string>(METODOS);

/** ¿Es `nombre` un método del contrato? (lista blanca; `Object.hasOwn` evita «constructor», «__proto__»). */
export function esMetodo(nombre: unknown): nombre is NombreMetodo {
  return typeof nombre === 'string' && CONJUNTO.has(nombre);
}
