<script lang="ts">
  import { untrack } from 'svelte';
  import { spd } from '../../api.ts';
  import type { TratamientoDto, MomentoTomaDto, PautaDto, TomaDia } from '../../../servicios/api.ts';
  import { constantes, pedidor, vigente, type Pedido } from '../../lib/dominio.ts';
  import Dialogo from '../../componentes/Dialogo.svelte';
  import Campo from '../../componentes/Campo.svelte';
  import Aviso from '../../componentes/Aviso.svelte';
  import { fecha, hoyIso, sumarDias, unidades } from '../../lib/formato.ts';
  import { DIAS_SEMANA, DIAS_SEMANA_LARGO, avisar, mensajeError } from '../../componentes/util.ts';
  import { ORIGENES, PATRONES } from './constantes.ts';

  let { tratamiento, momentos, onguardado, oncancelar }: {
    tratamiento: TratamientoDto | null; momentos: MomentoTomaDto[]; onguardado: (t: TratamientoDto) => void; oncancelar: () => void;
  } = $props();

  const activos = $derived(momentos.filter(m => m.activo).sort((a, b) => a.orden - b.orden));
  const actual = $derived(tratamiento ? [...tratamiento.pautas].sort((a, b) => (b.version ?? 0) - (a.version ?? 0))[0] : undefined);

  const a0 = untrack(() => actual);
  // Estado del formulario: parte de la pauta vigente (si la hay) para cambiar sólo lo que cambia.
  let patron = $state<PautaDto['patron']>(a0?.patron ?? 'diario');
  let diasSemana = $state<number[]>(a0?.diasSemana ? [...a0.diasSemana] : []);
  let cadaNDias = $state<string | number>(a0?.cadaNDias ?? 2);
  let cicloOn = $state<string | number>(a0?.cicloOn ?? 21); let cicloOff = $state<string | number>(a0?.cicloOff ?? 7);
  let fechaAncla = $state(a0?.fechaAncla ?? '');
  let vigenteDesde = $state(hoyIso());
  // Último día (opcional). Con «7 días» se cuenta desde «Vale desde» y se mueve con él; escrito a mano, se queda donde está.
  // Un final que ya pasó no se arrastra a la pauta nueva.
  let duracion = $state<number | null>(null); let hastaEscrito = $state(a0?.vigenteHasta && a0.vigenteHasta >= hoyIso() ? a0.vigenteHasta : '');
  const vigenteHasta = $derived(duracion && vigenteDesde ? sumarDias(vigenteDesde, duracion - 1) : hastaEscrito);
  const DURACIONES = [7, 10, 14];
  let origen = $state<PautaDto['origen']>(a0 ? 'revision_farmaceutica' : 'receta');
  let origenDetalle = $state(''); let instrucciones = $state(a0?.instrucciones ?? '');
  let dosis = $state<Record<number, number>>(Object.fromEntries((a0?.dosis ?? []).map(d => [d.momentoId, d.unidades])));
  let error = $state<string | null>(null); let ocupado = $state(false);
  // «Corregir un error»: si el servicio rechaza porque ya hay una pauta que empieza ese mismo día, se ofrece sustituirla dejando constancia del motivo.
  let ofrecerCorreccion = $state(false); let correccion = $state(false); let motivoCorreccion = $state('');
  const hayPautaEseDia = $derived(!!tratamiento?.pautas.some(p => p.vigenteDesde === vigenteDesde));
  const esHoy = $derived(vigenteDesde === hoyIso());

  const PASOS = [0, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 2.5, 3, 3.5, 4, 5, 6, 8, 10];
  const opcionesDosis = (v: number) => (PASOS.includes(v) ? PASOS : [...PASOS, v].sort((a, b) => a - b)).map(x => ({ valor: x, texto: x === 0 ? 'Nada' : unidades(x) }));

  function pauta(): PautaDto {
    const esCorreccion = correccion && hayPautaEseDia;
    const p: PautaDto = { vigenteDesde, vigenteHasta: vigenteHasta || null, patron, origen: esCorreccion ? 'correccion' : origen,
      origenDetalle: (esCorreccion ? motivoCorreccion : origenDetalle).trim() || null, instrucciones: instrucciones.trim() || null,
      // «Si precisa» no va por momentos del día: una dosis de una pauta anterior no puede viajar escondida.
      dosis: patron === 'si_precisa' ? [] : activos.filter(m => (dosis[m.id] ?? 0) > 0).map(m => ({ momentoId: m.id, unidades: dosis[m.id]! })) };
    if (patron === 'dias_semana') p.diasSemana = [...diasSemana].sort((a, b) => a - b);
    if (patron === 'cada_n_dias') { p.cadaNDias = Number(cadaNDias); if (fechaAncla) p.fechaAncla = fechaAncla; }
    if (patron === 'ciclo') { p.cicloOn = Number(cicloOn); p.cicloOff = Number(cicloOff); if (fechaAncla) p.fechaAncla = fechaAncla; }
    return p;
  }
  /** Comprobaciones en lenguaje de persona (las reglas de fondo las vuelve a aplicar el servicio). */
  function problemas(p: PautaDto): string | null {
    if (!vigenteDesde) return 'Indica desde qué día vale esta pauta.';
    if (vigenteHasta && vigenteHasta < vigenteDesde) return 'El último día no puede ser anterior al primero.';
    if (p.patron === 'dias_semana' && !p.diasSemana?.length) return 'Marca al menos un día de la semana.';
    if (p.patron === 'cada_n_dias' && !(Number.isInteger(p.cadaNDias) && p.cadaNDias! >= 1)) return 'Indica cada cuántos días se toma (un número entero).';
    if (p.patron === 'ciclo') {
      if (!(Number.isInteger(p.cicloOn) && p.cicloOn! >= 1)) return 'Indica cuántos días seguidos se toma.';
      if (!(Number.isInteger(p.cicloOff) && p.cicloOff! >= 0)) return 'Indica cuántos días de descanso hay (0 si no hay).';
    }
    if (p.origen === 'correccion' && hayPautaEseDia && (p.origenDetalle ?? '').length < 5) return 'Para corregir una pauta escribe qué estaba mal (unas palabras bastan, mínimo 5 letras): queda en el historial.';
    if (p.patron !== 'si_precisa' && !p.dosis.length) return 'Indica la dosis en al menos un momento del día.';
    return null;
  }
  const { maxUnidadesPorToma } = constantes();
  const borrador = $derived(pauta());
  // Avisos de la pauta y vista previa de la semana: los calcula el programa con la pauta que hay en pantalla. Mientras
  // no llegan los de ESTA pauta (o si no se pueden pedir) no se deja guardar: guardar sin haber visto los avisos no.
  let pedidoAvisos = $state<Pedido<string[]> | null>(null);
  const pedirAvisos = pedidor((p: PautaDto, pa: string | null) => spd.avisosPauta(p, pa ?? undefined), (x) => (pedidoAvisos = x));
  const entradasAvisos = $derived([borrador, tratamiento?.principioActivo ?? null] as [PautaDto, string | null]);
  $effect(() => { pedirAvisos(entradasAvisos); });
  const avisosR = $derived(vigente(pedidoAvisos, entradasAvisos));
  const avisos = $derived(avisosR?.ok ? avisosR.datos : []);
  // Qué pasa al terminar y qué le va a faltar a la hoja del paciente: también lo dice el programa.
  type Explicacion = { fin?: { texto: string; atencion: boolean }; avisos: string[] };
  let pedidoExplica = $state<Pedido<Explicacion> | null>(null);
  const pedirExplica = pedidor((p: PautaDto, emb: boolean, hoy: string) => spd.explicarPauta(p, emb, hoy), (x) => (pedidoExplica = x));
  const emblistable = $derived(tratamiento?.emblistable !== false);
  const entradasExplica = $derived(problemas(borrador) ? null : [borrador, emblistable, hoyIso()] as [PautaDto, boolean, string]);
  $effect(() => { if (entradasExplica) pedirExplica(entradasExplica); });
  const explicaR = $derived(vigente(pedidoExplica, entradasExplica));
  const explica = $derived(explicaR?.ok ? explicaR.datos : null);
  // Vista previa de 7 días: desde el primer día en que toca (si arranca antes de hoy, desde hoy).
  const inicioVista = $derived(vigenteDesde > hoyIso() ? vigenteDesde : hoyIso());
  const pideVista = $derived(!problemas(borrador) && borrador.patron !== 'si_precisa');
  let pedidoTomas = $state<Pedido<TomaDia[]> | null>(null);
  const pedirTomas = pedidor((p: PautaDto, desde: string, hasta: string) => spd.tomasDelPeriodo(p, desde, hasta), (x) => (pedidoTomas = x));
  const entradasTomas = $derived(pideVista ? [borrador, inicioVista, sumarDias(inicioVista, 6)] as [PautaDto, string, string] : null);
  $effect(() => { if (entradasTomas) pedirTomas(entradasTomas); });
  const tomasR = $derived(vigente(pedidoTomas, entradasTomas));
  // Si la regla rechaza la pauta (DOMINIO) no hay vista previa, como antes; el servicio la rechazará al guardar con el
  // mismo motivo. Cualquier otro fallo se dice y bloquea.
  const vista = $derived(tomasR?.ok ? { dias: Array.from({ length: 7 }, (_, i) => sumarDias(inicioVista, i)), tomas: tomasR.datos } : null);
  const errorRegla = $derived(
    avisosR && !avisosR.ok ? `No se han podido comprobar los avisos de la pauta: ${avisosR.error}`
    : explicaR && !explicaR.ok && explicaR.codigo !== 'DOMINIO' ? `No se ha podido comprobar la pauta: ${explicaR.error}`
    : tomasR && !tomasR.ok && tomasR.codigo !== 'DOMINIO' ? `No se ha podido preparar la vista previa: ${tomasR.error}` : null);
  const calculando = $derived(!avisosR || (!!entradasTomas && !tomasR) || (!!entradasExplica && !explicaR));
  function diaCorto(iso: string) { const d = new Date(iso + 'T00:00:00Z').getUTCDay(); return DIAS_SEMANA[(d + 6) % 7]!; }

  async function guardar() {
    error = null;
    if (!tratamiento) return;
    const p = pauta(); const prob = problemas(p);
    ofrecerCorreccion = false;
    if (prob) { error = prob; return; }
    if (calculando || errorRegla) { error = errorRegla ?? 'Espera a que se comprueben los avisos de la pauta.'; return; }
    ocupado = true;
    const r = await spd.guardarPauta(tratamiento.id, p);
    ocupado = false;
    if (r.ok) { avisar(p.origen === 'correccion' && hayPautaEseDia ? 'Pauta corregida. La versión errónea queda en el historial con tu motivo.' : 'Pauta guardada. La anterior queda en el historial.'); onguardado(r.datos); }
    else { error = mensajeError(r); ofrecerCorreccion = hayPautaEseDia && !correccion; }
  }
  function alternarDia(d: number) { diasSemana = diasSemana.includes(d) ? diasSemana.filter(x => x !== d) : [...diasSemana, d]; }
</script>

<Dialogo abierto={!!tratamiento} titulo={tratamiento ? `Pauta de ${tratamiento.principioActivo}` : ''} onclose={oncancelar} ancho={920}>
  {#if tratamiento}
    {#if actual}<Aviso tipo="info" titulo="Pauta actual">{tratamiento.pautaVigenteTexto}. Lo que guardes aquí será una versión nueva; la anterior se conserva en el historial.</Aviso>{/if}
    <div class="cols-2">
      <Campo etiqueta="Vale desde el día" tipo="fecha" bind:valor={vigenteDesde} requerido />
      <Campo etiqueta="Hasta el día (opcional)" tipo="fecha" min={vigenteDesde} bind:valor={() => vigenteHasta, (v) => { duracion = null; hastaEscrito = String(v ?? ''); }} ayuda="El último día que se toma. En blanco: sin fin.">
        <div class="fila" role="group" aria-label="Duración contada desde «Vale desde»" style="margin-top:.35rem">
          {#each DURACIONES as n}<button class="btn mini" class:principal={duracion === n} type="button" aria-pressed={duracion === n} onclick={() => (duracion = n)} disabled={!vigenteDesde}>{n} días</button>{/each}
          {#if vigenteHasta}<button class="btn enlace" type="button" onclick={() => { duracion = null; hastaEscrito = ''; }}>Sin fin</button>{/if}
        </div>
      </Campo>
    </div>
    {#if explica?.fin}<div data-prueba="fin-pauta"><Aviso tipo={explica.fin.atencion ? 'atencion' : 'info'} titulo={explica.fin.atencion ? 'Revisa las fechas' : 'Cuándo termina'}>{explica.fin.texto}</Aviso></div>{/if}
    {#if correccion && hayPautaEseDia}
      <div class="seccion" data-prueba="corregir-pauta">
        <Aviso tipo="atencion" titulo="Corriges la pauta del {fecha(vigenteDesde)}">la versión errónea no se borra: queda en el historial con tu motivo.</Aviso>
        <Campo etiqueta="¿Qué estaba mal en la pauta anterior?" bind:valor={motivoCorreccion} requerido autofocus ayuda="Obligatorio. Por ejemplo: «se tecleó 2 en la cena en vez de 1». Queda en el historial y en la auditoría." />
        <button class="btn enlace" type="button" onclick={() => { correccion = false; motivoCorreccion = ''; }}>No es una corrección: la cambio por un día posterior</button>
      </div>
    {/if}
    {#if !emblistable}<Aviso tipo="info" titulo="Va aparte">esta pauta no lo mete en el blíster: se imprime en la etiqueta y en la hoja del paciente. Si no se cuenta en unidades de 0 a {maxUnidadesPorToma} (insulina, ml de jarabe…), no la definas: escribe cómo se toma en la nota del tratamiento.</Aviso>{/if}
    <div class="cols-2">
      <div>
        <fieldset class="campo" style="border:none;padding:0;margin:0 0 .8rem">
          <legend style="font-weight:600;font-size:.9rem;margin-bottom:.3rem">¿Cuándo se toma?</legend>
          <div class="apilado">{#each Object.entries(PATRONES) as [k, t]}<label class="marca"><input type="radio" name="patron" value={k} bind:group={patron} />{t}</label>{/each}</div>
        </fieldset>
        {#if patron === 'dias_semana'}
          <div class="campo"><span id="lbl-dias" style="font-weight:600;font-size:.9rem">Días de la semana</span>
            <div class="chips-dias" role="group" aria-labelledby="lbl-dias">
              {#each DIAS_SEMANA as d, i}<label><input type="checkbox" checked={diasSemana.includes(i + 1)} onchange={() => alternarDia(i + 1)} aria-label={DIAS_SEMANA_LARGO[i]} />{d}</label>{/each}
            </div></div>
        {:else if patron === 'cada_n_dias'}
          <div class="cols-2"><Campo etiqueta="Se toma cada… días" tipo="numero" bind:valor={cadaNDias} min={2} step={1} />
            <Campo etiqueta="Primer día de toma" tipo="fecha" bind:valor={fechaAncla} ayuda="Si lo dejas vacío se mantiene la fase de la versión anterior; en la primera pauta es obligatorio." /></div>
        {:else if patron === 'ciclo'}
          <div class="cols-3"><Campo etiqueta="Días seguidos de toma" tipo="numero" bind:valor={cicloOn} min={1} step={1} />
            <Campo etiqueta="Días de descanso" tipo="numero" bind:valor={cicloOff} min={0} step={1} />
            <Campo etiqueta="Primer día del ciclo" tipo="fecha" bind:valor={fechaAncla} /></div>
        {/if}
      </div>
      <div>
        {#if patron !== 'si_precisa'}
          <div class="campo"><span style="font-weight:600;font-size:.9rem">{emblistable ? 'Dosis en cada momento (unidades: comprimidos, cápsulas…)' : 'Cantidad en cada momento (sobres, inhalaciones…)'}</span>
            <div class="dosis-grid">
              {#each activos as m (m.id)}
                <div class="celda"><strong>{m.nombre}</strong>{#if m.hora}<span class="suave pequeno">{m.hora}</span>{/if}
                  <select aria-label="Dosis en {m.nombre}" value={dosis[m.id] ?? 0} onchange={(e) => (dosis[m.id] = Number(e.currentTarget.value))}>
                    {#each opcionesDosis(dosis[m.id] ?? 0) as o (o.valor)}<option value={o.valor}>{o.texto}</option>{/each}
                  </select></div>
              {/each}
            </div>
            <span class="ayuda">Como máximo {maxUnidadesPorToma} unidades en cada toma.</span></div>
        {:else}<Aviso tipo="info">Esta medicación no se prepara en el blíster: sale en la etiqueta y en la hoja del paciente como «si precisa», con las instrucciones que escribas.</Aviso>{/if}
      </div>
    </div>

    {#if avisos.length}{#each avisos as a}<Aviso tipo="atencion">{a}</Aviso>{/each}{/if}
    {#if errorRegla}<Aviso tipo="bloqueo" titulo="No se puede guardar todavía">{errorRegla}</Aviso>{/if}

    <Campo etiqueta="Instrucciones para la toma" tipo="area" filas={2} bind:valor={instrucciones} maxlength={500}
      ayuda={patron === 'si_precisa' ? 'Se imprimen en la etiqueta y en la hoja del paciente. Cuánto, cada cuánto y el máximo al día.'
        : emblistable ? 'Se imprimen en la hoja del paciente, junto al medicamento, tal como las escribas. Ejemplo: «con el desayuno».'
        : 'Se imprimen en la etiqueta y en la hoja del paciente, tal como las escribas. Ejemplo: «sobres, disueltos en medio vaso de agua».'} />
    {#each explica?.avisos ?? [] as a}<div data-prueba="aviso-hoja"><Aviso tipo="atencion" titulo="Le faltará a la hoja">{a}</Aviso></div>{/each}

    {#if vista}
      <div class="seccion"><h3>Así quedaría la próxima semana</h3>
        <div style="overflow:auto"><table class="vista-semanal" aria-label="Vista previa de la semana">
          <thead><tr><th></th>{#each vista.dias as d}<th>{diaCorto(d)} {Number(d.slice(8))}{#if vigenteHasta && d > vigenteHasta}<br /><span class="suave" data-prueba="dia-sin-pauta">ya no</span>{/if}</th>{/each}</tr></thead>
          <tbody>
            {#each activos.filter(m => (dosis[m.id] ?? 0) > 0) as m (m.id)}
              <tr><td class="rot">{m.nombre}</td>
                {#each vista.dias as d}{@const t = vista.tomas.find(x => x.fecha === d && x.momentoId === m.id)}<td class:toma={!!t}>{t ? unidades(t.unidades) : ''}</td>{/each}</tr>
            {/each}
          </tbody></table></div>
        <p class="suave pequeno">Los huecos en blanco son días sin toma. Revisa que coincide con lo que indica el médico.</p>
      </div>
    {/if}

    <div class="cols-2">
      <Campo etiqueta="¿De dónde sale esta pauta?" tipo="seleccion" bind:valor={origen} opciones={Object.entries(ORIGENES).map(([valor, texto]) => ({ valor, texto }))} />
      <Campo etiqueta="Detalle del origen" bind:valor={origenDetalle} ayuda="Nº de receta, fecha del informe, nombre del médico…" />
    </div>
  {/if}
  {#snippet pie()}
    {#if error}
      <div style="flex:1" role="alert" data-prueba="error-pauta">
        <strong class="error-texto">No se ha guardado: {error}</strong>
        {#if ofrecerCorreccion}<div class="pequeno">Si la pauta del {fecha(vigenteDesde)} era un error, corrígela; si el cambio es nuevo, elige un día posterior en «Vale desde».
          <button class="btn mini" type="button" onclick={() => { correccion = true; ofrecerCorreccion = false; error = null; }} data-prueba="corregir-hoy">{esHoy ? 'Corregir un error de hoy' : 'Corregir un error de esa fecha'}</button></div>{/if}
      </div>
    {/if}
    <button class="btn" onclick={oncancelar}>Cancelar</button>
    <button class="btn principal" onclick={guardar} disabled={ocupado || calculando || !!errorRegla}>{calculando ? 'Comprobando…' : 'Guardar pauta'}</button>
  {/snippet}
</Dialogo>
