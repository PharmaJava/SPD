<script lang="ts">
  /**
   * Omitir o sustituir UN medicamento en ESTE blíster (no cambia el tratamiento).
   *  - Omitir: motivo obligatorio. En la etiqueta sale «medicamento saltado (*)» y el farmacéutico lo acepta al validar.
   *  - Sustituir: sólo por otro medicamento en custodia del MISMO principio activo, dosis y forma (lo compara el programa; si
   *    falta un dato, no se puede). Sólo un farmacéutico o el titular, con motivo; si cambia el aspecto, hay que confirmar
   *    la descripción física del sustituto.
   * Todo se guarda con el blíster y queda auditado al marcarlo como preparado.
   */
  import { spd } from '../../api.ts';
  import type { OpcionesSustitucionDto, SustitucionEntrada } from '../../../servicios/api.ts';
  import Modal from './Modal.svelte';
  import Nota from './Nota.svelte';
  import { puedeValidar } from './util.ts';

  let { modo = $bindable(null), tratamiento, rol, onOmitir, onSustituir }: {
    modo: 'omitir' | 'sustituir' | null; tratamiento: { id: number; nombre: string } | null; rol?: string | null;
    onOmitir: (motivo: string) => void; onSustituir: (s: SustitucionEntrada) => void;
  } = $props();

  const MIN = 5;
  let motivo = $state('');
  let error = $state('');
  let opciones = $state<OpcionesSustitucionDto | null>(null);
  let cargando = $state(false);
  let elegido = $state<string | null>(null);
  let descripcionVista = $state(false);
  const puede = $derived(puedeValidar(rol));

  $effect(() => {
    if (!modo) return;
    motivo = ''; error = ''; elegido = null; descripcionVista = false; opciones = null;
    if (modo === 'sustituir' && tratamiento) {
      cargando = true;
      spd.opcionesSustitucion(tratamiento.id).then(r => { cargando = false; if (r.ok) opciones = r.datos; else error = r.error; });
    }
  });
  const opcion = $derived(opciones?.opciones.find(o => o.cn === elegido) ?? null);
  const abierto = $derived(modo !== null);

  function aceptar() {
    error = '';
    if (motivo.trim().length < MIN) { error = `Escribe el motivo (al menos ${MIN} caracteres).`; return; }
    if (modo === 'omitir') { onOmitir(motivo.trim()); modo = null; return; }
    if (!tratamiento || !opcion) { error = 'Elige el medicamento que lo sustituye.'; return; }
    if (!opcion.equivalencia.equivalente) { error = 'Ese medicamento no se puede usar como sustituto.'; return; }
    if (opcion.equivalencia.aparienciaCambia && !descripcionVista) { error = 'Confirma que has comprobado el aspecto del sustituto.'; return; }
    onSustituir({ tratamientoId: tratamiento.id, cnSustituto: opcion.cn, motivo: motivo.trim(), confirmarDescripcion: opcion.equivalencia.aparienciaCambia ? true : undefined });
    modo = null;
  }
</script>

<Modal titulo={modo === 'omitir' ? 'Omitir un medicamento en este blíster' : 'Sustituir un medicamento en este blíster'} abierto={abierto} onCerrar={() => (modo = null)}>
  {#if tratamiento}
    {#if modo === 'omitir'}
      <p><strong>{tratamiento.nombre}</strong> no irá en este blíster. El tratamiento no cambia: sólo este blíster.</p>
      <Nota gravedad="atencion">En la etiqueta saldrá como «medicamento saltado (*)» y el farmacéutico tendrá que aceptarlo al validar.</Nota>
    {:else}
      <p>Sustituir <strong>{tratamiento.nombre}</strong>{opciones?.nombreReferencia ? ` (${opciones.nombreReferencia})` : ''} sólo en este blíster.</p>
      {#if !puede}
        <Nota gravedad="bloqueo">Sólo un farmacéutico o el titular puede sustituir un medicamento. Avísale.</Nota>
      {:else if cargando}
        <div class="cargando-linea">Buscando cajas en custodia…</div>
      {:else if opciones && !opciones.cnReferencia}
        <Nota gravedad="bloqueo">El tratamiento no tiene un medicamento de referencia con el que comparar: no se puede comprobar el sustituto.</Nota>
      {:else if opciones && !opciones.opciones.length}
        <Nota gravedad="info">No hay en custodia cajas de otro medicamento asociadas a este tratamiento. Registra antes la caja del sustituto en Cajas, asociada a este tratamiento.</Nota>
      {:else if opciones}
        <div class="apilado" role="radiogroup" aria-label="Medicamento sustituto">
          {#each opciones.opciones as o (o.cn)}
            <label class="tarjeta fila" style="gap:.6rem;cursor:{o.equivalencia.equivalente ? 'pointer' : 'not-allowed'};opacity:{o.equivalencia.equivalente ? 1 : .75}">
              <input type="radio" name="sustituto" value={o.cn} bind:group={elegido} disabled={!o.equivalencia.equivalente} data-prueba="sustituto-{o.cn}" />
              <span class="espacio"><strong>{o.nombre}</strong> · CN {o.cn} · {o.cajas} {o.cajas === 1 ? 'caja' : 'cajas'}
                {#if o.equivalencia.equivalente}<br /><span class="suave pequeno">Mismo principio activo, dosis y forma.</span>
                {:else}<br /><span class="pequeno">No se puede: {o.equivalencia.motivos.join(' ')}</span>{/if}
              </span>
            </label>
          {/each}
        </div>
        {#if opcion?.equivalencia.aparienciaCambia}
          <Nota gravedad="atencion">El aspecto puede ser distinto. Descripción confirmada del sustituto: <strong>{opcion.descripcion ?? 'no hay ninguna confirmada'}</strong>.</Nota>
          {#if opcion.descripcion}
            <label class="fila" style="gap:.6rem"><input type="checkbox" bind:checked={descripcionVista} data-prueba="confirmar-descripcion" /> He comprobado el aspecto del sustituto con esta descripción.</label>
          {:else}
            <Nota gravedad="bloqueo">Confirma antes la descripción física del sustituto en Medicamentos.</Nota>
          {/if}
        {/if}
      {/if}
    {/if}
    {#if modo === 'omitir' || puede}
      <div class="campo margen-s">
        <label for="motivo-cambio">Motivo (obligatorio)</label>
        <textarea id="motivo-cambio" bind:value={motivo} data-prueba="motivo-cambio" placeholder={modo === 'omitir' ? 'P. ej.: suspendido por el médico hasta la próxima revisión' : 'P. ej.: falta de suministro del habitual'}></textarea>
      </div>
    {/if}
    {#if error}<Nota gravedad="bloqueo">{error}</Nota>{/if}
  {/if}
  {#snippet pie()}
    <button class="btn" type="button" onclick={() => (modo = null)}>Cancelar</button>
    {#if modo === 'omitir' || puede}
      <button class="btn principal" type="button" onclick={aceptar} data-prueba="aceptar-cambio">{modo === 'omitir' ? 'Omitir en este blíster' : 'Sustituir en este blíster'}</button>
    {/if}
  {/snippet}
</Modal>
