<script lang="ts">
  /**
   * Quién recoge el SPD: nombre, relación con el paciente, DNI/NIE y firma (opcional).
   * Lo comprueba el programa al registrar (letra del DNI/NIE, documento de la ficha, autorizados): aquí sólo se recoge y se
   * enseña el error en su campo para corregirlo.
   */
  import type { Ajustes, ContactoDto } from '../../../servicios/api.ts';
  import '../../estilos/u2.css';
  import Firma from '../../componentes/Firma.svelte';
  import { ERRORES_DOCUMENTO, RELACIONES_RECOGE, type DatosRecoge } from './tipos.ts';

  let { datos = $bindable(), modo = 'paciente', pacienteNombre = '', contactos = [], ajustes, errorCodigo = '', errorTexto = '' }: {
    datos: DatosRecoge; modo?: 'paciente' | 'lote'; pacienteNombre?: string; contactos?: ContactoDto[]; ajustes: Ajustes | null;
    errorCodigo?: string; errorTexto?: string;
  } = $props();

  const contacto = $derived(typeof datos.quien === 'number' ? contactos.find(c => c.id === datos.quien) : undefined);
  const docOpcional = $derived(datos.quien === 'paciente' && !!ajustes?.documentoOpcionalSiRecogePaciente);
  const errorDoc = $derived(ERRORES_DOCUMENTO.includes(errorCodigo) ? errorTexto : '');
  const errorNombre = $derived(errorCodigo === 'RECOGE_SIN_NOMBRE' ? errorTexto : '');

  function cambiaQuien() {
    if (datos.quien === 'paciente') { datos.nombre = pacienteNombre; datos.relacion = 'paciente'; }
    else if (datos.quien === 'otra') { datos.nombre = ''; datos.relacion = modo === 'lote' ? 'residencia' : 'familiar'; }
    else { datos.nombre = contacto?.nombre ?? ''; datos.relacion = ''; }
    datos.documento = ''; datos.extranjero = false;
  }
</script>

<div class="apilado" style="gap:.2rem">
  {#if modo === 'paciente'}
    <div class="campo"><label for="quien-recoge">¿Quién lo recoge?</label>
      <select id="quien-recoge" bind:value={datos.quien} onchange={cambiaQuien} data-prueba="quien-recoge">
        <option value="paciente">El propio paciente ({pacienteNombre})</option>
        {#each contactos as c (c.id)}<option value={c.id}>{c.nombre}{c.parentesco ? ' (' + c.parentesco + ')' : ''} · autorizado</option>{/each}
        <option value="otra">Otra persona</option>
      </select>
      {#if !contactos.length}<span class="ayuda">Este paciente no tiene contactos autorizados para recoger. Se pueden añadir en su ficha.</span>{/if}
    </div>
  {/if}

  {#if datos.quien === 'otra'}
    <div class="dos-campos">
      <div class="campo"><label for="recoge-nombre">Nombre y apellidos de quien recoge<span class="req" aria-hidden="true"> *</span></label>
        <input id="recoge-nombre" bind:value={datos.nombre} autocomplete="off" class:error={!!errorNombre} aria-invalid={errorNombre ? 'true' : undefined} aria-required="true" data-prueba="recoge-nombre" />
        {#if errorNombre}<span class="error-texto">{errorNombre}</span>{/if}
      </div>
      <div class="campo"><label for="recoge-relacion">Relación con {modo === 'lote' ? 'los pacientes' : 'el paciente'}</label>
        <select id="recoge-relacion" bind:value={datos.relacion} data-prueba="recoge-relacion">
          {#each RELACIONES_RECOGE as r (r.valor)}<option value={r.valor}>{r.texto}</option>{/each}
        </select>
      </div>
    </div>
  {:else if typeof datos.quien === 'number'}
    <div class="campo"><label for="recoge-relacion">Relación con el paciente</label>
      <select id="recoge-relacion" bind:value={datos.relacion} data-prueba="recoge-relacion">
        <option value="">La de su ficha de contacto</option>
        {#each RELACIONES_RECOGE as r (r.valor)}<option value={r.valor}>{r.texto}</option>{/each}
      </select>
    </div>
  {/if}

  <div class="campo" class:mal={!!errorDoc}>
    <label for="recoge-doc">{datos.extranjero ? 'Documento de identidad (pasaporte u otro)' : 'DNI o NIE de quien recoge'}{#if !docOpcional}<span class="req" aria-hidden="true"> *</span>{/if}</label>
    <input id="recoge-doc" bind:value={datos.documento} autocomplete="off" maxlength="20" class:error={!!errorDoc} aria-invalid={errorDoc ? 'true' : undefined}
      aria-required={docOpcional ? undefined : 'true'} aria-describedby="recoge-doc-ayuda" data-prueba="recoge-documento" style="max-width:16rem;text-transform:uppercase" />
    {#if errorDoc}<span class="error-texto" id="recoge-doc-ayuda" data-prueba="error-documento">{errorDoc}</span>
    {:else}<span class="ayuda" id="recoge-doc-ayuda">{docOpcional ? 'Opcional: la farmacia permite registrar sin documento cuando recoge el propio paciente.'
      : datos.extranjero ? 'Un documento extranjero no se puede comprobar: se registra tal cual.'
      : contacto ? 'Se comprueba la letra y, si la ficha del contacto tiene documento, que coincida.' : 'Se comprueba la letra de control.'}</span>{/if}
  </div>
  {#if ajustes?.admiteDocumentoExtranjero}
    <label class="fila" style="gap:.4rem;margin-bottom:.6rem"><input type="checkbox" bind:checked={datos.extranjero} style="width:auto;min-height:0" data-prueba="recoge-extranjero" /> Es un documento extranjero (no es DNI ni NIE)</label>
  {/if}

  <Firma bind:firma={datos.firma} />
</div>
