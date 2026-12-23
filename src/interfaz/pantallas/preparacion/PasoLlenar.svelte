<script lang="ts">
  /**
   * Paso 2 · Llenar: el mapa del blíster es el protagonista. Se elige un medicamento (clic, número o
   * escaneando su caja) y la pantalla resalta el SIGUIENTE alvéolo con las unidades que van.
   * Lo marcado se guarda solo (en la base cifrada, lib/llenado-guardado.ts) para retomarlo tras una interrupción.
   *
   * Dos modos (preferencia de este equipo): «alvéolo a alvéolo» (el de siempre) y «por medicamento»
   * (LlenarPorMedicamento: se escanea una caja y se encienden todos sus alvéolos). Al terminar por medicamento sale la
   * prerrevisión con el total de cada alvéolo.
   */
  import { untrack } from 'svelte';
  import { spd } from '../../api.ts';
  import type { Ajustes, AlveoloReabierto, AvanceLlenado, CeldaBlister, EvaluacionPreparacion, MapaBlister, Resultado, PasoLlenado, SustitucionEntrada, VerificacionCaja } from '../../../servicios/api.ts';
  import CambiosMedicamento from './CambiosMedicamento.svelte';
  import LlenarPorMedicamento from './LlenarPorMedicamento.svelte';
  import OtraCaja from './OtraCaja.svelte';
  import Prerrevision from './Prerrevision.svelte';
  import { pedidor, vigente, type Pedido } from '../../lib/dominio.ts';
  import { fecha, unidades } from '../../lib/formato.ts';
  import { recibirLecturas } from '../../lib/lector.ts';
  import '../../estilos/u2.css';
  import Leyenda from './Leyenda.svelte';
  import Mapa from './Mapa.svelte';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import Ayuda from '../../componentes/Ayuda.svelte';
  import { guardarModoLlenado, leerModoLlenado, mensajeError, type ModoLlenado } from '../../componentes/util.ts';
  import { colorMed, guardarLocal, ir, leerLocal, pita } from './util.ts';
  import { QUE_HACER, solucionComun } from './ayuda-bloqueos.ts';

  /** Lo que se pone de un medicamento en un alvéolo. Si la toma sale de dos cajas, `lotes` lleva las dos con su parte. */
  type Tarea = { clave: string; mapa: number; fila: number; columna: number; tratamientoId: number; unidades: number; lotes: { lote: string; unidades: number }[] };
  type Condiciones = { temperatura: number; humedad: number; observaciones?: string };
  let { evaluacion, claveGuardado, ajustes, marcando, errorMarcar, codigoMarcar = '', pacienteIdPrep, yaPreparado = false, rol = null, cambiosBloqueados = false,
    onMarcar, onHoja, onAtras, onVerificar, onOmitir, onQuitarOmision, onSustituir, onQuitarSustitucion, onCancelar, onPdfEtiqueta, onCajaAnadida, onAvance }: {
    evaluacion: EvaluacionPreparacion; claveGuardado: string; ajustes: Ajustes | null; marcando: boolean; errorMarcar: string; codigoMarcar?: string; pacienteIdPrep?: number; yaPreparado?: boolean;
    rol?: string | null; cambiosBloqueados?: boolean;
    onMarcar: (c: Condiciones) => void; onHoja: () => void; onAtras: () => void;
    onVerificar: (v: VerificacionCaja) => void;
    onOmitir: (tratamientoId: number, motivo: string) => void; onQuitarOmision: (tratamientoId: number) => void;
    onSustituir: (s: SustitucionEntrada) => void; onQuitarSustitucion: (tratamientoId: number) => void;
    /** Cancelar la preparación (con motivo: si ya está guardada, se anula). */
    onCancelar: (motivo: string) => void;
    /** Guarda el blíster como preparado (sin pasar a Validar) y descarga la etiqueta provisional en PDF. */
    onPdfEtiqueta: (c: Condiciones) => Promise<string>;
    /** Otra caja guardada: vuelve a repartir y devuelve la evaluación nueva (falla si el blíster ya está preparado). */
    onCajaAnadida?: (motivo: string) => Promise<EvaluacionPreparacion>;
    /** Lo marcado ha cambiado: se guarda. `huella` es la del reparto con el que está comprobado. */
    onAvance?: (huella: string, a: Pick<AvanceLlenado, 'hechos' | 'lineasHechas' | 'pila'>) => void;
  } = $props();

  // Modo de llenado: preferencia de ESTE equipo (no es un dato de nadie; se guarda junto al aspecto).
  let modoLlenado = $state<ModoLlenado>(leerModoLlenado());
  function cambiarModo(m: ModoLlenado) { modoLlenado = m; guardarModoLlenado(m); }

  // ── tareas en orden de llenado (el orden de celdas lo da el programa; aquí sólo se recorre) ──
  // Hasta que llega el orden de ESTOS mapas no hay tareas ni se puede marcar nada (ni dar el blíster por preparado):
  // con la lista vacía «faltan 0» y se daría por completo un blíster sin llenar.
  async function ordenes(mapas: MapaBlister[], pos: 'izquierda' | 'derecha'): Promise<Resultado<CeldaBlister[][]>> {
    const rs = await Promise.all(mapas.map((m) => spd.ordenLlenado(m, pos)));
    const mal = rs.find((r) => !r.ok);
    if (mal && !mal.ok) return mal;
    return { ok: true, datos: rs.map((r) => (r.ok ? r.datos : [])) };
  }
  let pedidoOrden = $state<Pedido<CeldaBlister[][]> | null>(null);
  const pedirOrden = pedidor(ordenes, (x) => (pedidoOrden = x));
  const entradasOrden = $derived([evaluacion.mapas, ajustes?.posicionInicial ?? 'izquierda'] as [MapaBlister[], 'izquierda' | 'derecha']);
  $effect(() => { pedirOrden(entradasOrden); });
  const ordenR = $derived(vigente(pedidoOrden, entradasOrden));
  let conciliando = $state(false);
  const listo = $derived(!!ordenR?.ok && !conciliando);
  const tareas = $derived.by<Tarea[]>(() => {
    const out: Tarea[] = [];
    if (!ordenR?.ok) return out;
    for (const [i, mapa] of evaluacion.mapas.entries()) {
      for (const celda of ordenR.datos[i] ?? []) {
        const al = evaluacion.alveolos.find(a => a.mapa === mapa.indice && a.fila === celda.fila && a.columna === celda.columna);
        // Una tarea por medicamento y alvéolo (una toma que sale de dos cajas es UNA tarea con sus dos lotes).
        for (const x of al?.contenido ?? []) {
          const clave = `${mapa.indice}:${celda.fila}:${celda.columna}:${x.tratamientoId}`;
          let t = out.find(o => o.clave === clave);
          if (!t) { t = { clave, mapa: mapa.indice, fila: celda.fila, columna: celda.columna, tratamientoId: x.tratamientoId, unidades: 0, lotes: [] }; out.push(t); }
          t.unidades += x.unidades;
          if (x.lote) t.lotes.push({ lote: x.lote, unidades: x.unidades });
        }
      }
    }
    return out;
  });
  let hechosLista = $state<string[]>(leerLocal<string[]>(claveGuardado, []));
  const hechos = $derived(new Set(hechosLista));
  $effect(() => { guardarLocal(claveGuardado, hechosLista); });
  // Llenado por medicamento: líneas (alvéolo + caja) ya puestas y la pila para deshacer. Viven aquí para poder conciliarlas
  // también desde el modo alvéolo a alvéolo cuando se añade otra caja.
  type Completado = { tratamientoId: number; lineas: string[]; claves: string[] };
  let lineasHechas = $state<string[]>(leerLocal<string[]>(claveGuardado + '.lineas', []));
  let pila = $state<Completado[]>(leerLocal<Completado[]>(claveGuardado + '.pila', []));
  $effect(() => { guardarLocal(claveGuardado + '.lineas', lineasHechas); guardarLocal(claveGuardado + '.pila', pila); });

  // ── el reparto con el que está comprobado lo marcado ──
  // Si cambia (se omite o se sustituye un medicamento, otra caja, otra pauta), de lo marcado se conserva SÓLO lo que sigue igual:
  // lo decide el programa (`conciliarLlenado`). Lo demás vuelve a pendiente y se enseña para comprobarlo con las manos.
  type Base = { huella: string; pasos: PasoLlenado[] };
  let base = $state.raw<Base | null>(leerLocal<Base | null>(claveGuardado + '.base', null));
  let conciliacion: Promise<string> = Promise.resolve('');
  function ponerAlDia(ev: EvaluacionPreparacion): Promise<string> {
    const nueva = ev.huellaReparto ? { huella: ev.huellaReparto, pasos: $state.snapshot(ev.pasosLlenado ?? []) as PasoLlenado[] } : null;
    if (!nueva || nueva.huella === base?.huella) return conciliacion;
    const antes = base; base = nueva; guardarLocal(claveGuardado + '.base', nueva);
    if (!antes || (!hechosLista.length && !lineasHechas.length)) return conciliacion;
    conciliando = true;
    return (conciliacion = conciliar(antes.pasos, nueva.pasos).finally(() => { conciliando = false; }));
  }
  /** Devuelve por qué no se ha podido comprobar ('' si se ha podido). */
  async function conciliar(antes: PasoLlenado[], despues: PasoLlenado[]): Promise<string> {
    const r = await spd.conciliarLlenado(antes, despues, $state.snapshot(hechosLista), $state.snapshot(lineasHechas));
    if (!r.ok) {
      // Ante la duda, nada de lo marcado se da por bueno.
      hechosLista = []; lineasHechas = []; pila = []; reabiertos = [];
      avisoOtraCaja = { g: 'bloqueo', t: `No se ha podido comprobar lo ya marcado con el reparto nuevo (${mensajeError(r)}): todo vuelve a pendiente. Revisa el blíster entero.` };
      return avisoOtraCaja.t;
    }
    const k = new Set(r.datos.hechos); const l = new Set(r.datos.lineasHechas);
    hechosLista = r.datos.hechos; lineasHechas = r.datos.lineasHechas;
    pila = pila.map(p => ({ ...p, lineas: p.lineas.filter(x => l.has(x)), claves: p.claves.filter(x => k.has(x)) })).filter(p => p.lineas.length || p.claves.length);
    reabiertos = r.datos.reabiertos;
    return '';
  }
  $effect(() => { void evaluacion.huellaReparto; untrack(() => { void ponerAlDia(evaluacion); }); });
  $effect(() => {
    const a = { hechos: $state.snapshot(hechosLista), lineasHechas: $state.snapshot(lineasHechas), pila: $state.snapshot(pila) };
    if (!conciliando && base && !yaPreparado) { const h = base.huella; untrack(() => onAvance?.(h, a)); }
  });

  const progreso = $derived.by(() => {
    const p: Record<number, { hechos: number; total: number }> = {};
    for (const m of evaluacion.leyenda) p[m.tratamientoId] = { hechos: 0, total: 0 };
    for (const t of tareas) { const r = (p[t.tratamientoId] ??= { hechos: 0, total: 0 }); r.total++; if (hechos.has(t.clave)) r.hechos++; }
    return p;
  });
  const totalHechos = $derived(tareas.filter(t => hechos.has(t.clave)).length);
  const faltan = $derived(tareas.length - totalHechos);

  let activo = $state<number | null>(null);
  const siguiente = $derived(activo === null ? null : tareas.find(t => t.tratamientoId === activo && !hechos.has(t.clave)) ?? null);
  const primerIncompleto = $derived(evaluacion.leyenda.find(m => (progreso[m.tratamientoId]?.hechos ?? 0) < (progreso[m.tratamientoId]?.total ?? 0))?.tratamientoId ?? null);
  let iniciado = false;
  $effect(() => { if (listo && !iniciado) { iniciado = true; activo = primerIncompleto; } });

  let mapaSel = $state(0);
  $effect(() => { if (siguiente) mapaSel = siguiente.mapa; });
  const mapaActual = $derived(evaluacion.mapas.find(m => m.indice === mapaSel) ?? evaluacion.mapas[0]);
  const medActivo = $derived(evaluacion.leyenda.find(m => m.tratamientoId === activo));
  const indiceActivo = $derived(evaluacion.leyenda.findIndex(m => m.tratamientoId === activo));

  let aviso = $state<{ g: 'ok' | 'atencion' | 'bloqueo' | 'info'; t: string } | null>(null);
  let escaneo = $state('');
  let campoEscaneo: HTMLInputElement | undefined = $state();

  function elegir(id: number) { activo = id; aviso = null; }
  function avanzarSiCompleto(id: number) {
    const p = progreso[id];
    // `progreso` se recalcula tras el cambio: se mira con la lista nueva
    const hechosAhora = tareas.filter(t => t.tratamientoId === id && hechosLista.includes(t.clave)).length;
    if (p && hechosAhora >= p.total) {
      const nombre = evaluacion.leyenda.find(m => m.tratamientoId === id)?.nombre ?? 'El medicamento';
      const otro = evaluacion.leyenda.find(m => m.tratamientoId !== id && tareas.filter(t => t.tratamientoId === m.tratamientoId && !hechosLista.includes(t.clave)).length > 0);
      aviso = { g: 'ok', t: `${nombre}: completo.${otro ? ` Sigue con ${otro.nombre}.` : ' Ya está todo marcado.'}` };
      activo = otro?.tratamientoId ?? id;
    }
  }
  // Un doble clic (o una tecla que se repite) no puede marcar dos alvéolos: cada puesto se pone con las manos, no cabe otro marcado en un cuarto de segundo.
  let ultimoMarcado = 0;
  function marcarSiguiente(e?: Event) {
    if (!listo) return;
    if (e instanceof KeyboardEvent && e.repeat) return;
    if (e instanceof MouseEvent && e.detail > 1) return;
    const ahora = performance.now();
    if (ahora - ultimoMarcado < 250) return;
    const s = siguiente; if (!s) return;
    ultimoMarcado = ahora;
    hechosLista = [...hechosLista, s.clave];
    avanzarSiCompleto(s.tratamientoId);
  }
  function deshacer() {
    if (!listo || !hechosLista.length) return;
    const ultima = hechosLista[hechosLista.length - 1];
    hechosLista = hechosLista.slice(0, -1);
    const t = tareas.find(x => x.clave === ultima); if (t) activo = t.tratamientoId;
    aviso = { g: 'info', t: 'Último alvéolo desmarcado.' };
  }
  function alternar(fila: number, columna: number) {
    if (!listo) return;
    const aqui = tareas.filter(t => t.mapa === mapaActual.indice && t.fila === fila && t.columna === columna);
    const t = aqui.length === 1 ? aqui[0] : aqui.find(x => x.tratamientoId === activo);
    if (!t) { aviso = { g: 'atencion', t: 'En este alvéolo van dos medicamentos: elige antes cuál estás poniendo.' }; return; }
    if (hechos.has(t.clave)) hechosLista = hechosLista.filter(k => k !== t.clave);
    else { hechosLista = [...hechosLista, t.clave]; activo = t.tratamientoId; avanzarSiCompleto(t.tratamientoId); }
  }

  // ── caja escaneada: ¿es de este blíster? ──
  // La lectura la hace el programa. Si se escanea otra caja antes de que vuelva, sólo cuenta la última.
  let lecturas = 0;
  async function leerCaja(e?: Event) {
    const bruto = escaneo; escaneo = '';
    if (!bruto.trim()) { marcarSiguiente(e); return; }
    const sep = ajustes?.lector.separadorGs ?? '';
    const mia = ++lecturas;
    const r = await spd.parsearGS1(bruto, { separadores: sep ? [sep] : [] });
    if (mia !== lecturas) return;
    if (!r.ok) { pita(); aviso = { g: 'bloqueo', t: `No se ha podido leer el código: ${r.error} Elige el medicamento en la lista y comprueba el lote en la caja.` }; return; }
    const l = r.datos;
    if (l.gtin === undefined && bruto.trim().startsWith('(')) { pita(); aviso = { g: 'bloqueo', t: `No se puede usar ese texto: ${l.errores.join(' ')} Elige el medicamento en la lista y comprueba el lote en la caja.` }; return; }
    if (l.gtin === undefined) { pita(); aviso = { g: 'atencion', t: 'No he podido leer ese código. Escanea el DataMatrix de la caja o elige el medicamento en la lista.' }; return; }
    if (l.ambiguo || !l.lote) { aviso = { g: 'atencion', t: 'El lector no ha enviado el separador: no puedo saber el lote. Elige el medicamento en la lista y comprueba el lote en la caja.' }; return; }
    // Sin CN no se sabe qué medicamento es: el lote solo no basta (dos laboratorios pueden usar el mismo).
    if (!l.cn) { pita(); aviso = { g: 'atencion', t: 'No puedo saber el código nacional de esta caja: elige el medicamento en la lista y comprueba la caja.' }; return; }
    const lote = l.lote.toLowerCase();
    const coinciden = evaluacion.lineasReparto.filter(x => x.lote.toLowerCase() === lote && (!l.caducidad || x.caducidad === l.caducidad) && x.cn === l.cn);
    const ids = [...new Set(coinciden.map(x => x.tratamientoId))];
    if (!ids.length) {
      pita();
      aviso = { g: 'bloqueo', t: `Esta caja (lote ${l.lote}) NO es una de las que se usan en este blíster. Déjala y coge la que indica la pantalla.` };
      return;
    }
    if (ids.length > 1) { aviso = { g: 'atencion', t: 'Ese lote sale en más de un medicamento de este blíster: elígelo en la lista.' }; return; }
    activo = ids[0];
    for (const envaseId of new Set(coinciden.map(x => x.envaseId))) onVerificar({ envaseId, origen: 'lector' });
    const nombre = evaluacion.leyenda.find(m => m.tratamientoId === ids[0])?.nombre ?? '';
    const p = progreso[ids[0]];
    aviso = p && p.hechos >= p.total ? { g: 'info', t: `${nombre}: ya estaba todo marcado.` } : { g: 'ok', t: `Caja correcta: ${nombre}, lote ${l.lote}.` };
  }
  function teclaGlobal(e: KeyboardEvent) {
    if (modoLlenado === 'medicamento') return;   // el modo por medicamento tiene sus propias teclas
    const t = e.target as HTMLElement | null;
    if (t && t.closest('input,textarea,select,button,a,dialog')) return;
    if (e.altKey || e.ctrlKey || e.metaKey) return;   // Alt+número es cambiar de sección (atajo global), no elegir medicamento
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); marcarSiguiente(e); }
    else if (e.key === 'Backspace') { e.preventDefault(); deshacer(); }
  }

  // Las cifras llegan aparte (lib/lector.ts): la primera de un código escaneado no puede elegir un medicamento.
  function cifra(e: Event) { const m = modoLlenado === 'alveolo' ? evaluacion.leyenda[Number((e as CustomEvent<string>).detail) - 1] : undefined; if (m && !document.querySelector('dialog[open]')) elegir(m.tratamientoId); }
  $effect(() => {
    window.addEventListener('spd:cifra', cifra);
    return () => window.removeEventListener('spd:cifra', cifra);
  });
  // Una caja escaneada sin tener el foco en el campo se comprueba igual; nunca cuenta como «Ya está puesto».
  $effect(() => { if (modoLlenado !== 'alveolo') return; return recibirLecturas(t => { escaneo = t; void leerCaja(); }); });

  // ── condiciones de la sala y cierre ──
  // La sala es la misma para todos los blísteres de la mañana: se recuerda la ÚLTIMA MEDIDA que ha escrito una persona (nunca un
  // valor inventado), se dice de qué hora es y a las dos horas se vuelve a pedir. Vive en memoria y se borra al bloquear.
  const SALA_VALE_MS = 2 * 60 * 60_000;
  type Medida = { temperatura: string; humedad: string; cuando: number };
  const medida = ((m: Medida | null) => (m && Date.now() - m.cuando < SALA_VALE_MS ? m : null))(leerLocal<Medida | null>('spd.sala', null));
  let temperatura = $state(medida?.temperatura ?? ''); let humedad = $state(medida?.humedad ?? ''); let observaciones = $state('');
  const reutilizada = $derived(!!medida && temperatura === medida.temperatura && humedad === medida.humedad);
  const horaMedida = medida ? new Date(medida.cuando).toTimeString().slice(0, 5) : '';
  function recordarSala() { if (!reutilizada) guardarLocal('spd.sala', { temperatura, humedad, cuando: Date.now() }); }
  let campoTemperatura: HTMLInputElement | undefined = $state();
  let errorSala = $state('');
  let confirmando = $state(false);
  const num = (s: string) => Number(s.replace(',', '.'));
  function pedirMarcar() {
    errorSala = '';
    if (!listo) { errorSala = 'Todavía no está el orden de llenado del blíster: no se puede dar por preparado.'; return; }
    if (!salaAnotada()) return;
    if (faltan > 0) confirmando = true; else marcar();
  }
  function marcar() { confirmando = false; prerrevision = false; onMarcar(condiciones()); }
  const condiciones = (): Condiciones => ({ temperatura: num(temperatura), humedad: num(humedad), observaciones: observaciones.trim() || undefined });
  function salaAnotada(): boolean {
    if (!temperatura.trim() || !humedad.trim() || !Number.isFinite(num(temperatura)) || !Number.isFinite(num(humedad))) { errorSala = 'Anota la temperatura y la humedad de la sala: son un registro obligatorio de la preparación.'; campoTemperatura?.focus(); return false; }
    recordarSala();
    return true;
  }

  // ── prerrevisión (al terminar por medicamento) ──
  let prerrevision = $state(false); let errorPre = $state(''); let guardandoPdf = $state(false);
  // El diálogo tapa los campos de la sala: se cierra y se lleva a la persona a ellos.
  function irALaSala() { prerrevision = false; setTimeout(() => campoTemperatura?.focus(), 60); }
  function continuarPre() {
    errorPre = ''; errorSala = '';
    if (!salaAnotada()) { irALaSala(); return; }
    if (faltan > 0) { errorPre = `En pantalla faltan ${faltan} ${faltan === 1 ? 'puesto' : 'puestos'} por marcar.`; return; }
    marcar();
  }
  async function pdfPre() {
    errorPre = ''; errorSala = '';
    if (!salaAnotada()) { irALaSala(); return; }
    if (faltan > 0) { errorPre = `En pantalla faltan ${faltan} ${faltan === 1 ? 'puesto' : 'puestos'} por marcar.`; return; }
    guardandoPdf = true;
    try { errorPre = await onPdfEtiqueta(condiciones()); } finally { guardandoPdf = false; }
  }

  // ── cancelar la preparación ──
  let cancelando = $state(false); let motivoCancelar = $state(''); let errorCancelar = $state('');
  function cancelar() {
    errorCancelar = '';
    if (motivoCancelar.trim().length < 5) { errorCancelar = 'Escribe el motivo (al menos 5 caracteres).'; return; }
    cancelando = false; onCancelar(motivoCancelar.trim()); motivoCancelar = '';
  }

  // ── omitir o sustituir (modo alvéolo a alvéolo: sobre el medicamento elegido) ──
  let cambio = $state<'omitir' | 'sustituir' | null>(null);

  // ── se ha acabado la caja: añadir otra ──
  // Bloqueado (y explicado) si el blíster ya está preparado: su reparto está congelado.
  const BLOQUEO_PREPARADO = 'Este blíster ya está guardado como preparado: su reparto (cajas y lotes) está congelado y no se cambia. Si de verdad falta medicación, cancela la preparación (se anula con el motivo) y prepárala de nuevo con la caja nueva.';
  let otraCajaDe = $state<{ id: number; nombre: string } | null>(null);
  let otraCajaAbierta = $state(false);
  let reabiertos = $state<AlveoloReabierto[]>([]);
  let avisoOtraCaja = $state<{ g: 'ok' | 'atencion' | 'bloqueo' | 'info'; t: string } | null>(null);
  function pedirOtraCaja(tratamientoId: number) {
    const nombre = evaluacion.leyenda.find(m => m.tratamientoId === tratamientoId)?.nombre ?? 'el medicamento';
    if (yaPreparado || !onCajaAnadida) { avisoOtraCaja = { g: 'bloqueo', t: BLOQUEO_PREPARADO }; return; }
    avisoOtraCaja = null; otraCajaDe = { id: tratamientoId, nombre }; otraCajaAbierta = true;
  }
  const cajasDe = (tid: number | undefined) => (evaluacion.pasosLlenado ?? []).find(p => p.tratamientoId === tid)?.lotes ?? [];
  /**
   * La caja nueva ya está guardada: se rehace el reparto y, de lo marcado, se conserva SÓLO lo que sigue con la misma caja
   * (lo decide el programa). Lo que cambia de lote vuelve a pendiente y se enseña para comprobarlo con las manos.
   */
  async function otraCajaGuardada(c: { envaseId: number; lote: string; anterior: string | null }) {
    if (!onCajaAnadida || !otraCajaDe) return;
    const nombre = otraCajaDe.nombre;
    const nueva = await onCajaAnadida(`Se ha acabado la caja de ${nombre}${c.anterior ? ` (lote ${c.anterior})` : ''}: se añade otra (nº ${c.envaseId}, lote ${c.lote})`);
    if (await ponerAlDia(nueva)) return;
    activo = otraCajaDe.id;
    const sigue = modoLlenado === 'medicamento'
      ? `Escanea cada caja para encender sólo sus alvéolos: ${c.anterior ? `primero la anterior (lote ${c.anterior}) para comprobar lo que ya has puesto, después ` : ''}la nueva (lote ${c.lote}).`
      : 'En el mapa, cada alvéolo de este medicamento lleva el número de la caja con la que va.';
    avisoOtraCaja = { g: reabiertos.length ? 'atencion' : 'ok', t: `Caja nueva de ${nombre} guardada (lote ${c.lote}) y reparto rehecho con las dos cajas. ${sigue}` };
  }
  const revisar = $derived(new Set(reabiertos.map(x => `${x.mapa}:${x.fila}:${x.columna}`)));
  function dondeReabierto(x: AlveoloReabierto): string {
    const m = evaluacion.mapas.find(mp => mp.indice === x.mapa);
    const f = m?.filas[x.fila]?.fecha;
    return `${f ? fecha(f) : x.fecha ? fecha(x.fecha) : 'fila ' + (x.fila + 1)} · ${m?.columnas[x.columna]?.nombre ?? ''}${evaluacion.mapas.length > 1 ? ` · blíster ${x.mapa + 1}` : ''}`;
  }
  const cajasTexto = (cs: AlveoloReabierto['ahora']) => cs.length ? cs.map(c => `caja nº ${c.envaseId}, lote ${c.lote} (${c.cantidad})`).join(' y ') : 'ese alvéolo ya no lleva este medicamento, sácalo';

  const dia = (f: string | null) => f ? fecha(f) : '';
  const sigMapa = $derived(siguiente ? evaluacion.mapas.find(m => m.indice === siguiente!.mapa) : null);
  const textoSig = $derived(siguiente && sigMapa ? `${sigMapa.filas[siguiente.fila]?.fecha ? dia(sigMapa.filas[siguiente.fila].fecha) : 'fila ' + (siguiente.fila + 1)} · ${sigMapa.columnas[siguiente.columna]?.nombre ?? ''}${evaluacion.mapas.length > 1 ? ` · blíster ${siguiente.mapa + 1}` : ''}` : '');
</script>

<svelte:window onkeydown={teclaGlobal} />

{#snippet selectorModo()}
  <span class="espacio"></span>
  <span class="conmutador" role="group" aria-label="Modo de llenado">
    <button class:activo={modoLlenado === 'medicamento'} type="button" aria-pressed={modoLlenado === 'medicamento'} onclick={() => cambiarModo('medicamento')} data-prueba="modo-medicamento">Por medicamento</button>
    <button class:activo={modoLlenado === 'alveolo'} type="button" aria-pressed={modoLlenado === 'alveolo'} onclick={() => cambiarModo('alveolo')} data-prueba="modo-alveolo">Alvéolo a alvéolo</button>
  </span>
  <Ayuda titulo="Modo de llenado">«Alvéolo a alvéolo»: la pantalla señala el siguiente alvéolo y se marca uno a uno. «Por medicamento»: se escanea la caja de un medicamento, se encienden todos los alvéolos donde va con su cantidad y se reparte de una vez. En los dos, el farmacéutico valida después alvéolo por alvéolo. Se recuerda en este equipo.</Ayuda>
{/snippet}
{#if avisoOtraCaja}<div aria-live="polite" data-prueba="aviso-otra-caja"><Nota gravedad={avisoOtraCaja.g}>{avisoOtraCaja.t}</Nota></div>{/if}
{#if reabiertos.length}
  <div data-prueba="reabiertos"><Nota gravedad="atencion">
    <strong>{#if reabiertos.every(x => x.ahora.length)}{reabiertos.length === 1 ? 'Este alvéolo estaba marcado y ahora va con otra caja o cantidad' : `Estos ${reabiertos.length} alvéolos estaban marcados y ahora van con otra caja o cantidad`}{:else}{reabiertos.length === 1 ? 'Este alvéolo estaba marcado y ya no es lo que toca' : `Estos ${reabiertos.length} alvéolos estaban marcados y ya no son lo que toca`}{/if}: comprueba lo que has puesto.</strong>
    {#if reabiertos.some(x => x.ahora.length)}Los que cambian de caja o de cantidad vuelven a estar pendientes (en el mapa, con el borde de aviso).{/if}
    <ul class="sin-margen">
      {#each reabiertos as x (x.clave)}<li>{x.nombre} · {dondeReabierto(x)}: {x.ahora.length ? 'ahora va con ' : ''}{cajasTexto(x.ahora)}{x.antes.length ? ` (antes, lote ${x.antes.map(a => a.lote).join(' y ')})` : ''}.</li>{/each}
    </ul>
    {#snippet accion()}<button class="btn mini" type="button" onclick={() => (reabiertos = [])} data-prueba="reabiertos-entendido">Entendido</button>{/snippet}
  </Nota></div>
{/if}
{#if ordenR && !ordenR.ok}
  <Nota gravedad="bloqueo">No se ha podido preparar el orden de llenado: {ordenR.error}</Nota>
{:else if !ordenR}
  <div class="tarjeta cargando-linea">Preparando el orden de llenado…</div>
{/if}
{#snippet sala()}
    <section class="tarjeta" aria-labelledby="t-sala">
      <h2 id="t-sala">Condiciones de la sala <Ayuda titulo="Condiciones de la sala">Temperatura y humedad de la zona donde se prepara, medidas al llenar. Quedan anotadas en el registro de este blíster.</Ayuda></h2>
      <div class="dos-campos">
        <div class="campo"><label for="temp">Temperatura (°C)</label><input id="temp" bind:this={campoTemperatura} bind:value={temperatura} inputmode="decimal" data-prueba="temperatura" class:error={!!errorSala && !temperatura.trim()} /></div>
        <div class="campo"><label for="hum">Humedad (%)</label><input id="hum" bind:value={humedad} inputmode="decimal" data-prueba="humedad" class:error={!!errorSala && !humedad.trim()} /></div>
      </div>
      {#if reutilizada}<p class="suave pequeno" data-prueba="sala-reutilizada" style="margin-top:0">Es la medida que anotaste a las {horaMedida}. Cámbiala si ha variado.</p>{/if}
      <div class="campo"><label for="obs">Observaciones (opcional)</label><textarea id="obs" bind:value={observaciones}></textarea></div>
      {#if errorSala}<Nota gravedad="bloqueo">{errorSala}</Nota>{/if}
      {#if errorMarcar}
        {@const sol = solucionComun(codigoMarcar, errorMarcar, pacienteIdPrep)}
        <Nota gravedad="bloqueo">{errorMarcar}{#if QUE_HACER[codigoMarcar]}<br /><span class="suave">{QUE_HACER[codigoMarcar]}</span>{/if}
          {#snippet accion()}{#if sol}<button class="btn" type="button" onclick={() => (sol.hacer ? sol.hacer() : ir(sol.ruta!))}>{sol.texto}</button>{/if}{/snippet}
        </Nota>
      {/if}
    </section>
{/snippet}

{#if modoLlenado === 'medicamento'}
  <LlenarPorMedicamento {evaluacion} bind:hechosLista bind:lineasHechas bind:pila {ajustes} pacienteId={pacienteIdPrep} {rol} {cambiosBloqueados} {onVerificar} onOtraCaja={pedirOtraCaja} {revisar}
    {onOmitir} {onQuitarOmision} {onSustituir} {onQuitarSustitucion} onTerminado={() => { errorPre = ''; prerrevision = true; }} cabecera={selectorModo} lateral={sala}>
    {#snippet pie()}
      <button class="btn mini" type="button" onclick={() => { errorPre = ''; prerrevision = true; }} disabled={!evaluacion.totalesAlveolo} data-prueba="abrir-prerrevision">Prerrevisión: total de cada alvéolo</button>
      <button class="btn mini" type="button" onclick={onHoja}>Hoja de trabajo</button>
    {/snippet}
  </LlenarPorMedicamento>
{:else}
<div class="dos-col">
  <section class="tarjeta" aria-labelledby="t-mapa-llenar">
    <div class="fila cab-mapa"><h2 id="t-mapa-llenar" class="sin-margen">Mapa del blíster</h2>
      {@render selectorModo()}
      {#if evaluacion.mapas.length > 1}
        <div class="fila" role="tablist" aria-label="Blísteres">
          {#each evaluacion.mapas as m (m.indice)}
            <button class="btn mini" class:principal={m.indice === mapaSel} type="button" role="tab" aria-selected={m.indice === mapaSel} onclick={() => (mapaSel = m.indice)}>Blíster {m.indice + 1}</button>
          {/each}
        </div>
      {/if}
    </div>

    {#if aviso}<div aria-live="polite"><Nota gravedad={aviso.g}>{aviso.t}</Nota></div>{/if}

    {#if siguiente && medActivo}
      <div class="indicacion-siguiente" data-prueba="siguiente">
        <span class="chip-med" style="--c:{colorMed(medActivo.color, indiceActivo)}"><span class="letra">{medActivo.letra}</span><span class="ud">{unidades(siguiente.unidades)}</span></span>
        <div class="espacio">
          <div class="grande">Pon {unidades(siguiente.unidades)} de {medActivo.nombre}</div>
          <div>en <strong>{textoSig}</strong>{#if siguiente.lotes.length === 1}&nbsp;· de la caja con lote <strong>{siguiente.lotes[0].lote}</strong>{:else if siguiente.lotes.length > 1}&nbsp;· de las cajas con {#each siguiente.lotes as l, i (i)}{i ? ' y ' : ''}lote <strong>{l.lote}</strong> ({unidades(l.unidades)}){/each}{/if}</div>
          {#if medActivo.nota}<div class="negrita" style="white-space:pre-line" data-prueba="nota-activo">Nota: {medActivo.nota}</div>{/if}
        </div>
        <button class="btn principal grande" type="button" onclick={(e) => marcarSiguiente(e)} data-prueba="marcar-siguiente">Ya está puesto <span class="atajo">Intro</span></button>
      </div>
    {:else if medActivo && progreso[medActivo.tratamientoId]?.total}
      {#if !aviso}<Nota gravedad="ok">{medActivo.nombre} está completo.</Nota>{/if}
    {:else}
      <Nota gravedad="info">Elige un medicamento de la lista (o escanea su caja) para que se marque dónde va.</Nota>
    {/if}

    {#if mapaActual}
      <Mapa mapa={mapaActual} alveolos={evaluacion.alveolos} leyenda={evaluacion.leyenda} {hechos}
        resaltar={activo} siguiente={siguiente && siguiente.mapa === mapaActual.indice ? { fila: siguiente.fila, columna: siguiente.columna } : null} onCelda={alternar} {revisar} />
    {/if}
    <div class="fila margen-s">
      <button class="btn mini" type="button" onclick={deshacer} disabled={!hechosLista.length}>Deshacer el último <span class="atajo">Retroceso</span></button>
      <button class="btn mini" type="button" onclick={onHoja}>Hoja de trabajo</button>
      <span class="espacio"></span>
      <span class="suave" data-prueba="total-avance">{totalHechos} de {tareas.length} puestos</span>
    </div>
  </section>

  <aside class="apilado">
    <section class="tarjeta" aria-labelledby="t-meds">
      <h2 id="t-meds">Medicamentos</h2>
      <div class="campo">
        <label for="escanear-caja">Escanea la caja que vas a usar</label>
        <input id="escanear-caja" bind:this={campoEscaneo} bind:value={escaneo} placeholder="Pasa el lector…" autocomplete="off"
          onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); void leerCaja(e); } }} data-prueba="escaneo-llenar" />
        <span class="ayuda" data-prueba="pista-legible">Si el lector no lo lee, escribe el texto de debajo, con los paréntesis.</span>
      </div>
      <Leyenda leyenda={evaluacion.leyenda} {activo} {progreso} seleccionable mostrarDescripcion onElegir={elegir} />
      {#if medActivo}
        <div class="fila margen-s" style="gap:.3rem">
          <button class="btn mini" type="button" onclick={() => pedirOtraCaja(medActivo.tratamientoId)} data-prueba="otra-caja">Se ha acabado la caja: añadir otra</button>
        </div>
      {/if}
      {#if medActivo && !cambiosBloqueados}
        <div class="fila margen-s" style="gap:.3rem">
          <span class="suave pequeno">{medActivo.nombre}:</span>
          <button class="btn mini" type="button" onclick={() => (cambio = 'omitir')} data-prueba="omitir-activo">Omitir en este blíster</button>
          {#if medActivo.sustituyeA}<button class="btn mini" type="button" onclick={() => onQuitarSustitucion(medActivo.tratamientoId)}>Quitar sustitución</button>
          {:else}<button class="btn mini" type="button" onclick={() => (cambio = 'sustituir')}>Sustituir</button>{/if}
        </div>
      {/if}
      {#each evaluacion.omitidos ?? [] as o (o.tratamientoId)}
        <Nota gravedad="atencion"><strong>{o.nombre}</strong> no va en este blíster: {o.motivo}.
          {#snippet accion()}{#if !cambiosBloqueados}<button class="btn mini" type="button" onclick={() => onQuitarOmision(o.tratamientoId)}>Quitar la omisión</button>{/if}{/snippet}</Nota>
      {/each}
    </section>
    {@render sala()}
  </aside>
</div>
{/if}

<CambiosMedicamento bind:modo={cambio} tratamiento={medActivo ? { id: medActivo.tratamientoId, nombre: medActivo.nombre } : null} {rol}
  onOmitir={(m) => { if (medActivo) onOmitir(medActivo.tratamientoId, m); }} {onSustituir} />
<Prerrevision bind:abierto={prerrevision} {evaluacion} ocupado={marcando || guardandoPdf} error={errorPre || errorMarcar} onContinuar={continuarPre} onPdf={pdfPre} />
<Modal titulo="Cancelar la preparación" bind:abierto={cancelando}>
  <p>{yaPreparado ? 'El blíster ya está guardado: se ANULARÁ con este motivo (queda en el historial).' : 'Se descarta lo que se ha puesto: vacía el blíster antes de volver a empezar. Ninguna caja se ha descontado.'}</p>
  <div class="campo"><label for="motivo-cancelar">Motivo</label><textarea id="motivo-cancelar" bind:value={motivoCancelar} data-prueba="motivo-cancelar"></textarea></div>
  {#if errorCancelar}<Nota gravedad="bloqueo">{errorCancelar}</Nota>{/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (cancelando = false)}>Seguir llenando</button>
    <button class="btn peligro" type="button" onclick={cancelar} data-prueba="confirmar-cancelar">Cancelar la preparación</button>
  {/snippet}
</Modal>

<div class="barra-acciones">
  <button class="btn" type="button" onclick={onAtras}>← Volver a revisar</button>
  <button class="btn" type="button" onclick={() => { errorCancelar = ''; cancelando = true; }} data-prueba="cancelar-preparacion">Cancelar preparación</button>
  <span class="espacio"></span>
  {#if faltan > 0}<span class="suave">Faltan {faltan} {faltan === 1 ? 'puesto' : 'puestos'} por marcar.</span>{/if}
  <button class="btn principal grande" type="button" onclick={pedirMarcar} disabled={marcando || !listo} data-prueba="marcar-preparado">
    {marcando ? 'Guardando…' : yaPreparado ? 'Seguir a validar' : 'Marcar como preparado'} →</button>
</div>

<Modal titulo="¿Está completo el blíster?" bind:abierto={confirmando}>
  <p>En pantalla faltan <strong>{faltan}</strong> {faltan === 1 ? 'puesto' : 'puestos'} por marcar. Sólo sigue si has comprobado que el blíster físico está completo y la pantalla se ha quedado atrás.</p>
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (confirmando = false)}>Todavía no, sigo llenando</button>
    <button class="btn peligro" type="button" onclick={marcar} disabled={!listo} data-prueba="confirmar-completo">Sí, el blíster está completo</button>
  {/snippet}
</Modal>

{#if pacienteIdPrep}
  <OtraCaja bind:abierto={otraCajaAbierta} modo="llenar" pacienteId={pacienteIdPrep} tratamiento={otraCajaDe}
    cajasDelReparto={cajasDe(otraCajaDe?.id)} finPeriodo={evaluacion.finPeriodo ?? null} {ajustes} onGuardada={otraCajaGuardada} />
{/if}
