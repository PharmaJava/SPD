/**
 * Grupo «dominio» del contrato para la versión Electron y el servidor de desarrollo: las mismas reglas que en Tauri
 * sirve `spd_dominio`, aquí servidas por src/dominio. Sólo envuelve (no hay lógica nueva) y desaparecerá con la
 * limpieza final de Electron. Un error de la regla vuelve como fallo `DOMINIO` con su mensaje.
 */
import type { ApiDominio, Resultado } from './api.ts';
import { ok, fallo } from './contexto.ts';
import { parsearGS1, normalizarCN, GS } from '../dominio/gs1.ts';
import { tomasDelPeriodo, avisosPauta, MAX_UNIDADES_POR_TOMA } from '../dominio/calendario-pauta.ts';
import {
  normalizarConfigImpresion, tamanoDeEtiqueta, componerImpresion, hojaDePrueba, validarRejilla, validarPosicionLibre, validarRollo,
  validarAjustable, libresDesde, COPIAS_MAX, TAM_ETIQUETA_POR_DEFECTO, MODOS_IMPRESION, NOMBRE_MODO, PLANTILLAS_HOJA, ESCALA_MIN_PCT,
  ESCALA_MAX_PCT,
} from '../dominio/etiquetas-hoja.ts';
import { bloqueosParaMostrar } from '../dominio/preparacion.ts';
import { ordenLlenado } from '../dominio/disposicion-blister.ts';
import { sugerirCentros, buscarCentroIgual, TIPOS_CENTRO, ETIQUETA_TIPO_CENTRO } from '../dominio/origen-paciente.ts';
import { resumenDescripcion } from '../dominio/descripcion-fisica.ts';
import { GESTIONABLES_SIN_FIRMA } from '../dominio/documentos-gestion.ts';
import { DIAS_AVISO_CADUCIDAD_POR_DEFECTO, MAX_UNIDADES_ENVASE } from '../dominio/entrada-envase.ts';

async function regla<T>(f: () => T): Promise<Resultado<T>> {
  try { return ok(f()); } catch (e) { return fallo(e instanceof Error ? e.message : String(e), 'DOMINIO'); }
}

export function crearDominio(): ApiDominio {
  return {
    constantesDominio: () => regla(() => ({
      maxUnidadesPorToma: MAX_UNIDADES_POR_TOMA, maxUnidadesEnvase: MAX_UNIDADES_ENVASE,
      diasAvisoCaducidadPorDefecto: DIAS_AVISO_CADUCIDAD_POR_DEFECTO, copiasMax: COPIAS_MAX,
      tamEtiquetaPorDefecto: { ...TAM_ETIQUETA_POR_DEFECTO }, gestionablesSinFirma: [...GESTIONABLES_SIN_FIRMA],
      tiposCentro: [...TIPOS_CENTRO], etiquetaTipoCentro: { ...ETIQUETA_TIPO_CENTRO }, separadorGs: GS,
      modosImpresion: [...MODOS_IMPRESION], nombreModo: { ...NOMBRE_MODO },
      plantillasHoja: PLANTILLAS_HOJA.map((p) => ({ ...p, rejilla: { ...p.rejilla } })),
      escalaMinPct: ESCALA_MIN_PCT, escalaMaxPct: ESCALA_MAX_PCT,
    })),
    parsearGS1: (entrada, opciones) => regla(() => parsearGS1(entrada, { separadores: opciones?.separadores })),
    normalizarCN: (entrada) => regla(() => normalizarCN(entrada)),
    tomasDelPeriodo: (pauta, desde, hasta) => regla(() => tomasDelPeriodo(pauta as never, desde, hasta)),
    avisosPauta: (pauta, pa) => regla(() => avisosPauta(pauta as never, pa)),
    normalizarConfigImpresion: (raw) => regla(() => normalizarConfigImpresion(raw)),
    tamanoDeEtiqueta: (c, modo) => regla(() => tamanoDeEtiqueta(c, modo ?? c.modo)),
    componerImpresion: (html, c, modo, copias) => regla(() => componerImpresion(html, c, modo ?? c.modo, copias ?? 1)),
    hojaDePrueba: (c, modo) => regla(() => hojaDePrueba(c, modo ?? c.modo)),
    bloqueosParaMostrar: (b, u) => regla(() => bloqueosParaMostrar(b, u)),
    ordenLlenado: (mapa, pos) => regla(() => ordenLlenado(mapa, pos)),
    sugerirCentros: (centros, escrito) => regla(() => sugerirCentros(centros, escrito)),
    buscarCentroIgual: (centros, nombre, excluirId) => regla(() => buscarCentroIgual(centros, nombre, excluirId) ?? null),
    resumenDescripcion: (p) => regla(() => resumenDescripcion(p)),
    validarRejilla: (r) => regla(() => validarRejilla(r)),
    validarPosicionLibre: (p, r) => regla(() => validarPosicionLibre(p, r)),
    validarRollo: (r) => regla(() => validarRollo(r)),
    validarAjustable: (a) => regla(() => validarAjustable(a)),
    libresDesde: (r, primera) => regla(() => libresDesde(r, primera)),
  };
}
