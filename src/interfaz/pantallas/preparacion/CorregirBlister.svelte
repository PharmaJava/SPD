<script lang="ts">
  /**
   * «Corregir este blíster» (sólo farmacéutico o titular, y sólo un blíster validado o entregado): pide el motivo y, si ya se
   * entregó, la confirmación de que el blíster físico se ha recogido o retirado. El programa anula el original (no lo borra:
   * queda enlazado con el nuevo) y crea un blíster nuevo del mismo paciente y periodo, que hay que llenar y validar como
   * cualquier otro. Quien decide si se puede es el servicio; aquí sólo se pregunta.
   */
  import { spd } from '../../api.ts';
  import type { EntregaDto, PreparacionDto } from '../../../servicios/api.ts';
  import { fecha, fechaHora, hoyIso } from '../../lib/formato.ts';
  import { mensajeError } from '../../componentes/util.ts';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import { corto } from './util.ts';

  type Blister = Pick<PreparacionDto, 'id' | 'idPublico' | 'estado' | 'fechaInicio' | 'fechaFin' | 'pacienteNombre'>;
  let { preparacion, onCorregida, mini = false, conBoton = true, abierto = $bindable(false) }: {
    preparacion: Blister; onCorregida: (nueva: PreparacionDto) => void; mini?: boolean;
    /** Sin botón propio: quien lo usa abre el diálogo con `abierto` (p. ej. desde una fila de una tabla). */
    conBoton?: boolean; abierto?: boolean;
  } = $props();

  const MIN_MOTIVO = 5;
  let motivo = $state(''); let retirada = $state(false);
  let error = $state(''); let trabajando = $state(false);
  let entrega = $state<EntregaDto | null>(null);
  const entregado = $derived(preparacion.estado === 'entregado');
  // La corrección repite los mismos días y un blíster no se prepara para días pasados: el servicio la rechazaría siempre.
  const empezado = $derived(abierto && preparacion.fechaInicio < hoyIso());
  const listo = $derived(!empezado && motivo.trim().length >= MIN_MOTIVO && (!entregado || retirada));

  // Cada vez que se abre, empieza en blanco (y, si se entregó, dice a quién y cuándo).
  $effect(() => {
    if (!abierto) return;
    motivo = ''; retirada = false; error = ''; entrega = null;
    if (preparacion.estado === 'entregado') spd.obtenerEntrega(preparacion.id).then(r => { entrega = r.ok ? r.datos : null; });
  });
  async function corregir() {
    if (motivo.trim().length < MIN_MOTIVO) { error = `Explica el motivo (al menos ${MIN_MOTIVO} caracteres): queda en el historial.`; return; }
    if (entregado && !retirada) { error = 'Confirma que el blíster entregado se ha recogido o retirado.'; return; }
    trabajando = true; error = '';
    const r = await spd.corregirPreparacion(preparacion.id, { motivo: motivo.trim(), ...(entregado ? { confirmarRetirada: retirada } : {}) });
    trabajando = false;
    if (!r.ok) { error = mensajeError(r); return; }
    abierto = false;
    onCorregida(r.datos);
  }
</script>

{#if conBoton}
  <button class="btn" class:mini type="button" onclick={() => (abierto = true)} data-prueba="corregir-blister" aria-label="Corregir el blíster {corto(preparacion.idPublico)}">Corregir este blíster</button>
{/if}

<Modal titulo="Corregir el blíster {corto(preparacion.idPublico)}" bind:abierto>
  <div class="apilado" data-prueba="dialogo-correccion">
    <p class="sin-margen">Blíster de <strong>{preparacion.pacienteNombre}</strong>, del {fecha(preparacion.fechaInicio)} al {fecha(preparacion.fechaFin)}.</p>
    {#if empezado}
      <Nota gravedad="bloqueo"><strong>Este blíster ya ha empezado</strong> ({fecha(preparacion.fechaInicio)}): no se puede preparar otro para días que ya han pasado. Anúlalo en la ficha del paciente (pestaña Blísteres) y prepara uno nuevo desde hoy.</Nota>
    {:else}
    <p class="sin-margen">Se prepara un blíster <strong>nuevo</strong> del mismo paciente y periodo, que hay que llenar y validar como cualquier otro.
      Éste queda <strong>anulado</strong> («sustituido»), enlazado con el nuevo: no se borra ni se cambia nada más de él.</p>
    {#if entregado}
      <Nota gravedad="atencion"><strong>Este blíster ya se entregó</strong>{#if entrega}{" "}a {entrega.entregadoA} el {fechaHora(entrega.entregadoEn)}{/if}.
        Hay que recogerlo o retirarlo. Lo que se recoge no vuelve a las cajas: sus unidades <strong>no</strong> se devuelven.</Nota>
      <label class="fila" style="gap:.8rem;cursor:pointer">
        <input type="checkbox" bind:checked={retirada} style="width:1.6rem;min-height:1.6rem" data-prueba="confirmar-retirada" />
        <span class="negrita">Confirmo que el blíster entregado se ha recogido o retirado.</span>
      </label>
    {:else}
      <Nota gravedad="info">Retira este blíster de la zona de entrega y deshazlo: <strong>no se puede entregar</strong>. Sus unidades vuelven a las cajas para el blíster nuevo (si desechas alguna, anótalo en Cajas).</Nota>
    {/if}
    <div class="campo"><label for="motivo-correccion">Motivo de la corrección</label>
      <textarea id="motivo-correccion" bind:value={motivo} placeholder="Por ejemplo: alvéolo del jueves con la dosis cambiada" data-prueba="motivo-correccion"></textarea>
      <span class="suave pequeno">Al menos {MIN_MOTIVO} caracteres. Queda en el historial con tu nombre y la hora.</span></div>
    {/if}
    {#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
  </div>
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (abierto = false)}>No corregir</button>
    <button class="btn principal" type="button" onclick={corregir} disabled={trabajando || !listo} data-prueba="confirmar-correccion">{trabajando ? 'Corrigiendo…' : 'Anular éste y preparar el nuevo'}</button>
  {/snippet}
</Modal>
