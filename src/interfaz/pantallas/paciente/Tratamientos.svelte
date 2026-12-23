<script lang="ts">
  import { spd } from '../../api.ts';
  import type { MedicamentoDto, TratamientoDto, MomentoTomaDto } from '../../../servicios/api.ts';
  import Dialogo from '../../componentes/Dialogo.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import Aviso from '../../componentes/Aviso.svelte';
  import Confirmar from '../../componentes/Confirmar.svelte';
  import Cargando from '../../componentes/Cargando.svelte';
  import Icono from '../../componentes/Icono.svelte';
  import Cobertura from '../../componentes/Cobertura.svelte';
  import EditorPauta from './EditorPauta.svelte';
  import { fecha } from '../../lib/formato.ts';
  import { avisar, mensajeError } from '../../componentes/util.ts';
  import { ORIGENES, pautaTerminada, sinPauta, textoPauta } from './constantes.ts';
  import { ir } from '../../router.ts';

  let { pacienteId, tratamientos, momentos, alcambiar, irA }: { pacienteId: number; tratamientos: TratamientoDto[] | null; momentos: MomentoTomaDto[]; alcambiar: () => void; irA: (p: string) => void } = $props();

  let verFinalizados = $state(false); let finalizados = $state<TratamientoDto[]>([]);
  let editandoDatos = $state<Partial<TratamientoDto> | null>(null); let errDatos = $state<Record<string, string>>({}); let errGeneral = $state<string | null>(null); let ocupado = $state(false);
  let conPauta = $state<TratamientoDto | null>(null); let finalizando = $state<TratamientoDto | null>(null); let versiones = $state<number | null>(null);
  // El CN escrito, mirado en el catálogo de la farmacia: `false` = no está.
  let delCatalogo = $state<MedicamentoDto | false | null>(null); let errorCn = $state('');
  let nombreNuevo = $state(''); let errorNuevo = $state(''); let anadiendo = $state(false);
  // Lo que se ha rellenado con el dato del catálogo: se dice de dónde sale y se puede cambiar.
  let propuesto = $state<{ principioActivo?: string; dosisTexto?: string }>({});
  // Lo que avisa el programa al añadir un medicamento, guardar una pauta o finalizar (p. ej. un blíster ya hecho que lleva la
  // pauta anterior). Se queda en pantalla hasta que alguien lo lee. Los blísteres, además, siguen en el Resumen y en Blísteres
  // hasta que se arreglan: eso no lo quita «Entendido».
  let avisosTrasCambio = $state<string[]>([]); let hayBlisteres = $state(false);
  function decirCambio(antes: TratamientoDto | null, despues: TratamientoDto) { avisosTrasCambio = avisosNuevos(antes, despues); hayBlisteres = !!despues.blisteresAfectados?.length; }
  const avisosNuevos = (antes: TratamientoDto | null, despues: TratamientoDto) => (despues.avisos ?? []).filter(a => !(antes?.avisos ?? []).includes(a));

  $effect(() => { if (verFinalizados) spd.listarTratamientos(pacienteId, true).then(r => { if (r.ok) finalizados = r.datos.filter(t => t.finalizadoEn); }); });
  const activos = $derived((tratamientos ?? []).filter(t => !t.finalizadoEn));

  // El CN en el catálogo: si está, propone el principio activo (y la dosis, si es un dato suyo); si no, se puede añadir aquí.
  $effect(() => {
    const cn = editandoDatos?.cnPreferente?.trim(); delCatalogo = null; errorCn = ''; errorNuevo = '';
    if (!cn || !/^\d{6,7}$/.test(cn)) return;
    const t = setTimeout(async () => {
      const r = await spd.obtenerMedicamento(cn);
      if (editandoDatos?.cnPreferente?.trim() !== cn) return;
      if (r.ok) { delCatalogo = r.datos ?? false; if (r.datos) proponer(r.datos); } else errorCn = `No se ha podido mirar en Medicamentos: ${mensajeError(r)}`;
    }, 250);
    return () => clearTimeout(t);
  });
  /** Rellena SÓLO lo que está vacío (o lo que rellenó un CN anterior): lo que ha escrito la persona no se pisa. */
  function proponer(m: MedicamentoDto) {
    const e = editandoDatos; if (!e) return;
    const p = m.propuestaTratamiento;
    if (!e.principioActivo?.trim() || e.principioActivo === propuesto.principioActivo) { e.principioActivo = p?.principioActivo ?? ''; propuesto.principioActivo = p?.principioActivo; }
    if (!e.dosisTexto?.trim() || e.dosisTexto === propuesto.dosisTexto) { e.dosisTexto = p?.dosisTexto ?? ''; propuesto.dosisTexto = p?.dosisTexto; }
  }
  /** Alta en el catálogo sin salir del formulario. El nombre lo escribe la persona; el resto se completa en Medicamentos. */
  async function anadirMedicamento() {
    const cn = editandoDatos?.cnPreferente?.trim(); if (!cn) return;
    errorNuevo = '';
    if (!nombreNuevo.trim()) { errorNuevo = 'Escribe el nombre tal como viene en la caja.'; return; }
    anadiendo = true;
    const r = await spd.guardarMedicamento({ cn, nombre: nombreNuevo.trim(), creadoManual: true });
    anadiendo = false;
    if (!r.ok) { errorNuevo = mensajeError(r); return; }
    delCatalogo = r.datos; nombreNuevo = ''; errGeneral = null; avisar('Añadido a Medicamentos. Falta confirmar allí su aspecto.');
  }

  function nuevo() { editandoDatos = { principioActivo: '', dosisTexto: '', cnPreferente: '', indicacion: '', emblistable: true, motivoNoEmblistable: '', notaFarmaceutico: '' }; limpiar(); }
  function limpiar() { errDatos = {}; errGeneral = null; propuesto = {}; nombreNuevo = ''; errorNuevo = ''; }
  async function guardarDatos(despuesPauta: boolean) {
    const e = editandoDatos; if (!e) return;
    errDatos = {}; errGeneral = null;
    if (!e.principioActivo?.trim()) errDatos.principio = 'Escribe el medicamento o principio activo.';
    if (e.cnPreferente && !/^\d{6,7}$/.test(e.cnPreferente.trim())) errDatos.cn = 'El código nacional (CN) tiene 6 o 7 cifras.';
    else if (e.cnPreferente?.trim() && delCatalogo === false) errDatos.cn = 'Este código no está en Medicamentos: añádelo aquí debajo o déjalo en blanco.';
    if (e.emblistable === false && !e.motivoNoEmblistable?.trim()) errDatos.motivo = 'Explica por qué no va en el blíster.';
    if (Object.keys(errDatos).length) return;
    ocupado = true;
    const n = (v?: string | null) => (v?.trim() ? v.trim() : undefined);
    const r = await spd.guardarTratamiento({ id: e.id, pacienteId, principioActivo: e.principioActivo!.trim(), dosisTexto: n(e.dosisTexto), cnPreferente: n(e.cnPreferente), indicacion: n(e.indicacion),
      emblistable: e.emblistable !== false, motivoNoEmblistable: e.emblistable === false ? n(e.motivoNoEmblistable) : undefined, notaFarmaceutico: n(e.notaFarmaceutico) });
    ocupado = false;
    if (!r.ok) { errGeneral = r.error; return; }
    const esNuevo = !e.id;
    editandoDatos = null; avisar('Tratamiento guardado.'); alcambiar();
    if (esNuevo) decirCambio(null, r.datos);
    if (despuesPauta) conPauta = r.datos;
  }
  async function finalizar(motivo: string) {
    const t = finalizando!; const r = await spd.finalizarTratamiento(t.id, motivo);
    if (r.ok) { finalizando = null; decirCambio(t, r.datos); avisar('Tratamiento finalizado.'); alcambiar(); if (verFinalizados) verFinalizados = false; } else { finalizando = null; avisar(r.error, 'bloqueo', 6000); }
  }
  // La nota de lo que va aparte (o es «si precisa») sale en los papeles del paciente; la de lo que va en el blíster es interna.
  const notaImpresa = (t: Partial<TratamientoDto>) => t.emblistable === false || !!t.pautas?.some(p => p.patron === 'si_precisa');
  const sinAspecto = (t: TratamientoDto) => t.emblistable && t.medicamento && t.medicamento.descripcionEstado !== 'confirmada';
</script>

<div class="fila" style="margin-bottom:1rem">
  <h2 class="sin-margen">Tratamientos</h2><span class="espacio"></span>
  <label class="marca"><input type="checkbox" bind:checked={verFinalizados} />Ver también los finalizados</label>
  <button class="btn principal" onclick={nuevo}>Nuevo tratamiento</button>
</div>

{#if avisosTrasCambio.length}
  <div data-prueba="avisos-tras-cambio" style="margin-bottom:1rem">
    <Aviso tipo="atencion" titulo="Revisa esto antes de seguir">{#each avisosTrasCambio as a}<span style="display:block">{a}</span>{/each}</Aviso>
    {#if hayBlisteres}<p class="suave pequeno">Los blísteres seguirán a la vista en el Resumen y en Blísteres hasta que se arreglen.</p>{/if}
    <div class="fila">{#if hayBlisteres}<button class="btn principal" type="button" onclick={() => irA('blisteres')} data-prueba="ver-blisteres-afectados">Ver sus blísteres</button>{/if}
      <button class="btn" type="button" onclick={() => (avisosTrasCambio = [])}>Entendido</button></div>
  </div>
{/if}

{#if !tratamientos}<Cargando />
{:else if !activos.length}
  <div class="tarjeta vacio"><h2>Sin tratamientos en curso</h2><p>Añade cada medicamento que toma el paciente y define su pauta.</p><button class="btn principal" onclick={nuevo}>Nuevo tratamiento</button></div>
{/if}

{#each [...activos, ...(verFinalizados ? finalizados : [])] as t (t.id)}
  <article class="tarjeta tratamiento" class:finalizado={!!t.finalizadoEn}>
    <div class="cabecera">
      <div style="flex:1">
        <h3 class="sin-margen" style="font-size:1.15rem">{t.principioActivo}{#if t.dosisTexto}<span class="suave" style="font-weight:500; margin-left:.4rem">{t.dosisTexto}</span>{/if}</h3>
        {#if t.indicacion}<div class="suave pequeno">Para: {t.indicacion}</div>{/if}
        {#if t.medicamento}<div class="pequeno">Medicamento: {t.medicamento.nombre} <span class="suave">(CN {t.medicamento.cn})</span></div>{/if}
      </div>
      {#if t.finalizadoEn}<span class="etiqueta">Finalizado {fecha(t.finalizadoEn)}</span>
      {:else if !t.emblistable}<span class="etiqueta info">Va aparte del blíster</span>
      {:else}<div class="derecha"><div class="suave pequeno">Cobertura</div><div>{#if t.finPauta?.cubierta}<span class="etiqueta ok">Cubre hasta el final</span>{:else}<Cobertura dias={t.coberturaDias} />{/if}</div></div>{/if}
    </div>
    <div class="pauta-texto">{#if sinPauta(t)}<span class="cobertura-baja cobertura-vista"><Icono n="alerta" tam={15} />Sin pauta definida</span>{:else if t.pautas.length || t.finalizadoEn}{t.pautaVigenteTexto}{:else}Sin pauta (va aparte){/if}</div>
    {#if t.instruccionesVigentes}<div class="pequeno" style="white-space:pre-line" data-prueba="instrucciones-vigentes">{t.instruccionesVigentes}</div>{/if}
    {#if pautaTerminada(t)}
      <div data-prueba="pauta-terminada">
        <Aviso tipo="atencion" titulo="La pauta {t.finPauta?.texto}">el tratamiento sigue abierto, pero ya no {t.emblistable ? 'entra en más blísteres' : 'sale en la etiqueta ni en la hoja del paciente'}.
          <button class="btn enlace" onclick={() => (finalizando = t)}>Finalizar el tratamiento</button> <button class="btn enlace" onclick={() => (conPauta = t)}>Poner una pauta nueva</button></Aviso>
      </div>
    {/if}
    {#if !t.finalizadoEn && !t.emblistable && !t.pautas.length && !t.notaFarmaceutico}<Aviso tipo="atencion" titulo="Sin posología">ni pauta ni nota: la hoja del paciente dirá que lo toma, pero no cómo.</Aviso>{/if}
    {#if !t.emblistable && t.motivoNoEmblistable}<div class="pequeno suave">Motivo: {t.motivoNoEmblistable}</div>{/if}
    {#if t.notaFarmaceutico}<Aviso tipo="info" titulo={notaImpresa(t) ? 'Nota (sale en los papeles del paciente)' : 'Nota interna'}><span style="white-space:pre-line">{t.notaFarmaceutico}</span></Aviso>{/if}
    {#if sinAspecto(t)}<Aviso tipo="atencion" titulo="Aspecto sin confirmar">El aspecto de {t.medicamento?.nombre} no está confirmado. <button class="btn enlace" onclick={() => ir('medicamentos')}>Confirmarlo en Medicamentos</button></Aviso>{/if}
    {#if t.finalizadoEn && t.motivoFin}<div class="pequeno suave">Motivo: {t.motivoFin}</div>{/if}
    {#if !t.finalizadoEn}
      <div class="fila" style="margin-top:.6rem">
        <button class="btn" onclick={() => (conPauta = t)}>{t.pautas.length ? 'Cambiar la pauta' : 'Definir la pauta'}</button>
        <button class="btn" onclick={() => { editandoDatos = { ...t, motivoNoEmblistable: t.motivoNoEmblistable ?? '' }; limpiar(); }}>Editar datos</button>
        {#if t.pautas.length}<button class="btn enlace" onclick={() => (versiones = versiones === t.id ? null : t.id)}>{versiones === t.id ? 'Ocultar historial' : 'Historial de la pauta'} ({t.pautas.length})</button>{/if}
        <span class="espacio"></span>
        <button class="btn peligro" onclick={() => (finalizando = t)}>Finalizar</button>
      </div>
    {:else if t.pautas.length}
      <button class="btn enlace" onclick={() => (versiones = versiones === t.id ? null : t.id)}>{versiones === t.id ? 'Ocultar historial' : 'Historial de la pauta'}</button>
    {/if}
    {#if versiones === t.id}
      <ol class="versiones" aria-label="Versiones de la pauta">
        {#each [...t.pautas].sort((a, b) => (b.version ?? 0) - (a.version ?? 0)) as p (p.id ?? p.version)}
          <li><strong>Versión {p.version ?? '—'}</strong>, desde {fecha(p.vigenteDesde)}{p.vigenteHasta ? ' hasta ' + fecha(p.vigenteHasta) : ''}: {textoPauta(p, momentos)}.{#if p.instrucciones} Instrucciones: «{p.instrucciones}».{/if}
            <span class="suave">Origen: {ORIGENES[p.origen]}{p.origenDetalle ? ' (' + p.origenDetalle + ')' : ''}.</span></li>
        {/each}
      </ol>
    {/if}
  </article>
{/each}

<Dialogo abierto={!!editandoDatos} titulo={editandoDatos?.id ? 'Editar tratamiento' : 'Nuevo tratamiento'} onclose={() => (editandoDatos = null)} ancho={680}>
  {#if editandoDatos}
    <Campo etiqueta="Código nacional (CN) del envase" bind:valor={editandoDatos.cnPreferente} error={errDatos.cn} inputmode="numeric" maxlength={7} autofocus={!editandoDatos.id}
      ayuda="Opcional. Si lo escribes primero, se rellena lo que ya se sabe de él.">
      {#if delCatalogo}<div class="ayuda" data-prueba="cn-en-catalogo">{delCatalogo.nombre}</div>{/if}
      {#if errorCn}<div class="error-texto" role="alert">{errorCn}</div>{/if}
    </Campo>
    {#if delCatalogo === false}
      <div class="tarjeta" style="margin-bottom:1rem" data-prueba="cn-nuevo">
        <p class="sin-margen">El CN {editandoDatos.cnPreferente?.trim()} no está en Medicamentos.</p>
        <Campo etiqueta="Nombre del medicamento, como viene en la caja" bind:valor={nombreNuevo} error={errorNuevo} onenter={anadirMedicamento} maxlength={250} />
        <button class="btn" type="button" onclick={anadirMedicamento} disabled={anadiendo} data-prueba="anadir-medicamento">{anadiendo ? 'Añadiendo…' : 'Añadir este medicamento'}</button>
      </div>
    {/if}
    <div class="cols-2">
      <Campo etiqueta="Medicamento o principio activo" bind:valor={editandoDatos.principioActivo} error={errDatos.principio} requerido autofocus={!!editandoDatos.id}
        ayuda={propuesto.principioActivo && editandoDatos.principioActivo === propuesto.principioActivo ? 'Propuesto con el dato de Medicamentos: revísalo.' : 'Ejemplo: «Metformina»'} />
      <Campo etiqueta="Dosis del envase (texto)" bind:valor={editandoDatos.dosisTexto}
        ayuda={propuesto.dosisTexto && editandoDatos.dosisTexto === propuesto.dosisTexto ? 'Propuesta con el dato de Medicamentos: revísala.' : 'Ejemplo: «850 mg»'} />
    </div>
    <Campo etiqueta="¿Para qué lo toma?" bind:valor={editandoDatos.indicacion} />
    <label class="marca"><input type="checkbox" checked={editandoDatos.emblistable !== false} onchange={(e) => (editandoDatos!.emblistable = e.currentTarget.checked)} />Va en el blíster</label>
    {#if editandoDatos.emblistable === false}<Campo etiqueta="¿Por qué no va en el blíster?" bind:valor={editandoDatos.motivoNoEmblistable} error={errDatos.motivo} ayuda="Ejemplo: «es un sobre», «se parte en cuartos»." />{/if}
    <Campo etiqueta="Nota del farmacéutico" tipo="area" filas={2} bind:valor={editandoDatos.notaFarmaceutico} maxlength={1000}
      ayuda={notaImpresa(editandoDatos) ? 'Se imprime en la etiqueta y en la hoja del paciente. Ejemplo: «guardar en la nevera».'
        : 'Sólo para la farmacia: se ve al preparar y en la hoja de trabajo. Lo que tenga que leer el paciente va en «Instrucciones para la toma», en la pauta.'} />
    {#if editandoDatos.notaFarmaceutico?.trim() && editandoDatos.emblistable === false}<Aviso tipo="atencion" titulo="La nota la leerá el paciente">al ir aparte, sale en la etiqueta y en su hoja tal como está escrita.</Aviso>{/if}
    {#if errGeneral}<Aviso tipo="bloqueo" titulo="No se ha guardado">{errGeneral}</Aviso>{/if}
  {/if}
  {#snippet pie()}
    <button class="btn" onclick={() => (editandoDatos = null)}>Cancelar</button>
    {#if !editandoDatos?.id}<button class="btn" onclick={() => guardarDatos(false)} disabled={ocupado}>Guardar sin pauta</button>{/if}
    <button class="btn principal" onclick={() => guardarDatos(!editandoDatos?.id)} disabled={ocupado}>{editandoDatos?.id ? 'Guardar' : 'Guardar y definir la pauta'}</button>
  {/snippet}
</Dialogo>

{#key conPauta?.id}
  <EditorPauta tratamiento={conPauta} {momentos} oncancelar={() => (conPauta = null)} onguardado={(d) => { decirCambio(conPauta, d); conPauta = null; alcambiar(); }} />
{/key}

<Confirmar abierto={!!finalizando} titulo="Finalizar tratamiento" mensaje={`¿Dejar de preparar ${finalizando?.principioActivo ?? ''}? Queda en el historial; no se borra.`}
  confirmarTexto="Finalizar" peligro pideMotivo etiquetaMotivo="Motivo (p. ej. «suspendido por el médico»)" onconfirmar={finalizar} oncancelar={() => (finalizando = null)} />
