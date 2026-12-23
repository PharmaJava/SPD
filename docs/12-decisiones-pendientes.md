# 12. Decisiones

## Tomadas (28-oct-2026)

| # | Decisión | Consecuencia |
|---|---|---|
| 1 | **Se regala; licencia freeware** (gratis, redistribuible sin modificar, no vendible). Ver `LICENSE.txt` | Sin soporte ni garantía obligatorios; el texto legal hay que revisarlo con un abogado. Una farmacia es responsable de sus propios datos, no el autor |
| 2 | Interfaz: la elige el desarrollador, **bonita y sencilla** → Svelte 5 (doc 13) | |
| 3 | **Contraseña al arrancar**, configurable en el primer uso, con **clave de recuperación exportable** (texto para imprimir y URI de app de autenticación) | Doc 10 §10.1 |
| 4 | Lector e impresora: **adaptables** | Lector serie o teclado con separador configurable; impresoras por driver con perfil y calibración |
| 5 | **Ámbito nacional** (sin requisitos de una comunidad concreta) | Doc 08 |
| 12 | **DataMatrix opcional; lote y caducidad OBLIGATORIOS** en cada caja | Esquema con CHECK; `validarEntradaEnvase()` |

| 6 | **Sólo un farmacéutico (o el titular) valida** un SPD; el técnico puede preparar. El farmacéutico puede validar lo que él mismo ha preparado, con registro | Doc 03; `puedeValidar()` |
| 7 | **Validez estándar 14 días; opción de hasta 30** (no recomendada por los documentos de referencia), apagada por defecto, con justificación por preparación y marcada como desviación | `src-tauri/dominio/src/caducidad_spd.rs`; doc 03 y 08 |
| 8 | **Momentos de toma:** los define el farmacéutico en el primer uso (plantilla de partida editable) | Sin valores sembrados en la base |
| 9 | **Conservación tras la baja: 2 años** | A confirmar con abogado (doc 08) |
| 10 | **No se admiten cajas que traiga el paciente** | Eliminado `procedencia` del modelo |
| 13 | **Criterio estricto de «14 días»** (29-oct-2026, a raíz de un fallo reportado por un tester clínico): el SPD cubre como máximo 14 días **naturales contando el día de la preparación como el primero**. Preparado el día D con validez 14, el último día válido es **D+13**; un periodo de 15 días con validez 14 **bloquea** (`PERIODO_NO_CABE`), también si empieza el mismo día. Preparar un día antes de empezar y cubrir 14 días ya no cabe: o se prepara el mismo día, o el periodo es de 13. La misma cuenta vale para la validez ampliada (30 días → D+29) | `calcularCaducidadSpd()`; el mensaje de bloqueo lo explica; `src-tauri/dominio/src/pruebas/correcciones_tester.rs` (antes `tests/correcciones-tester.test.ts`) |
| 11 | **El instalador se distribuye desde las *releases* de GitHub** de tu repositorio | Ver doc 14 |
| 14 | **Sin marca de «borrador» en los documentos** (3-nov-2026): se quita el banner de la pantalla de documentos y la marca del documento impreso/PDF (`esBorrador` desaparece del contrato). La cautela «son borradores para revisar con un abogado» queda **sólo** en Ajustes → Acerca de (aviso legal), el README y el manual | El papel que firma el paciente es solo el texto del documento. Sigue pendiente la revisión jurídica (B) |
| 15 | **Consentimientos opcionales** (3-nov-2026): ajuste «Exigir consentimientos firmados para validar», **activado por defecto**; solo el titular lo cambia, con motivo, auditado | Desactivado, lo pendiente es información y no bloquea. **La farmacia asume la responsabilidad** de gestionarlos fuera del programa. Rol, alergia, caducidad y alertas de calidad siguen bloqueando. Doc 09 §9.4 |
| 16 | **«Gestionado sin firma individual»** (3-nov-2026), por paciente y masivo por centro («Aceptar todo»): registro con origen propio, motivo obligatorio, usuario y fecha; solo titular/farmacéutico; revocable y auditado; **no se falsifica ni se imprime una firma** | Esquema v3 (`origen`, `motivo_gestion`, calidad `sin_firma`). **La farmacia asume la responsabilidad** de ese consentimiento (p. ej. recogido por la residencia). Doc 09 §9.5 |
| 17 | **Notificaciones** (3-nov-2026): tostadas que se cierran con un clic (error/atención a los 10 s si no hay ratón encima, idénticas agrupadas, «Cerrar todas»); avisos de «Hoy» con «Marcar como visto»/«Quitar»; los de **seguridad nunca se ocultan**; solo se recuerdan tipos de avisos generales, jamás nombres | `src/interfaz/lib/reglas-avisos.ts`. El asistente de preparar muestra una vez el problema que antes salía en varias cajas rojas |
| 18 | **Contraseña de arranque y PIN opcionales** (4-nov-2026): la contraseña sigue siendo la opción recomendada y por defecto, pero se puede trabajar «sin contraseña de arranque» (clave de datos envuelta con Windows/DPAPI, ligada al usuario de Windows) y se puede desactivar el PIN y/o pedir usuario al arrancar. Sólo el titular, con motivo, aviso y casilla de confirmación; todo auditado | **No protege frente a quien use la sesión de Windows.** Las copias hechas sin contraseña sólo se abren en el mismo usuario/equipo; en otro, con la clave de recuperación. Sin contraseña → con contraseña **rota** la clave de datos (clave de recuperación nueva). Con PIN activado siempre se elige usuario al arrancar. Validar exige elegir farmacéutico/titular también sin PIN. En la 2.0 el almacén es DPAPI y se prueba de verdad en la CI de Windows (en la 1.x no se llegó a probar con `safeStorage` real). Doc 10 §10.1.bis, §10.2 | `src-tauri/src/pruebas_acceso.rs`, `src-tauri/servicios/src/pruebas/almacen.rs` (antes `tests/acceso-sin-contrasena.test.ts`) |
| 19 | **Modos de impresión de la etiqueta** (4-nov-2026): rollo (A), folio con hoja de etiquetas con primera libre (B) y ajustable con escala 25–200 % y desplazamiento (C). Guardado por farmacia (Ajustes → Impresoras) y rápido en la vista previa; el PDF es exactamente la misma página | Una etiqueta que no cabe en el espacio elegido **no se recorta: no se imprime**. Las plantillas de hoja son valores de partida editables. Doc 07 §7.6; `src-tauri/dominio/src/etiquetas_hoja.rs`; `src-tauri/dominio/src/pruebas/etiquetas_hoja.rs` (antes `tests/etiquetas-hoja.test.ts`) |
| 20 | **«Hoy» empieza por «A quién le toca»** (22-dic-2026): los pacientes ordenados por el último día que cubre su blíster; avisos iguales en una línea con «Ver cuáles» | `src-tauri/dominio/src/agenda.rs`. Aviso con 7 días. Un blíster hecho sin entregar cuenta para la fecha, pero se dice que está sin entregar |
| 21 | **Primer día propuesto: el siguiente al último blíster** (22-dic-2026), en lugar de «el próximo lunes» | Lo calcula el servicio (`sugerirInicio`); se puede cambiar y se avisa si quedan días sin blíster |
| 22 | **Una caja leída entera se guarda sola** (23-dic-2026) sólo si es de un tratamiento del paciente y no hay ningún bloqueo ni aviso | Antes hacía falta un Intro por caja y al escanear seguido se perdían. Con cualquier duda espera a una persona, y la siguiente lectura no pisa la pendiente |
| 23 | **El lector no pulsa botones** (23-dic-2026): una ráfaga de teclas con Intro fuera de un campo se trata como una lectura | `src/interfaz/lib/lector.ts`. Antes, el Intro del lector daba por puesto un alvéolo aunque la caja fuera de otro paciente |
| 24 | **«Por medicamento» es el modo de llenado de partida** (23-dic-2026) | Quien ya eligió uno en su equipo lo conserva |
| 25 | **La medida de la sala vale dos horas** (23-dic-2026): se repite la última que ha escrito una persona, con su hora a la vista | No es un valor por defecto: sin una medida anterior el campo está vacío y es obligatorio. Vive en memoria y se borra al bloquear |
| 26 | **La nota del farmacéutico es interna** si el medicamento va en el blíster: se ve al preparar y en la hoja de trabajo, no en la hoja del paciente. La de lo que va aparte sí se imprime. Lo que tiene que leer el paciente va en «Instrucciones para la toma» | A confirmar por Antonio. Doc 07 §7.1 |
| 27 | **Un blíster que no coincide con el tratamiento de hoy se señala hasta que se arregla**, sin guardar nada: se calcula comparándolo. No se registra «di instrucciones al paciente» (haría falta una tabla) | A confirmar por Antonio. Doc 04 §4.6 |

## Pendientes

| # | Pregunta |
|---|---|
| B | Confirmar con abogado/Colegio: la validez de 30 días, los 2 años de conservación y la licencia, y **la revisión de los textos de consentimiento** (ya sin marca de borrador en pantalla; la cautela está en el aviso legal) |
| E | Confirmar con abogado: el valor de **«gestionado sin firma individual»** (consentimiento recogido por un centro) y la **responsabilidad de la farmacia** al no exigir consentimientos |
| C | Instalador sin firma de código: avisos de SmartScreen (doc 14) |
| D | ¿El repo debe ser público para publicar releases? (doc 14) |
