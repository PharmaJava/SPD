<script lang="ts">
  /** Cobertura de cajas (días) con icono + texto + color: nunca sólo el color. Umbrales: los de `coberturaVista`. */
  import Icono from './Icono.svelte';
  import { coberturaVista } from './util.ts';
  let { dias }: { dias: number | null | undefined } = $props();
  const c = $derived(coberturaVista(dias));
  const icono = $derived(c.clase === 'cobertura-nula' ? 'bloqueo' : c.clase === 'cobertura-baja' ? 'alerta' : c.clase === 'cobertura-ok' ? 'ok' : '');
  const explicacion = $derived(c.clase === 'cobertura-nula' ? 'No hay cajas para cubrir la pauta: registra cajas antes de preparar.'
    : c.clase === 'cobertura-baja' ? 'Quedan pocas unidades: conviene pedir o registrar más cajas.'
    : c.clase === 'cobertura-ok' ? 'Días que cubren las cajas en uso.' : 'Sin tratamientos que ir al blíster.');
</script>
<span class="cobertura-vista {c.clase}" title={explicacion}>{#if icono}<Icono n={icono} tam={15} />{/if}{c.texto}<span class="solo-lectores">. {explicacion}</span></span>
