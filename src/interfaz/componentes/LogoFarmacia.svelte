<script lang="ts">
  /**
   * Logo de la farmacia para la cabecera de la tarjeta (opcional). Sólo PNG o JPEG y de tamaño limitado: lo comprueba
   * el programa por el contenido del fichero, no por su extensión. Nunca la marca del programa.
   */
  import { spd } from '../api.ts';
  import { constantes } from '../lib/dominio.ts';
  import { avisar } from './util.ts';

  let { puedeCambiar }: { puedeCambiar: boolean } = $props();
  const maxKb = Math.floor(constantes().logoMaxBytes / 1024);

  let logo = $state<string | null>(null); let cargado = $state(false); let error = $state('');
  $effect(() => { spd.obtenerLogoFarmacia().then((r) => { if (r.ok) logo = r.datos; else error = r.error; cargado = true; }); });

  async function guardar(dataUrl: string | null) {
    error = '';
    const r = await spd.guardarLogoFarmacia(dataUrl);
    if (r.ok) { logo = r.datos; avisar(dataUrl ? 'Logo guardado.' : 'Logo quitado.'); } else error = r.error;
  }
  function elegido(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const f = input.files?.[0];
    input.value = '';
    if (!f) return;
    if (f.size > constantes().logoMaxBytes) { error = `El logo ocupa ${Math.ceil(f.size / 1024)} KB: como mucho ${maxKb} KB (redúcelo antes de subirlo).`; return; }
    const lector = new FileReader();
    lector.onload = () => { if (typeof lector.result === 'string') void guardar(lector.result); };
    lector.onerror = () => { error = 'No se ha podido leer el fichero.'; };
    lector.readAsDataURL(f);
  }
</script>

<div class="apilado" data-prueba="logo-farmacia">
  <p class="suave sin-margen">Opcional. Sale en la cabecera de la etiqueta de la tarjeta. Imagen PNG o JPEG de hasta {maxKb} KB; mejor apaisada y con fondo blanco.</p>
  {#if cargado}
    {#if logo}
      <div class="marco-logo"><img src={logo} alt="Logo de la farmacia" data-prueba="logo-vista" /></div>
    {:else}<p class="suave sin-margen">Sin logo.</p>{/if}
    {#if puedeCambiar}
      <div class="fila">
        <label class="btn">Elegir imagen…<input type="file" accept="image/png,image/jpeg" onchange={elegido} class="fichero" data-prueba="logo-fichero" /></label>
        {#if logo}<button class="btn" type="button" onclick={() => guardar(null)} data-prueba="quitar-logo">Quitar el logo</button>{/if}
      </div>
    {:else}<p class="suave pequeno sin-margen">Sólo el titular puede cambiar el logo.</p>{/if}
  {/if}
  {#if error}<div class="error-texto" role="alert">{error}</div>{/if}
</div>

<style>
  .marco-logo { border: 1px dashed var(--borde); padding: .5rem; width: fit-content; background: #fff; }
  .marco-logo img { max-width: 60mm; max-height: 25mm; display: block; }
  .fichero { position: absolute; width: 1px; height: 1px; opacity: 0; }
  label.btn { position: relative; cursor: pointer; }
</style>
