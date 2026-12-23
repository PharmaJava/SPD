<script lang="ts">
  /**
   * «Anular» un blíster que ya no es lo que toca (la pauta cambió, caducó, el paciente ya no está): pide confirmar que el
   * blíster físico se aparta y el motivo, que ya viene escrito con lo que ha pasado. Lo anulado queda en el historial.
   */
  import { spd } from '../../api.ts';
  import type { PreparacionDto } from '../../../servicios/api.ts';
  import { fecha } from '../../lib/formato.ts';
  import { mensajeError } from '../../componentes/util.ts';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import { corto } from './util.ts';

  let { abierto = $bindable(false), preparacion, motivoInicial = '', preparar = false, onAnulado }: {
    abierto?: boolean; preparacion: PreparacionDto; motivoInicial?: string;
    /** Después se vuelve a preparar el mismo paciente y periodo. */
    preparar?: boolean; onAnulado: () => void;
  } = $props();
  const MIN_MOTIVO = 5;
  let motivo = $state(''); let apartado = $state(false); let error = $state(''); let trabajando = $state(false);
  $effect(() => { if (abierto) { motivo = motivoInicial; apartado = false; error = ''; } });
  async function anular() {
    if (motivo.trim().length < MIN_MOTIVO) { error = `Escribe el motivo (al menos ${MIN_MOTIVO} caracteres).`; return; }
    trabajando = true; error = '';
    const r = await spd.anularPreparacion(preparacion.id, motivo.trim());
    trabajando = false;
    if (!r.ok) { error = mensajeError(r); return; }
    abierto = false; onAnulado();
  }
</script>

<Modal titulo={preparar ? 'Anular y volver a preparar' : 'Anular el blíster'} bind:abierto>
  <div class="apilado" data-prueba="dialogo-anular">
    <p class="sin-margen">Blíster <strong>{corto(preparacion.idPublico)}</strong> de <strong>{preparacion.pacienteNombre}</strong>, del {fecha(preparacion.fechaInicio)} al {fecha(preparacion.fechaFin)}. Queda anulado en el historial, con el motivo y tu nombre.</p>
    <Nota gravedad="atencion">El blíster que hay en la mesa <strong>no se puede usar tal como está</strong>: apártalo y vacíalo{preparar ? ' antes de empezar a llenar el nuevo' : ''}.{preparacion.estado === 'validado' ? ' Sus unidades vuelven a las cajas (si desechas alguna, anótalo en Cajas).' : ''}</Nota>
    <label class="fila" style="gap:.8rem;cursor:pointer">
      <input type="checkbox" bind:checked={apartado} style="width:1.6rem;min-height:1.6rem" data-prueba="blister-apartado" />
      <span class="negrita">He apartado el blíster físico.</span>
    </label>
    <div class="campo"><label for="motivo-anular">Motivo</label><textarea id="motivo-anular" bind:value={motivo} data-prueba="motivo-anular"></textarea></div>
    {#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
  </div>
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>Volver</button>
    <button class="btn peligro" type="button" onclick={anular} disabled={trabajando || !apartado || motivo.trim().length < MIN_MOTIVO} data-prueba="confirmar-anular">{trabajando ? 'Anulando…' : preparar ? 'Anular y volver a preparar' : 'Anular el blíster'}</button>
  {/snippet}
</Modal>
