<script lang="ts">
  /**
   * «Blísteres»: tres vistas de solo lectura sobre los blísteres de la farmacia.
   *  - Consulta: tabla con filtros, orden por columna y páginas; sin el histórico (entregados y anulados) salvo que se pida.
   *  - Por validar (cola de revisión): blísteres preparados agrupados por paciente; «Ir a validar» abre Preparar con la lista,
   *    para pasar al siguiente sin volver aquí. Validar se hace allí, como siempre.
   *  - Buscar por lote: en qué blísteres se usó un lote y qué cajas de ese lote hay en custodia (para una retirada o una
   *    alerta de calidad). Cada búsqueda queda en la auditoría.
   * Nada de esto cambia un blíster.
   */
  import { onMount } from 'svelte';
  import { spd, datos } from '../api.ts';
  import type { AlertaCalidadDto, BlisterAfectadoDto, CentroDto, ColumnaOrden, EstadoPreparacion, FilaBlister, FiltroBlisteres, PaginaBlisteres, PreparacionDto, ResultadoBuscarLote, TarjetaCola } from '../../servicios/api.ts';
  import { fecha, fechaHora } from '../lib/formato.ts';
  import '../estilos/u2.css';
  import BlisteresAfectados from '../componentes/BlisteresAfectados.svelte';
  import Pestanas from '../componentes/Pestanas.svelte';
  import Nota from './preparacion/Nota.svelte';
  import { cargarSesion, corto, dejarPaso, ir, puedeValidar, rutas, tomarPaso } from './preparacion/util.ts';
  import CorregirBlister from './preparacion/CorregirBlister.svelte';
  import { empezarLista } from './preparacion/lista-trabajo.ts';

  let { seccion }: { seccion?: string } = $props();
  const PESTANAS = [{ id: 'consulta', etiqueta: 'Consulta' }, { id: 'revision', etiqueta: 'Por validar' }, { id: 'lote', etiqueta: 'Buscar por lote' }];
  let activa = $state(PESTANAS.some(p => p.id === seccion) ? seccion! : 'consulta');
  // Un enlace a otra pestaña (#/blisteres/revision) con la pantalla ya abierta la cambia.
  $effect(() => { const x = seccion; if (x && PESTANAS.some(p => p.id === x)) activa = x; });
  $effect(() => { const h = `#/blisteres/${activa}`; if (location.hash !== h) history.replaceState(null, '', h); });

  const ESTADOS: Record<EstadoPreparacion, { t: string; c: string }> = {
    borrador: { t: 'Borrador', c: 'info' }, preparado: { t: 'Por validar', c: 'atencion' }, validado: { t: 'Validado', c: 'ok' },
    entregado: { t: 'Entregado', c: 'ok' }, anulado: { t: 'Anulado', c: 'bloqueo' },
  };
  function abrir(pacienteId: number, preparacionId: number) { dejarPaso('spd.abrirPreparacion', String(preparacionId)); ir(rutas.preparar(pacienteId)); }

  // Corregir un blíster validado o entregado (farmacéutico o titular): abre el nuevo en Preparar.
  let puedeCorregir = $state(false);
  let corrigiendo = $state<Pick<PreparacionDto, 'id' | 'idPublico' | 'estado' | 'fechaInicio' | 'fechaFin' | 'pacienteNombre'> | null>(null); let abiertoCorregir = $state(false);
  function corregida(n: PreparacionDto) { abrir(n.pacienteId, n.id); }

  // Blísteres hechos que no coinciden con el tratamiento de hoy, de todos los pacientes activos. Los entregados no salen en la
  // consulta sin pedir el histórico: por eso van aparte y arriba. `null`: no se ha podido comprobar.
  let afectados = $state<BlisterAfectadoDto[] | null>([]);
  const afectado = (id: number) => afectados?.some(a => a.preparacionId === id) ?? false;

  let centros = $state<CentroDto[]>([]);
  onMount(async () => {
    puedeCorregir = puedeValidar((await cargarSesion())?.rol);
    spd.blisteresAfectados().then(r => (afectados = r.ok ? r.datos : null));
    try { centros = await datos(spd.listarCentros()); } catch { /* sin centros: el filtro sólo ofrece «todos» */ }
    const l = tomarPaso('spd.buscarLote');
    if (l) { activa = 'lote'; lote = l; void buscar(); }
  });

  // ── Consulta ──
  let filtro = $state<FiltroBlisteres>({ orden: 'fechaInicio', descendente: false, pagina: 1, incluirHistorico: false });
  let pagina = $state<PaginaBlisteres | null>(null); let errorC = $state(''); let cargandoC = $state(false);
  let centroSel = $state(''); let estadoSel = $state('');
  let seq = 0;
  async function consultar() {
    const mi = ++seq; cargandoC = true; errorC = '';
    const f: FiltroBlisteres = { ...$state.snapshot(filtro), estado: (estadoSel || undefined) as EstadoPreparacion | undefined, centroId: centroSel === '' ? undefined : Number(centroSel),
      texto: filtro.texto?.trim() || undefined, desde: filtro.desde || undefined, hasta: filtro.hasta || undefined };
    const r = await spd.consultarBlisteres(f);
    if (mi !== seq) return;
    cargandoC = false;
    if (r.ok) pagina = r.datos; else { errorC = r.error; pagina = null; }
  }
  $effect(() => { if (activa !== 'consulta') return; void [filtro.orden, filtro.descendente, filtro.pagina, filtro.incluirHistorico, centroSel, estadoSel, filtro.desde, filtro.hasta]; const t = setTimeout(consultar, 0); return () => clearTimeout(t); });
  let texto = $state('');
  $effect(() => { const v = texto; const t = setTimeout(() => { if ((filtro.texto ?? '') !== v) { filtro.texto = v; filtro.pagina = 1; void consultar(); } }, 300); return () => clearTimeout(t); });
  function ordenar(c: ColumnaOrden) { if (filtro.orden === c) filtro.descendente = !filtro.descendente; else { filtro.orden = c; filtro.descendente = false; } filtro.pagina = 1; }
  const COLS: { c: ColumnaOrden; t: string }[] = [
    { c: 'paciente', t: 'Paciente' }, { c: 'centro', t: 'Centro' }, { c: 'id', t: 'Blíster' }, { c: 'estado', t: 'Estado' },
    { c: 'fechaInicio', t: 'Inicio' }, { c: 'fechaFin', t: 'Final' }, { c: 'fechaPreparacion', t: 'Preparado' },
  ];

  // ── Cola de revisión ──
  let cola = $state<TarjetaCola[] | null>(null); let errorR = $state(''); let textoCola = $state(''); let centroCola = $state('');
  let abiertas = $state<Record<number, boolean>>({});
  async function cargarCola() {
    errorR = '';
    const r = await spd.colaRevision({ texto: textoCola.trim() || undefined, centroId: centroCola === '' ? undefined : Number(centroCola) });
    if (r.ok) cola = r.datos; else { errorR = r.error; cola = null; }
  }
  $effect(() => { if (activa !== 'revision') return; void [textoCola, centroCola]; const t = setTimeout(cargarCola, 200); return () => clearTimeout(t); });
  const totalCola = $derived(cola?.reduce((n, t) => n + t.blisteres.length, 0) ?? 0);
  function irAValidar(pacienteId: number, preparacionId: number) {
    const elementos = (cola ?? []).flatMap(t => t.blisteres.map(b => ({ pacienteId: t.pacienteId, preparacionId: b.preparacionId })));
    empezarLista({ titulo: 'Por validar', elementos }, Math.max(0, elementos.findIndex(e => e.preparacionId === preparacionId && e.pacienteId === pacienteId)));
  }

  // ── Buscar por lote ──
  let lote = $state(''); let cn = $state('');
  let resultado = $state<ResultadoBuscarLote | null>(null); let errorL = $state(''); let buscando = $state(false);
  let alertas = $state<AlertaCalidadDto[] | null>(null);
  $effect(() => { if (activa === 'lote' && alertas === null) spd.listarAlertasCalidad().then(r => { alertas = r.ok ? r.datos : []; }); });
  async function buscar() {
    errorL = ''; buscando = true;
    const r = await spd.buscarPorLote({ lote, cn: cn.trim() || undefined });
    buscando = false;
    if (r.ok) resultado = r.datos; else { errorL = r.error; resultado = null; }
  }
  function desdeAlerta(a: AlertaCalidadDto) { lote = a.lote ?? ''; cn = a.cn ?? ''; void buscar(); }
</script>

<div class="cabecera-pagina">
  <div><h1>Blísteres</h1><p class="subtitulo">Consulta, cola de validación y búsqueda por lote. Aquí sólo se consulta: los blísteres se preparan y validan en Preparar.</p></div>
</div>

{#if corrigiendo}<CorregirBlister preparacion={corrigiendo} conBoton={false} bind:abierto={abiertoCorregir} onCorregida={corregida} />{/if}

<Pestanas pestanas={PESTANAS.map(p => p.id === 'revision' ? { ...p, contador: totalCola || null } : p)} bind:activa />

{#if activa === 'consulta'}
  {#if afectados}
    <BlisteresAfectados lista={afectados} conPaciente>{#snippet acciones(b)}
      {#if puedeCorregir && b.sePuedeCorregir}<button class="btn principal" type="button" onclick={() => { corrigiendo = { ...b, id: b.preparacionId, pacienteNombre: b.paciente }; abiertoCorregir = true; }}>Corregir</button>{/if}
      <button class="btn" type="button" onclick={() => ir(rutas.paciente(b.pacienteId, 'blisteres'))}>Ver en su ficha</button>{/snippet}</BlisteresAfectados>
  {:else}<Nota gravedad="atencion">No se ha podido comprobar si los blísteres ya hechos coinciden con el tratamiento de hoy. Vuelve a abrir esta pantalla.</Nota>{/if}
  <section class="tarjeta" id="panel-consulta" role="tabpanel" aria-labelledby="pest-consulta">
    <div class="filtros fila" style="gap:.6rem;align-items:end;flex-wrap:wrap">
      <div class="campo"><label for="f-texto">Buscar</label><input id="f-texto" bind:value={texto} placeholder="Paciente, centro o código" data-prueba="consulta-texto" /></div>
      <div class="campo"><label for="f-estado">Estado</label>
        <select id="f-estado" bind:value={estadoSel} onchange={() => (filtro.pagina = 1)} data-prueba="consulta-estado">
          <option value="">Todos{filtro.incluirHistorico ? '' : ' (sin histórico)'}</option>
          {#each Object.entries(ESTADOS) as [k, v] (k)}<option value={k}>{v.t}</option>{/each}
        </select></div>
      <div class="campo"><label for="f-centro">Centro</label>
        <select id="f-centro" bind:value={centroSel} onchange={() => (filtro.pagina = 1)}>
          <option value="">Todos</option><option value="0">Sin centro</option>
          {#each centros as c (c.id)}<option value={String(c.id)}>{c.nombre}</option>{/each}
        </select></div>
      <div class="campo"><label for="f-desde">Desde</label><input id="f-desde" type="date" bind:value={filtro.desde} onchange={() => (filtro.pagina = 1)} /></div>
      <div class="campo"><label for="f-hasta">Hasta</label><input id="f-hasta" type="date" bind:value={filtro.hasta} onchange={() => (filtro.pagina = 1)} /></div>
      <label class="fila" style="gap:.4rem"><input type="checkbox" bind:checked={filtro.incluirHistorico} onchange={() => (filtro.pagina = 1)} data-prueba="consulta-historico" /> Histórico (entregados y anulados)</label>
    </div>
    {#if errorC}<Nota gravedad="bloqueo">{errorC}</Nota>{/if}
    {#if pagina}
      <div class="scroll-x margen-s">
        <table class="tabla" data-prueba="tabla-blisteres">
          <thead><tr>
            {#each COLS as col (col.c)}
              <th aria-sort={filtro.orden === col.c ? (filtro.descendente ? 'descending' : 'ascending') : 'none'}>
                <button class="btn enlace" type="button" onclick={() => ordenar(col.c)} data-prueba="orden-{col.c}">{col.t}{filtro.orden === col.c ? (filtro.descendente ? ' ↓' : ' ↑') : ''}</button></th>
            {/each}
          </tr></thead>
          <tbody>
            {#each pagina.filas as f (f.id)}
              {@const e = ESTADOS[f.estado]}
              <tr class="fila-clic" onclick={() => abrir(f.pacienteId, f.id)} data-prueba="fila-blister">
                <td><button class="btn enlace" type="button" onclick={(ev) => { ev.stopPropagation(); abrir(f.pacienteId, f.id); }}>{f.pacienteNombre}</button></td>
                <td>{f.centroNombre ?? '—'}</td>
                <td class="mono">{corto(f.idPublico)}</td>
                <td><span class="etiqueta {afectado(f.id) ? 'atencion' : e.c}">{e.t}</span>{#if afectado(f.id)}<br /><span class="etiqueta atencion" data-prueba="fila-afectada">No coincide con el tratamiento de hoy</span>{/if}
                  {#if f.corregidoPor}<br /><span class="pequeno negrita" data-prueba="sustituido-por">Sustituido por {corto(f.corregidoPorIdPublico ?? '')}</span>{/if}
                  {#if f.corrigeA}<br /><span class="pequeno negrita" data-prueba="corrige-a">Corrige a {corto(f.corrigeAIdPublico ?? '')}</span>{/if}
                  {#if puedeCorregir && (f.estado === 'validado' || f.estado === 'entregado')}<br /><button class="btn mini" type="button" onclick={(ev) => { ev.stopPropagation(); corrigiendo = f; abiertoCorregir = true; }} data-prueba="corregir-fila" aria-label="Corregir el blíster {corto(f.idPublico)}">Corregir</button>{/if}</td>
                <td class="nowrap">{fecha(f.fechaInicio)}</td>
                <td class="nowrap">{fecha(f.fechaFin)}</td>
                <td class="nowrap">{f.preparadoEn ? fechaHora(f.preparadoEn) : '—'}</td>
              </tr>
            {:else}
              <tr><td colspan="7" class="vacio">Ningún blíster con estos filtros.</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div class="fila margen-s">
        <span class="suave" data-prueba="consulta-total">{pagina.total} {pagina.total === 1 ? 'blíster' : 'blísteres'}</span><span class="espacio"></span>
        <button class="btn mini" type="button" disabled={pagina.pagina <= 1} onclick={() => (filtro.pagina = pagina!.pagina - 1)}>← Anterior</button>
        <span data-prueba="consulta-pagina">Página {pagina.pagina} de {Math.max(pagina.paginas, 1)}</span>
        <button class="btn mini" type="button" disabled={pagina.pagina >= pagina.paginas} onclick={() => (filtro.pagina = pagina!.pagina + 1)} data-prueba="consulta-siguiente">Siguiente →</button>
      </div>
    {:else if cargandoC}<div class="cargando-linea">Cargando…</div>{/if}
  </section>
{:else if activa === 'revision'}
  <section class="apilado" id="panel-revision" role="tabpanel" aria-labelledby="pest-revision">
    <div class="tarjeta fila" style="gap:.6rem;align-items:end;flex-wrap:wrap">
      <div class="campo"><label for="c-texto">Buscar</label><input id="c-texto" bind:value={textoCola} placeholder="Paciente, centro o código" /></div>
      <div class="campo"><label for="c-centro">Centro</label>
        <select id="c-centro" bind:value={centroCola}><option value="">Todos</option><option value="0">Sin centro</option>
          {#each centros as c (c.id)}<option value={String(c.id)}>{c.nombre}</option>{/each}</select></div>
    </div>
    {#if errorR}<Nota gravedad="bloqueo">{errorR}</Nota>
    {:else if !cola}<div class="cargando-linea">Cargando…</div>
    {:else if !cola.length}<div class="tarjeta vacio" data-prueba="cola-vacia">No hay blísteres esperando validación.</div>
    {:else}
      {#each cola as t (t.pacienteId)}
        {@const meds = t.blisteres.reduce((n, b) => n + b.medicamentos, 0)}
        <section class="tarjeta" data-prueba="tarjeta-cola">
          <div class="fila">
            <button class="btn enlace" type="button" aria-expanded={!!abiertas[t.pacienteId]} onclick={() => (abiertas = { ...abiertas, [t.pacienteId]: !abiertas[t.pacienteId] })}>
              {abiertas[t.pacienteId] ? '▾' : '▸'} <strong>{t.pacienteNombre}</strong></button>
            <span class="suave">{t.centroNombre ?? 'Sin centro'}{t.habitacion ? ` · hab. ${t.habitacion}` : ''}</span>
            <span class="espacio"></span>
            <span class="etiqueta">{t.blisteres.length} {t.blisteres.length === 1 ? 'blíster' : 'blísteres'}</span>
            <span class="etiqueta">{meds} {meds === 1 ? 'medicamento' : 'medicamentos'}</span>
            <button class="btn principal mini" type="button" onclick={() => irAValidar(t.pacienteId, t.blisteres[0]!.preparacionId)} data-prueba="ir-a-validar">Ir a validar</button>
          </div>
          {#if abiertas[t.pacienteId]}
            <ul class="lista-plana margen-s">
              {#each t.blisteres as b (b.preparacionId)}
                <li><span class="espacio"><strong class="mono">{corto(b.idPublico)}</strong> · {fecha(b.fechaInicio)} – {fecha(b.fechaFin)} · {b.tarjetas} {b.tarjetas === 1 ? 'tarjeta' : 'tarjetas'} · {b.medicamentos} {b.medicamentos === 1 ? 'medicamento' : 'medicamentos'}
                  <br /><span class="suave pequeno">Preparado por {b.preparadoPor ?? '—'} {b.preparadoEn ? fechaHora(b.preparadoEn) : ''}</span>
                  {#if b.omitidos}<span class="etiqueta atencion">{b.omitidos} omitido{b.omitidos === 1 ? '' : 's'}</span>{/if}
                  {#if b.sustituciones}<span class="etiqueta atencion">{b.sustituciones} sustituido{b.sustituciones === 1 ? '' : 's'}</span>{/if}
                  {#if b.datosReutilizados}<span class="etiqueta atencion">{b.datosReutilizados} caja{b.datosReutilizados === 1 ? '' : 's'} sin escanear</span>{/if}</span>
                  <button class="btn mini" type="button" onclick={() => irAValidar(t.pacienteId, b.preparacionId)}>Validar</button></li>
              {/each}
            </ul>
          {/if}
        </section>
      {/each}
    {/if}
  </section>
{:else}
  <section class="apilado" id="panel-lote" role="tabpanel" aria-labelledby="pest-lote">
    <form class="tarjeta fila" style="gap:.6rem;align-items:end;flex-wrap:wrap" onsubmit={(e) => { e.preventDefault(); void buscar(); }}>
      <div class="campo"><label for="l-lote">Lote</label><input id="l-lote" bind:value={lote} autocomplete="off" data-prueba="buscar-lote" /></div>
      <div class="campo"><label for="l-cn">CN (opcional)</label><input id="l-cn" bind:value={cn} inputmode="numeric" autocomplete="off" data-prueba="buscar-lote-cn" /></div>
      <button class="btn principal" type="submit" disabled={buscando} data-prueba="buscar-lote-boton">Buscar</button>
      <span class="suave pequeno">Sin CN se busca ese lote en cualquier medicamento. Cada búsqueda queda en la auditoría.</span>
    </form>
    {#if errorL}<Nota gravedad="bloqueo">{errorL}</Nota>{/if}
    {#if resultado}
      <section class="tarjeta" data-prueba="resultado-lote">
        <h2>Lote {resultado.busqueda.lote}{resultado.busqueda.cn ? ` · CN ${resultado.busqueda.cn}` : ' · cualquier medicamento'}</h2>
        {#each resultado.alertas as a (a.id)}<Nota gravedad="bloqueo">Alerta de calidad {a.referencia}{a.descripcion ? `: ${a.descripcion}` : ''}</Nota>{/each}
        <h3>Cajas en custodia ({resultado.cajas.length})</h3>
        {#if !resultado.cajas.length}<p class="suave">Ninguna caja de este lote en custodia.</p>
        {:else}
          <ul class="lista-plana">
            {#each resultado.cajas as c (c.envaseId)}
              <li><span class="espacio"><strong>{c.pacienteNombre}</strong> · {c.medicamento} (CN {c.cn}) · lote {c.lote} · caduca {fecha(c.caducidad)} · quedan {c.unidadesRestantes}</span>
                <button class="btn mini" type="button" onclick={() => ir(rutas.cajas(c.pacienteId))}>Ver cajas</button></li>
            {/each}
          </ul>
        {/if}
        <h3>Blísteres en los que se usó ({resultado.blisteres.length})</h3>
        {#if !resultado.blisteres.length}<p class="suave">Ningún blíster con este lote.</p>
        {:else}
          <div class="scroll-x">
            <table class="tabla" data-prueba="tabla-lote">
              <thead><tr><th>Paciente</th><th>Centro</th><th>Blíster</th><th>Periodo</th><th>Estado</th><th>Preparado</th><th>Entregado</th><th></th></tr></thead>
              <tbody>
                {#each resultado.blisteres as b (b.preparacionId + ':' + b.lote + ':' + b.cn)}
                  {@const e = ESTADOS[b.estado]}
                  <tr><td>{b.pacienteNombre}</td><td>{b.centroNombre ?? '—'}</td><td class="mono">{corto(b.idPublico)}</td>
                    <td class="nowrap">{fecha(b.fechaInicio)} – {fecha(b.fechaFin)}</td><td><span class="etiqueta {e.c}">{e.t}</span></td>
                    <td class="nowrap">{b.preparadoEn ? fechaHora(b.preparadoEn) : '—'}</td><td class="nowrap">{b.entregadoEn ? fechaHora(b.entregadoEn) : '—'}</td>
                    <td><button class="btn mini" type="button" onclick={() => abrir(b.pacienteId, b.preparacionId)}>Abrir</button></td></tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
      </section>
    {/if}
    <section class="tarjeta">
      <h2>Alertas de calidad importadas</h2>
      {#if alertas === null}<div class="cargando-linea">Cargando…</div>
      {:else if !alertas.length}<p class="suave">No hay alertas de calidad importadas.</p>
      {:else}
        <ul class="lista-plana" data-prueba="lista-alertas">
          {#each alertas as a (a.id)}
            <li><span class="espacio"><strong>{a.referencia}</strong>{a.cn ? ` · CN ${a.cn}` : ''}{a.lote ? ` · lote ${a.lote}` : ''}{a.descripcion ? ` — ${a.descripcion}` : ''}</span>
              {#if a.lote}<button class="btn mini" type="button" onclick={() => desdeAlerta(a)} data-prueba="buscar-alerta">Buscar este lote</button>{/if}</li>
          {/each}
        </ul>
      {/if}
    </section>
  </section>
{/if}
