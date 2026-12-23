<script lang="ts">
  /**
   * Alertas de calidad: la lista de las registradas y el alta a mano, en dos pasos (escribirla y ver a quién afecta ANTES de
   * guardarla). No se consulta nada en internet: se copian los datos de la nota de la AEMPS.
   */
  import { spd } from '../../api.ts';
  import type { AfectadosAlerta, AlertaCalidadDto, VistaImprimible } from '../../../servicios/api.ts';
  import { avisar, mensajeError } from '../../componentes/util.ts';
  import { fecha, hoyIso } from '../../lib/formato.ts';
  import Aviso from '../../componentes/Aviso.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import Cargando from '../../componentes/Cargando.svelte';
  import Dialogo from '../../componentes/Dialogo.svelte';
  import VistaPrevia from '../preparacion/VistaPrevia.svelte';
  import Afectados from './Afectados.svelte';

  let { onbuscar }: { onbuscar: (a: AlertaCalidadDto) => void } = $props();
  let lista = $state<AlertaCalidadDto[] | null>(null); let errorLista = $state<string | null>(null);
  async function cargar() { const r = await spd.listarAlertasCalidad(); if (r.ok) { lista = r.datos; errorLista = null; } else errorLista = mensajeError(r); }
  $effect(() => { void cargar(); });

  // ── Alta ──
  const VACIA = { referencia: '', cn: '', lote: '', fecha: '', descripcion: '', url: '' };
  let abierta = $state(false); let f = $state({ ...VACIA }); let error = $state<string | null>(null); let ocupado = $state(false);
  let previa = $state<AfectadosAlerta | null>(null);
  let dlg: { pedirCerrar: () => void } | undefined = $state();
  const sucio = $derived(!!(f.referencia.trim() || f.cn.trim() || f.lote.trim() || f.descripcion.trim() || f.url.trim()));
  const datosAlerta = () => ({ referencia: f.referencia.trim(), cn: f.cn.trim() || undefined, lote: f.lote.trim() || undefined, fecha: f.fecha || undefined, descripcion: f.descripcion.trim() || undefined, url: f.url.trim() || undefined });
  function nueva(parecida?: AfectadosAlerta) {
    // «Otro lote de la misma alerta»: se conserva todo menos el lote.
    f = parecida ? { referencia: parecida.referencia, cn: parecida.cn ?? '', lote: '', fecha: parecida.fecha ?? '', descripcion: parecida.descripcion ?? '', url: parecida.url ?? '' } : { ...VACIA, fecha: hoyIso() };
    viendo = false; previa = null; error = null; abierta = true;
  }
  async function ver() {
    if (ocupado) return;
    ocupado = true; error = null;
    const r = await spd.previsualizarAlertaCalidad(datosAlerta());
    ocupado = false;
    if (r.ok) previa = r.datos; else error = mensajeError(r);
  }
  async function registrar() {
    if (ocupado || !previa) return;
    ocupado = true; error = null;
    const r = await spd.importarAlertaCalidad(datosAlerta());
    if (!r.ok) { ocupado = false; error = mensajeError(r); return; }
    avisar('Alerta registrada. Lo afectado ya no se puede preparar, validar ni entregar.');
    await cargar();
    ocupado = false; abierta = false;
    const g = r.datos.alerta;
    const mia = lista?.find(a => a.referencia === g.referencia && (a.cn ?? null) === (g.cn ?? null) && (a.lote ?? null) === (g.lote ?? null));
    if (mia) void abrir(mia.id);
  }

  // ── Detalle de una registrada ──
  let detalle = $state<AfectadosAlerta | null>(null); let viendo = $state(false); let errorDetalle = $state<string | null>(null);
  let vista = $state<VistaImprimible | null>(null); let impresora = $state<string | null>(null);
  async function abrir(id: number) {
    detalle = null; vista = null; errorDetalle = null; viendo = true;
    const r = await spd.afectadosAlertaCalidad(id);
    if (r.ok) detalle = r.datos; else errorDetalle = mensajeError(r);
  }
  async function imprimir() {
    if (!detalle?.id) return;
    const [r, aj] = await Promise.all([spd.vistaAfectadosAlerta(detalle.id), spd.obtenerAjustes()]);
    if (aj.ok) impresora = aj.datos.impresoraDocumentos ?? null;
    if (r.ok) vista = r.datos; else errorDetalle = mensajeError(r);
  }
  const que = (a: { cn?: string | null; lote?: string | null }) => [a.cn ? `CN ${a.cn}` : 'cualquier medicamento', a.lote ? `lote ${a.lote}` : 'todos los lotes'].join(' · ');
</script>

{#snippet cabecera(a: AfectadosAlerta)}
  <div style="margin-bottom:.8rem">
  <p class="sin-margen"><strong>{a.medicamento ?? (a.cn ? 'Medicamento sin ficha en el programa' : 'Cualquier medicamento')}</strong> · {que(a)}{a.fecha ? ` · ${fecha(a.fecha)}` : ''}</p>
  {#if a.descripcion}<p class="sin-margen">{a.descripcion}</p>{/if}
  {#if a.url}<p class="sin-margen"><a href={a.url} target="_blank" rel="noopener noreferrer">Abrir la nota de la AEMPS</a> <span class="suave pequeno">(en el navegador)</span></p>{/if}
  </div>
{/snippet}

<section class="tarjeta apilado">
  <div class="fila"><h2 class="sin-margen">Alertas de calidad</h2><span class="espacio"></span><button class="btn" type="button" onclick={() => nueva()} data-prueba="nueva-alerta">Registrar una alerta</button></div>
  <p class="suave sin-margen">Cuando la AEMPS retira un lote, regístralo aquí: verás a quién afecta y el programa no dejará usarlo.</p>
  {#if errorLista}<Aviso tipo="bloqueo" titulo="No se han podido cargar las alertas">{errorLista}</Aviso>
  {:else if lista === null}<Cargando />
  {:else if !lista.length}<p class="suave sin-margen">No hay ninguna registrada.</p>
  {:else}
    <ul class="lista-plana" data-prueba="lista-alertas">
      {#each lista as a (a.id)}
        <li><span class="espacio"><strong>{a.referencia}</strong> · {que(a)}{a.fecha ? ` · ${fecha(a.fecha)}` : ''}{a.descripcion ? ` — ${a.descripcion}` : ''}</span>
          {#if a.lote}<button class="btn mini" type="button" onclick={() => onbuscar(a)} data-prueba="buscar-alerta">Buscar este lote</button>{/if}
          <button class="btn mini" type="button" onclick={() => abrir(a.id)} data-prueba="ver-afectados" aria-label="Ver a quién afecta la alerta {a.referencia}">A quién afecta</button></li>
      {/each}
    </ul>
  {/if}
</section>

<Dialogo bind:this={dlg} abierto={abierta} titulo={previa ? `Alerta ${previa.referencia}: a quién afecta` : 'Registrar una alerta de calidad'} ancho={previa ? 860 : 620} {sucio} onclose={() => (abierta = false)}>
  {#if !previa}
    <p class="sin-margen">Copia los datos de la nota de la AEMPS. Todavía no se guarda nada: primero verás a quién afecta.</p>
    <div class="cols-2 margen-s">
      <Campo id="al-ref" etiqueta="Referencia" bind:valor={f.referencia} requerido autofocus placeholder="R_34/2026" maxlength={100} onenter={ver} />
      <Campo id="al-fecha" etiqueta="Fecha de la alerta" tipo="fecha" bind:valor={f.fecha} max={hoyIso()} />
      <Campo id="al-cn" etiqueta="CN del medicamento" bind:valor={f.cn} inputmode="numeric" maxlength={20} ayuda="Las 6 cifras de la caja. No es el número de registro (NR)." onenter={ver} />
      <Campo id="al-lote" etiqueta="Lote" bind:valor={f.lote} maxlength={60} ayuda="Uno por alerta. Vacío: afecta a todos los lotes de ese CN." onenter={ver} />
    </div>
    <Campo id="al-desc" etiqueta="Qué pasa" tipo="area" bind:valor={f.descripcion} filas={2} maxlength={2000} />
    <Campo id="al-url" etiqueta="Enlace a la nota oficial (opcional)" bind:valor={f.url} maxlength={500} placeholder="https://www.aemps.gob.es/…" onenter={ver} />
  {:else}
    {@render cabecera(previa)}
    {#if previa.id}<Aviso tipo="info" titulo="Esta alerta ya está registrada">Con la misma referencia, CN y lote. No se volverá a guardar.</Aviso>{/if}
    {#if !previa.id}<Aviso tipo="atencion" titulo="Compruébala antes de registrarla">Una alerta registrada no se puede borrar: desde ese momento no se podrá usar {previa.alcance === 'todos_los_lotes' ? 'ninguna caja de ese medicamento' : 'ese lote'}.</Aviso>{/if}
    <Afectados a={previa} enlaces={false} />
  {/if}
  {#if error}<Aviso tipo="bloqueo">{error}</Aviso>{/if}
  {#snippet pie()}
    {#if !previa}
      <button class="btn" type="button" onclick={() => dlg?.pedirCerrar()}>Cancelar</button>
      <button class="btn principal" type="button" onclick={ver} disabled={ocupado} data-prueba="ver-a-quien">Ver a quién afecta</button>
    {:else}
      <button class="btn" type="button" onclick={() => { previa = null; error = null; }}>Volver a los datos</button>
      {#if previa.id}<button class="btn principal" type="button" onclick={() => { const id = previa!.id!; abierta = false; void abrir(id); }}>Abrirla</button>
      {:else}<button class="btn principal" type="button" onclick={registrar} disabled={ocupado} data-prueba="registrar-alerta">Registrar la alerta</button>{/if}
    {/if}
  {/snippet}
</Dialogo>

<Dialogo abierto={viendo} titulo={detalle ? `Alerta ${detalle.referencia}: a quién afecta` : 'Alerta de calidad'} ancho={900} onclose={() => (viendo = false)}>
  {#if errorDetalle}<Aviso tipo="bloqueo">{errorDetalle}</Aviso>{/if}
  {#if detalle}
    {#if vista}
      <button class="btn enlace" type="button" onclick={() => (vista = null)}>Volver a la lista</button>
      <VistaPrevia titulo="Lista de afectados" {vista} nombreArchivo={`alerta-${detalle.referencia.toLowerCase().replace(/[^a-z0-9]+/g, '-')}.pdf`} {impresora} />
    {:else}{@render cabecera(detalle)}<Afectados a={detalle} />{/if}
  {:else if !errorDetalle}<Cargando />{/if}
  {#snippet pie()}
    {#if detalle && !vista}<button class="btn" type="button" onclick={() => nueva(detalle!)} data-prueba="otro-lote">Añadir otro lote de esta alerta</button>{/if}
    <span class="espacio"></span>
    <button class="btn" type="button" onclick={() => (viendo = false)}>Cerrar</button>
    {#if detalle && !vista}<button class="btn principal" type="button" onclick={imprimir} data-prueba="imprimir-afectados">Imprimir la lista</button>{/if}
  {/snippet}
</Dialogo>
