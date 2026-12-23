<script lang="ts">
  /**
   * Blísteres ya hechos que no coinciden con el tratamiento de hoy (docs/04 §4.6). Los calcula el servicio cada vez
   * (`blisteresAfectados`): no hay «Entendido» que los quite. Desaparecen al corregir o anular el blíster, o al acabarse.
   */
  import type { Snippet } from 'svelte';
  import type { BlisterAfectadoDto } from '../../servicios/api.ts';
  import { fecha } from '../lib/formato.ts';
  import Nota from '../pantallas/preparacion/Nota.svelte';
  import { corto } from '../pantallas/preparacion/util.ts';
  let { lista, conPaciente = false, acciones }: {
    lista: BlisterAfectadoDto[]; /** Dice de quién es (listas de varios pacientes). */ conPaciente?: boolean; acciones?: Snippet<[BlisterAfectadoDto]>;
  } = $props();
</script>

{#each lista as b (b.preparacionId)}
  <div data-prueba="blister-afectado">
    <Nota gravedad="atencion">
      <strong>{conPaciente ? `${b.paciente}: el` : 'El'} blíster {corto(b.idPublico)} ({b.estado}, del {fecha(b.fechaInicio)} al {fecha(b.fechaFin)}) no coincide con el tratamiento de hoy.</strong>
      <ul class="margen-s">{#each b.desajustes as d (d.tratamientoId + d.texto)}<li>Este blíster {d.texto}.</li>{/each}</ul>
      {b.queHacer}
      {#snippet accion()}{#if acciones}<div class="fila">{@render acciones(b)}</div>{/if}{/snippet}
    </Nota>
  </div>
{/each}
