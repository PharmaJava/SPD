<script lang="ts">
  /** Paso 1 · Revisar: periodo, validez y lo que dice el programa (bloqueos, avisos, caducidad del SPD). */
  import { spd } from '../../api.ts';
  import type { Ajustes, Bloqueo, EvaluacionPreparacion, PlanAgenda } from '../../../servicios/api.ts';
  import { entradasBloqueos, pedidor, vigente, type Pedido } from '../../lib/dominio.ts';
  import { fecha, fechaCorta, fechaLarga, hoyIso, sumarDias } from '../../lib/formato.ts';
  import '../../estilos/u2.css';
  import BuscaPaciente from './BuscaPaciente.svelte';
  import Leyenda from './Leyenda.svelte';
  import Mapa from './Mapa.svelte';
  import Nota from './Nota.svelte';
  import OtraCaja from './OtraCaja.svelte';
  import { mensajeError } from '../../componentes/util.ts';
  import Icono from '../../componentes/Icono.svelte';
  import Ayuda from '../../componentes/Ayuda.svelte';
  import { ir, rutas } from './util.ts';
  import { QUE_HACER, solucionComun } from './ayuda-bloqueos.ts';
  import { SOLO_PARA_VALIDAR, type EntradaPreparar } from './tipos.ts';


  let { entrada = $bindable(), pacienteIdInicial, plan = null, ajustes, evaluacion, evaluando, errorEval, bloqueada = false, yaPreparado = false, onSiguiente, onHoja, onCajaAnadida }: {
    entrada: EntradaPreparar; pacienteIdInicial?: number; /** Hasta cuándo tiene blíster el paciente y desde qué día se propone el siguiente. */ plan?: PlanAgenda | null; ajustes: Ajustes | null; evaluacion: EvaluacionPreparacion | null;
    evaluando: boolean; errorEval: string; bloqueada?: boolean; onSiguiente: () => void; onHoja: () => void;
    /** El blíster ya está guardado como preparado (o más): su reparto no se cambia. */
    yaPreparado?: boolean;
    /** Otra caja guardada: vuelve a repartir (evaluando otra vez o rehaciendo el borrador) y devuelve la evaluación nueva. */
    onCajaAnadida?: (motivo: string) => Promise<EvaluacionPreparacion>;
  } = $props();

  // ── «Añadir otra caja» sin salir de la preparación (cuando faltan unidades de un medicamento) ──
  let otraCaja = $state<{ id: number; nombre: string } | null>(null);
  let otraCajaAbierta = $state(false);
  let avisoOtraCaja = $state<{ g: 'ok' | 'bloqueo'; t: string } | null>(null);
  /** Medicamentos a los que les faltan unidades y que nombra este bloqueo (si el texto junta varios, todos). */
  function faltantesDe(texto: string) {
    const fs = evaluacion?.faltantes ?? [];
    const nombrados = fs.filter(f => texto.includes(`${f.nombre}:`));
    return nombrados.length ? nombrados : fs;
  }
  function abrirOtraCaja(f: { tratamientoId: number; nombre: string }) {
    avisoOtraCaja = null; otraCaja = { id: f.tratamientoId, nombre: f.nombre }; otraCajaAbierta = true;
  }
  async function otraCajaGuardada(c: { envaseId: number; lote: string }) {
    if (!onCajaAnadida || !otraCaja) return;
    const nombre = otraCaja.nombre;
    try {
      await onCajaAnadida(`Faltaban unidades de ${nombre}: se añade otra caja (nº ${c.envaseId}, lote ${c.lote})`);
      avisoOtraCaja = { g: 'ok', t: `Caja nueva de ${nombre} guardada (lote ${c.lote}). El reparto se ha vuelto a hacer con las cajas de ahora: revisa lo que dice el programa.` };
    } catch (e) { avisoOtraCaja = { g: 'bloqueo', t: `La caja se ha guardado, pero no se ha podido volver a repartir: ${mensajeError(e)}` }; }
  }

  const hoy = hoyIso();
  function proximoLunes(): string {
    const d = new Date(hoy + 'T00:00:00Z'); const dow = d.getUTCDay() === 0 ? 7 : d.getUTCDay();
    return sumarDias(hoy, 8 - dow);
  }
  const lunes = proximoLunes();
  // Con un blíster que aún dura, lo normal es seguir al día siguiente. Antes de ese día se solaparía: no se ofrece.
  const seguido = $derived(plan?.desdeSugerido && (plan.dias ?? 0) > 0 ? plan.desdeSugerido : null);
  function modo(m: EntradaPreparar['modoInicio']) {
    entrada.modoInicio = m;
    if (m === 'seguido' && seguido) entrada.desde = seguido;
    else if (m === 'lunes') entrada.desde = lunes; else if (m === 'hoy') entrada.desde = hoy;
  }
  const estandar = $derived(ajustes?.diasValidezSpd ?? 14);
  const permiteExtendida = $derived(!!ajustes?.validezExtendidaPermitida);

  // El mismo problema una sola vez: «faltan N unidades» y «las unidades no coinciden» son lo mismo si lo primero explica lo segundo.
  // Lo junta el programa. Mientras no llega lo de ESTA evaluación (o si no se puede pedir) no se puede seguir.
  let pedidoBloqueos = $state<Pedido<Bloqueo[]> | null>(null);
  const pedirBloqueos = pedidor((b: Bloqueo[], u: ReturnType<typeof entradasBloqueos>[1]) => spd.bloqueosParaMostrar(b, u), (x) => (pedidoBloqueos = x));
  const entradasB = $derived(evaluacion ? entradasBloqueos(evaluacion) : null);
  $effect(() => { if (entradasB) pedirBloqueos(entradasB); });
  const bloqueosR = $derived(vigente(pedidoBloqueos, entradasB));
  const bloqueosVistos = $derived(bloqueosR?.ok ? bloqueosR.datos : []);
  const errorBloqueos = $derived(bloqueosR && !bloqueosR.ok ? `No se han podido preparar los bloqueos para enseñarlos: ${bloqueosR.error}` : '');
  const bloqueosQueImpiden = $derived(bloqueosVistos.filter(b => !SOLO_PARA_VALIDAR.includes(b.codigo)));
  const bloqueosDeValidar = $derived(bloqueosVistos.filter(b => SOLO_PARA_VALIDAR.includes(b.codigo)));
  const puedeSeguir = $derived(!!evaluacion && !evaluando && !!bloqueosR?.ok && bloqueosQueImpiden.length === 0 && !!entrada.paciente);

  /** Enlace de solución según el código estable del bloqueo. */
  function solucion(codigo: string, texto: string): { texto: string; ruta?: string; hacer?: () => void } | null {
    const p = entrada.paciente?.id;
    switch (codigo) {
      case 'UNIDADES_INSUFICIENTES': case 'CAJA_CADUCA_EN_PERIODO': case 'SIN_LOTES_USADOS': case 'ENVASE_DE_OTRO_TRATAMIENTO':
        return { texto: 'Ir a Cajas', ruta: rutas.cajas(p) };
      case 'CONSENTIMIENTO_NO_VIGENTE': return p ? { texto: 'Ir a Documentos', ruta: rutas.paciente(p, 'documentos') } : null;
      case 'PAUTA_INVALIDA': case 'NADA_QUE_PREPARAR': case 'TOMA_SIN_CELDA': case 'MOMENTO_INEXISTENTE':
        return p ? { texto: 'Revisar el tratamiento', ruta: rutas.paciente(p, 'tratamiento') } : null;
      case 'PERIODO_NO_CABE': return entrada.modoInicio === 'hoy' || seguido ? null : { texto: 'Empezar hoy', hacer: () => modo('hoy') };
      case 'VALIDEZ_EXTENDIDA_NO_ACTIVADA': return { texto: 'Ir a Ajustes', ruta: '#/ajustes' };
      default: return solucionComun(codigo, texto, p);
    }
  }
  const cad = $derived(evaluacion?.caducidadSpd);
  const porque = $derived(cad?.limitadaPor === 'lote' ? 'porque una de las cajas que se usan caduca antes' : cad?.limitadaPor === 'validez' ? `porque el SPD dura ${entrada.validez} días desde la preparación` : '');
</script>

{#if entrada.paciente && evaluacion && !errorEval && bloqueosR?.ok && !evaluando}
  <!-- Conclusión en una línea (el detalle sigue abajo, completo): lo primero que se lee. -->
  <div class="veredicto {bloqueosQueImpiden.length ? 'bloqueo' : bloqueosDeValidar.length || evaluacion.avisos.length ? 'atencion' : 'ok'}" role="status" data-prueba="veredicto-revisar">
    <Icono n={bloqueosQueImpiden.length ? 'bloqueo' : bloqueosDeValidar.length || evaluacion.avisos.length ? 'alerta' : 'ok'} tam={26} />
    <div>
      {#if bloqueosQueImpiden.length}
        <strong>Todavía no se puede preparar.</strong> {bloqueosQueImpiden.length === 1 ? 'Hay 1 cosa que resolver: está más abajo, en rojo, con su botón para arreglarla.' : `Hay ${bloqueosQueImpiden.length} cosas que resolver: están más abajo, en rojo, con su botón para arreglarlas.`}
      {:else}
        <strong>Se puede preparar.</strong>
        {#if bloqueosDeValidar.length}Pero no se podrá validar hasta resolver {bloqueosDeValidar.length === 1 ? '1 cosa' : `${bloqueosDeValidar.length} cosas`} (en ámbar, abajo).{/if}
        {#if evaluacion.avisos.length}Lee {evaluacion.avisos.length === 1 ? 'el aviso' : `los ${evaluacion.avisos.length} avisos`} de «Ten en cuenta».{/if}
        Comprueba lo que se va a preparar y empieza.
      {/if}
    </div>
    {#if puedeSeguir}<span class="espacio"></span><button class="btn principal" type="button" onclick={onSiguiente} data-prueba="empezar-llenar-arriba">{bloqueada ? 'Seguir llenando' : 'Empezar a llenar'} →</button>{/if}
  </div>
{/if}

<section class="tarjeta" aria-labelledby="t-periodo">
  <h2 id="t-periodo">¿Para quién y para cuántos días?</h2>
  <div class="dos-campos">
    <div>
      <BuscaPaciente bind:paciente={entrada.paciente} idInicial={pacienteIdInicial} enfocar={!pacienteIdInicial && !entrada.paciente} />
    </div>
    <div class="campo">
      <label for="dias">Días del blíster</label>
      <select id="dias" bind:value={entrada.dias} disabled={bloqueada} data-prueba="dias">
        <option value={7}>7 días (una semana)</option><option value={14}>14 días</option><option value={28}>28 días</option>
      </select>
    </div>
  </div>
  <div class="campo">
    <span class="negrita" style="font-size:.9rem" id="lbl-inicio">Primer día de toma</span>
    <div class="fila" role="group" aria-labelledby="lbl-inicio">
      {#if seguido}<button type="button" class="btn opcion" class:elegida={entrada.modoInicio === 'seguido'} aria-pressed={entrada.modoInicio === 'seguido'} disabled={bloqueada} onclick={() => modo('seguido')} data-prueba="inicio-seguido">Al acabar el anterior · {fechaCorta(seguido)}</button>{/if}
      {#if !seguido || lunes > seguido}<button type="button" class="btn opcion" class:elegida={entrada.modoInicio === 'lunes'} aria-pressed={entrada.modoInicio === 'lunes'} disabled={bloqueada} onclick={() => modo('lunes')}>Próximo lunes · {fechaCorta(lunes)}</button>{/if}
      {#if !seguido}<button type="button" class="btn opcion" class:elegida={entrada.modoInicio === 'hoy'} aria-pressed={entrada.modoInicio === 'hoy'} disabled={bloqueada} onclick={() => modo('hoy')}>Hoy · {fechaCorta(hoy)}</button>{/if}
      <button type="button" class="btn opcion" class:elegida={entrada.modoInicio === 'otra'} aria-pressed={entrada.modoInicio === 'otra'} disabled={bloqueada} onclick={() => modo('otra')}>Otra fecha</button>
      {#if entrada.modoInicio === 'otra'}<input type="date" bind:value={entrada.desde} min={hoy} style="width:auto" aria-label="Primer día de toma" disabled={bloqueada} />{/if}
    </div>
    <span class="ayuda" data-prueba="texto-inicio">Empieza el {fechaLarga(entrada.desde)}.{#if plan?.ultimoFin}{' '}{(plan.dias ?? 0) > 0 ? `Tiene blíster hasta el ${fechaCorta(plan.ultimoFin)}.` : `Su último blíster se acabó el ${fechaCorta(plan.ultimoFin)}.`}{#if entrada.desde > (plan.desdeSugerido ?? entrada.desde)}{' '}<strong class="aviso-hueco">Quedan sin blíster del {fechaCorta(plan.desdeSugerido)} al {fechaCorta(sumarDias(entrada.desde, -1))}.</strong>{/if}{/if}</span>
  </div>
  {#if permiteExtendida}
  <div class="campo">
    <span class="negrita" style="font-size:.9rem" id="lbl-validez">Validez del SPD <Ayuda titulo="Validez del SPD">Plazo máximo, contado desde el día de la preparación, durante el que se puede usar el blíster. El estándar de la farmacia se cambia en Ajustes → Validez del SPD; ampliarlo exige justificarlo.</Ayuda></span>
      <div class="fila" role="group" aria-labelledby="lbl-validez">
        <button type="button" class="btn opcion" class:elegida={entrada.validez === estandar} aria-pressed={entrada.validez === estandar} disabled={bloqueada} onclick={() => (entrada.validez = estandar)}>{estandar} días (estándar)</button>
        <button type="button" class="btn opcion" class:elegida={entrada.validez === 30} aria-pressed={entrada.validez === 30} disabled={bloqueada} onclick={() => (entrada.validez = 30)}>30 días (requiere justificación)</button>
      </div>
      {#if entrada.validez > estandar}
        <label for="justif" class="negrita" style="font-size:.9rem">Justificación de la validez ampliada</label>
        <textarea id="justif" bind:value={entrada.justificacion} disabled={bloqueada} placeholder="Por qué se amplía y qué estabilidad se ha comprobado…"></textarea>
      {/if}
  </div>
  {/if}
</section>

<div class="margen-m" aria-live="polite">
  {#if !entrada.paciente}
    <div class="tarjeta vacio">Elige un paciente para ver si se puede preparar su blíster.</div>
  {:else if evaluando && !evaluacion}
    <div class="tarjeta cargando-linea">Revisando el tratamiento, las cajas y las caducidades…</div>
  {:else if errorEval}
    <Nota gravedad="bloqueo">{errorEval}</Nota>
  {:else if evaluacion}
    <div class="apilado" class:evaluando>
      {#if errorBloqueos}<Nota gravedad="bloqueo">{errorBloqueos}</Nota>
      {:else if !bloqueosR}<div class="tarjeta cargando-linea">Comprobando lo que impide preparar…</div>{/if}
      {#if bloqueosQueImpiden.length}
        <section class="tarjeta" aria-labelledby="t-bloq">
          <h2 id="t-bloq">Antes de preparar hay que resolver esto</h2>
          {#each bloqueosQueImpiden as b (b.codigo + b.texto)}
            {@const s = solucion(b.codigo, b.texto)}
            {@const otras = b.codigo === 'UNIDADES_INSUFICIENTES' && onCajaAnadida && !yaPreparado && entrada.paciente ? faltantesDe(b.texto) : []}
            <Nota gravedad="bloqueo">{b.texto}{#if QUE_HACER[b.codigo]}<br /><span class="suave">{QUE_HACER[b.codigo]}</span>{/if}
              {#snippet accion()}<span class="fila" style="gap:.3rem;justify-content:flex-end">
                {#each otras as f (f.tratamientoId)}
                  <button class="btn principal" type="button" onclick={() => abrirOtraCaja(f)} data-prueba="otra-caja-revisar-{f.tratamientoId}">Añadir otra caja{otras.length > 1 ? ` de ${f.nombre}` : ''}</button>
                {/each}
                {#if s}<button class="btn" type="button" onclick={() => (s.hacer ? s.hacer() : ir(s.ruta!))}>{s.texto}</button>{/if}
              </span>{/snippet}
            </Nota>
          {/each}
        </section>
      {/if}

      {#if avisoOtraCaja}<div aria-live="polite" data-prueba="aviso-otra-caja"><Nota gravedad={avisoOtraCaja.g}>{avisoOtraCaja.t}</Nota></div>{/if}

      {#if bloqueosDeValidar.length}
        <section class="tarjeta">
          <h2>Se puede preparar, pero todavía no validar</h2>
          {#each bloqueosDeValidar as b (b.codigo)}
            {@const s = solucion(b.codigo, b.texto)}
            <Nota gravedad="atencion">{b.texto}{#if QUE_HACER[b.codigo]}<br /><span class="suave">{QUE_HACER[b.codigo]}</span>{/if}
              {#snippet accion()}{#if s}<button class="btn" type="button" onclick={() => (s.hacer ? s.hacer() : ir(s.ruta!))}>{s.texto}</button>{/if}{/snippet}
            </Nota>
          {/each}
        </section>
      {/if}

      {#if evaluacion.avisos.length}
        <section class="tarjeta" aria-labelledby="t-avisos">
          <h2 id="t-avisos">Ten en cuenta</h2>
          {#each evaluacion.avisos as a (a.codigo + a.texto)}<Nota gravedad="atencion">{a.texto}</Nota>{/each}
        </section>
      {/if}

      <div class="dos-col">
        <section class="tarjeta" aria-labelledby="t-res">
          <h2 id="t-res">Qué se va a preparar</h2>
          {#if evaluacion.leyenda.length}<Leyenda leyenda={evaluacion.leyenda} mostrarDescripcion />
          {:else}<div class="vacio">No hay ningún medicamento para meter en el blíster en estas fechas.</div>{/if}
          {#if evaluacion.aparte.length}
            <Nota gravedad="info"><strong>Se da aparte</strong> (no va en el blíster). En la etiqueta y en la hoja del paciente saldrá:
              <ul class="margen-s" data-prueba="textos-aparte">{#each evaluacion.aparte as a (a.tratamientoId)}<li style="white-space:pre-line">{a.texto ?? a.nombre}</li>{/each}</ul></Nota>
          {/if}
        </section>
        <section class="tarjeta" aria-labelledby="t-cad">
          <h2 id="t-cad">Caducidad del SPD <Ayuda titulo="Caducidad del SPD">La fecha que irá en la etiqueta: la más temprana entre el final de la validez y la caducidad de las cajas que se usan. Debajo se dice cuál de las dos manda.</Ayuda></h2>
          {#if cad?.caducidadSpd}
            <div class="negrita" style="font-size:1.4rem" data-prueba="caducidad-spd">{fecha(cad.caducidadSpd)}</div>
            <div class="suave">{porque}</div>
            {#if cad.fueraDeEstandar}<Nota gravedad="atencion">Validez fuera del estándar: queda anotada como desviación asumida.</Nota>{/if}
            {#each cad.avisos as a (a)}<Nota gravedad="atencion">{a}</Nota>{/each}
          {:else}
            <div class="suave">Se calculará cuando se pueda repartir la medicación a las cajas.</div>
          {/if}
          {#each cad?.errores ?? [] as a (a)}<Nota gravedad="bloqueo">{a}</Nota>{/each}
          <dl class="ficha-detalle">
            <dt>Periodo</dt><dd>{fecha(entrada.desde)} – {evaluacion.finPeriodo ? fecha(evaluacion.finPeriodo) : '—'} ({entrada.dias} días)</dd>
            <dt>Cajas usadas</dt><dd>{new Set(evaluacion.lineasReparto.map(l => l.envaseId)).size}</dd>
          </dl>
        </section>
      </div>

      {#if evaluacion.mapas.length}
        <section class="tarjeta" aria-labelledby="t-mapa">
          <h2 id="t-mapa">Así quedará el blíster</h2>
          {#each evaluacion.mapas as m (m.indice)}
            {#if evaluacion.mapas.length > 1}<h3>Blíster {m.indice + 1} · {fecha(m.desde)} – {fecha(m.hasta)}</h3>{/if}
            <Mapa mapa={m} alveolos={evaluacion.alveolos} leyenda={evaluacion.leyenda} />
          {/each}
        </section>
      {/if}
    </div>
  {/if}
</div>

<div class="barra-acciones">
  {#if evaluacion && !puedeSeguir && bloqueosQueImpiden.length}<span class="suave">Resuelve lo marcado en rojo para continuar.</span>{/if}
  <span class="espacio"></span>
  <button class="btn" type="button" onclick={onHoja} disabled={!evaluacion || !evaluacion.mapas.length}>Hoja de trabajo</button>
  <button class="btn principal grande" type="button" onclick={onSiguiente} disabled={!puedeSeguir} data-prueba="empezar-llenar">
    {bloqueada ? 'Seguir llenando' : 'Empezar a llenar'} →</button>
</div>

{#if entrada.paciente}
  <OtraCaja bind:abierto={otraCajaAbierta} modo="revisar" pacienteId={entrada.paciente.id} tratamiento={otraCaja}
    cajasDelReparto={(evaluacion?.pasosLlenado ?? []).find(p => p.tratamientoId === otraCaja?.id)?.lotes ?? []}
    finPeriodo={evaluacion?.finPeriodo ?? null} {ajustes} onGuardada={otraCajaGuardada} />
{/if}
