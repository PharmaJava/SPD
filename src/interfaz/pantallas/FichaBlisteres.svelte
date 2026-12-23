<script lang="ts">
  /** Pestaña «Blísteres» de la ficha: preparaciones del paciente, con su estado. */
  import { spd, datos } from '../api.ts';
  import type { BlisterAfectadoDto, EstadoPreparacion, PreparacionDto } from '../../servicios/api.ts';
  import { fecha } from '../lib/formato.ts';
  import '../estilos/u2.css';
  import BlisteresAfectados from '../componentes/BlisteresAfectados.svelte';
  import CorregirBlister from './preparacion/CorregirBlister.svelte';
  import Modal from './preparacion/Modal.svelte';
  import Nota from './preparacion/Nota.svelte';
  import { cargarSesion, corto, dejarPaso, ir, mensaje, puedeValidar, rutas } from './preparacion/util.ts';

  /** `alcambiar`: algo de aquí ha cambiado lo que enseña la cabecera de la ficha (cobertura, pendientes). */
  let { pacienteId, alcambiar }: { pacienteId: number; alcambiar?: () => void } = $props();
  let lista = $state<PreparacionDto[]>([]); let cargando = $state(true); let error = $state('');
  let anulando = $state<PreparacionDto | null>(null); let abierto = $state(false); let motivo = $state(''); let errorAnular = $state(''); let trabajando = $state(false); let recogido = $state(false);
  // Blísteres hechos que no coinciden con el tratamiento de hoy. `null`: no se ha podido comprobar.
  let afectados = $state<BlisterAfectadoDto[] | null>([]);
  const afectado = (id: number) => afectados?.some(a => a.preparacionId === id) ?? false;
  // Corregir y anular lo ya validado o entregado: farmacéutico o titular (el servicio lo vuelve a comprobar).
  let puede = $state(false); cargarSesion().then(s => (puede = puedeValidar(s?.rol)));
  let corrigiendo = $state<PreparacionDto | null>(null); let abiertoCorregir = $state(false);
  const hecho = (p: PreparacionDto) => p.estado === 'validado' || p.estado === 'entregado';
  function corregir(id: number) { corrigiendo = lista.find(p => p.id === id) ?? null; abiertoCorregir = !!corrigiendo; }

  const ESTADOS: Record<EstadoPreparacion, { t: string; c: string }> = {
    borrador: { t: 'Borrador', c: 'info' }, preparado: { t: 'Preparado, falta validar', c: 'atencion' }, validado: { t: 'Validado', c: 'ok' },
    entregado: { t: 'Entregado', c: 'ok' }, anulado: { t: 'Anulado', c: 'bloqueo' },
  };
  async function cargar() {
    cargando = true; error = '';
    try { lista = await datos(spd.listarPreparaciones({ pacienteId, estado: 'todas' })); } catch (e) { error = mensaje(e); } finally { cargando = false; }
    const r = await spd.blisteresAfectados(pacienteId); afectados = r.ok ? r.datos : null;
  }
  $effect(() => { pacienteId; void cargar(); });

  function abrir(p: PreparacionDto, imprimir = false) { dejarPaso('spd.abrirPreparacion', String(p.id)); void imprimir; ir(rutas.preparar(pacienteId)); }
  function pedirAnular(p: PreparacionDto) { anulando = p; motivo = ''; errorAnular = ''; recogido = false; abierto = true; }
  async function anular() {
    if (!anulando) return;
    if (!motivo.trim()) { errorAnular = 'Escribe el motivo: queda en el historial.'; return; }
    if (anulando.estado === 'entregado' && !recogido) { errorAnular = 'Confirma que el blíster entregado se ha recogido o retirado.'; return; }
    trabajando = true;
    const r = await spd.anularPreparacion(anulando.id, motivo.trim());
    trabajando = false;
    if (!r.ok) { errorAnular = r.error; return; }
    abierto = false; await cargar(); alcambiar?.();
  }
</script>

<div class="fila" style="margin-bottom:1rem">
  <h2 class="sin-margen">Blísteres</h2><span class="espacio"></span>
  <button class="btn principal" type="button" onclick={() => ir(rutas.preparar(pacienteId))} data-prueba="nuevo-blister">Preparar un blíster</button>
</div>
{#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
{#if corrigiendo}<CorregirBlister preparacion={corrigiendo} conBoton={false} bind:abierto={abiertoCorregir} onCorregida={(n) => abrir(n)} />{/if}
{#if afectados}
  <BlisteresAfectados lista={afectados}>{#snippet acciones(b)}{#if puede}
    {#if b.sePuedeCorregir}<button class="btn principal" type="button" onclick={() => corregir(b.preparacionId)} data-prueba="corregir-afectado">Corregir</button>
    {:else}<button class="btn" type="button" onclick={() => { const p = lista.find(x => x.id === b.preparacionId); if (p) pedirAnular(p); }} data-prueba="anular-afectado">Anular</button>{/if}{/if}{/snippet}</BlisteresAfectados>
{:else}<Nota gravedad="atencion">No se ha podido comprobar si los blísteres ya hechos coinciden con el tratamiento de hoy. Vuelve a abrir la ficha.</Nota>{/if}
{#if cargando}<div class="cargando-linea">Cargando…</div>
{:else if !lista.length}<div class="tarjeta vacio">Todavía no se ha preparado ningún blíster para este paciente.</div>
{:else}
  <div class="tarjeta scroll-x">
    <table class="tabla" data-prueba="lista-blisteres">
      <thead><tr><th>Blíster</th><th>Periodo</th><th>Caduca</th><th>Estado</th><th></th></tr></thead>
      <tbody>
        {#each lista as p (p.id)}
          {@const e = ESTADOS[p.estado]}
          <tr>
            <td class="negrita mono">{corto(p.idPublico)}</td>
            <td class="nowrap">{fecha(p.fechaInicio)} – {fecha(p.fechaFin)}</td>
            <td class="nowrap">{fecha(p.caducidadSpd)}{#if p.fueraDeEstandar} <span class="etiqueta atencion">ampliada</span>{/if}</td>
            <td><span class="etiqueta {afectado(p.id) ? 'atencion' : e.c}">{e.t}</span>{#if afectado(p.id)} <span class="etiqueta atencion" data-prueba="fila-afectada">No coincide con el tratamiento de hoy</span>{/if}
              {#if p.corregidoPor}<br /><span class="pequeno negrita">Sustituido por {corto(p.corregidoPorIdPublico ?? '')}</span>{/if}
              {#if p.corrigeA}<br /><span class="pequeno negrita">Corrige a {corto(p.corrigeAIdPublico ?? '')}</span>{/if}</td>
            <td class="derecha nowrap">
              {#if p.estado !== 'anulado'}<button class="btn mini" type="button" onclick={() => abrir(p)} aria-label="{p.estado === 'validado' || p.estado === 'entregado' ? 'Abrir y reimprimir' : 'Abrir'} el blíster {corto(p.idPublico)}">{p.estado === 'validado' || p.estado === 'entregado' ? 'Abrir y reimprimir' : 'Abrir'}</button>{/if}
              {#if puede && hecho(p)}<button class="btn mini" type="button" onclick={() => corregir(p.id)} data-prueba="corregir-fila" aria-label="Corregir el blíster {corto(p.idPublico)}">Corregir</button>{/if}
              {#if p.estado !== 'anulado' && (p.estado !== 'entregado' || (puede && afectado(p.id)))}<button class="btn mini peligro" type="button" onclick={() => pedirAnular(p)} aria-label="Anular el blíster {corto(p.idPublico)}">Anular</button>{/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<Modal titulo="Anular el blíster" bind:abierto>
  {#if anulando}
    <p>Vas a anular <strong>{corto(anulando.idPublico)}</strong> ({fecha(anulando.fechaInicio)} – {fecha(anulando.fechaFin)}). No se borra: queda en el historial con su motivo.</p>
    {#if anulando.estado === 'entregado'}
      <Nota gravedad="atencion"><strong>Este blíster ya se entregó.</strong> Hay que recogerlo o retirarlo. Lo que se recoge no vuelve a las cajas: sus unidades <strong>no</strong> se devuelven.</Nota>
      <label class="fila" style="gap:.8rem;cursor:pointer"><input type="checkbox" bind:checked={recogido} style="width:1.6rem;min-height:1.6rem" data-prueba="confirmar-recogido" />
        <span class="negrita">Confirmo que el blíster entregado se ha recogido o retirado.</span></label>
    {/if}
    <div class="campo"><label for="motivo-anular">Motivo</label><textarea id="motivo-anular" bind:value={motivo}></textarea></div>
    {#if errorAnular}<Nota gravedad="bloqueo">{errorAnular}</Nota>{/if}
  {/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>No anular</button>
    <button class="btn peligro" type="button" onclick={anular} disabled={trabajando}>Anular el blíster</button>
  {/snippet}
</Modal>
