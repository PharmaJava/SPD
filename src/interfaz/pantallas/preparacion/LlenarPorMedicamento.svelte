<script lang="ts">
  /**
   * Llenado «por medicamento»: se escanea la caja de UN medicamento y el mapa enciende TODOS los alvéolos donde va, con la
   * cantidad en grande; se reparte de una vez y «Medicamento completado» (Intro) lo da por puesto y pasa al siguiente.
   *
   * Seguridad:
   *  - Nada se enciende sin comprobar la caja (CN, lote y caducidad) contra el reparto de ESTE blíster (lo decide el
   *    programa: `comprobarCajaLlenado`). Sin escanear, sólo con «Cargar últimos datos» y confirmándolo expresamente.
   *  - Lo que se da por puesto son EXACTAMENTE las celdas del reparto de esa caja (`pasosLlenado`): aquí no se calcula nada.
   *  - La validación del farmacéutico sigue siendo alvéolo por alvéolo.
   * El avance se guarda en memoria (como el llenado alvéolo a alvéolo, con las mismas claves) para retomarlo.
   */
  import type { Snippet } from 'svelte';
  import { spd } from '../../api.ts';
  import type { Ajustes, CeldaLlenado, EvaluacionPreparacion, PasoLlenado, SustitucionEntrada, UltimosDatosCaja, VerificacionCaja } from '../../../servicios/api.ts';
  import { fecha } from '../../lib/formato.ts';
  import { recibirLecturas } from '../../lib/lector.ts';
  import { indicadorAlveolos, usarIndicador } from '../../lib/indicador-alveolos.ts';
  import { crearIndicadorPantalla, type IndicadorPantalla } from '../../lib/indicador-pantalla.ts';
  import { copiarTexto } from '../../componentes/util.ts';
  import CambiosMedicamento from './CambiosMedicamento.svelte';
  import Mapa from './Mapa.svelte';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import { colorMed, pita } from './util.ts';

  type Completado = { tratamientoId: number; lineas: string[]; claves: string[] };
  let { evaluacion, hechosLista = $bindable(), lineasHechas = $bindable(), pila = $bindable(), ajustes, pacienteId, rol, cambiosBloqueados, onVerificar,
    onOmitir, onQuitarOmision, onSustituir, onQuitarSustitucion, onTerminado, onOtraCaja, revisar = new Set(), cabecera, pie, lateral }: {
    evaluacion: EvaluacionPreparacion; hechosLista: string[];
    /** Líneas (alvéolo + caja) ya puestas y la pila para deshacer: las guarda quien llena (PasoLlenar) para retomarlas. */
    lineasHechas: string[]; pila: Completado[];
    ajustes: Ajustes | null; pacienteId?: number;
    rol?: string | null; cambiosBloqueados: boolean; onVerificar: (v: VerificacionCaja) => void;
    onOmitir: (tratamientoId: number, motivo: string) => void; onQuitarOmision: (tratamientoId: number) => void;
    onSustituir: (s: SustitucionEntrada) => void; onQuitarSustitucion: (tratamientoId: number) => void; onTerminado: () => void;
    /** «Se ha acabado la caja: añadir otra» para este medicamento. */
    onOtraCaja?: (tratamientoId: number) => void;
    /** Alvéolos («mapa:fila:columna») que vuelven a pendiente porque ahora van con otra caja. */
    revisar?: Set<string>;
    /** Lo pone PasoLlenar: selector de modo, botones bajo el mapa y condiciones de la sala. */
    cabecera?: Snippet; pie?: Snippet; lateral?: Snippet;
  } = $props();

  const pasos = $derived<PasoLlenado[]>(evaluacion.pasosLlenado ?? []);
  const claveCelda = (c: CeldaLlenado, tid: number) => `${c.mapa}:${c.fila}:${c.columna}:${tid}`;
  const claveLinea = (c: CeldaLlenado, tid: number) => `${claveCelda(c, tid)}:${c.envaseId}`;

  const hechas = $derived(new Set(lineasHechas));
  const hechos = $derived(new Set(hechosLista));
  // Una línea está puesta si se completó aquí o si su alvéolo se marcó en el llenado alvéolo a alvéolo.
  const pendientes = (p: PasoLlenado) => p.celdas.filter(c => !hechas.has(claveLinea(c, p.tratamientoId)) && !hechos.has(claveCelda(c, p.tratamientoId)));
  const completo = (p: PasoLlenado) => pendientes(p).length === 0;

  let actualId = $state<number | null>(null);
  $effect(() => {
    const p = pasos.find(x => x.tratamientoId === actualId);
    if (!p || completo(p)) actualId = pasos.find(x => !completo(x))?.tratamientoId ?? null;
  });
  const actual = $derived(pasos.find(p => p.tratamientoId === actualId) ?? null);
  const indice = (tid: number) => Math.max(0, evaluacion.leyenda.findIndex(l => l.tratamientoId === tid));
  const ley = (tid: number) => evaluacion.leyenda.find(l => l.tratamientoId === tid);

  // Caja comprobada para el medicamento en curso: sólo entonces se enciende el mapa.
  let caja = $state<{ tratamientoId: number; envaseId: number; lote: string } | null>(null);
  // Si el reparto cambia (otra caja añadida), la caja comprobada ya no vale: hay que volver a escanear.
  $effect(() => { void evaluacion.lineasReparto; caja = null; });
  const cajaVale = $derived(!!caja && !!actual && caja.tratamientoId === actual.tratamientoId);
  const celdasLuz = $derived(cajaVale && actual ? pendientes(actual).filter(c => c.envaseId === caja!.envaseId) : []);
  const luzPorMapa = $derived.by(() => {
    const m = new Map<number, Map<string, string>>();
    for (const mp of evaluacion.mapas) m.set(mp.indice, new Map());
    for (const c of celdasLuz) m.get(c.mapa)?.set(`${c.fila}:${c.columna}`, c.cantidad);
    return m;
  });
  // Si el tipo de blíster tiene las medidas de la cazoleta, la mesa de luz (ventana aparte) enseña los mismos alvéolos
  // que el mapa. Sólo señala: la pantalla sigue siendo la referencia y no recibe datos del paciente.
  let mesa: IndicadorPantalla | null = null;
  $effect(() => {
    const t = ajustes?.tipoBlister;
    if (!t?.cazoleta) return;
    mesa = crearIndicadorPantalla($state.snapshot(t));
    usarIndicador(mesa);
    return () => { mesa?.cerrar(); mesa = null; usarIndicador(null); };
  });
  $effect(() => { const c = celdasLuz; if (mesa && c.length) mesa.mapa = Math.min(...c.map(x => x.mapa)); void (c.length ? indicadorAlveolos().iluminar(c) : indicadorAlveolos().apagar()).catch(() => { aviso = { g: 'atencion', t: 'El indicador de alvéolos no responde: sigue con la pantalla.' }; }); });

  let aviso = $state<{ g: 'ok' | 'atencion' | 'bloqueo' | 'info'; t: string } | null>(null);
  function elegir(tid: number) { if (tid !== actualId) { actualId = tid; caja = null; aviso = null; } }

  function siguientePendiente(desde: number): PasoLlenado | null {
    const i = pasos.findIndex(p => p.tratamientoId === desde);
    const orden = [...pasos.slice(i + 1), ...pasos.slice(0, Math.max(i, 0))];
    return orden.find(p => !completo(p)) ?? null;
  }

  // Un doble Intro no puede dar dos medicamentos por puestos.
  let ultimo = 0;
  function completar(e?: Event) {
    if (e instanceof KeyboardEvent && e.repeat) return;
    const ahora = performance.now(); if (ahora - ultimo < 400) return;
    if (!actual) return;
    if (!cajaVale || !celdasLuz.length) { pita(); aviso = { g: 'atencion', t: `Escanea antes la caja de ${actual.nombre}: hasta que se comprueba no se enciende ni se da nada por puesto.` }; return; }
    ultimo = ahora;
    const p = actual; const lineas = celdasLuz.map(c => claveLinea(c, p.tratamientoId));
    const nuevas = new Set([...lineasHechas, ...lineas]);
    // El alvéolo (la clave del llenado alvéolo a alvéolo) queda hecho cuando están todas sus líneas (dos cajas en una toma).
    const claves = [...new Set(celdasLuz.map(c => claveCelda(c, p.tratamientoId)))]
      .filter(k => p.celdas.filter(c => claveCelda(c, p.tratamientoId) === k).every(c => nuevas.has(claveLinea(c, p.tratamientoId))) && !hechos.has(k));
    lineasHechas = [...nuevas];
    hechosLista = [...hechosLista, ...claves];
    pila = [...pila, { tratamientoId: p.tratamientoId, lineas, claves }];
    caja = null;
    const resto = p.celdas.filter(c => !nuevas.has(claveLinea(c, p.tratamientoId)) && !hechos.has(claveCelda(c, p.tratamientoId)));
    if (resto.length) {
      const otro = p.lotes.find(l => resto.some(c => c.envaseId === l.envaseId));
      aviso = { g: 'info', t: `${p.nombre}: faltan ${resto.length} ${resto.length === 1 ? 'alvéolo' : 'alvéolos'} de otra caja${otro ? ` (lote ${otro.lote})` : ''}. Escanéala para seguir.` };
      return;
    }
    const sig = siguientePendiente(p.tratamientoId);
    if (sig) { actualId = sig.tratamientoId; aviso = { g: 'ok', t: `${p.nombre}: completado. Ahora ${sig.nombre}: escanea su caja.` }; }
    else { actualId = null; aviso = { g: 'ok', t: 'Todos los medicamentos están puestos. Revisa el total de cada alvéolo.' }; onTerminado(); }
  }
  function deshacer() {
    const u = pila[pila.length - 1]; if (!u) return;
    pila = pila.slice(0, -1);
    const l = new Set(u.lineas); const k = new Set(u.claves);
    lineasHechas = lineasHechas.filter(x => !l.has(x));
    hechosLista = hechosLista.filter(x => !k.has(x));
    actualId = u.tratamientoId; caja = null;
    aviso = { g: 'info', t: `Deshecho: ${pasos.find(p => p.tratamientoId === u.tratamientoId)?.nombre ?? 'el último medicamento'} vuelve a estar pendiente.` };
  }

  // ── caja escaneada ──
  let escaneo = $state('');
  let lecturas = 0;
  async function leerCaja() {
    const bruto = escaneo; escaneo = '';
    if (!bruto.trim()) { completar(); return; }
    const sep = ajustes?.lector.separadorGs ?? '';
    const mia = ++lecturas;
    const r = await spd.parsearGS1(bruto, { separadores: sep ? [sep] : [] });
    if (mia !== lecturas) return;
    if (!r.ok) { pita(); aviso = { g: 'bloqueo', t: `No se ha podido leer el código: ${r.error}` }; return; }
    const l = r.datos;
    if (l.ambiguo) { pita(); aviso = { g: 'atencion', t: 'El lector no ha enviado el separador: no puedo saber el lote. Vuelve a escanear o usa «Cargar últimos datos».' }; return; }
    if (!l.cn || !l.lote || !l.caducidad) { pita(); aviso = { g: 'atencion', t: 'De esta caja no puedo leer el código nacional, el lote y la caducidad: los tres hacen falta para encender el mapa.' }; return; }
    const candidatos = [...(actual ? [actual] : []), ...pasos.filter(p => p !== actual && !completo(p))];
    for (const p of candidatos) {
      const c = await spd.comprobarCajaLlenado($state.snapshot(p) as PasoLlenado, { cn: l.cn, lote: l.lote, caducidad: l.caducidad });
      if (mia !== lecturas) return;
      if (!c.ok) continue;
      const lote = p.lotes.find(x => x.envaseId === c.datos);
      if (!pendientes(p).some(x => x.envaseId === c.datos)) { aviso = { g: 'info', t: `${p.nombre}, lote ${l.lote}: lo de esta caja ya está puesto.` }; return; }
      actualId = p.tratamientoId;
      caja = { tratamientoId: p.tratamientoId, envaseId: c.datos, lote: lote?.lote ?? l.lote };
      onVerificar({ envaseId: c.datos, origen: 'lector' });
      aviso = { g: 'ok', t: `Caja correcta: ${p.nombre}, lote ${l.lote}. Reparte en los alvéolos encendidos y pulsa «Medicamento completado».` };
      return;
    }
    pita();
    aviso = { g: 'bloqueo', t: `Esta caja (lote ${l.lote}) NO es una de las que se usan en este blíster para lo que falta. Déjala y coge la que indica la pantalla.` };
  }

  // Escanear sin tener el foco en el campo: se comprueba la caja; el Intro del lector no da por completado el medicamento.
  $effect(() => recibirLecturas(t => { escaneo = t; void leerCaja(); }));

  // ── cargar últimos datos (sin escanear, confirmándolo) ──
  let ultimos = $state<{ paso: PasoLlenado; datos: UltimosDatosCaja | null; error: string } | null>(null);
  let ultimosAbierto = $state(false);
  let confirmoCaja = $state(false);
  async function cargarUltimos() {
    if (!actual || !pacienteId) return;
    const pend = pendientes(actual);
    const lote = actual.lotes.find(x => pend.some(c => c.envaseId === x.envaseId));
    if (!lote) return;
    confirmoCaja = false;
    const r = await spd.ultimosDatosCaja({ pacienteId, cn: lote.cn, envasesReparto: actual.lotes.map(x => x.envaseId) });
    ultimos = { paso: actual, datos: r.ok ? r.datos : null, error: r.ok ? '' : r.error };
    ultimosAbierto = true;
  }
  function usarUltimos() {
    const u = ultimos; if (!u?.datos || u.datos.problema || !confirmoCaja) return;
    if (!pendientes(u.paso).some(c => c.envaseId === u.datos!.envaseId)) { aviso = { g: 'atencion', t: 'Lo de esa caja ya está puesto: escanea la caja que falta.' }; ultimosAbierto = false; return; }
    actualId = u.paso.tratamientoId;
    caja = { tratamientoId: u.paso.tratamientoId, envaseId: u.datos.envaseId, lote: u.datos.lote };
    onVerificar({ envaseId: u.datos.envaseId, origen: 'datos_reutilizados', confirmado: true });
    aviso = { g: 'atencion', t: `Datos reutilizados (lote ${u.datos.lote}): queda anotado que la caja no se escaneó.` };
    ultimosAbierto = false;
  }

  // ── omitir y sustituir ──
  let cambio = $state<'omitir' | 'sustituir' | null>(null);
  let cambioDe = $state<{ id: number; nombre: string } | null>(null);
  function pedirCambio(p: { tratamientoId: number; nombre: string }, m: 'omitir' | 'sustituir') { cambioDe = { id: p.tratamientoId, nombre: p.nombre }; cambio = m; }
  let copiado = $state<number | null>(null);
  async function copiar(p: PasoLlenado) {
    const cn = p.lotes[0]?.cn || ley(p.tratamientoId)?.cn || '';
    if (cn && await copiarTexto(cn)) { copiado = p.tratamientoId; setTimeout(() => { if (copiado === p.tratamientoId) copiado = null; }, 1500); }
  }

  function tecla(e: KeyboardEvent) {
    const t = e.target as HTMLElement | null;
    if (t && t.closest('input,textarea,select,button,a,dialog')) return;
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === 'Enter') { e.preventDefault(); completar(e); }
    else if (e.key === 'Backspace') { e.preventDefault(); deshacer(); }
  }
  const ddmm = (iso: string | null | undefined) => { const m = /^\d{4}-(\d{2})-(\d{2})/.exec(iso ?? ''); return m ? `${m[2]}/${m[1]}` : '—'; };
  const omitidos = $derived(evaluacion.omitidos ?? []);
  const hechosMed = $derived(pasos.filter(completo).length);
</script>

<svelte:window onkeydown={tecla} />

{#if !evaluacion.pasosLlenado}
  <Nota gravedad="bloqueo">No se puede llenar por medicamento: el reparto de este blíster no se ha podido colocar en el mapa. Usa el llenado alvéolo a alvéolo.</Nota>
{:else}
  <div class="dos-col columnas-llenar">
  <section class="tarjeta" aria-labelledby="t-mapa-med">
    <div class="fila cab-mapa"><h2 id="t-mapa-med" class="sin-margen">Mapa del blíster</h2>{@render cabecera?.()}</div>
    {#if aviso}<div aria-live="polite" class:solo-lectores={aviso.g === 'ok' && cajaVale}><Nota gravedad={aviso.g}>{aviso.t}</Nota></div>{/if}
    {#if actual}
      <div class="indicacion-siguiente" class:con-caja={cajaVale} data-prueba="medicamento-en-curso">
        <span class="insignia-med" style="--c:{colorMed(ley(actual.tratamientoId)?.color, indice(actual.tratamientoId))}" aria-hidden="true">{ley(actual.tratamientoId)?.letra ?? '?'}</span>
        <div class="espacio">
          <div class="grande">{actual.nombre}</div>
          {#if cajaVale && caja}
            <div>Caja comprobada: lote <strong>{caja.lote}</strong>. Pon en cada alvéolo encendido la cantidad que indica.</div>
          {:else}
            <div>Escanea su caja para encender los alvéolos. <button class="btn enlace en-linea" type="button" onclick={cargarUltimos} disabled={!pacienteId} data-prueba="cargar-ultimos">¿Sin lector? Cargar últimos datos</button></div>
          {/if}
          {#each evaluacion.leyenda.filter(l => l.tratamientoId === actual!.tratamientoId && l.nota) as l (l.tratamientoId)}<div class="negrita" style="white-space:pre-line" data-prueba="nota-activo">Nota: {l.nota}</div>{/each}
        </div>
        <div class="linea-escaneo">
          <input id="escanear-med" bind:value={escaneo} placeholder={cajaVale ? 'Siguiente caja…' : 'Pasa el lector por la caja…'} aria-label="Escanea la caja" autocomplete="off" data-prueba="escaneo-medicamento"
            onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); void leerCaja(); } }} />
          <button class="btn" class:principal={cajaVale} type="button" onclick={(e) => completar(e)} disabled={!cajaVale || !celdasLuz.length} data-prueba="medicamento-completado">Medicamento completado <span class="atajo">Intro</span></button>
        </div>
      </div>
    {:else if pasos.length}
      <Nota gravedad="ok">Todos los medicamentos están puestos.</Nota>
    {/if}
    <div class:mapas-lado={evaluacion.mapas.length > 1}>
      {#each evaluacion.mapas as m (m.indice)}
        <div>
          {#if evaluacion.mapas.length > 1}<h3>Blíster {m.indice + 1} · Del {ddmm(m.desde)} al {ddmm(m.hasta)}</h3>{/if}
          <Mapa mapa={m} alveolos={evaluacion.alveolos} leyenda={evaluacion.leyenda} {hechos} compacto={evaluacion.mapas.length > 1}
            resaltar={cajaVale ? null : actualId} iluminadas={cajaVale ? luzPorMapa.get(m.indice) ?? new Map() : null} {revisar} />
        </div>
      {/each}
    </div>
    <div class="fila margen-s">
      <button class="btn mini" type="button" onclick={deshacer} disabled={!pila.length} data-prueba="deshacer-medicamento">Deshacer el último completado <span class="atajo">Retroceso</span></button>
      {@render pie?.()}
      <span class="espacio"></span>
      <span class="suave pequeno">Del {fecha(evaluacion.mapas[0]?.desde)} al {fecha(evaluacion.mapas[evaluacion.mapas.length - 1]?.hasta)}</span>
    </div>
  </section>

  <aside class="apilado">
  <section class="tarjeta" aria-labelledby="t-meds-paso">
    <div class="fila"><h2 id="t-meds-paso" class="sin-margen">Medicamentos</h2><span class="espacio"></span><span class="suave" data-prueba="avance-medicamentos">{hechosMed} de {pasos.length} completados</span></div>
    <div class="tarjetas-med margen-s" role="list">
      {#each pasos as p (p.tratamientoId)}
        {@const l = ley(p.tratamientoId)}
        {@const hecho = completo(p)}
        {@const enCurso = p.tratamientoId === actualId}
        <div class="tarjeta-med" class:en-curso={enCurso} class:completado={hecho} role="listitem" data-prueba="tarjeta-med-{p.tratamientoId}">
          <button type="button" class="elegir-med" onclick={() => elegir(p.tratamientoId)} aria-pressed={enCurso}>
            <span class="insignia-med" style="--c:{colorMed(l?.color, indice(p.tratamientoId))}" aria-hidden="true">{l?.letra ?? '?'}</span>
            <span class="texto"><span class="nombre">{p.nombre}</span>
              <span class="desc">{l?.descripcion || 'Sin descripción física confirmada'}</span>
              <span class="desc">CN {p.lotes[0]?.cn || l?.cn || '—'}{l?.sustituyeA ? ` · sustituye a ${l.sustituyeA}` : ''}</span>
              {#if p.lotes.length > 1}<span class="desc">{p.lotes.length} cajas: {p.lotes.map(x => `lote ${x.lote} (${x.celdas})`).join(', ')}</span>{/if}</span>
            <span class="a-la-derecha"><span class="resumen" data-prueba="resumen-{p.tratamientoId}">{p.resumen}</span>
              <span class="etiqueta {hecho ? 'ok' : enCurso ? 'info' : ''}" data-prueba="estado-{p.tratamientoId}">{hecho ? 'Completado' : enCurso ? 'En curso' : 'Pendiente'}</span></span>
          </button>
          {#if enCurso}<span class="fila" style="gap:.3rem">
            {#if onOtraCaja}<button class="btn mini" type="button" onclick={() => onOtraCaja(p.tratamientoId)} data-prueba="otra-caja">Se ha acabado la caja</button>{/if}
            {#if !cambiosBloqueados && !hecho}
              <button class="btn mini" type="button" onclick={() => pedirCambio(p, 'omitir')} data-prueba="omitir-{p.tratamientoId}">Omitir</button>
              {#if l?.sustituyeA}<button class="btn mini" type="button" onclick={() => onQuitarSustitucion(p.tratamientoId)}>Quitar sustitución</button>
              {:else}<button class="btn mini" type="button" onclick={() => pedirCambio(p, 'sustituir')} data-prueba="sustituir-{p.tratamientoId}">Sustituir</button>{/if}
            {/if}
            <button class="btn mini" type="button" onclick={() => copiar(p)} data-prueba="copiar-cn-{p.tratamientoId}">{copiado === p.tratamientoId ? 'Copiado' : 'Copiar CN'}</button>
          </span>{/if}
        </div>
      {/each}
      {#each omitidos as o (o.tratamientoId)}
        <div class="tarjeta-med omitido" role="listitem" data-prueba="tarjeta-omitida-{o.tratamientoId}">
          <span class="nombre">{o.nombre}</span>
          <span class="pequeno">Motivo: {o.motivo}</span>
          <span class="etiqueta atencion">Omitido · medicamento saltado (*)</span>
          {#if !cambiosBloqueados}<span><button class="btn mini" type="button" onclick={() => onQuitarOmision(o.tratamientoId)}>Quitar la omisión</button></span>{/if}
        </div>
      {/each}
    </div>
    {#if cambiosBloqueados}<p class="suave pequeno sin-margen">Este blíster ya está guardado: para omitir o sustituir un medicamento hay que anularlo y prepararlo de nuevo.</p>{/if}
  </section>
  {@render lateral?.()}
  </aside>
  </div>
{/if}

<CambiosMedicamento bind:modo={cambio} tratamiento={cambioDe} {rol}
  onOmitir={(m) => { if (cambioDe) onOmitir(cambioDe.id, m); }} onSustituir={onSustituir} />

<Modal titulo="Cargar últimos datos de la caja" bind:abierto={ultimosAbierto}>
  {#if ultimos}
    {#if ultimos.error}<Nota gravedad="bloqueo">{ultimos.error}</Nota>
    {:else if !ultimos.datos}<Nota gravedad="info">No hay ningún blíster anterior de este paciente con este medicamento: escanea la caja.</Nota>
    {:else}
      <dl class="ficha-detalle">
        <dt>Medicamento</dt><dd>{ultimos.paso.nombre} · CN {ultimos.datos.cn}</dd>
        <dt>Lote</dt><dd data-prueba="ultimos-lote">{ultimos.datos.lote}</dd>
        <dt>Caducidad</dt><dd>{fecha(ultimos.datos.caducidad)}</dd>
        {#if ultimos.datos.numeroSerie}<dt>N.º de serie</dt><dd>{ultimos.datos.numeroSerie}</dd>{/if}
        <dt>Quedan</dt><dd>{ultimos.datos.unidadesRestantes} unidades en custodia</dd>
      </dl>
      {#if ultimos.datos.problema}
        <Nota gravedad="bloqueo">{ultimos.datos.problema} Escanea la caja que vas a usar.</Nota>
      {:else}
        <Nota gravedad="atencion">Escanear la caja es lo preferente. Si usas estos datos, queda anotado que no se escaneó.</Nota>
        <label class="fila" style="gap:.6rem"><input type="checkbox" bind:checked={confirmoCaja} data-prueba="confirmo-caja" /> Tengo en la mano esta caja: el lote y la caducidad coinciden.</label>
      {/if}
    {/if}
  {/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (ultimosAbierto = false)}>Cancelar</button>
    <button class="btn principal" type="button" onclick={usarUltimos} disabled={!ultimos?.datos || !!ultimos.datos.problema || !confirmoCaja} data-prueba="usar-ultimos">Usar estos datos</button>
  {/snippet}
</Modal>
