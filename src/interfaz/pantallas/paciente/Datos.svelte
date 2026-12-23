<script lang="ts">
  import type { PacienteDto, CentroDto, SaludDatoDto, ContactoDto } from '../../../servicios/api.ts';
  import FormPaciente from './FormPaciente.svelte';
  import Salud from './Salud.svelte';
  import Contactos from './Contactos.svelte';
  import Situacion from './Situacion.svelte';

  let { paciente, centros, salud, contactos, alcambiar }: { paciente: PacienteDto; centros: CentroDto[]; salud: SaludDatoDto[]; contactos: ContactoDto[]; alcambiar: () => void } = $props();
</script>

<section class="seccion"><h2>Datos del paciente</h2>
  <div class="tarjeta">{#key paciente.id + ':' + paciente.altaEn}<FormPaciente inicial={paciente} {centros} onguardado={alcambiar} />{/key}</div>
</section>
<div class="tarjeta seccion"><Salud pacienteId={paciente.id} {salud} {alcambiar} /></div>
<div class="tarjeta seccion"><Contactos pacienteId={paciente.id} {contactos} {alcambiar} /></div>
<Situacion {paciente} {alcambiar} />
