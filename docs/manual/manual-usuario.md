# SPD · Manual de usuario

Guía rápida para el personal de la farmacia. Versión 2.5 · Programa gratuito para Windows.

> **Importante.** SPD organiza, registra e imprime. **No decide dosis ni tratamientos** y no sustituye al farmacéutico ni a la ficha técnica. La farmacia es responsable de comprobar cada preparación y de los datos de sus pacientes.

## 1. Instalar el programa

1. Descarga la última versión desde **https://github.com/PharmaJava/SPD/releases/latest** (fichero `SPD-Instalador-Windows.exe`).
2. Ábrelo. Como el programa **todavía no está firmado digitalmente**, Windows puede mostrar el aviso azul *«Windows protegió su PC»* (SmartScreen). No es un virus: pulsa **Más información** y después **Ejecutar de todas formas**.
3. Acepta la licencia y sigue el instalador. Al terminar, abre **SPD** desde el escritorio o el menú Inicio.

Junto a cada versión se publica su suma de comprobación (SHA-256) por si quieres verificar el fichero descargado.

**Si ya usabas la versión 1.x**: la 2.0 es un programa renovado que **no trae los datos de la 1.x**; empieza vacía y se instala aparte, sin tocar la 1.x. La 1.x no se actualiza sola a la 2.0: hay que descargarla e instalarla a mano. Da de alta de nuevo farmacia, usuarios y pacientes en la 2.0 y **no desinstales la 1.x hasta haberlo hecho**.

## 2. Primer uso: contraseña y clave de recuperación

La primera vez, SPD te guía en siete pasos: bienvenida, datos de la farmacia, datos del titular, **contraseña**, momentos de toma (desayuno, comida, cena…), **clave de recuperación** y final.

- **Contraseña de la farmacia** (mínimo 10 caracteres): protege todos los datos de los pacientes. Elige una frase larga que recuerdes. Se pide al abrir el programa.
- Cada persona del equipo entra además con su **usuario y un PIN** (Ajustes → Usuarios).
- **Clave de recuperación**: se muestra **una sola vez**. Es la **única forma de recuperar los datos** si olvidas la contraseña. **Imprímela y guárdala fuera del ordenador** (caja fuerte, sobre cerrado). Sin contraseña y sin clave, los datos no se pueden abrir: nadie puede ayudarte.

![Clave de recuperación: se muestra una sola vez](img/clave.png)

**¿Contraseña obligatoria?** No: la casilla **«Proteger con contraseña (recomendado)»** viene marcada. Si la desmarcas, SPD abre sin pedir nada, con tu usuario de Windows. Los datos siguen cifrados en el disco, pero **cualquier persona que abra Windows con tu usuario podrá abrir SPD y ver los datos de los pacientes**. Seguirás teniendo clave de recuperación. Puedes cambiarlo después en **Ajustes → Seguridad** (solo el titular, con un motivo; antes se hace una copia de seguridad). Si usas SPD en otro equipo o con otro usuario de Windows, hará falta la clave de recuperación.

**PIN y usuarios**: en **Ajustes → Seguridad → PIN y usuarios** el titular puede dejar de pedir el PIN y/o que se elija usuario al arrancar. Aunque no haya PIN, **para validar un blíster hay que elegir a un farmacéutico o al titular y confirmarlo**; la validación queda a su nombre.

Si olvidas la contraseña: en la pantalla de entrada pulsa **«He perdido la contraseña»** y escribe la clave de recuperación.

## 3. La pantalla «Hoy»

Es lo primero que se ve al entrar. De arriba abajo:

- Dos accesos directos: **Entrada de cajas** y **Preparar un blíster**.
- Si hay algo que **impide trabajar** o que afecta a la seguridad (un blíster ya hecho que no coincide con el tratamiento de hoy, una alerta de calidad, una caja caducada, las copias sin carpeta), sale lo primero y no se puede ocultar.
- **A quién le toca**: los pacientes por orden de urgencia, con el último día que cubre su blíster. En **Esta semana** están los que ya no tienen y los que se quedan sin él en 7 días; en **Primer blíster**, los que aún no han empezado; en **Más adelante**, el resto. Los de una misma residencia salen juntos, con **Preparar el centro**. Si las cajas no le llegan, lo dice en la misma línea.
- **A medias**: los blísteres por terminar de llenar, por validar y listos para entregar. El botón de cada uno abre **ese** blíster en el paso que toca.
- **Qué cajas pedir**, en resumen.
- **Conviene revisar**: el resto de avisos. Los que son iguales para varios pacientes se juntan en una línea («4 pacientes sin el consentimiento registrado»); **Ver cuáles** los enseña uno a uno.

Mientras no haya pacientes, **Hoy** enseña los **primeros pasos** (copias, medicamentos, primer paciente, cajas) con un botón para cada uno.

**Atajos de teclado**: **/** o **Ctrl+K** buscan un paciente, un medicamento o un lote; **Alt+1** … **Alt+7** van a cada sección del menú; **F1** enseña la lista completa (también en «Atajos de teclado», abajo a la izquierda).

![Pantalla Hoy con blísteres en curso](img/hoy.png)

## 4. Dar de alta a un paciente

Menú **Pacientes → Nuevo paciente**. Obligatorios: nombre y primer apellido. Rellena fecha de nacimiento, DNI/NIE, tarjeta sanitaria y contacto, y revisa las alergias y datos de salud. Sin el DNI/NIE no se puede registrar la firma de los consentimientos (punto 9).

En **«Origen del paciente»** elige:

- **Individual**: vive en su domicilio.
- **Un centro** (residencia, hospital…): escribe el nombre del centro (si ya existe, se reutiliza), su tipo y la habitación o planta. Así puedes filtrar luego a todos los pacientes de una residencia.

![Origen del paciente: individual o centro](img/paciente-origen.png)

Tras crearlo verás su ficha, con avisos de lo que falta («Qué hay que hacer»): consentimientos, tratamientos…

### Pausa, baja y vuelta

En **Datos** se cambia la situación del paciente (activo, en pausa, baja o fallecido), con su motivo. **Volver a activar** lo devuelve al servicio con su historial. Antes de prepararle nada, repasa el tratamiento y las cajas: pueden haber cambiado mientras estaba fuera. Cuando hagas la revisión del tratamiento, pulsa **Revisión hecha** para que quede anotada con tu nombre.

## 5. Medicamentos y pauta

- En **Medicamentos** puedes buscar un medicamento en la **AEMPS (CIMA)** por su código nacional. A CIMA solo viaja el código nacional o el nombre del medicamento, **nunca datos de pacientes**. Lo que viene de CIMA se muestra con su fuente y **tú lo confirmas o lo corriges**. El aspecto del comprimido figura «por completar» hasta que un farmacéutico lo confirma.
- En la ficha del paciente, pestaña **Tratamiento → Nuevo tratamiento**: escribe el código nacional, si lo tienes (si ya está en Medicamentos, propone el principio activo; si no está, puedes añadirlo ahí mismo sin perder lo escrito), el principio activo y la dosis, y después la **pauta**: qué días (todos, algunos, cada N días, ciclos, «solo si precisa») y cuántas unidades en cada momento del día. La tabla «Así quedaría la próxima semana» te permite comprobarlo antes de guardar.
- Indica **de dónde sale la pauta** (receta, informe…): queda registrado. **Las dosis las introduce o confirma un farmacéutico**; el programa no las inventa.
- Si cambia la pauta, no se borra la anterior: se guarda una nueva versión con quién y cuándo.
- **Hasta el día** (opcional): para un tratamiento con fin, como un antibiótico. Puedes escribir la fecha o pulsar **7, 10 o 14 días** (el primero cuenta). Después deja de entrar en el blíster. El tratamiento no se finaliza solo: la ficha dice «La pauta terminó el…» y te deja finalizarlo o ponerle otra pauta.
- **Instrucciones para la toma**: se imprimen en la **hoja del paciente**, junto al medicamento, tal como las escribas.
- **Nota del farmacéutico**: la ve quien prepara (Revisar, Llenar y hoja de trabajo). Si el medicamento va en el blíster es **interna** y no sale en la hoja del paciente; si va aparte, sí sale en la etiqueta y en la hoja.
- Lo que **va aparte** (sobres, inhaladores…) también puede tener pauta. No entra en el blíster ni se calculan sus cajas: sale en la etiqueta y en la hoja, en «Administrar aparte». Si no tiene ni pauta ni nota, el programa avisa al preparar de que la hoja no dirá cómo se toma.

### Si cambias el tratamiento con blísteres ya hechos

Al cambiar una pauta, añadir un medicamento o finalizarlo, el programa dice qué blísteres ya hechos no coinciden y qué días. **Pulsar «Entendido» no lo da por resuelto**: el blíster sigue señalado en el **Resumen** de la ficha y en **Blísteres** hasta que lo corrijas, lo anules o pase su último día.

- Si el blíster **no ha empezado**: pulsa **Corregir**.
- Si **ya ha empezado**: no se puede corregir. Da instrucciones al paciente, o anúlalo y prepara otro desde hoy.

![Editor de la pauta](img/pauta.png)

### Alergias por grupo (código ATC)

Una alergia a una familia de medicamentos (por ejemplo, las penicilinas) se puede registrar además contra un **grupo ATC**:

1. En la ficha del paciente → **Datos → Salud**, edita o añade la alergia y escribe el **código del grupo** (por ejemplo `J01C`). El nombre del grupo lo escribes tú o, con **«Buscar el nombre que dio CIMA»**, se toma del que CIMA dio para algún medicamento ya guardado; queda anotado de dónde sale. El programa no tiene una lista propia de grupos.
2. En **Medicamentos**, cada ficha tiene un apartado **Código ATC**. Al consultar CIMA, si CIMA lo da, aparece **«Usar el ATC de CIMA»**; también se puede escribir a mano. Queda **«sin confirmar»** hasta que un farmacéutico (o el titular) pulsa **«Confirmar ATC»**. Si se cambia, hay que volver a confirmarlo.
3. Al preparar, si un medicamento del blíster tiene el ATC **confirmado** dentro del grupo de una alergia, sale como **posible alergia** y bloquea la validación hasta que el farmacéutico la revise, igual que la alergia por nombre. Si el paciente tiene alergias por grupo y algún medicamento **no** tiene el ATC confirmado, sale el aviso **«No se puede comprobar…»**, que no se puede ocultar: compruébalo tú y confirma el ATC en su ficha.

## 6. Registrar las cajas

Cada caja que entra se registra en **Cajas** (o desde la ficha del paciente → *Entrada de cajas*):

1. Elige **de quién es la caja** (y, si quieres, a qué tratamiento va).
2. **Escanea el DataMatrix** de la caja con el lector (el cursor ya está en el campo). Si no tienes lector, escribe el código nacional y pulsa Intro.
3. Si el lector lee la caja entera, es de uno de sus tratamientos y no hay ningún aviso, **se guarda sola**: puedes pasar una caja tras otra sin tocar el teclado. Con cualquier duda (no es de ningún tratamiento suyo, caduca pronto, parece repetida…) el programa **espera**: comprueba y pulsa **Guardar la caja**, o **Descartar**. Mientras esa caja está pendiente, la siguiente no la sustituye.
4. El **lote** y la **caducidad** son **obligatorios**. Si el lector no los trae, escríbelos desde la caja y guarda. A la derecha ves la **cobertura**: cuántos días cubre ya lo registrado. Si no cubre el periodo, el programa te avisa antes de preparar.

Ante la duda (código ambiguo, lote ilegible) el programa **bloquea y pregunta**: nunca adivina un lote.

![Entrada de cajas](img/cajas.png)

### Si el lector no lee el código: el texto con paréntesis

Debajo del DataMatrix la caja trae el mismo contenido en texto, por ejemplo `(01)08470006543214(17)281231(10)MET26A(21)SERIE0001`. Puedes **escribirlo tal cual, con los paréntesis**, en el campo de escaneo de **Cajas** o de **Llenar**: los bloques pueden ir en cualquier orden y con espacios entre ellos. Se comprueba igual que el DataMatrix (dígito de control del GTIN, fecha de caducidad válida, lote y serie); si algo no cuadra, el programa dice qué y no lo usa. Sólo se aceptan los identificadores (01), (17), (10), (21), (11), (712) y (714).

### Qué cajas pedir

En **Hoy** hay un resumen **«Qué cajas pedir»** y el botón **Ver la lista**. La lista calcula, con las pautas activas y las cajas en custodia, lo que falta para los **próximos N días** (14 por defecto; se cambia en **Ajustes → Validez del SPD** y lo decide el farmacéutico):

- Una fila por medicamento (CN, unidades que faltan, unidades por caja y **cajas aproximadas**); con **Ver los pacientes** se despliega lo de cada paciente. Las cajas que caducan antes de usarse **no cuentan**.
- Lo que no se puede calcular (pautas **«si precisa»** y lo que **va aparte** del blíster) sale en **«Revisar a mano»**.
- **Imprimir** saca la lista con los pacientes; **Exportar CSV** guarda sólo CN, nombre, unidades y cajas, **sin datos de pacientes**, para el programa de gestión.

La lista **no pide nada a nadie**: revísala antes de hacer el pedido.

## 7. Preparar y validar el SPD

Desde **Hoy** (botón **Preparar** de cada paciente), el menú **Preparar** o la ficha. Arriba están siempre el **paciente y sus alergias**, los cuatro pasos y en cuál estás:

1. **Revisar**: el programa propone empezar **el día siguiente al último blíster** del paciente, para que no quede un hueco ni se solapen; puedes elegir otro día y, si deja días sin blíster, lo avisa. Comprueba consentimientos, cajas y caducidades. Arriba resume en una línea si **se puede preparar** (verde o ámbar) o **todavía no** (rojo, con cuántas cosas faltan); debajo está cada problema con su botón para resolverlo. Si falta algo, no deja continuar.
2. **Llenar**: sigue el orden de llenado e identifica cada caja leyendo su código con el lector. Una caja de otro paciente o caducada se rechaza. Se puede escanear sin pinchar antes en ningún campo: el lector nunca marca un alvéolo como puesto. La temperatura y la humedad se anotan una vez; durante dos horas los siguientes blísteres traen esa medida, con la hora a la que se anotó, y se puede cambiar.
3. **Validar**: la validación la hace **un farmacéutico (o el titular) con su propio usuario**, comparando el blíster con el mapa. Un técnico o administrativo puede preparar pero **no validar**.
4. **Etiqueta y entrega**: se enciende al validar. Desde ahí se imprime la etiqueta y la hoja del paciente y se registra quién lo recoge (punto 8).

Los iconos **?** junto a algunas palabras (validez, caducidad del SPD, condiciones de la sala…) explican en una frase qué significan.

La **caducidad del SPD es de 14 días** desde su preparación (ajustable hasta 30 solo si la farmacia lo activa en Ajustes y justifica cada uso). El programa guarda qué lote fue a qué blíster.

![Paso de validación del blíster](img/validar.png)

### Si dejas un blíster a medio llenar

Lo que vas marcando se guarda solo. Si se bloquea el programa o se apaga el equipo, el blíster sale en **Hoy → A medias** con lo que llevabas puesto («12 de 42 puestos») y el botón **Seguir**. Antes de continuar hay que **comprobarlo contra el blíster** que está en la mesa.

Si entre tanto ha cambiado la pauta o las cajas, el programa no deja seguir donde se dejó: dice qué ha cambiado, y hay que vaciar el blíster y empezar de cero.

### Llenar por medicamento

![Llenado por medicamento: se escanea la caja y se encienden sus alvéolos](img/llenar.png)

En el paso **Llenar**, encima del mapa se elige entre **Por medicamento**, que es como empieza el programa porque necesita muchas menos pulsaciones, y **Alvéolo a alvéolo**. Cada equipo recuerda su elección.

En **Por medicamento**:

- A la derecha sale **cada medicamento** con su letra, su aspecto, su CN, un resumen de la pauta («1 × 7 · 0,5 × 7») y su estado: *pendiente*, *en curso*, *completado* u *omitido*. Al elegir uno salen sus botones: **Se ha acabado la caja**, **Omitir**, **Sustituir** y **Copiar CN**.
- **Escanea la caja.** El programa comprueba el **CN, el lote y la caducidad** antes de hacer nada. Si la caja no es la que toca, la rechaza y dice por qué. Si es correcta, **enciende en el mapa todos los alvéolos** de ese medicamento con la cantidad grande («2», «½», «1½»). Con 14 días se ven los dos blísteres, uno al lado del otro.
- El mapa respeta el sentido de las tomas de *Ajustes*. Si el blíster se llena boca abajo, sale en espejo.
- Cuando todos los alvéolos encendidos estén llenos, pulsa **Medicamento completado** o **Intro**. **Deshacer el último completado** (o **Retroceso**) vuelve atrás.
- **¿Sin lector? Cargar últimos datos** propone el lote y la caducidad de la última caja en uso de ese medicamento. Sólo se aplican si marcas «Tengo en la mano esta caja». Si esa caja está caducada o no sirve, el programa lo dice y no la propone.
- **Cancelar preparación** pide un motivo. Si el blíster ya estaba guardado, queda **anulado** con ese motivo; no se borra.

Este modo sólo ayuda a llenar. La **validación** del farmacéutico sigue siendo **alvéolo por alvéolo**.

### Prerrevisión

Al completar el último medicamento se abre la **Prerrevisión**:

- Salen los mapas completos, en la misma orientación en que se han llenado, con sus fechas («Del 18/12 al 24/12»).
- Cada alvéolo indica **cuántas unidades tiene que llevar en total**, sumando todos los medicamentos. Si está vacío, ese alvéolo no lleva nada. Cada columna tiene un fondo distinto para no confundir las tomas.
- Si se ha **omitido** algún medicamento, aparece arriba un aviso.
- **Descargar etiqueta en PDF** guarda la etiqueta con la plantilla de Ajustes. Hasta que el blíster se valida, lleva la marca «SIN VALIDAR».
- **Continuar** pasa a Validar.

### Omitir o sustituir un medicamento en este blíster

El medicamento elegido tiene dos botones: **Omitir** y **Sustituir**. Los cambios afectan **sólo a este blíster**; el tratamiento no cambia.

- **Omitir** pide un motivo; por ejemplo, «suspendido por el médico hasta la próxima revisión». En la etiqueta, en la hoja del paciente y en la tabla «Medicamento fuera de blíster» de la tarjeta, ese medicamento sale como «medicamento saltado (*)» con el motivo. Al validar, el farmacéutico ve la lista de omitidos y tiene que **aceptarlos**; si no los acepta, no se puede validar. Mientras el blíster no esté guardado, se puede **quitar la omisión**.
- **Sustituir** sólo ofrece medicamentos **en custodia** del paciente con el **mismo principio activo, la misma dosis y la misma forma**. Si falta algún dato para compararlos, no se ofrecen. Sólo puede sustituir un **farmacéutico o el titular**, y tiene que dar un motivo. Si el sustituto **tiene otro aspecto**, hay que confirmar que se ha comprobado. La sustitución sale en la leyenda y en Validar.

### Añadir otra caja durante la preparación

Si una caja no llega para todo el blíster, se puede añadir otra **sin salir de la preparación**. El blíster queda con **los dos lotes** de ese medicamento.

- **En Revisar**, junto al aviso «faltan unidades», pulsa **Añadir otra caja**. Escanea la caja nueva, escribe el texto con paréntesis o teclea el CN, el lote y la caducidad. El lote y la caducidad son obligatorios y se hacen las mismas comprobaciones que en **Cajas**. Al guardarla, el programa vuelve a repartir: primero la caja que caduca antes.
- **Al llenar** (en los dos modos), pulsa **Se ha acabado la caja: añadir otra**. Primero se pregunta cuántas unidades **tenía de verdad** la caja al empezar este blíster: las que has puesto de ella más las que queden. Si no coincide con lo que cuenta el programa, escribe el número real y el motivo. Sólo se puede corregir a la baja. Si pones 0, la caja queda **agotada**. Queda anotado quién lo corrigió, cuándo, cuántas había antes y después, y por qué. Después se registra la caja nueva.
- Al rehacer el reparto, los alvéolos ya marcados que **siguen con la misma caja** se conservan. Los que **ahora van con otra caja** vuelven a pendientes. El programa avisa: «ahora va con la caja nº…, lote…: comprueba lo que has puesto». En el mapa se marcan con un borde de aviso y cada alvéolo lleva el **número de la caja** con la que va. Debajo del mapa salen los lotes de cada caja.
- En **Por medicamento**, después de añadir la caja hay que **escanear otra vez**: cada caja enciende sólo sus alvéolos. Primero la anterior, para comprobar lo que ya has puesto, y después la nueva.
- La etiqueta, la hoja del paciente y la etiqueta de la tarjeta salen con los dos lotes y sus caducidades.
- Si el blíster **ya está guardado como preparado**, su reparto no se cambia. Para usar otra caja hay que **cancelar la preparación** (queda anulada con el motivo) y prepararla de nuevo.

## 8. Etiquetas e impresión

Una vez validado el blíster aparecen **Etiqueta** y **Hoja del paciente** (plan de administración en A4):

- Pulsa **Imprimir** o **Guardar como PDF**: el PDF sale con el mismo diseño y tamaño que el papel (etiqueta o A4), elige tú dónde guardarlo (el nombre sugerido lleva apellidos y fecha, nunca el DNI) y sirve para imprimir en otro equipo si fallan las impresoras. Lo mismo vale para la hoja de trabajo y los documentos de la ficha. En Ajustes → *Impresoras* eliges la impresora y puedes imprimir una página de prueba; el tamaño de etiqueta es configurable.
- **Cómo se imprime la etiqueta**, a elegir en la vista previa (y por defecto en Ajustes → *Impresoras*):
  - **Impresora de etiquetas (rollo)**: una etiqueta del tamaño del rollo.
  - **Folio con hoja de etiquetas**: una impresora normal y hojas adhesivas. Elige la hoja (3×7, 2×4…; **comprueba sus medidas con la caja**) e indica **la primera etiqueta libre** (fila y columna) para aprovechar una hoja empezada; tras imprimir, SPD recuerda la siguiente. Si lo que hay que escribir no cabe en la etiqueta, **no se imprime** (nunca se recorta).
  - **Ajustable**: la etiqueta sobre un folio A4 con escala (25–200 %) y desplazamiento X/Y en mm, para calibrar a tu hoja.
  - Con **Hoja de prueba** imprimes una cuadrícula sin datos para comprobar la alineación antes de gastar etiquetas. En el diálogo de Windows elige papel **A4** y escala **100 % / «Tamaño real»**, nunca «Ajustar a la página». **Guardar como PDF** genera exactamente la misma página.
- Si el paciente necesita **letra grande**, márcalo en su ficha y saldrá así.
- Después se registra la **entrega** al paciente o cuidador.

![Etiqueta del blíster y botones de impresión](img/etiqueta.png)

### Etiquetas de la tarjeta semanal

Si usas tarjetas semanales de cartón (4 tomas × 7 días con una zona blanca arriba), puedes imprimir la etiqueta a medida:

1. **Ajustes → Disposición del blíster → Tipo de tarjeta**: pulsa *Configurar el tipo de tarjeta* y **mide tu tarjeta con una regla** (las medidas que salen son sólo de partida): tamaño, zona blanca de la etiqueta, rótulos de las columnas y **lote del material** de la caja de tarjetas en uso (se anota en cada preparación; cámbialo al abrir una caja nueva). Si la tarjeta trae **los días impresos** (Lun … Dom), las filas tienen que ser «Días fijos de la semana» y sin girar: si no, SPD no deja guardar y explica por qué (la fila «Lun» llevaría otro día).
2. **Ajustes → Impresoras → Impresión en la tarjeta semanal**: imprime la **hoja de calibración** con escala 100 %, pon la tarjeta encima a contraluz y anota cuánto hay que mover lo impreso (mm). Se guarda para cada impresora.
3. **Ajustes → Farmacia → Logo** (opcional, sólo el titular): PNG o JPEG pequeño. Sale en la cabecera; nunca sale la marca del programa.
4. Al imprimir, elige la **plantilla**: *cabecera* (paciente, rango, tarjeta sanitaria, farmacia, farmacéutico que validó, contacto, preparación e ID, tipo y lote de la tarjeta, medicación fuera del blíster, signos SP/DE/* y avisos de conservación), *tabla de contenido* (medicamento, posología 1-0-0,5-0, apariencia, lote y caducidad MM/AA) o *tabla de contenido en A4*. Puedes imprimirla **directamente sobre la tarjeta** (en A4, ya colocada y calibrada) o como **etiqueta adhesiva** del tamaño de la zona. Si hay varias tarjetas, elige cuál.

La apariencia sólo sale si la descripción física está **confirmada**; si no, pone «sin confirmar». Un nombre largo se recorta con «…» y la vista previa lo avisa. Una preparación creada antes de configurar la tarjeta no tiene lote de tarjeta anotado y su cabecera no se imprime (no se adivina).

### Mesa de luz con pantalla

Una tableta o un monitor plano tumbado **bajo la cazoleta transparente** sirve de mesa de luz: enciende los alvéolos donde va el medicamento que estás llenando, con la cantidad en grande. En la pantalla **sólo** se ven la cuadrícula y las cantidades, ningún dato del paciente.

1. En el tipo de tarjeta, pulsa *Añadir las medidas de la cazoleta* y mide el primer alvéolo, su tamaño y la separación.
2. **Ajustes → Disposición del blíster → Mesa de luz → Abrir la mesa de luz** y lleva la ventana a la pantalla tumbada (*Pantalla completa*).
3. La primera vez se abre la **calibración** (tecla «C» para volver): pon una regla sobre la barra blanca hasta que mida 100 mm, mueve la cuadrícula hasta que coincida con la cazoleta, y elige giro y espejo (si llenas por detrás). Se guarda para esa pantalla en este equipo.
4. *Probar con un ejemplo* enciende una diagonal. La mesa sólo **señala**: manda la pantalla de llenado y la validación sigue siendo alvéolo a alvéolo. Si algo no cuadra, la mesa no enciende nada y lo dice.
5. Con la mesa abierta, el modo **Llenar por medicamento** la usa sola: al escanear una caja correcta, la mesa enciende los mismos alvéolos que el mapa. Si el medicamento va en más de una tarjeta, la mesa enseña la primera y dice en qué otras va.

### Registrar quién recoge el blíster

Con el blíster validado, pulsa **Registrar entrega** y di quién lo recoge:

- **El propio paciente**, uno de sus **contactos autorizados** (los que tienen marcada la autorización en su ficha) u **otra persona** (con su nombre y su relación: familiar, cuidador/a, personal del centro u otra).
- **DNI o NIE** de quien recoge: es obligatorio y el programa comprueba la letra. Si no cuadra, lo dice en el propio campo para corregirlo; no se guarda un documento con la letra mal. Si la ficha del paciente o del contacto tiene documento, tiene que coincidir.
- **Firma** (opcional): se firma con el ratón, el dedo o un lápiz en el recuadro. Se guarda cifrada con la entrega.
- Si quien recoge **no es el paciente ni un autorizado**, el programa avisa y pide confirmarlo; la entrega queda anotada como «no autorizada».

Después aparece la pestaña **Justificante de entrega**, para imprimirlo o guardarlo en PDF. El documento sale enmascarado (sólo las tres últimas cifras) en el justificante, en el historial del paciente y en la auditoría.

En **Ajustes → Entrega** el titular puede, con un motivo que queda en el historial, dejar el DNI/NIE como **opcional cuando recoge el propio paciente** y **admitir documentos extranjeros** (que no se pueden comprobar y se guardan tal cual). Por defecto, las dos cosas están desactivadas.

## 8 bis. Residencia: preparar y entregar por centro

Menú **Residencia**. Elige el **centro**, el **primer día** y los **días** (7, 14 o 28). Sale la lista de residentes activos de ese centro, **por planta y habitación** (la planta se anota en la ficha del paciente, junto a la habitación), con el estado de su blíster de ese periodo: *sin empezar*, *bloqueado* (con el motivo), *por llenar*, *por validar*, *listo para entregar* o *entregado*. Cada estado lleva su icono y su texto, no sólo color.

- **Preparar el siguiente** abre la pantalla de preparar con el siguiente residente pendiente y las fechas del centro. En esa pantalla, la franja **Residencia** tiene **Siguiente paciente** para seguir sin volver a buscar, y **Volver a la lista**. Cada blíster pasa sus propias comprobaciones y su validación, uno a uno: no hay validación en bloque.
- **Hoja por planta** imprime una hoja de comprobación por planta (o de una sola planta) con habitación, residente, código del blíster, estado y una casilla para marcar a mano.
- **Entregar los listos** entrega en un solo acto los blísteres que estén **listos**: se elige cuáles se llevan y quién los recoge (normalmente personal del centro, con su DNI/NIE y, si quiere, su firma). Los que no están listos no entran, y el programa dice cuáles y por qué. Por debajo se registra una entrega por blíster, cada una en el historial de su paciente, y sale un justificante con todos ellos.
- Si quien recoge no figura como autorizado de esos residentes, el programa pide confirmarlo, igual que en una entrega suelta.
- **Albarán de entrega.** Después de entregar, y desde **Entregas anteriores a este centro** (botón **Albarán**), sale un albarán con la relación de blísteres. Tiene un hueco para la **firma de quien recoge** y otro para el **sello del centro**. Se puede imprimir o guardar en PDF.
- **Paciente n/N.** En Preparar, la cabecera indica qué residente se está preparando y cuántos hay («Paciente 3/12»). **Anterior** y **Siguiente** pasan de uno a otro. Lo mismo ocurre cuando se trabaja una lista, por ejemplo la de *Blísteres → Por validar*.

## 8 ter. Blísteres: consulta, por validar y buscar por lote

Menú **Blísteres**. Esta pantalla sólo sirve para consultar. Los blísteres se preparan y se validan en Preparar.

- **Consulta**: tabla de blísteres con filtros por texto, estado, centro y fechas. Se ordena pulsando en una columna y se pasa de página con los botones de abajo. Por defecto no salen los entregados ni los anulados; para verlos, marca **Histórico (entregados y anulados)**.
- **Por validar**: blísteres preparados que esperan al farmacéutico, agrupados por paciente. Cada grupo indica los medicamentos y si hay omisiones, sustituciones o datos de caja reutilizados. **Ir a validar** abre el primero, y el resto se recorre con **Siguiente**. También se llega desde **Hoy → Ver la cola de validación**.
- **Buscar por lote**: escribe el lote y, si quieres, el CN. Salen las **cajas en custodia** con ese lote y los **blísteres** que lo llevan, con el paciente, el periodo, el estado y la entrega. Debajo están las **alertas de calidad** registradas, con el botón **Buscar este lote**. En *Hoy* hay el mismo botón junto a cada alerta. Cada búsqueda queda en la **auditoría**.

### Registrar una alerta de calidad de la AEMPS

En **Blísteres → Buscar por lote → Registrar una alerta** copias la referencia, el CN y el lote de la nota de la AEMPS. Antes de guardar nada verás **a quién afecta**: blísteres ya entregados, cajas que tiene el paciente en casa, blísteres sin entregar y cajas en custodia, con el teléfono para avisar y la lista para imprimir. Desde que se guarda, el programa no deja usar ese lote. Una alerta registrada no se puede borrar.

El programa **no consulta las alertas por su cuenta**: hay que registrarlas. Si dejas el lote vacío, vale para todas las cajas de ese medicamento.

### Corregir un blíster ya validado o entregado

Si un blíster validado tiene un error, no se edita: se **corrige con un blíster nuevo**. Sólo puede hacerlo un **farmacéutico** o el **titular**.

1. Pulsa **Corregir** en la fila del blíster (Blísteres → Consulta, o la pestaña **Blísteres** de la ficha del paciente) o **Corregir este blíster** en el paso *Etiqueta y entrega*.
2. Escribe el **motivo** (obligatorio, al menos 5 caracteres).
3. Si el blíster **ya se entregó**, el programa dice a quién y cuándo. Hay que **recogerlo o retirarlo** y marcar la casilla que lo confirma; sin ella no se puede corregir. Las unidades de un blíster entregado **no vuelven** a las cajas.
4. Si sólo estaba **validado**, retíralo de la zona de entrega y deshazlo: sus unidades **vuelven a las cajas** para el blíster nuevo.
5. Pulsa **Anular éste y preparar el nuevo**. Se abre un blíster nuevo del **mismo paciente y periodo**. Hay que llenarlo y validarlo como cualquier otro, con todas sus comprobaciones.

Qué queda registrado:

- El blíster original **no se borra ni se cambia**. Sólo pasa a **anulado** y queda enlazado con el nuevo. El motivo, quién lo corrigió, cuándo y si se confirmó la retirada quedan en la **auditoría**.
- En las listas, el original sale como **Sustituido por SPD-…** y el nuevo como **Corrige a SPD-…** (en Blísteres y en Hoy).
- La etiqueta, la hoja y la tarjeta del nuevo dicen **«Corrige al blíster …»**. Los documentos del original salen marcados como **anulados y sustituidos** y no se pueden imprimir como válidos.
- Si abres el original, Preparar te avisa de que está anulado y ofrece **Abrir** el que lo sustituye.
- Un blíster sólo puede tener **una corrección en curso**. No se corrige un borrador (todavía se puede cambiar) ni un blíster anulado. Si el blíster de la corrección se anula, se puede volver a corregir el original.

## 8 quáter. Usuarios y centros

En **Ajustes → Usuarios** el titular puede cambiar la función de una persona, ponerle un PIN nuevo o desactivarla, siempre con un motivo. Desactivar no borra: su nombre sigue en todo lo que hizo. No se puede dejar el programa sin ningún titular. Cada persona cambia su propio PIN con **Cambiar mi PIN**.

En **Ajustes → Centros** se corrigen el nombre, el tipo, el teléfono y la dirección de una residencia, o se deja de trabajar con ella.

## 9. Documentos y consentimientos

En la ficha del paciente, pestaña **Documentos**, aparecen los documentos del servicio. Pulsa **«Preparar para firmar»**, imprímelo, que lo firme el paciente (o su representante) y pulsa **«Marcar como firmado»**.

Para registrar la firma el documento tiene que estar completo: los datos de la farmacia (Ajustes → Farmacia: NIF, dirección, contacto de protección de datos…) y los del paciente y de quien firma (por ejemplo, su DNI/NIE). Si falta alguno, el programa dice cuál y no deja marcarlo como firmado hasta completarlo.

- Son **obligatorios para validar** el consentimiento informado del servicio y la información de protección de datos. Sin ellos no se puede validar ningún blíster (salvo que el titular lo desactive, ver más abajo).
- Los textos son **genéricos y son borradores: revísalos con un profesional del derecho antes de usarlos** en tu farmacia. El documento impreso no lleva ninguna marca ni aviso del programa: es solo el texto del documento.

### Si la farmacia no quiere exigir los consentimientos

En **Ajustes → Consentimientos** el titular puede desactivar **«Exigir consentimientos firmados para validar»** (por defecto está activado). Pide un motivo escrito y queda en la auditoría. **Si lo desactivas, la farmacia asume la responsabilidad de gestionar los consentimientos fuera del programa.** Los pendientes se siguen mostrando, pero como información (no en rojo) y ya no impiden validar. Puede volver a activarse cuando se quiera.

### Consentimientos que recoge el centro (residencias): «gestionado sin firma individual»

Cuando el consentimiento lo recoge la residencia y no lo firma cada paciente, puedes dejarlo registrado **sin falsear ninguna firma**:

- **Un paciente**: en su pestaña **Documentos**, botón **«Gestionado sin firma»** (junto al documento que falta). Escribe el motivo.
- **Todos los de un centro**: en **Pacientes**, elige el centro en el filtro y pulsa **«Aceptar todo»**. El diálogo te dice cuántos pacientes activos y qué documentos se registrarán, cuántos se saltan (porque ya lo tienen vigente), y pide un **motivo obligatorio** (por ejemplo, «Consentimiento recogido por el centro»).

Solo pueden hacerlo el titular y los farmacéuticos. En cada paciente el documento se ve como **«Gestionado por el centro, sin firma individual»**, con fecha, quién lo registró y el motivo; nunca se muestra ni se imprime como firmado. Se puede **revocar** (queda en el historial), y si más adelante el paciente firma, se registra la firma sustituyendo al registro gestionado. Todo queda en la auditoría. Es una decisión de la farmacia, que asume esa responsabilidad.

![Documentos del paciente: los obligatorios están marcados](img/documentos.png)

### Avisos y notificaciones

- Los mensajes breves que salen abajo a la derecha se cierran **con un clic**. Los de error y atención se cierran solos a los **10 segundos** si no tienes el ratón encima; si el mismo mensaje se repite, no se apila: sale una vez con «×3», por ejemplo. Cuando hay varios, aparece **«Cerrar todas»**.
- En la pantalla **Hoy**, cada aviso que no afecta a la seguridad tiene **«Marcar como visto»** (queda atenuado) y **«Quitar»** (se oculta). **«Quitar todos los vistos»** oculta los ya vistos y **«Mostrar de nuevo»** los recupera. Lo mismo vale para el distintivo «Copia de seguridad atrasada». En este equipo solo se recuerda el *tipo* de aviso general que quitaste, nunca nombres de pacientes.
- Los avisos de **seguridad** (consentimiento exigido que falta, caja caducada, alerta de calidad, alergia sin confirmar) y el de **copias sin carpeta** **no se pueden ocultar**.

## 10. Copias de seguridad y restauración

Los datos están **solo en este ordenador**. Una avería o un robo sin copia significa perderlo todo.

**Ajustes → Copias de seguridad**: elige una carpeta (mejor un disco externo, un USB o la nube de la farmacia) y pulsa **Crear copia ahora**. Las copias van **cifradas**. Además, con la carpeta elegida, el programa hace una copia automática cada día. Si la última copia tiene **más de 30 días**, aparece un aviso ámbar arriba y en **Hoy**; puedes quitarlo si te molesta.

**Mientras no elijas una carpeta no se hace ninguna copia**: ni la que pides con **Crear copia ahora** ni la automática diaria. El programa no guarda copias por su cuenta en el mismo disco, porque una avería del ordenador se las llevaría con los datos. Por eso, hasta que la elijas, la pantalla **Hoy** muestra en rojo «No se está haciendo ninguna copia de seguridad», que no se puede quitar, y en Ajustes la carpeta aparece como «Ninguna: no se están haciendo copias». Con la carpeta elegida, si aún no hay ninguna copia, **Hoy** también lo avisa. La copia que se hace antes de instalar una actualización o de cambiar la contraseña sí se guarda, si no hay carpeta, en la carpeta de datos del programa: sirve para deshacer ese cambio, no como copia de seguridad.

**Restaurar**: en la lista de copias pulsa **Restaurar…**, escribe la contraseña de la farmacia (si no usas contraseña de arranque, no hace falta) y la palabra **RESTAURAR**. Una copia hecha sin contraseña de arranque solo se abre en el mismo equipo y usuario de Windows; en otro hay que escribir su clave de recuperación. Cuidado: **sustituye todos los datos actuales** y se pierde lo hecho después de la copia (antes se guarda una copia del estado actual por si te arrepientes). Solo el titular puede restaurar.

![Copias de seguridad](img/ajustes-copias.png)

## 11. Actualizaciones

**Ajustes → Actualizaciones**. El programa comprueba si hay una versión nueva en la página de versiones de GitHub (no envía ningún dato de la farmacia ni de pacientes). **Siempre pregunta antes**: nunca descarga ni instala nada sin que lo aceptes, y nunca se reinicia solo. Antes de instalar hace una **copia de seguridad** y comprueba el instalador. Puedes desactivar la búsqueda al abrir el programa y pulsar **Buscar actualizaciones** cuando te venga bien (no a mitad de una preparación).

![Actualizaciones](img/ajustes-actualizaciones.png)

**Si tienes una versión de la 2.0 a la 2.4.0**, el botón de actualizar no funciona: tenía un fallo que se corrigió en la 2.4.1. Descarga el instalador una vez desde la página de versiones y ejecútalo encima; tus datos se conservan. A partir de ahí se actualiza sola.

## 12. Si algo falla

- **Olvidé la contraseña** → «He perdido la contraseña» + clave de recuperación (punto 2).
- **El lector no escribe el código** → haz clic en el campo «Pasa el lector…» y prueba en *Ajustes → Lector de códigos*. Como alternativa escribe el código nacional, lote y caducidad a mano.
- **No imprime** → *Ajustes → Impresoras*, elige la impresora y pulsa la página de prueba.
- **No me deja validar** → faltan consentimientos, hay una caja caducada o de otro paciente, o el usuario no es farmacéutico.
- **Algo no cuadra tras actualizar** → restaura la copia «Antes de actualizar» (Ajustes → Copias de seguridad).
- **El programa se bloquea solo** → es el bloqueo por inactividad: vuelve a entrar con la contraseña (sin contraseña de arranque, solo vuelve a pedir quién eres).
- **«Windows no ha abierto los datos»** → los datos se crearon sin contraseña con otro usuario de Windows u otro equipo: usa la clave de recuperación.

El historial de todo lo que se hace queda en **Auditoría**. Para dudas o errores escribe a través de **conveniodefarmacia.com**, indicando la versión (Ajustes → Acerca de) y **sin enviar nunca datos de pacientes**.

## 13. Acerca de y donación voluntaria

SPD lo desarrolla **PharmaJava**, farmacéutico y programador. Es un programa **gratuito (freeware)**: la licencia permite usarlo y copiarlo sin cobrar, pero no venderlo ni modificarlo. Más herramientas para farmacia en **https://conveniodefarmacia.com**.

Si te resulta útil, puedes apoyar el proyecto con una **donación voluntaria por PayPal**: https://paypal.me/boarding87, o **Ajustes → Acerca de → Donar con PayPal**, que abre tu navegador. Donar no da ninguna ventaja: el programa es igual para todos.

![Acerca de SPD (Ajustes → Acerca de)](img/ajustes-acerca.png)
