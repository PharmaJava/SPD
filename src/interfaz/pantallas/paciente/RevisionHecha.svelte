<script lang="ts">
  /** «Revisión hecha»: el farmacéutico da por revisado hoy el tratamiento y deja la fecha de la próxima. */
  import { spd } from '../../api.ts';
  import type { PacienteDto } from '../../../servicios/api.ts';
  import { avisar, mensajeError } from '../../componentes/util.ts';
  import { fecha, hoyIso } from '../../lib/formato.ts';
  import Campo from '../../componentes/Campo.svelte';
  import Dialogo from '../../componentes/Dialogo.svelte';

  let { paciente, abierto = $bindable(false), alcambiar }: { paciente: PacienteDto; abierto?: boolean; alcambiar: () => void } = $props();
  let proxima = $state(''); let nota = $state(''); let error = $state<string | null>(null); let ocupado = $state(false);
  $effect(() => {
    if (!abierto) return;
    proxima = ''; nota = ''; error = null; ocupado = false;
    // La fecha se propone (la regla es del programa) y se puede cambiar. Si no llega, se escribe a mano.
    spd.proponerRevision(hoyIso()).then(r => { if (r.ok && !proxima) proxima = r.datos; });
  });
  $effect(() => { proxima; error = null; });
  async function guardar() {
    if (!proxima) { error = 'Elige la fecha de la próxima revisión.'; return; }
    ocupado = true; error = null;
    const r = await spd.registrarRevision({ pacienteId: paciente.id, proxima, nota: nota.trim() || undefined });
    ocupado = false;
    if (!r.ok) { error = mensajeError(r); return; }
    abierto = false; avisar(`Revisión anotada. La próxima, el ${fecha(r.datos.proximaRevision)}.`); alcambiar();
  }
</script>

<Dialogo {abierto} titulo="Revisión del tratamiento hecha" ancho={480} onclose={() => (abierto = false)}>
  <p>Quedará anotado que hoy has revisado el tratamiento de <strong>{paciente.nombre} {paciente.apellido1}</strong>, con tu nombre.</p>
  <Campo id="proxima-revision" etiqueta="Próxima revisión" tipo="fecha" bind:valor={proxima} {error} requerido ayuda="Se propone dentro de seis meses. Cámbiala si hace falta." />
  <Campo id="nota-revision" etiqueta="Nota (opcional)" tipo="area" bind:valor={nota} maxlength={500} ayuda="Se guarda en el historial del paciente." />
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>Cancelar</button>
    <button class="btn principal" type="button" onclick={guardar} disabled={ocupado} data-prueba="guardar-revision">Guardar</button>
  {/snippet}
</Dialogo>
