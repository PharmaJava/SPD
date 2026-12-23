<script lang="ts">
  /** A quién afecta una alerta de calidad: a quién llamar, qué no entregar y qué apartar. Lo calcula el programa; aquí se enseña. */
  import type { AfectadosAlerta, PacienteAfectado } from '../../../servicios/api.ts';
  import { fecha, fechaHora } from '../../lib/formato.ts';
  import { corto, rutas } from '../preparacion/util.ts';
  import '../../estilos/u2.css';
  import Aviso from '../../componentes/Aviso.svelte';
  let { a, enlaces = true }: { a: AfectadosAlerta; enlaces?: boolean } = $props();
  const nada = $derived(!a.cajas.length && !a.cajasEnCasa.length && !a.blisteresSinEntregar.length && !a.blisteresEntregados.length);
  const de = $derived(a.medicamento ?? (a.cn ? `CN ${a.cn}` : ''));
</script>

{#snippet quien(p: PacienteAfectado)}
  {#if enlaces}<a class="negrita" href={rutas.paciente(p.id)}>{p.nombre}</a>{:else}<strong>{p.nombre}</strong>{/if}
  {#if p.centro}<div class="suave pequeno">{p.centro}{p.habitacion ? `, hab. ${p.habitacion}` : ''}</div>{/if}
{/snippet}
{#snippet telefono(p: PacienteAfectado)}
  {#if p.telefono}<div class="nowrap">{p.telefono}</div>{/if}
  {#if p.centroTelefono}<div class="nowrap">Centro: {p.centroTelefono}</div>{/if}
  {#if p.contacto}<div>{p.contacto}</div>{/if}
  {#if !p.telefono && !p.centroTelefono && !p.contacto}<span class="etiqueta atencion">Sin teléfono</span>{/if}
{/snippet}

<div class="apilado" data-prueba="afectados">
  {#if a.alcance === 'todos_los_lotes'}<Aviso tipo="atencion" titulo="Afecta a todos los lotes"><span data-prueba="todos-los-lotes">No has indicado ningún lote: la alerta vale para <strong>todas las cajas de {de}</strong>, sean del lote que sean.</span></Aviso>
  {:else if a.alcance === 'lote_de_cualquier_medicamento'}<Aviso tipo="info" titulo="Afecta a ese lote en cualquier medicamento">No has indicado el CN. Dos medicamentos distintos pueden llevar el mismo número de lote.</Aviso>{/if}
  {#each a.avisos as t (t)}<Aviso tipo="info">{t}</Aviso>{/each}
  {#if nada}
    <Aviso tipo="info" titulo="No afecta a nada de lo registrado">No hay cajas ni blísteres con {a.lote ? `el lote ${a.lote}` : 'ese medicamento'}. Comprueba también las existencias de la farmacia{a.cn && !a.medicamento ? ', y que el CN sea el de la caja y no el número de registro (NR)' : ''}.</Aviso>
  {/if}

  {#if a.blisteresEntregados.length}
    <section data-prueba="afectados-entregados"><h3>Ya entregados: hay que avisar ({a.blisteresEntregados.length})</h3>
      <div class="scroll-x"><table class="tabla"><thead><tr><th>Paciente</th><th>Teléfono</th><th>Blíster</th><th>Lleva</th></tr></thead><tbody>
        {#each a.blisteresEntregados as b (b.preparacionId)}<tr><td>{@render quien(b.paciente)}</td><td>{@render telefono(b.paciente)}</td>
          <td><span class="mono">{corto(b.idPublico)}</span><div class="nowrap">{fecha(b.fechaInicio)} – {fecha(b.fechaFin)}</div>{#if b.enCurso}<span class="etiqueta bloqueo">Lo está tomando</span>{:else}<span class="suave pequeno">Periodo terminado</span>{/if}
            {#if b.entregadoEn}<div class="suave pequeno">Entregado el {fechaHora(b.entregadoEn)}</div>{/if}</td><td>{b.contenido}</td></tr>{/each}
      </tbody></table></div></section>
  {/if}
  {#if a.cajasEnCasa.length}
    <section data-prueba="afectados-en-casa"><h3>Cajas que tiene el paciente: hay que avisar ({a.cajasEnCasa.length})</h3>
      <div class="scroll-x"><table class="tabla"><thead><tr><th>Paciente</th><th>Teléfono</th><th>Caja</th></tr></thead><tbody>
        {#each a.cajasEnCasa as c (c.envaseId)}<tr><td>{@render quien(c.paciente)}</td><td>{@render telefono(c.paciente)}</td><td>{c.medicamento} · lote {c.lote}{c.aparte ? ' · va aparte del blíster' : ''}</td></tr>{/each}
      </tbody></table></div></section>
  {/if}
  {#if a.blisteresSinEntregar.length}
    <section data-prueba="afectados-sin-entregar"><h3>Sin entregar: no los entregues ({a.blisteresSinEntregar.length})</h3>
      <div class="scroll-x"><table class="tabla"><thead><tr><th>Paciente</th><th>Blíster</th><th>Lleva</th></tr></thead><tbody>
        {#each a.blisteresSinEntregar as b (b.preparacionId)}<tr><td>{@render quien(b.paciente)}</td><td><span class="mono">{corto(b.idPublico)}</span><div class="nowrap">{fecha(b.fechaInicio)} – {fecha(b.fechaFin)}</div></td><td>{b.contenido}</td></tr>{/each}
      </tbody></table></div></section>
  {/if}
  {#if a.cajas.length}
    <section data-prueba="afectados-cajas"><h3>Cajas en la farmacia: apártalas ({a.cajas.length})</h3>
      <div class="scroll-x"><table class="tabla"><thead><tr><th>Paciente</th><th>Caja</th><th class="derecha">Quedan</th></tr></thead><tbody>
        {#each a.cajas as c (c.envaseId)}<tr><td>{@render quien(c.paciente)}</td><td>{c.medicamento} · lote {c.lote}{c.aparte ? ' · va aparte del blíster' : ''}</td><td class="derecha mono">{c.unidadesRestantes}</td></tr>{/each}
      </tbody></table></div></section>
  {/if}
</div>
