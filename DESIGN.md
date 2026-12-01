# Diseño de spacedd

Registrado a partir de la interfaz construida (`src/theme.rs`, `src/overlay*`).

## Carácter

Paleta de comandos: se busca, se elige y se entra. Sobria a propósito, porque se usa a veces con la pantalla compartida: sin neón, sin degradados y sin parecerse a Discord.

## Color

| Uso | Valor |
|---|---|
| Fondo del panel y campos | `#1b1d21` |
| Columna de sesiones, superficies | `#2a2d33` |
| Controles y fila elegida | `#353941` |
| Líneas | `#3b3f47` |
| Texto / secundario | `#e6e6e6` / `#a9adb6` |
| Acento azul (foco, actual, al día, acción principal) | `#5aa2ff`, texto encima `#08172e` |
| Pendiente de guardar | `#e3b35c` |
| Error y borrado | `#f28286` |
| Velo sobre el escritorio | negro al 65 % |

El acento no decora. Como mucho una acción principal rellena; «Guardar» solo lo es cuando hay cambios. Todo estado lleva forma y texto, no solo color (punto relleno o hueco).

## Marca de sesión

Cuadrado redondeado (redonda en el menú de sesión) con un color de la paleta de sesiones (ocho tonos claros, tinta `#0e1013` encima) o neutro (`#4a505c`, tinta clara); dentro, un icono de trazo, la inicial, nada o una imagen. Los colores identifican, no indican estado: la sesión actual lleva además un anillo de acento y el nombre en seminegrita.

## Dock

Cuatro tamaños: mini (60 %), pequeño (72 %, el de serie), mediano (86 %) y grande; las medidas son las del grande. El panel y la etiqueta con el nombre no se reducen. Diseño «mix»: píldora oscura de 66 px (`#14161b`, borde `#2a2e36`) a 20 px del borde derecho, centrada en vertical, con casillas redondas de 44 px separadas 10 px. Cada sesión muestra su color apagado (22 % sobre el fondo) con el dibujo en ese color; la actual, el color pleno con tinta `#0e1013` y un anillo del mismo color separado 2 px. El escritorio usa `#343944` y anillo claro. Nueva, ajustes y ocultar son casillas `#1e2128`. Al señalar, la casilla se aclara un 18 % y aparece su nombre en una etiqueta a la izquierda; al pulsar encoge un 5 %.

«Ocultar» la pliega en una pestaña de 6 px en el borde (10 al señalarla) con el color de la sesión actual. El panel lateral de 360 px (clic derecho o F2) comparte fondo y borde, con radio 32 y relleno 20; su alto sigue al contenido. La ventana tiene tamaño fijo y se recorta a lo visible.

## Menú de sesión y ajustes

Piezas en `src/overlay/widgets.rs`: botones en cápsula (principal blanco, secundario `#1e2128`, borrar `#f28b82` sobre `#2a1f22`), rótulos en mayúsculas `#9aa1af`, celdas redondas con anillo claro separado para color, icono y fondo, interruptores de 46 × 28 con el color de la sesión y selector segmentado. Borrar no pide confirmación en el dock: ofrece **Deshacer**.

## Ajustes

Tarjeta de 1080 × 720 como máximo, radio 20. Barra lateral de 232 px (`#1b1e24`) con las secciones y las sesiones, que son destino al arrastrar (borde claro); a su lado, la página, con «Esc» y la cruz arriba a la derecha. Sin botón de guardado general. Los ajustes van en grupos (`widgets::group`, radio 14) de filas separadas por una línea; la sesión se reparte en dos columnas desde 660 px.

**Procesos** es una tabla de filas de 44 px agrupadas, con casilla, icono real del programa, dos líneas, estado, memoria, procesador y menú. El estado lleva forma y texto: punto relleno (a la vista), hueco (oculto), copo `#8fc7ff` (congelado) y raya (de fondo). La selección abre una barra abajo; «Finalizar» pide confirmar en la misma barra, en rojo, y no admite un doble clic. El orden no cambia mientras el puntero está sobre la lista.

## Tipografía

Segoe UI y Segoe UI Semibold del sistema. Cuerpo 14, secundario 12, título 20, buscador 18.

## Forma y composición

- Lo que sigue fuera de una zona con desplazamiento se funde en su borde con el color de debajo (`theme::on`); no se corta en seco.
- Panel de 960 × 620 como máximo, centrado en la pantalla del ratón; radio 12, borde de 1 px, sombra desplazada y suave.
- Cabecera (buscador), cuerpo (detalle a la izquierda, sesiones en 300 px a la derecha) y pie (estado y guardar).
- Controles con radio 6; filas de sesión de 46 px con radio 8.
- Las teclas se dibujan junto a su acción (`theme::keycap`). Los iconos se dibujan con trazos, no con caracteres.

## Movimiento

Entrada de 300 ms y salida de 240 ms, ambas arrancando y frenando con suavidad: opacidad y un desplazamiento corto (24 px el dock, 18 px el panel central). Plegar y desplegar el dock dura 340 ms: la píldora sale mientras entra la pestaña. Al elegir sesión, color y anillo aparecen en 180 ms y la anterior se suelta en 90, al pulsar y sin esperar al programa; el anillo crece desde dentro y nunca alcanza al de la casilla vecina. Entre dock y ajustes, la vista actual sale antes de que entre la otra. El panel del dock entra y sale en 200 ms. Los primeros fotogramas se preparan sin mostrar nada, y cada uno avanza como mucho 1/50 s. Se hacen aunque Windows tenga las suyas desactivadas, porque se pidieron; se quitan en **Ajustes → General → Animaciones**.
