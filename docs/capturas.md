# Capturas de pantalla

Las pantallas que enseña el [Manual de usuario](manual/manual-usuario.md), en el orden en que aparecen. Todos los
datos son **inventados** (farmacia, titular, paciente, medicamentos y códigos): ninguno es real.

Se rehacen solas, por pantalla y desde una carpeta de datos vacía, con
[`docs/manual/capturas.mjs`](manual/capturas.mjs):

```
npm run build:interfaz && node docs/manual/capturas.mjs
```

## Primer uso: clave de recuperación

![Clave de recuperación](manual/img/clave.png)

Paso 6 del primer uso: la clave de recuperación, que se muestra una sola vez y es la única forma de abrir los datos si se olvida la contraseña.

## Alta de paciente: origen

![Origen del paciente](manual/img/paciente-origen.png)

Diálogo «Nuevo paciente», apartado «Origen del paciente»: individual o de un centro (residencia, hospital…), con su tipo y habitación.

## Pauta de un tratamiento

![Editor de la pauta](manual/img/pauta.png)

Editor de la pauta: qué días y cuántas unidades en cada momento, con la tabla «Así quedaría la próxima semana» para comprobarla antes de guardar.

## Documentos del paciente

![Documentos del paciente](manual/img/documentos.png)

Pestaña «Documentos» de la ficha: consentimientos pendientes, los «necesario para validar» y los botones «Preparar para firmar» y «Gestionado sin firma».

## Entrada de cajas

![Entrada de cajas](manual/img/cajas.png)

Pantalla «Cajas»: de quién es la caja, campo del lector de DataMatrix y, a la derecha, la cobertura del paciente y las entradas de hoy.

## Validar el blíster

![Paso de validación](manual/img/validar.png)

Paso «Validar» de la preparación: resumen del blíster, mapa para comparar con el blíster real y cómo es cada comprimido.

## Etiqueta e impresión

![Etiqueta del blíster](manual/img/etiqueta.png)

Tras validar: pestañas «Etiqueta» y «Hoja del paciente», «Guardar como PDF», «Imprimir», modo de impresión y vista previa de la etiqueta.

## Ajustes → Copias de seguridad

![Copias de seguridad](manual/img/ajustes-copias.png)

Estado de las copias («Copias al día»), carpeta elegida, «Crear copia ahora» y lista de copias con «Restaurar…» (la ruta `D:\Copias SPD` es ilustrativa).

## Ajustes → Actualizaciones

![Actualizaciones](manual/img/ajustes-actualizaciones.png)

Versión instalada, búsqueda de actualizaciones (siempre pregunta antes) y cómo volver a una versión anterior. *Esta captura sigue siendo de la versión 0.1.0: sin Tauri, el servidor de desarrollo no implementa el actualizador y la pantalla no llega a cargar.*

## Ajustes → Acerca de

![Acerca de SPD](manual/img/ajustes-acerca.png)

Versión, desarrollador, carpeta de datos, aviso legal y licencia de uso freeware (la ruta de datos es la típica de Windows, ilustrativa).
