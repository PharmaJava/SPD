<script lang="ts">
  /** Paso 3 · Validar (segunda persona: farmacéutico o titular), etiqueta, hoja del paciente y entrega. */
  import { spd } from '../../api.ts';
  import type { Ajustes, Bloqueo, ComprobacionEntrega, EntregaDto, EvaluacionPreparacion, PreparacionDto, UsuarioPublico, VistaImprimible } from '../../../servicios/api.ts';
  import { fecha, fechaHora, numero } from '../../lib/formato.ts';
  import '../../estilos/u2.css';
  import Entrega from './Entrega.svelte';
  import Leyenda from './Leyenda.svelte';
  import Mapa from './Mapa.svelte';
  import Nota from './Nota.svelte';
  import VistaPrevia from './VistaPrevia.svelte';
  import ImpresionEtiqueta from './ImpresionEtiqueta.svelte';
  import AnularBlister from './AnularBlister.svelte';
  import CorregirBlister from './CorregirBlister.svelte';
  import { corto, ir, nombrePdfSugerido, NOMBRE_ROL, puedeValidar } from './util.ts';
  import { QUE_HACER, solucionComun } from './ayuda-bloqueos.ts';
  import { entradasBloqueos, pedidor, vigente, type Pedido } from '../../lib/dominio.ts';
  import { mensajeError } from '../../componentes/util.ts';

  let { evaluacion, preparacion, sesion, ajustes, onCambio, onAtras, onNueva, onCorregida, onRepetir }: {
    evaluacion: EvaluacionPreparacion; preparacion: PreparacionDto; sesion: UsuarioPublico | null; ajustes: Ajustes | null;
    onCambio: (p: PreparacionDto) => void; onAtras: () => void; onNueva: () => void;
    /** Se ha corregido este blíster: abre el nuevo. */
    onCorregida: (nueva: PreparacionDto) => void;
    /** Se ha anulado este blíster para volver a prepararlo: mismo paciente y periodo, desde el principio. */
    onRepetir: () => void;
  } = $props();
  // Corregir un blíster validado o entregado: sólo farmacéutico o titular CON SU SESIÓN (el servicio lo vuelve a comprobar).
  const puedeCorregir = $derived((preparacion.estado === 'validado' || preparacion.estado === 'entregado') && puedeValidar(sesion?.rol));

  const validada = $derived(preparacion.estado === 'validado' || preparacion.estado === 'entregado');
  const entregada = $derived(preparacion.estado === 'entregado');
  // Sin PIN nadie queda identificado por entrar: validar pide ELEGIR al farmacéutico/titular y confirmar con un clic; la validación y
  // la auditoría quedan a su nombre. No se puede validar «como nadie» ni como un técnico.
  const sinPin = $derived(ajustes?.pedirPin === false);
  const puede = $derived(sinPin || puedeValidar(sesion?.rol));
  let candidatos = $state<UsuarioPublico[]>([]); let validadorId = $state<number | null>(null); let confirmoIdentidad = $state(false);
  $effect(() => {
    if (!sinPin || validada) return;
    spd.listarUsuarios().then(r => {
      if (!r.ok) return;
      candidatos = r.datos.filter(u => puedeValidar(u.rol));
      if (validadorId === null && sesion && candidatos.some(c => c.id === sesion.id)) validadorId = sesion.id;
    });
  });
  const nombreValidador = $derived(candidatos.find(c => c.id === validadorId)?.nombre ?? '');

  let comparado = $state(false);
  let validando = $state(false); let errorValidar = $state('');

  // La evaluación puede quedarse vieja (p. ej. se registró una alergia después de preparar): si al validar el servicio protesta, se vuelve a pedir.
  let evalLocal = $state<EvaluacionPreparacion | null>(null);
  const ev = $derived(evalLocal ?? evaluacion);
  const alergias = $derived(ev.avisos.filter(a => a.codigo === 'POSIBLE_ALERGIA'));
  // Alergias por grupo ATC que no se pueden comprobar (falta el ATC confirmado): siempre a la vista, no se ocultan.
  const noComprobables = $derived(ev.avisos.filter(a => a.codigo === 'ALERGIA_GRUPO_NO_COMPROBABLE'));
  const alergiaSinConfirmar = $derived(ev.bloqueos.some(b => b.codigo === 'ALERGIA_SIN_CONFIRMAR'));
  let alergiaRevisada = $state(false);
  // Medicamentos que NO van en este blíster: se enseñan a la vista y el farmacéutico tiene que aceptarlos uno a uno con su motivo.
  const omitidos = $derived(ev.omitidos ?? []);
  const sustituciones = $derived(ev.sustituciones ?? []);
  const omisionSinAceptar = $derived(ev.bloqueos.some(b => b.codigo === 'OMISION_SIN_ACEPTAR'));
  let omisionesAceptadas = $state(false);
  const OCULTOS = ['ROL_NO_PUEDE_VALIDAR', 'ALERGIA_SIN_CONFIRMAR', 'OMISION_SIN_ACEPTAR'];   // el de rol ya tiene su aviso; la alergia y las omisiones, su tarjeta
  // Los bloqueos tal como se enseñan los junta el programa. Hasta que llegan los de ESTA evaluación no se valida.
  let pedidoBloqueos = $state<Pedido<Bloqueo[]> | null>(null);
  const pedirBloqueos = pedidor((b: Bloqueo[], u: ReturnType<typeof entradasBloqueos>[1]) => spd.bloqueosParaMostrar(b, u), (x) => (pedidoBloqueos = x));
  const entradasB = $derived(entradasBloqueos(ev));
  $effect(() => { pedirBloqueos(entradasB); });
  const bloqueosR = $derived(vigente(pedidoBloqueos, entradasB));
  const bloqueosVistos = $derived(bloqueosR?.ok ? bloqueosR.datos.filter(b => !OCULTOS.includes(b.codigo)) : []);
  let entregando = $state(false);
  // Un blíster preparado que se ha quedado viejo (cambió la pauta o las cajas): el programa enseña lo que se llenó y por qué ya no vale.
  const vieja = $derived(!validada && ev.bloqueos.some(b => b.codigo === 'PREPARACION_DESACTUALIZADA'));

  // ── ¿se puede entregar? ── Se pregunta al abrir el blíster validado, antes de pedir quién recoge (la entrega lo vuelve a comprobar).
  let comprobacion = $state<ComprobacionEntrega | null>(null); let errorComprobar = $state('');
  $effect(() => {
    const id = preparacion.id; const toca = preparacion.estado === 'validado';
    comprobacion = null; errorComprobar = '';
    if (!toca) return;
    let vale = true;
    spd.comprobarEntrega(id).then(r => { if (!vale) return; if (r.ok) comprobacion = r.datos; else errorComprobar = mensajeError(r); });
    return () => { vale = false; };
  });
  const noEntregable = $derived(!!comprobacion && !comprobacion.entregable);
  let corrigiendo = $state(false); let anulando = $state(false);
  const motivoAnular = $derived(noEntregable ? comprobacion!.impedimentos.map(i => i.texto).join(' ') : vieja ? 'La pauta o las cajas han cambiado desde que se llenó.' : '');
  // Volver a preparar sólo tiene sentido si el paciente sigue en el servicio.
  const repetir = $derived(vieja || comprobacion?.salida === 'anular_y_preparar');

  // Qué le falta a «Validar»: un botón apagado que no dice por qué obliga a buscarlo por toda la página.
  const falta = $derived.by(() => {
    const l: string[] = [];
    if (alergiaSinConfirmar && !alergiaRevisada) l.push('confirmar la posible alergia');
    if (omisionSinAceptar && !omisionesAceptadas) l.push('aceptar lo que no va en el blíster');
    if (!comparado) l.push('marcar que lo has comparado con el mapa');
    if (sinPin && (validadorId === null || !confirmoIdentidad)) l.push('decir quién valida');
    return l;
  });

  const lotes = $derived.by(() => {
    const m = new Map<number, { nombre: string; lote: string; caducidad: string; unidades: number }>();
    for (const l of ev.lineasReparto) {
      const x = m.get(l.envaseId) ?? { nombre: l.nombre, lote: l.lote, caducidad: l.caducidad, unidades: 0 };
      x.unidades += l.unidades; m.set(l.envaseId, x);
    }
    return [...m.values()];
  });

  async function validar() {
    if (!bloqueosR?.ok) return;   // sin haber enseñado los bloqueos de esta evaluación no se valida
    validando = true; errorValidar = '';
    // La confirmación sólo viaja si la persona la ha marcado en pantalla Y hay una posible alergia delante.
    const opc: { confirmarAlergias?: boolean; validadorId?: number; aceptarOmisiones?: boolean } = {};
    if (alergiaSinConfirmar && alergiaRevisada) opc.confirmarAlergias = true;
    if (omisionSinAceptar && omisionesAceptadas) opc.aceptarOmisiones = true;
    if (sinPin && validadorId !== null) opc.validadorId = validadorId;
    const r = await spd.validarPreparacion(preparacion.id, Object.keys(opc).length ? opc : undefined);
    if (!r.ok) {
      errorValidar = mensajeError(r);
      const o = await spd.obtenerPreparacion(preparacion.id);
      if (o.ok) { evalLocal = o.datos.evaluacion; alergiaRevisada = false; omisionesAceptadas = false; }
      validando = false; return;
    }
    validando = false;
    onCambio(r.datos);
  }

  // Vistas imprimibles (etiqueta y hoja A4): se piden cuando hacen falta
  let verBorrador = $state(false);
  let pestana = $state<'etiqueta' | 'hoja' | 'justificante'>('etiqueta');
  let vistas = $state<{ etiqueta?: VistaImprimible; hoja?: VistaImprimible; justificante?: VistaImprimible }>({});
  let errorVista = $state(''); let cargandoVista = $state(false);
  async function cargarVista(cual: 'etiqueta' | 'hoja' | 'justificante') {
    cargandoVista = true; errorVista = '';
    const r = cual === 'etiqueta' ? await spd.vistaEtiqueta(preparacion.id) : cual === 'hoja' ? await spd.vistaHojaPaciente(preparacion.id) : await spd.vistaJustificanteEntrega(preparacion.id);
    cargandoVista = false;
    if (r.ok) vistas = { ...vistas, [cual]: r.datos }; else errorVista = r.error;
  }
  $effect(() => { preparacion.estado; vistas = {}; });          // al validar o entregar se vuelven a pedir
  $effect(() => { if ((validada || verBorrador) && pestana === 'hoja' && !vistas.hoja && !cargandoVista) void cargarVista('hoja'); });
  $effect(() => { if (entregada && pestana === 'justificante' && !vistas.justificante && !cargandoVista) void cargarVista('justificante'); });
  // Quién lo recogió (documento enmascarado): se enseña al lado de «Entregado».
  let entrega = $state<EntregaDto | null>(null);
  $effect(() => { if (entregada) spd.obtenerEntrega(preparacion.id).then(r => { entrega = r.ok ? r.datos : null; }); else entrega = null; });
  const motivoEtiqueta = 'La etiqueta definitiva sólo se imprime cuando el blíster está validado.';
</script>

<div class="apilado">
  {#if preparacion.corrigeA}
    <Nota gravedad="info" id="corrige-a"><span data-prueba="corrige-a"><strong>Corrige al blíster {corto(preparacion.corrigeAIdPublico ?? '')}</strong>, que quedó anulado. Se llena y se valida como cualquier otro; su etiqueta y su hoja lo dicen.</span></Nota>
  {/if}
  {#if entregada}
    <Nota gravedad="ok" id="entregada"><strong>Entregado.</strong> {corto(preparacion.idPublico)} · {fechaHora(preparacion.validadoEn)} validado por {preparacion.validadoPor ?? '—'}.
      {#if entrega}<span data-prueba="recogido-por">Lo recogió {entrega.entregadoA}{entrega.documentoEnmascarado ? ` (${entrega.documentoEnmascarado})` : ''} el {fechaHora(entrega.entregadoEn)}{entrega.conFirma ? ', con firma' : ''}{entrega.noAutorizado ? '; no figuraba como autorizado (confirmado al entregar)' : ''}.</span>{/if}
      {#snippet accion()}<button class="btn" type="button" onclick={onNueva}>Preparar otro</button>{/snippet}</Nota>
  {:else if noEntregable && comprobacion}
    <Nota gravedad="bloqueo" id="no-entregable"><strong>Este blíster está validado, pero ya no se puede entregar.</strong>
      <ul class="margen-s" data-prueba="impedimentos">{#each comprobacion.impedimentos as i (i.codigo + i.texto)}<li>{i.texto}</li>{/each}</ul>
      {puedeCorregir ? comprobacion.queHacer : 'Apártalo y avisa a un farmacéutico (o al titular): es quien puede corregirlo o anularlo.'}
      {#snippet accion()}{#if puedeCorregir}
        {#if comprobacion?.salida === 'corregir'}<button class="btn principal" type="button" onclick={() => (corrigiendo = true)} data-prueba="corregir-desde-aviso">Corregir este blíster</button>
        {:else}<button class="btn principal" type="button" onclick={() => (anulando = true)} data-prueba="anular-desde-aviso">{repetir ? 'Anular y volver a preparar' : 'Anular el blíster'}</button>{/if}
      {/if}{/snippet}</Nota>
  {:else if validada}
    {#if errorComprobar}<Nota gravedad="bloqueo">No se ha podido comprobar si este blíster se puede entregar: {errorComprobar}</Nota>{/if}
    <Nota gravedad="ok" id="validada"><strong>Blíster validado</strong> por {preparacion.validadoPor ?? '—'} el {fechaHora(preparacion.validadoEn)}. Ya puedes imprimir la etiqueta y la hoja del paciente.</Nota>
  {:else if vieja}
    <!-- Lo primero de la pantalla: antes de comparar nada con el mapa. -->
    <Nota gravedad="bloqueo" id="desactualizada"><strong>Este blíster ya no se puede validar.</strong>
      <ul class="margen-s" data-prueba="que-ha-cambiado">{#each ev.bloqueos.filter(b => b.codigo === 'PREPARACION_DESACTUALIZADA') as b (b.texto)}<li>{b.texto}</li>{/each}</ul>
      {#snippet accion()}<button class="btn principal" type="button" onclick={() => (anulando = true)} data-prueba="anular-y-repetir">Anular y volver a preparar</button>{/snippet}</Nota>
  {:else if !puede}
    <Nota gravedad="info" id="sin-permiso">
      <strong>Falta la validación de un farmacéutico.</strong> Has entrado como {NOMBRE_ROL[sesion?.rol ?? ''] ?? 'usuario'}, y este paso lo hace un farmacéutico (o el titular) con su propio usuario, mirando el blíster. Avísale: el blíster queda guardado como «preparado» y esperándole.
    </Nota>
  {/if}

  <section class="tarjeta" aria-labelledby="t-resumen">
    <h2 id="t-resumen">Resumen del blíster {corto(preparacion.idPublico)}</h2>
    <div class="cuatro-campos">
      <div><div class="suave pequeno">Paciente</div><strong>{preparacion.pacienteNombre}</strong></div>
      <div><div class="suave pequeno">Periodo</div><strong>{fecha(preparacion.fechaInicio)} – {fecha(preparacion.fechaFin)}</strong></div>
      <div><div class="suave pequeno">Caduca el</div><strong data-prueba="caducidad-final">{fecha(preparacion.caducidadSpd)}</strong>{#if preparacion.fueraDeEstandar} <span class="etiqueta atencion">fuera del estándar</span>{/if}</div>
      <div><div class="suave pequeno">Preparado por</div><strong>{preparacion.preparadoPor ?? '—'}</strong> <span class="suave pequeno">{fechaHora(preparacion.preparadoEn)}</span></div>
    </div>
    {#if preparacion.temperatura != null || preparacion.humedad != null}
      <div class="suave margen-s">Sala: {numero(preparacion.temperatura)} °C · {numero(preparacion.humedad)} % de humedad</div>
    {/if}
    {#if preparacion.fueraDeEstandar && preparacion.justificacionValidez}<Nota gravedad="atencion">Validez ampliada. Justificación: {preparacion.justificacionValidez}</Nota>{/if}
  </section>

  {#if alergias.length}
    <section class="tarjeta" aria-labelledby="t-alergia" data-prueba="posible-alergia">
      <h2 id="t-alergia">Posible alergia detectada</h2>
      <Nota gravedad={validada ? 'atencion' : 'bloqueo'}>
        {alergias.length === 1 ? 'Un medicamento de este blíster coincide con una alergia registrada del paciente:' : 'Estos medicamentos coinciden con alergias registradas del paciente:'}
        <ul class="margen-s">{#each alergias as a (a.texto)}<li>{a.texto}</li>{/each}</ul>
      </Nota>
      {#if !validada && !vieja && alergiaSinConfirmar}
        {#if puede}
          <label class="fila" style="gap:.8rem;cursor:pointer">
            <input type="checkbox" bind:checked={alergiaRevisada} style="width:1.6rem;min-height:1.6rem" data-prueba="alergia-revisada" />
            <span class="negrita">He revisado la posible alergia con el paciente o el prescriptor.</span>
          </label>
          <p class="suave pequeno sin-margen">Sin esta confirmación el blíster no se puede validar. Queda anotado quién la ha dado y cuándo.</p>
        {:else}
          <Nota gravedad="info">Esta posible alergia la tiene que revisar un farmacéutico (o el titular) antes de validar el blíster.</Nota>
        {/if}
      {/if}
    </section>
  {/if}

  {#if omitidos.length}
    <section class="tarjeta" aria-labelledby="t-omitidos" data-prueba="omitidos">
      <h2 id="t-omitidos">Medicamentos que NO van en este blíster</h2>
      <Nota gravedad={validada ? 'atencion' : 'bloqueo'}>
        En la etiqueta saldrán como «medicamento saltado (*)».
        <ul class="margen-s">{#each omitidos as o (o.tratamientoId)}<li><strong>{o.nombre}</strong>: {o.motivo}</li>{/each}</ul>
      </Nota>
      {#if !validada && !vieja && omisionSinAceptar}
        {#if puede}
          <label class="fila" style="gap:.8rem;cursor:pointer">
            <input type="checkbox" bind:checked={omisionesAceptadas} style="width:1.6rem;min-height:1.6rem" data-prueba="aceptar-omisiones" />
            <span class="negrita">Acepto que este blíster sale sin {omitidos.length === 1 ? 'este medicamento' : 'estos medicamentos'}, por el motivo anotado.</span>
          </label>
          <p class="suave pequeno sin-margen">Sin esta aceptación el blíster no se puede validar. Queda anotado quién la ha dado y cuándo.</p>
        {:else}
          <Nota gravedad="info">Lo tiene que aceptar un farmacéutico (o el titular) al validar.</Nota>
        {/if}
      {/if}
    </section>
  {/if}

  {#if sustituciones.length}
    <section class="tarjeta" aria-labelledby="t-sustituciones" data-prueba="sustituciones">
      <h2 id="t-sustituciones">Medicamentos sustituidos en este blíster</h2>
      <ul class="lista-plana">
        {#each sustituciones as s (s.tratamientoId)}
          <li><span class="espacio"><strong>{s.nombreSustituto}</strong> (CN {s.cnSustituto}) en lugar de {s.nombreOriginal || 'CN ' + s.cnOriginal}<br />
            <span class="suave pequeno">Motivo: {s.motivo}{s.aparienciaCambia ? ' · cambia el aspecto: compara con la descripción del sustituto' : ''}</span></span></li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if noComprobables.length}
    <section class="tarjeta" aria-labelledby="t-alergia-grupo" data-prueba="alergia-grupo-no-comprobable">
      <h2 id="t-alergia-grupo">Alergia por grupo sin poder comprobar</h2>
      <Nota gravedad="atencion">
        El paciente tiene alergias registradas por grupo ATC y de algún medicamento no hay código ATC confirmado: el programa no puede decir si pertenece al grupo. Compruébalo tú.
        <ul class="margen-s">{#each noComprobables as a (a.texto)}<li>{a.texto}</li>{/each}</ul>
      </Nota>
    </section>
  {/if}

  {#if !validada}
    <div class="dos-col">
      <section class="tarjeta" aria-labelledby="t-comp">
        <h2 id="t-comp">{vieja ? 'Lo que se puso en el blíster' : 'Comprueba el blíster contra el mapa'}</h2>
        {#if vieja}<p class="suave sin-margen">Es el mapa con el que se llenó, no el de la pauta de hoy.</p>{/if}
        {#each ev.mapas as m (m.indice)}
          {#if ev.mapas.length > 1}<h3>Blíster {m.indice + 1} · {fecha(m.desde)} – {fecha(m.hasta)}</h3>{/if}
          <Mapa mapa={m} alveolos={ev.alveolos} leyenda={ev.leyenda} />
        {/each}
      </section>
      <aside class="apilado">
        <section class="tarjeta" aria-labelledby="t-asp">
          <h2 id="t-asp">Cómo es cada comprimido</h2>
          <Leyenda leyenda={ev.leyenda} mostrarDescripcion />
        </section>
        <section class="tarjeta" aria-labelledby="t-lot">
          <h2 id="t-lot">Cajas usadas</h2>
          <ul class="lista-plana" data-prueba="lotes-usados">
            {#each lotes as l (l.nombre + l.lote)}
              <li><span class="espacio"><strong>{l.nombre}</strong><br /><span class="suave pequeno">lote {l.lote} · caduca {fecha(l.caducidad)}</span></span><span class="etiqueta">{numero(l.unidades)} ud.</span></li>
            {/each}
          </ul>
        </section>
      </aside>
    </div>

    {#if bloqueosR && !bloqueosR.ok}<Nota gravedad="bloqueo">No se han podido preparar los bloqueos para enseñarlos: {bloqueosR.error}</Nota>
    {:else if !bloqueosR}<div class="cargando-linea">Comprobando lo que impide validar…</div>{/if}
    {#each vieja ? [] : bloqueosVistos as b (b.codigo + b.texto)}
      {@const s = solucionComun(b.codigo, b.texto, preparacion.pacienteId)}
      <Nota gravedad="bloqueo">{b.texto}{#if QUE_HACER[b.codigo]}<br /><span class="suave">{QUE_HACER[b.codigo]}</span>{/if}
        {#snippet accion()}{#if s}<button class="btn" type="button" onclick={() => (s.hacer ? s.hacer() : ir(s.ruta!))}>{s.texto}</button>{/if}{/snippet}
      </Nota>
    {/each}
    {#if errorValidar && !vieja}<Nota gravedad="bloqueo">{errorValidar}</Nota>{/if}

    {#if vieja}<!-- nada que validar: la salida es el botón del aviso -->
    {:else if puede}
      <section class="tarjeta fuerte">
        <label class="fila" style="gap:.8rem;cursor:pointer">
          <input type="checkbox" bind:checked={comparado} style="width:1.6rem;min-height:1.6rem" data-prueba="he-comparado" />
          <span class="negrita">He comparado el blíster con el mapa y con la descripción de cada comprimido.</span>
        </label>
        {#if sinPin}
          <div class="apilado" data-prueba="validador-sin-pin" style="margin-top:1rem">
            <label for="validador" class="negrita">¿Quién valida? (farmacéutico o titular)</label>
            <select id="validador" bind:value={validadorId} data-prueba="validador">
              <option value={null}>— Elegir —</option>
              {#each candidatos as c (c.id)}<option value={c.id}>{c.nombre} · {NOMBRE_ROL[c.rol] ?? c.rol}</option>{/each}
            </select>
            <label class="fila" style="gap:.8rem;cursor:pointer">
              <input type="checkbox" bind:checked={confirmoIdentidad} style="width:1.6rem;min-height:1.6rem" data-prueba="confirmo-identidad" />
              <span class="negrita">Confirmo que soy {nombreValidador || 'la persona elegida'} y que valido este blíster.</span>
            </label>
            <p class="suave pequeno sin-margen">El PIN está desactivado: la validación y la auditoría quedarán a nombre de la persona elegida.</p>
          </div>
        {/if}
      </section>
    {:else}
      <div class="fila"><button class="btn" type="button" onclick={() => (verBorrador = !verBorrador)}>{verBorrador ? 'Ocultar' : 'Ver'} la etiqueta provisional</button></div>
    {/if}
  {/if}

  {#if validada || verBorrador}
    <section class="tarjeta" aria-labelledby="t-imp">
      <h2 id="t-imp">Imprimir</h2>
      <div class="fila" role="tablist" style="margin-bottom:.8rem">
        <button class="btn" class:principal={pestana === 'etiqueta'} role="tab" aria-selected={pestana === 'etiqueta'} type="button" onclick={() => (pestana = 'etiqueta')} data-prueba="pestana-etiqueta">Etiqueta</button>
        <button class="btn" class:principal={pestana === 'hoja'} role="tab" aria-selected={pestana === 'hoja'} type="button" onclick={() => (pestana = 'hoja')} data-prueba="pestana-hoja">Hoja del paciente</button>
        {#if entregada}<button class="btn" class:principal={pestana === 'justificante'} role="tab" aria-selected={pestana === 'justificante'} type="button" onclick={() => (pestana = 'justificante')} data-prueba="pestana-justificante">Justificante de entrega</button>{/if}
      </div>
      {#if errorVista}<Nota gravedad="bloqueo">{errorVista}</Nota>{/if}
      {#if pestana === 'etiqueta'}
        {#key preparacion.estado}
          <ImpresionEtiqueta preparacionId={preparacion.id} nombreArchivo={nombrePdfSugerido('etiqueta', preparacion.pacienteNombre)} {ajustes} motivoNoImprimir={validada ? '' : motivoEtiqueta} />
        {/key}
      {:else if pestana === 'justificante'}
        {#if cargandoVista && !vistas.justificante}<div class="cargando-linea">Preparando la vista previa…</div>{/if}
        {#if vistas.justificante}
          <VistaPrevia titulo="Justificante de entrega" vista={vistas.justificante} nombreArchivo={nombrePdfSugerido('justificante-entrega', preparacion.pacienteNombre)} impresora={ajustes?.impresoraDocumentos} />
        {/if}
      {:else}
        {#if cargandoVista && !vistas.hoja}<div class="cargando-linea">Preparando la vista previa…</div>{/if}
        {#if vistas.hoja}
          {#key preparacion.estado}
            <VistaPrevia titulo="Hoja del paciente (plan de administración)" vista={vistas.hoja} nombreArchivo={nombrePdfSugerido('hoja-paciente', preparacion.pacienteNombre)}
              impresora={ajustes?.impresoraDocumentos} motivoNoImprimir={validada ? '' : motivoEtiqueta} />
          {/key}
        {/if}
      {/if}
    </section>
  {/if}
</div>

<AnularBlister bind:abierto={anulando} {preparacion} motivoInicial={motivoAnular} preparar={repetir} onAnulado={() => (repetir ? onRepetir() : onNueva())} />
<Entrega bind:abierto={entregando} {preparacion} pacienteNombre={preparacion.pacienteNombre} {ajustes} onEntregada={onCambio} />

<div class="barra-acciones fija">
  <button class="btn" type="button" onclick={onAtras} disabled={validada}>← Volver a llenar</button>
  <span class="espacio"></span>
  {#if puedeCorregir}<CorregirBlister {preparacion} {onCorregida} bind:abierto={corrigiendo} />{/if}
  {#if !validada}
    {#if puede && !vieja && falta.length}<span class="suave" data-prueba="falta-validar">Falta {falta.length > 1 ? falta.slice(0, -1).join(', ') + ' y ' + falta[falta.length - 1] : falta[0]}.</span>{/if}
    {#if puede && !vieja}<button class="btn principal grande" type="button" onclick={validar} disabled={!bloqueosR?.ok || !comparado || validando || (alergiaSinConfirmar && !alergiaRevisada) || (omisionSinAceptar && !omisionesAceptadas) || (sinPin && (validadorId === null || !confirmoIdentidad))} data-prueba="validar">{validando ? 'Validando…' : 'Validar el blíster'}</button>{/if}
  {:else if !entregada}
    <button class="btn principal grande" type="button" onclick={() => (entregando = true)} disabled={!comprobacion?.entregable} data-prueba="registrar-entrega">Registrar entrega</button>
  {:else}
    <button class="btn principal grande" type="button" onclick={onNueva}>Preparar otro blíster</button>
  {/if}
</div>
