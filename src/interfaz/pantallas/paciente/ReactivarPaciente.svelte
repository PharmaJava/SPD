<script lang="ts">
  /** Diálogo «Volver a activar»: con motivo y, si constaba como fallecido, confirmando que se marcó por error. */
  import { spd } from '../../api.ts';
  import type { PacienteDto } from '../../../servicios/api.ts';
  import { avisar, mensajeError } from '../../componentes/util.ts';
  import Aviso from '../../componentes/Aviso.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import Dialogo from '../../componentes/Dialogo.svelte';

  let { paciente, abierto = $bindable(false), alcambiar }: { paciente: PacienteDto; abierto?: boolean; alcambiar: () => void } = $props();
  let motivo = $state(''); let fueError = $state(false); let error = $state<string | null>(null); let ocupado = $state(false);
  $effect(() => { if (abierto) { motivo = ''; fueError = false; error = null; ocupado = false; } });
  const fallecido = $derived(paciente.estado === 'fallecido');

  async function reactivar() {
    if (motivo.trim().length < 3) { error = 'Escribe el motivo (unas palabras bastan).'; return; }
    ocupado = true; error = null;
    const r = await spd.reactivarPaciente(paciente.id, motivo.trim(), fallecido ? fueError : undefined);
    ocupado = false;
    if (!r.ok) { error = mensajeError(r); return; }
    abierto = false;
    avisar('Paciente activo de nuevo. Revisa su tratamiento y sus cajas antes de preparar.', 'atencion');
    alcambiar();
  }
</script>

<Dialogo {abierto} titulo="Volver a activar a {paciente.nombre} {paciente.apellido1}" ancho={520} onclose={() => (abierto = false)}>
  {#if fallecido}<Aviso tipo="bloqueo" titulo="Consta como fallecido">Sigue sólo si se marcó por error. Comprueba antes que es la persona correcta.</Aviso>{/if}
  <Aviso tipo="atencion" titulo="Antes de preparar, revisa">
    <ul class="sin-margen"><li>el tratamiento: puede haber cambiado mientras estaba fuera (un ingreso suele cambiarlo);</li><li>las cajas: cuáles siguen aquí, cuáles han caducado y cuáles se devolvieron.</li></ul>
  </Aviso>
  <Campo etiqueta="Motivo" bind:valor={motivo} {error} requerido autofocus placeholder={fallecido ? 'Ej.: se marcó a otro paciente' : 'Ej.: vuelve del hospital'} onenter={() => { if (!fallecido || fueError) void reactivar(); }} />
  {#if fallecido}<label class="marca"><input type="checkbox" bind:checked={fueError} data-prueba="fue-un-error" />Confirmo que se marcó como fallecido por error</label>{/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>Cancelar</button>
    <button class="btn principal" type="button" onclick={reactivar} disabled={ocupado || (fallecido && !fueError)} data-prueba="confirmar-reactivar">Volver a activar</button>
  {/snippet}
</Dialogo>
