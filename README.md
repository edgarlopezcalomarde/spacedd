# spacedd

<img src="assets/spacedd.png" alt="Logo de spacedd: un cubo azul translúcido" width="96">

Sesiones de trabajo para Windows 11, en segundo plano.

## Instalar

Pega este comando en PowerShell:

```powershell
irm https://raw.githubusercontent.com/edgarlopezcalomarde/spacedd/main/install.ps1 | iex
```

Descarga la última versión ya compilada, comprueba su firma, la copia a `%LOCALAPPDATA%\Programs\spacedd`, lo añade al menú Inicio y lo arranca: aparece un icono en la bandeja. No pide permisos de administrador ni necesita compilar nada.

Si ya tienes una copia del proyecto, `powershell -ExecutionPolicy Bypass -File .\install.ps1` compila e instala esa copia.

- **Requisitos:** Windows 11 de 64 bits. Solo para compilar desde una copia hacen falta Rust y las herramientas de C++ de Visual Studio; si faltan, el instalador las pide con `winget` (son varios GB y Windows pedirá confirmación).
- **Arrancar con Windows:** márcalo en **Ajustes → General** (o añade `-ConWindows` si instalas desde una copia).
- **Actualizar:** ejecuta el mismo comando. Cierra la versión en marcha y conserva tus sesiones.
- **Desinstalar:** sal desde la bandeja, desmarca el arranque con Windows y borra `%LOCALAPPDATA%\Programs\spacedd` y el acceso «spacedd» del menú Inicio. Tus datos están en `%APPDATA%\spacedd`. Si instalaste una versión anterior, `%LOCALAPPDATA%\spacedd-build` ya no se usa y puede borrarse.

## Atajos

| Atajo | Acción |
|---|---|
| Alt+Shift+Espacio | Mostrar u ocultar las sesiones |
| Alt+Shift+S | Si está cerrado: abre y guarda la sesión actual (o pide nombre). Si está abierto: lo cierra. En modo dock solo lo muestra u oculta |
| Alt+Shift+F1..F12 | Entrar o salir de una sesión |
| Ctrl+Alt+Shift+R | **Emergencia:** mostrar todas las ventanas |

Se cambian en **Ajustes → General**: pulsa el atajo y luego las teclas nuevas (Esc cancela, Suprimir lo quita). Los que usen la tecla Windows se escriben en `config.toml`. Abrir spacedd cuando ya está en marcha muestra las sesiones. El clic derecho en el icono de la bandeja (también entre los iconos ocultos) abre el menú; **Salir** cierra spacedd y la interfaz.

## Sesiones

Una sesión es un conjunto de ventanas que se muestra solo: al entrar se ocultan las dos pantallas. Nada se cierra al cambiar de una a otra.

**Crear una:** abre lo que necesites, pulsa Alt+Shift+S, ponle nombre e Intro. Se guarda cada programa con su pantalla y posición, las direcciones de las pestañas y las carpetas del Explorador.

**Guardar cambios:** el guardado es manual (Alt+Shift+S con el overlay cerrado, o «Guardar sesión»). El overlay indica *al día* o *con cambios sin guardar*; compara programas, posiciones y número de pestañas, así que navegar dentro de una pestaña no lo cambia.

**Reabrir:** si sus ventanas siguen vivas aparecen al instante; si no, spacedd las abre y las coloca donde estaban.

En el overlay: escribe para buscar, ↑↓ elige, Intro abre, F2 renombra, Ctrl+S guarda, Ctrl+N nueva, Esc cierra. Los cambios de nombre y contenido se guardan solos al salir del campo.

### Qué conviene saber

- Al guardar, spacedd **recorre las pestañas** de Chrome, Edge, Brave, Vivaldi u Opera para leer sus direcciones: se ven cambiar un momento y las pestañas en reposo se recargan. Las ventanas de incógnito no se guardan. En Firefox se guarda el programa, no las pestañas.
- Windows no dice de qué perfil es cada ventana del navegador. Para fijar uno, pon en **Opciones → Opciones del navegador** `--profile-directory="Profile 2"` (el nombre aparece en `chrome://version`).
- De otros programas se guardan sus argumentos de arranque, no el documento abierto. Puedes editarlos. Quedan en texto plano: revisa que no contengan contraseñas.
- Una app de instancia única que ya esté abierta no crea ventana nueva y no entra en la sesión.

## Modo dock

En **Ajustes → General** eliges entre el panel completo y el **dock lateral** (y el tamaño del dock: mini, pequeño, mediano o grande): una columna a la derecha con el dibujo de cada sesión y su nombre al pasar por encima. Alt+Shift+Espacio la muestra y la cierra; el botón **Ocultar** la pliega en una pestaña en el borde (clic en ella, o el mismo atajo, para desplegarla). Plegada sigue abierta; ciérrala con el atajo o Esc para liberar su memoria.

- Clic en una sesión para entrar; «Escritorio» para salir. El cambio es inmediato.
- **Nueva**: guarda lo que tienes abierto o empieza una vacía.
- **Clic derecho** (o F2) en una sesión: nombre, color, icono, fondo, interruptores y **Eliminar sesión**, que borra al momento y ofrece **Deshacer** mientras el menú siga abierto.
- **La sesión que dejas se guarda sola** en segundo plano, ya oculta, también si cambias con su atajo, desde el menú o con una orden.
- Al guardar solo gira un indicador sobre la sesión si lo pides tú; el guardado en segundo plano no muestra nada.
- Apaga **Guardar cambios al salir** en las que quieras conservar tal cual (plantillas), como la de reuniones.

Si al abrirla no llegó a aparecer alguna ventana, se guarda igualmente y las que falten se conservan hasta que pulses **Guardar ahora** o se abra entera.

Si cierras todas sus ventanas y sales, se guarda vacía y no vuelve a abrirlas. No se guarda sola si tiene «Cerrar sus ventanas al salir», si no se pueden leer las pestañas o si vuelves a ella antes de que termine. Tampoco al cerrar spacedd, apagar o usar «Mostrar todas las ventanas».

## Ajustes

Una barra lateral con **Procesos**, **General** y tus sesiones. Los cambios se guardan al momento; Esc cierra.

- **Sesiones**: clic en una para cambiar su nombre, aspecto, fondo, atajo, interruptores, navegador y ventanas guardadas. Crea otra con **Nueva sesión** y reordénalas arrastrando (o con Alt+↑/↓).
- **General**: modo de uso, tamaño del dock, atajos, animaciones y arranque con Windows.

### Procesos

Lo que está en marcha, con su estado (a la vista, oculto, congelado o de fondo), memoria y uso de procesador. Solo se mide mientras miras esta página.

- **Agrupar** por sesión, por programa (cada uno de sus procesos) o nada. Un programa incluye los procesos que lanzó y no tienen ventana propia.
- **Filtros**: con ventana, en segundo plano, solo congelados y los de Windows (apagados de serie).
- **Mover** ventanas a otra sesión: arrástralas a la barra lateral, usa **⋯** o selecciona varias y pulsa **Mover a…**. La que lleves a una sesión que no está en uso se oculta y aparece al abrirla. Despliega un programa para mover una sola de sus ventanas. Lo que no tiene ventana no se puede mover.
- **Cerrar ventanas** se lo pide al programa; antes despierta lo congelado. Si pregunta algo, sigue abierta en su sesión: ve a ella para contestar.
- **Finalizar** mata los procesos, tras confirmarlo, y **se pierde lo no guardado**. Los de Windows no se pueden finalizar, y los de administrador tampoco si spacedd no lo es.

## Congelar al salir

Los programas de una sesión que no se ve se **congelan** a los pocos segundos: siguen en memoria pero no usan procesador, y se despiertan al volver. Viene activado en todas; se quita por sesión con **Congelar programas al salir** (clic derecho en el dock, u **Opciones** en el panel completo). Quítalo en las que tengan descargas, servidores, compilaciones o cualquier trabajo que deba seguir.

Nunca se congelan:

- un programa que tenga algo a la vista o ventanas en el escritorio o en otra sesión que no se congele (Chrome o la Terminal, si los usas también fuera);
- los navegadores, las apps de llamadas, mensajes, correo, música y sincronización, y las partes de Windows.

Todo se despierta al salir de spacedd, apagar o usar «Mostrar todas las ventanas» (Ctrl+Alt+Shift+R). Si spacedd se cierra a la fuerza, ábrelo otra vez o ejecuta `spacedd restore`. Un programa congelado no responde: si desde fuera intentas abrir algo con él, no pasará nada hasta que vuelvas a su sesión.

## Aspecto y escritorio de cada sesión

- **Aspecto**: color, un icono, la inicial, solo color o una imagen tuya.
- **Escritorio**: fondo propio en las dos pantallas (una imagen, un color liso de los propuestos o cualquiera con **Color a medida**) y ocultar los iconos. Al volver al escritorio, o al cerrar spacedd, se recupera lo anterior. Si usabas Contenido destacado de Windows, vuelve como imagen fija.

## Antes de una reunión

- Prepara una sesión limpia (la de ejemplo es `reunion`).
- Activa **No molestar** en Windows: spacedd no silencia notificaciones.
- Una ventana *nueva* que se abra durante la sesión (aunque sea de otra app) se verá.
- No se ocultan ni se guardan las ventanas de apps ejecutadas como administrador, como el Administrador de tareas: **siguen a la vista y no se avisa**, así que ciérralas antes de compartir pantalla. Tampoco se ocultan las ventanas flotantes de herramientas sin ventana principal, el escritorio ni la barra de tareas.

## Órdenes

```
spacedd overlay | save | open <sesión> | session <sesión> | leave
spacedd restore | reload | quit
```

`spacedd restore` muestra todo lo oculto aunque el programa se haya cerrado mal.

## Datos

`%APPDATA%\spacedd\config.toml` (sesiones, atajos y ajustes) y `state.toml` (qué ventana está en cada sitio). Las asignaciones de ventanas abiertas sobreviven a reiniciar spacedd, no a reiniciar el equipo; las sesiones guardadas sí.

Para pruebas: `SPACEDD_DIR` cambia la carpeta de datos (y permite otra instancia a la vez) y `SPACEDD_ONLY` limita todo a ventanas cuyo título contenga ese texto.

## Publicar una versión

```powershell
powershell -ExecutionPolicy Bypass -File .\publicar.ps1
```

Con todo en commit y desde `main`: sube el número de versión, compila, firma el programa, hace el commit y la etiqueta, los sube y crea la release de GitHub con `spacedd.exe`, que es lo que descarga el instalador. `-Version 0.2.0` fija el número y `-SoloFirmar` compila y firma sin publicar. Si algo falla, deshace lo que llevaba hecho.

La primera vez crea un certificado en `secretos\` (`firma.pfx` y `firma.clave`), que git ignora: **guarda una copia fuera del equipo** y no lo compartas. Es autofirmado: sirve para que el instalador compruebe que el programa es el tuyo, pero Windows no lo reconoce como editor de confianza y puede avisar si alguien descarga el `.exe` con el navegador. Para usar un certificado propio, pon esos dos archivos ahí y vacía `$firma` en `install.ps1`.
