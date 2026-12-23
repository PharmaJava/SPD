<script lang="ts">
  import { spd } from '../../api.ts';
  import { constantes } from '../../lib/dominio.ts';
  import type { BlisterAfectadoDto, PacienteDto, TratamientoDto, EstadoConsentimientosDto, ContactoDto, MomentoTomaDto, CentroDto } from '../../../servicios/api.ts';
  import Aviso from '../../componentes/Aviso.svelte';
  import BlisteresAfectados from '../../componentes/BlisteresAfectados.svelte';
  import Cobertura from '../../componentes/Cobertura.svelte';
  import { ir } from '../../router.ts';
  import { fecha, hoyIso } from '../../lib/formato.ts';
  import RevisionHecha from './RevisionHecha.svelte';
  import { CONTACTO_TIPOS, pautaTerminada, sinCaja as faltaCaja, sinPauta as faltaPauta } from './constantes.ts';

  let { paciente, tratamientos, consent, contactos, momentos, centros, afectados, irA, puedeRevisar, alcambiar }: {
    puedeRevisar: boolean; alcambiar: () => void;
    paciente: PacienteDto; tratamientos: TratamientoDto[]; consent: EstadoConsentimientosDto | null; contactos: ContactoDto[]; momentos: MomentoTomaDto[]; centros: CentroDto[];
    /** Blísteres hechos que no coinciden con el tratamiento de hoy (`null`: no se ha podido comprobar). */
    afectados: BlisterAfectadoDto[] | null; irA: (p: string) => void;
  } = $props();
  let revisando = $state(false);
  const revisionVencida = $derived((paciente.estado === 'activo' || paciente.estado === 'pausado') && !!paciente.proximaRevision && paciente.proximaRevision <= hoyIso());
  let titulos = $state<Record<string, string>>({});
  $effect(() => { spd.listarPlantillasDocumento().then(r => { if (r.ok) titulos = Object.fromEntries(r.datos.map(p => [p.codigo, p.titulo])); }); });
  const tit = (l: string[]) => l.map(c => titulos[c] ?? c.replace(/_/g, ' ')).join(', ');
  const activos = $derived(tratamientos.filter(t => !t.finalizadoEn));
  const sinPauta = $derived(activos.filter(faltaPauta));
  const terminadas = $derived(activos.filter(pautaTerminada));
  const sinAspecto = $derived(activos.filter(t => t.emblistable && t.medicamento && t.medicamento.descripcionEstado !== 'confirmada'));
  const sinCaja = $derived(activos.filter(faltaCaja));
</script>

<div class="rejilla" style="grid-template-columns: 2fr 1fr; align-items:start">
  <div>
    <section class="seccion">
      <h2>Qué hay que hacer</h2>
      {#if afectados}
        <BlisteresAfectados lista={afectados}>{#snippet acciones()}<button class="btn" type="button" onclick={() => irA('blisteres')} data-prueba="ir-a-afectado">Ir a sus blísteres</button>{/snippet}</BlisteresAfectados>
      {:else}<Aviso tipo="atencion" titulo="Sin comprobar">No se ha podido comprobar si los blísteres ya hechos coinciden con el tratamiento de hoy. Vuelve a abrir la ficha.</Aviso>{/if}
      {#if consent && !consent.completo}
        <Aviso tipo={consent.exigido ? 'atencion' : 'info'} titulo={consent.exigido ? 'Faltan consentimientos' : 'Consentimientos pendientes (la farmacia no los exige para validar)'}>{#if consent.faltan.length}Sin firmar: {tit(consent.faltan)}. {/if}{#if consent.desactualizados.length}Desactualizados: {tit(consent.desactualizados)}. {/if}{#if consent.revocados.length}Revocados: {tit(consent.revocados)}. {/if}
          <button class="btn enlace" onclick={() => irA('documentos')}>Ir a documentos</button></Aviso>
      {/if}
      {#if !activos.length}<Aviso tipo="info" titulo="Sin tratamientos">Añade los medicamentos que toma. <button class="btn enlace" onclick={() => irA('tratamiento')}>Ir a tratamiento</button></Aviso>{/if}
      {#each sinPauta as t}<Aviso tipo="atencion" titulo="Sin pauta">{t.principioActivo} no tiene pauta. <button class="btn enlace" onclick={() => irA('tratamiento')}>Definirla</button></Aviso>{/each}
      {#each terminadas as t}<Aviso tipo="atencion" titulo="Pauta terminada">La pauta de {t.principioActivo} {t.finPauta?.texto}: ya no entra en más blísteres. <button class="btn enlace" onclick={() => irA('tratamiento')}>Finalizarlo o poner otra pauta</button></Aviso>{/each}
      {#each sinAspecto as t}<Aviso tipo="atencion" titulo="Aspecto sin confirmar">{t.medicamento?.nombre}: hay que confirmar cómo es el medicamento antes de preparar.</Aviso>{/each}
      {#each sinCaja as t}<Aviso tipo="atencion" titulo="Sin cajas">No hay unidades de {t.principioActivo} para cubrir la pauta. <button class="btn enlace" onclick={() => ir('cajas/' + paciente.id)}>Registrar cajas</button></Aviso>{/each}
      {#if revisionVencida}<Aviso tipo="info" titulo="Toca revisar el tratamiento">Le tocaba el {fecha(paciente.proximaRevision)}.{#if puedeRevisar} <button class="btn enlace" onclick={() => (revisando = true)} data-prueba="revision-hecha-aviso">Revisión hecha</button>{:else} La da por hecha un farmacéutico o el titular.{/if}</Aviso>{/if}
      {#if paciente.estado === 'activo' && (consent?.completo || consent?.exigido === false) && activos.length && afectados?.length === 0 && !sinPauta.length && !terminadas.length && !sinAspecto.length && !sinCaja.length}
        <Aviso tipo="ok" titulo="Todo en orden">Se puede preparar.</Aviso>
      {/if}
      <div class="fila" style="margin-top:.8rem">
        <button class="btn principal grande" onclick={() => ir('preparar/' + paciente.id)}>Preparar blíster</button>
        <button class="btn grande" onclick={() => ir('cajas/' + paciente.id)}>Entrada de cajas</button>
      </div>
    </section>

    <section class="seccion">
      <h2>Tratamientos en curso</h2>
      {#if !activos.length}<p class="suave">Ninguno todavía.</p>{:else}
        <table class="tabla"><thead><tr><th>Medicamento</th><th>Pauta</th><th>Cobertura</th></tr></thead><tbody>
          {#each activos as t (t.id)}
            <tr><td class="negrita">{t.principioActivo} <span class="suave" style="font-weight:400">{t.dosisTexto ?? ''}</span></td>
              <td>{#if !t.emblistable}<span class="etiqueta info">Va aparte</span> {/if}{t.pautas.length || t.emblistable ? t.pautaVigenteTexto : ''}{#if t.instruccionesVigentes}<br /><span class="suave pequeno">{t.instruccionesVigentes}</span>{/if}</td><td>{#if !t.emblistable}—{:else if t.finPauta?.cubierta}<span class="etiqueta ok">Hasta el final</span>{:else}<Cobertura dias={t.coberturaDias} />{/if}</td></tr>
          {/each}</tbody></table>
        <button class="btn enlace" onclick={() => irA('tratamiento')}>Ver y editar tratamiento</button>
      {/if}
    </section>
  </div>
  <aside>
    <section class="tarjeta seccion">
      <h3>Datos básicos</h3>
      <dl class="par">
        <dt>Nacimiento</dt><dd>{fecha(paciente.fechaNacimiento)}</dd>
        <dt>Teléfono</dt><dd>{paciente.telefono ?? '—'}</dd>
        <dt>Origen</dt><dd>{#if paciente.centroId}{@const ce = centros.find(c => c.id === paciente.centroId)}{ce?.nombre ?? 'Centro'}{ce ? ' · ' + constantes().etiquetaTipoCentro[ce.tipo] : ''}{:else}Individual (domicilio){/if}{paciente.planta ? ' · planta ' + paciente.planta : ''}{paciente.habitacion ? ' · hab. ' + paciente.habitacion : ''}</dd>
        <dt>Próxima revisión</dt><dd>{fecha(paciente.proximaRevision)}{#if puedeRevisar && (paciente.estado === 'activo' || paciente.estado === 'pausado')}<br /><button class="btn enlace" onclick={() => (revisando = true)} data-prueba="revision-hecha">Revisión hecha</button>{/if}</dd>
        {#if paciente.letraGrande}<dt>Hoja</dt><dd>Letra grande</dd>{/if}
        {#if paciente.necesitaBraille}<dt>Braille</dt><dd>Sí</dd>{/if}
      </dl>
    </section>
    <section class="tarjeta seccion">
      <h3>Contactos</h3>
      {#if !contactos.length}<p class="suave sin-margen">Sin contactos.</p>{:else}
        {#each contactos.slice(0, 4) as c (c.id)}<div style="margin-bottom:.5rem"><strong>{c.nombre}</strong><br><span class="suave pequeno">{CONTACTO_TIPOS[c.tipo] ?? c.tipo}{c.telefono ? ' · ' + c.telefono : ''}</span></div>{/each}
      {/if}
      <button class="btn enlace" onclick={() => irA('datos')}>Ver todos</button>
    </section>
  </aside>
</div>
<RevisionHecha {paciente} bind:abierto={revisando} {alcambiar} />
