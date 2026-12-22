<script lang="ts">
  /**
   * «Situación del paciente»: pausar, dar de baja, marcar como fallecido o volver a activar.
   * Antes de sacarlo del servicio enseña lo que queda suelto (cajas en custodia y blísteres sin entregar). Es un aviso: no bloquea.
   */
  import { spd } from '../../api.ts';
  import type { EnvaseDto, EstadoPaciente, EstadoPreparacion, PacienteDto, PreparacionDto } from '../../../servicios/api.ts';
  import { avisar, mensajeError } from '../../componentes/util.ts';
  import { fecha } from '../../lib/formato.ts';
  import { ir } from '../../router.ts';
  import { corto } from '../preparacion/util.ts';
  import Aviso from '../../componentes/Aviso.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import Cargando from '../../componentes/Cargando.svelte';
  import Dialogo from '../../componentes/Dialogo.svelte';
  import ReactivarPaciente from './ReactivarPaciente.svelte';

  let { paciente, alcambiar }: { paciente: PacienteDto; alcambiar: () => void } = $props();
  type Salida = Exclude<EstadoPaciente, 'activo'>;
  const TEXTO: Record<Salida, string> = { pausado: 'Pausar', baja: 'Dar de baja', fallecido: 'Marcar como fallecido' };
  const SALIDAS: Record<EstadoPaciente, Salida[]> = { activo: ['pausado', 'baja', 'fallecido'], pausado: ['baja', 'fallecido'], baja: ['fallecido'], fallecido: [] };
  const SIN_ENTREGAR: Partial<Record<EstadoPreparacion, string>> = { borrador: 'borrador', preparado: 'por validar', validado: 'validado' };
  const MAX = 6;

  let reactivando = $state(false);
  let cambio = $state<Salida | null>(null); let motivo = $state(''); let errorMotivo = $state<string | null>(null); let errorGeneral = $state<string | null>(null); let ocupado = $state(false);
  let cajas = $state<EnvaseDto[] | null>(null); let blisteres = $state<PreparacionDto[] | null>(null); let errorCabos = $state<string | null>(null);
  const cargandoCabos = $derived(!errorCabos && (!cajas || !blisteres));

  async function abrir(e: Salida) {
    cambio = e; motivo = ''; errorMotivo = null; errorGeneral = null; cajas = null; blisteres = null; errorCabos = null;
    const [c, b] = await Promise.all([spd.listarEnvases(paciente.id), spd.listarPreparaciones({ pacienteId: paciente.id, estado: 'todas' })]);
    if (c.ok) cajas = c.datos; if (b.ok) blisteres = b.datos.filter(p => p.estado in SIN_ENTREGAR);
    const mal = !c.ok ? c : !b.ok ? b : null;
    if (mal) errorCabos = mensajeError(mal);
  }
  function irse(pestana: string) { cambio = null; ir(`pacientes/${paciente.id}/${pestana}`); }
  async function aplicar() {
    if (!cambio) return;
    if (motivo.trim().length < 3) { errorMotivo = 'Escribe el motivo (unas palabras bastan).'; return; }
    ocupado = true; errorMotivo = null; errorGeneral = null;
    const r = await spd.darDeBajaPaciente(paciente.id, motivo.trim(), cambio);
    ocupado = false;
    if (!r.ok) { errorGeneral = mensajeError(r); return; }
    cambio = null; avisar('Situación actualizada.'); alcambiar();
  }
</script>

<section class="seccion tarjeta" data-prueba="situacion-paciente">
  <h2>Situación del paciente</h2>
  {#if paciente.estado === 'activo'}<p class="suave">Si deja de usar el servicio no se borra nada: su historial se conserva el tiempo que exige la ley.</p>
  {:else if paciente.estado === 'fallecido'}<p class="suave">Consta como fallecido. Su historial se conserva el tiempo que exige la ley.</p>
  {:else}<p class="suave">Ahora no se le preparan blísteres. Su historial se conserva.</p>{/if}
  <div class="fila">
    {#if paciente.estado !== 'activo'}<button class="btn" type="button" onclick={() => (reactivando = true)} data-prueba="reactivar">{paciente.estado === 'fallecido' ? 'Se marcó por error…' : 'Volver a activar'}</button>{/if}
    {#each SALIDAS[paciente.estado] as e (e)}<button class="btn peligro" type="button" onclick={() => abrir(e)} data-prueba="salida-{e}">{TEXTO[e]}</button>{/each}
  </div>
</section>

<ReactivarPaciente {paciente} bind:abierto={reactivando} {alcambiar} />

<Dialogo abierto={!!cambio} titulo={cambio ? `${TEXTO[cambio]}: ${paciente.nombre} ${paciente.apellido1}` : ''} ancho={620} onclose={() => (cambio = null)}>
  {#if cambio}
    <p>Dejará de aparecer entre los pacientes activos y no se le podrán preparar blísteres. El historial se conserva.</p>
    <div data-prueba="cabos-sueltos">
      {#if cargandoCabos}<Cargando />
      {:else if errorCabos}<Aviso tipo="atencion" titulo="No se ha podido comprobar si quedan cajas o blísteres">{errorCabos} Míralo en su ficha antes de seguir.</Aviso>{/if}
      {#if cajas?.length}
        <Aviso tipo="atencion" titulo={cajas.length === 1 ? 'Queda 1 caja en custodia' : `Quedan ${cajas.length} cajas en custodia`}>
          <ul class="sin-margen">{#each cajas.slice(0, MAX) as c (c.id)}<li>{c.medicamentoNombre} · lote {c.lote} · quedan {c.unidadesRestantes}</li>{/each}{#if cajas.length > MAX}<li>y {cajas.length - MAX} más</li>{/if}</ul>
          <button class="btn enlace" type="button" onclick={() => irse('cajas')} data-prueba="ir-cajas">Ver las cajas</button>
        </Aviso>
        {#if cambio !== 'pausado'}
          <Aviso tipo="info" titulo="Si vas a devolver las cajas">imprime antes el recibí de devolución, en Documentos: sólo lista las cajas que siguen en custodia. Cuando las cierres ya no saldrán.
            <button class="btn enlace" type="button" onclick={() => irse('documentos')} data-prueba="ir-recibi">Ir a Documentos</button></Aviso>
        {/if}
      {/if}
      {#if blisteres?.length}
        <Aviso tipo="atencion" titulo={blisteres.length === 1 ? 'Hay 1 blíster sin entregar' : `Hay ${blisteres.length} blísteres sin entregar`}>
          <ul class="sin-margen">{#each blisteres.slice(0, MAX) as b (b.id)}<li>{corto(b.idPublico)} · {fecha(b.fechaInicio)} – {fecha(b.fechaFin)} · {SIN_ENTREGAR[b.estado]}</li>{/each}{#if blisteres.length > MAX}<li>y {blisteres.length - MAX} más</li>{/if}</ul>
          <button class="btn enlace" type="button" onclick={() => irse('blisteres')} data-prueba="ir-blisteres">Ver los blísteres</button>
        </Aviso>
      {/if}
      {#if cajas && blisteres && !cajas.length && !blisteres.length}<Aviso tipo="ok" titulo="Sin nada pendiente">No le quedan cajas en custodia ni blísteres sin entregar.</Aviso>{/if}
    </div>
    <Campo etiqueta="Motivo" bind:valor={motivo} error={errorMotivo} requerido placeholder={cambio === 'pausado' ? 'Ej.: ingreso en el hospital' : ''} onenter={aplicar} />
    {#if errorGeneral}<Aviso tipo="bloqueo">{errorGeneral}</Aviso>{/if}
  {/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (cambio = null)}>Cancelar</button>
    <button class="btn peligro" type="button" onclick={aplicar} disabled={ocupado || cargandoCabos} data-prueba="confirmar-salida">{cambio ? TEXTO[cambio] : ''}</button>
  {/snippet}
</Dialogo>
