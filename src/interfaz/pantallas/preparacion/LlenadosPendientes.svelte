<script lang="ts">
  /** Blísteres a medio llenar que esperan en la mesa: los del paciente elegido o, sin elegir, los de todos. */
  import { spd } from '../../api.ts';
  import type { LlenadoEnCurso } from '../../../servicios/api.ts';
  import { fechaCorta } from '../../lib/formato.ts';
  import Nota from './Nota.svelte';
  import { cuandoSeGuardo } from './util.ts';

  let { pacienteId, onSeguir }: { pacienteId?: number; onSeguir: (l: LlenadoEnCurso) => void } = $props();
  let lista = $state<LlenadoEnCurso[]>([]);
  $effect(() => {
    const id = pacienteId; let vigente = true; lista = [];
    spd.listarLlenados(id).then(r => { if (vigente && r.ok) lista = r.datos; });
    return () => { vigente = false; };
  });
</script>

{#each lista as l (l.id)}
  <div data-prueba="llenado-pendiente-{l.id}"><Nota gravedad="atencion">
    <strong>{pacienteId ? 'Este paciente tiene un blíster a medio llenar' : `${l.pacienteNombre}: blíster a medio llenar`}</strong>, del {fechaCorta(l.desde)} al {fechaCorta(l.hasta)}: {l.hechos} de {l.total} puestos, por {l.guardadoPor} {cuandoSeGuardo(l.guardadoEn)}.
    {#snippet accion()}<button class="btn" type="button" onclick={() => onSeguir(l)} data-prueba="seguir-llenado">Seguir con él</button>{/snippet}
  </Nota></div>
{/each}
