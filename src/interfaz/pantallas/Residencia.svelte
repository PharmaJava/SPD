<script lang="ts">
  /**
   * Modo Residencia: un centro y un periodo. Lista de residentes activos por planta y habitación con el estado de su blíster;
   * se prepara uno tras otro (cada blíster pasa sus propias comprobaciones en «Preparar»), se imprime la hoja por planta y se
   * entregan en un acto los que estén LISTOS (por debajo, una entrega auditada por blíster).
   */
  import { onMount } from 'svelte';
  import { spd, datos } from '../api.ts';
  import type { AlbaranResumen, Ajustes, CentroDto, FilaLote, LoteResidenciaDto, ResultadoEntregaLote, VistaImprimible } from '../../servicios/api.ts';
  import { fecha, hoyIso, sumarDias } from '../lib/formato.ts';
  import '../estilos/u2.css';
  import Icono from '../componentes/Icono.svelte';
  import Modal from './preparacion/Modal.svelte';
  import Nota from './preparacion/Nota.svelte';
  import QuienRecoge from './preparacion/QuienRecoge.svelte';
  import VistaPrevia from './preparacion/VistaPrevia.svelte';
  import type { DatosRecoge } from './preparacion/tipos.ts';
  import { corto, mensaje, rutas, tomarPaso } from './preparacion/util.ts';
  import { abrirEnPreparar, ESTADO_LOTE, guardarLote, leerLote, type LoteEnCurso } from './residencia/lote.ts';

  const hoy = hoyIso();
  function proximoLunes(): string { const dow = new Date(hoy + 'T00:00:00Z').getUTCDay() || 7; return sumarDias(hoy, 8 - dow); }

  let centros = $state<CentroDto[]>([]);
  let ajustes = $state<Ajustes | null>(null);
  // Desde «Hoy» («Preparar el centro»): el centro y el primer día en que alguien se queda sin blíster.
  function deHoy(): LoteEnCurso | null {
    try { const x = JSON.parse(tomarPaso('spd.residencia.centro') ?? 'null'); return x?.centroId ? { centroId: Number(x.centroId), centro: '', desde: typeof x.desde === 'string' ? x.desde : proximoLunes(), dias: 7 } : null; } catch { return null; }
  }
  const previo = deHoy() ?? leerLote();
  let centroId = $state<number | null>(previo?.centroId ?? null);
  let desde = $state(previo?.desde ?? proximoLunes());
  let dias = $state<7 | 14 | 28>(previo?.dias ?? 7);
  let lote = $state<LoteResidenciaDto | null>(null);
  let cargando = $state(false); let error = $state(''); let listoInicio = $state(false);

  onMount(async () => {
    try {
      centros = (await datos(spd.listarCentros())).filter(c => c.activo);
      if (centroId === null && centros.length === 1) centroId = centros[0]!.id;
    } catch (e) { error = mensaje(e); }
    try { ajustes = await datos(spd.obtenerAjustes()); } catch { /* valores estándar */ }
    listoInicio = true;
  });

  const enCurso = $derived<LoteEnCurso | null>(centroId != null && lote ? { centroId, centro: lote.centro.nombre, desde, dias } : null);

  let seq = 0;
  async function cargar() {
    if (centroId == null || !/^\d{4}-\d{2}-\d{2}$/.test(desde)) { lote = null; return; }
    const mi = ++seq; cargando = true; error = '';
    const r = await spd.loteResidencia({ centroId, desde, dias });
    if (mi !== seq) return;
    cargando = false;
    if (r.ok) { lote = r.datos; guardarLote({ centroId, centro: r.datos.centro.nombre, desde, dias }); elegidos = new Set(listos().map(f => f.preparacionId!)); }
    else { lote = null; error = r.error; }
  }
  $effect(() => { void centroId; void desde; void dias; if (listoInicio) void cargar(); });

  const filas = $derived(lote ? lote.grupos.flatMap(g => g.filas) : []);
  const listos = () => filas.filter(f => f.estado === 'listo' && f.preparacionId != null);
  const siguiente = $derived(lote?.siguientePacienteId != null ? filas.find(f => f.pacienteId === lote!.siguientePacienteId) ?? null : null);
  const nombrePlanta = (p: string | null) => (p ? `Planta ${p}` : 'Sin planta anotada');

  function abrir(f: FilaLote) { if (enCurso) abrirEnPreparar(f, enCurso); }
  function accion(f: FilaLote): string {
    switch (f.estado) {
      case 'sin_empezar': return 'Preparar';
      case 'por_llenar': return 'Seguir llenando';
      case 'por_validar': return 'Validar';
      case 'bloqueado': return 'Ver qué falta';
      default: return 'Ver';
    }
  }

  // ───── Hoja por planta ─────
  let hojaAbierta = $state(false); let plantaHoja = $state(''); let hoja = $state<VistaImprimible | null>(null); let errorHoja = $state('');
  async function verHoja() {
    if (centroId == null) return;
    hojaAbierta = true; hoja = null; errorHoja = '';
    const r = await spd.vistaHojaLote({ centroId, desde, dias, planta: plantaHoja || undefined });
    if (r.ok) hoja = r.datos; else errorHoja = r.error;
  }
  const plantas = $derived(lote ? lote.grupos.map(g => g.planta).filter((p): p is string => !!p) : []);

  // ───── Entrega por lotes ─────
  let elegidos = $state(new Set<number>());
  let entregaAbierta = $state(false);
  const vacioRecoge = (): DatosRecoge => ({ quien: 'otra', nombre: '', relacion: 'residencia', documento: '', extranjero: false, firma: null });
  let recoge = $state<DatosRecoge>(vacioRecoge());
  let observaciones = $state(''); let errorEntrega = $state(''); let codigoEntrega = $state(''); let pideConfirmar = $state('');
  let entregando = $state(false); let resultado = $state<ResultadoEntregaLote | null>(null);
  let justificante = $state<VistaImprimible | null>(null);
  const fuera = $derived(filas.filter(f => f.estado !== 'entregado' && !(f.estado === 'listo' && f.preparacionId != null && elegidos.has(f.preparacionId))));

  function abrirEntrega() {
    recoge = vacioRecoge(); observaciones = ''; errorEntrega = ''; codigoEntrega = ''; pideConfirmar = ''; resultado = null; justificante = null;
    entregaAbierta = true;
  }
  function alternar(id: number) { const s = new Set(elegidos); if (s.has(id)) s.delete(id); else s.add(id); elegidos = s; }
  $effect(() => { void recoge.nombre; void recoge.documento; void recoge.relacion; pideConfirmar = ''; });

  async function entregar(confirmar = false) {
    if (centroId == null) return;
    entregando = true; errorEntrega = ''; codigoEntrega = '';
    const r = await spd.entregarLoteResidencia({
      centroId, desde, dias, preparacionIds: [...elegidos], observaciones: observaciones.trim() || undefined,
      recoge: { nombre: recoge.nombre.trim(), relacion: recoge.relacion || undefined, documento: recoge.documento.trim() || undefined,
        documentoExtranjero: recoge.extranjero || undefined, firmaPng: recoge.firma ?? undefined, confirmarNoAutorizado: confirmar || undefined },
    });
    entregando = false;
    if (!r.ok) {
      if (r.codigo === 'RECOGE_NO_AUTORIZADO') { pideConfirmar = r.error; return; }
      errorEntrega = r.error; codigoEntrega = r.codigo ?? ''; return;
    }
    resultado = r.datos;
    const j = await spd.vistaJustificanteLote(r.datos.albaranId);
    if (j.ok) justificante = j.datos;
    void cargar(); void cargarAlbaranes();
  }

  // Albaranes: entregas por lotes anteriores del centro, con su albarán imprimible (firma y sello del centro).
  let albaranes = $state<AlbaranResumen[]>([]);
  async function cargarAlbaranes() { if (centroId == null) { albaranes = []; return; } const r = await spd.listarAlbaranes(centroId); albaranes = r.ok ? r.datos : []; }
  $effect(() => { void centroId; if (listoInicio) void cargarAlbaranes(); });
  let albaranAbierto = $state(false); let albaran = $state<VistaImprimible | null>(null); let errorAlbaran = $state(''); let albaranNumero = $state('');
  async function verAlbaran(id: number, numero: string) {
    albaran = null; errorAlbaran = ''; albaranNumero = numero; albaranAbierto = true;
    const r = await spd.vistaAlbaranEntrega(id);
    if (r.ok) albaran = r.datos; else errorAlbaran = r.error;
  }
</script>

<div class="cabecera-pagina">
  <div>
    <h1>Residencia</h1>
    <p class="subtitulo">Los residentes de un centro, por planta y habitación: prepara uno tras otro, imprime la hoja y entrega los que estén listos.</p>
  </div>
</div>

<section class="tarjeta" aria-labelledby="t-lote">
  <h2 id="t-lote" class="solo-lectores">Centro y periodo</h2>
  {#if listoInicio && !centros.length}
    <Nota gravedad="info">No hay ningún centro dado de alta. Los centros se crean desde la ficha de un paciente («Procede de un centro»).</Nota>
  {:else}
    <div class="fila" style="align-items:flex-end">
      <div class="campo" style="flex:2 1 260px"><label for="res-centro">Centro</label>
        <select id="res-centro" bind:value={centroId} data-prueba="residencia-centro">
          <option value={null} disabled>Elige un centro…</option>
          {#each centros as c (c.id)}<option value={c.id}>{c.nombre}</option>{/each}
        </select>
      </div>
      <div class="campo" style="flex:1 1 160px"><label for="res-desde">Primer día</label><input id="res-desde" type="date" bind:value={desde} data-prueba="residencia-desde" /></div>
      <div class="campo" style="flex:1 1 140px"><label for="res-dias">Días</label>
        <select id="res-dias" bind:value={dias} data-prueba="residencia-dias"><option value={7}>7 días</option><option value={14}>14 días</option><option value={28}>28 días</option></select>
      </div>
    </div>
    {#if lote}<p class="suave pequeno sin-margen">Del {fecha(lote.desde)} al {fecha(lote.hasta)}. Sólo cuenta el blíster que empieza y acaba en esas fechas.</p>{/if}
  {/if}
</section>

{#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
{#if cargando && !lote}<div class="cargando-linea">Cargando la residencia…</div>{/if}

{#if lote}
  <div class="fila" style="margin:1rem 0" data-prueba="resumen-lote">
    {#each Object.entries(ESTADO_LOTE) as [k, e] (k)}
      {@const n = { sin_empezar: lote.resumen.sinEmpezar, bloqueado: lote.resumen.bloqueado, por_llenar: lote.resumen.porLlenar, por_validar: lote.resumen.porValidar, listo: lote.resumen.listo, entregado: lote.resumen.entregado }[k] ?? 0}
      <span class="etiqueta con-icono {e.clase}"><Icono n={e.icono} tam={14} /> {e.texto}: {n}</span>
    {/each}
    <span class="espacio"></span>
    <span class="suave pequeno">{lote.resumen.total} residentes activos</span>
  </div>

  <div class="fila" style="margin-bottom:1rem">
    {#if siguiente}
      <button class="btn principal" type="button" onclick={() => abrir(siguiente)} data-prueba="preparar-siguiente"><Icono n="preparar" tam={18} /> Preparar el siguiente: {siguiente.nombre}</button>
    {:else if lote.resumen.bloqueado}
      <span class="etiqueta con-icono bloqueo" data-prueba="quedan-bloqueados"><Icono n="bloqueo" tam={14} /> {lote.resumen.bloqueado === 1 ? 'Queda 1 bloqueado: mira' : `Quedan ${lote.resumen.bloqueado} bloqueados: mira`} abajo qué le falta a cada uno</span>
    {:else if lote.resumen.total}
      <span class="etiqueta con-icono ok"><Icono n="ok" tam={14} /> No queda nadie por preparar</span>
    {/if}
    <span class="espacio"></span>
    <label class="solo-lectores" for="res-planta-hoja">Planta de la hoja</label>
    <select id="res-planta-hoja" bind:value={plantaHoja} style="width:auto" data-prueba="planta-hoja">
      <option value="">Todas las plantas</option>
      {#each plantas as p (p)}<option value={p}>Planta {p}</option>{/each}
    </select>
    <button class="btn" type="button" onclick={verHoja} disabled={!lote.resumen.total} data-prueba="ver-hoja-lote"><Icono n="imprimir" tam={18} /> Hoja por planta</button>
    <button class="btn principal" type="button" onclick={abrirEntrega} disabled={!lote.resumen.listo} data-prueba="entregar-lote"><Icono n="entrega" tam={18} /> Entregar los listos ({lote.resumen.listo})</button>
  </div>

  {#if !lote.resumen.total}
    <div class="vacio tarjeta">Este centro no tiene residentes activos.</div>
  {/if}

  {#each lote.grupos as g (g.planta ?? '')}
    <section class="tarjeta seccion" aria-labelledby="pl-{g.planta ?? 'sin'}" data-prueba="planta">
      <h2 id="pl-{g.planta ?? 'sin'}">{nombrePlanta(g.planta)} <span class="suave pequeno">· {g.filas.length} {g.filas.length === 1 ? 'residente' : 'residentes'}</span></h2>
      <table class="tabla">
        <thead><tr><th style="width:7rem">Habitación</th><th>Residente</th><th>Blíster</th><th>Qué pasa</th><th></th></tr></thead>
        <tbody>
          {#each g.filas as f (f.pacienteId)}
            {@const e = ESTADO_LOTE[f.estado]}
            <tr data-prueba="fila-lote" data-estado={f.estado}>
              <td class="negrita">{f.habitacion ?? '—'}</td>
              <td><a href={rutas.paciente(f.pacienteId)}>{f.nombre}</a></td>
              <td><span class="etiqueta con-icono {e.clase}"><Icono n={e.icono} tam={14} /> {e.texto}</span>{#if f.idPublico}<br /><span class="mono suave pequeno">{corto(f.idPublico)}</span>{/if}</td>
              <td class="pequeno">
                {#if f.motivos.length}<ul class="sin-margen" style="padding-left:1rem">{#each f.motivos as m (m)}<li>{m}</li>{/each}</ul>{/if}
                {#if f.pendientesValidar.length}<div class="suave">Al validar: {f.pendientesValidar.join(' · ')}</div>{/if}
              </td>
              <td class="derecha"><button class="btn pequeno" type="button" onclick={() => abrir(f)} data-prueba="abrir-fila">{accion(f)}</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/each}
{/if}

{#if lote && albaranes.length}
  <section class="tarjeta seccion" aria-labelledby="t-albaranes" data-prueba="albaranes">
    <h2 id="t-albaranes">Entregas anteriores a este centro</h2>
    <ul class="lista-plana">
      {#each albaranes as a (a.id)}
        <li><span class="espacio"><strong class="mono">{corto(a.idPublico)}</strong> · {fecha(a.fecha)} · {a.blisteres} {a.blisteres === 1 ? 'blíster' : 'blísteres'}{a.recibidoPor ? ` · recogió ${a.recibidoPor}` : ''}</span>
          <button class="btn mini" type="button" onclick={() => verAlbaran(a.id, a.idPublico)}>Albarán</button></li>
      {/each}
    </ul>
  </section>
{/if}

<Modal titulo="Albarán de entrega" bind:abierto={albaranAbierto} ancho>
  {#if errorAlbaran}<Nota gravedad="bloqueo">{errorAlbaran}</Nota>{/if}
  {#if !albaran && !errorAlbaran}<div class="cargando-linea">Preparando la vista previa…</div>{/if}
  {#if albaran}<VistaPrevia titulo="Albarán de entrega" vista={albaran} nombreArchivo={`albaran-entrega-${corto(albaranNumero)}.pdf`} impresora={ajustes?.impresoraDocumentos} />{/if}
</Modal>

<Modal titulo="Hoja de la residencia" bind:abierto={hojaAbierta} ancho>
  {#if errorHoja}<Nota gravedad="bloqueo">{errorHoja}</Nota>{/if}
  {#if !hoja && !errorHoja}<div class="cargando-linea">Preparando la vista previa…</div>{/if}
  {#if hoja}<VistaPrevia titulo={plantaHoja ? `Planta ${plantaHoja}` : 'Todas las plantas'} vista={hoja} nombreArchivo={`hoja-residencia-${desde}.pdf`} impresora={ajustes?.impresoraDocumentos} />{/if}
</Modal>

<Modal titulo="Entregar los blísteres listos" bind:abierto={entregaAbierta} ancho>
  {#if resultado}
    <Nota gravedad="ok" id="lote-entregado"><strong>Entregados {resultado.entregados.length} {resultado.entregados.length === 1 ? 'blíster' : 'blísteres'}</strong> (albarán {corto(resultado.idPublico)}). Cada uno queda registrado en el historial de su paciente.</Nota>
    {#if resultado.noEntregados.length}
      <Nota gravedad="atencion" id="lote-no-entregados"><strong>No se han entregado:</strong>
        <ul class="sin-margen">{#each resultado.noEntregados as n (n.pacienteId)}<li>{n.nombre}: {n.motivo}</li>{/each}</ul></Nota>
    {/if}
 <div class="fila"><button class="btn" type="button" onclick={() => verAlbaran(resultado!.albaranId, resultado!.idPublico)} data-prueba="ver-albaran">Albarán para el centro (firma y sello)</button></div>
    {#if justificante}<VistaPrevia titulo="Justificante de entrega" vista={justificante} nombreArchivo={`justificante-entrega-residencia-${desde}.pdf`} impresora={ajustes?.impresoraDocumentos} />{/if}
  {:else}
    <p>Marca los blísteres que se llevan. Antes de entregar, el programa vuelve a comprobar cada uno: si alguno ha dejado de estar listo, no entra y se dice por qué.</p>
    <ul class="lista-plana" data-prueba="lista-entrega">
      {#each listos() as f (f.preparacionId)}
        <li><label class="fila" style="gap:.5rem;flex:1"><input type="checkbox" checked={elegidos.has(f.preparacionId!)} onchange={() => alternar(f.preparacionId!)} style="width:auto;min-height:0" />
          <span><strong>{f.nombre}</strong> <span class="suave pequeno">{nombrePlanta(f.planta)} · hab. {f.habitacion ?? '—'} · {corto(f.idPublico ?? '')}</span></span></label></li>
      {/each}
    </ul>
    {#if fuera.length}
      <Nota gravedad="info" id="lote-fuera"><strong>No entran en esta entrega ({fuera.length}):</strong>
        <ul class="sin-margen">{#each fuera as f (f.pacienteId)}<li>{f.nombre}: {ESTADO_LOTE[f.estado].texto}{f.motivos.length ? ` (${f.motivos[0]})` : ''}</li>{/each}</ul></Nota>
    {/if}
    <h3>Quién los recoge</h3>
    <QuienRecoge bind:datos={recoge} modo="lote" {ajustes} errorCodigo={codigoEntrega} errorTexto={errorEntrega} />
    <div class="campo"><label for="obs-lote">Observaciones</label><textarea id="obs-lote" bind:value={observaciones}></textarea></div>
    {#if pideConfirmar}
      <Nota gravedad="atencion" id="aviso-no-autorizado"><strong>Quien recoge no figura como autorizado.</strong> {pideConfirmar} Si lo has comprobado con el centro, confírmalo: quedará anotado en cada entrega.</Nota>
    {:else if errorEntrega}<Nota gravedad="bloqueo">{errorEntrega}</Nota>{/if}
  {/if}
  {#snippet pie()}
    {#if resultado}
      <button class="btn principal" type="button" onclick={() => (entregaAbierta = false)} data-prueba="cerrar-entrega-lote">Cerrar</button>
    {:else}
      <button class="btn" type="button" onclick={() => (entregaAbierta = false)}>Cancelar</button>
      {#if pideConfirmar}
        <button class="btn principal" type="button" onclick={() => entregar(true)} disabled={entregando} data-prueba="confirmar-no-autorizado">Entregar igualmente</button>
      {:else}
        <button class="btn principal" type="button" onclick={() => entregar(false)} disabled={entregando || !elegidos.size || !recoge.nombre.trim()} data-prueba="confirmar-entrega-lote">Entregar {elegidos.size} {elegidos.size === 1 ? 'blíster' : 'blísteres'}</button>
      {/if}
    {/if}
  {/snippet}
</Modal>
