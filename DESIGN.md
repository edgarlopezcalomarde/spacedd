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

Cuadrado redondeado con un color de la paleta de sesiones (ocho tonos claros, tinta `#101214` encima) o neutro; dentro, un icono de trazo, la inicial, nada o una imagen. Los colores identifican, no indican estado: la sesión actual lleva además un anillo de acento y el nombre en seminegrita.

## Dock

Diseño «mix»: píldora oscura de 66 px (`#14161b`, borde `#2a2e36`) a 20 px del borde derecho, centrada en vertical, con casillas redondas de 44 px separadas 10 px. Cada sesión muestra su color apagado (22 % sobre el fondo) con el dibujo en ese color; la actual, el color pleno con tinta `#0e1013` y un anillo del mismo color separado 2 px. El escritorio usa `#343944` y anillo claro. Nueva, ajustes y ocultar son casillas `#1e2128`. Al señalar, la casilla se aclara un 18 % y aparece su nombre en una etiqueta a la izquierda; al pulsar encoge un 5 %.

«Ocultar» la pliega en una pestaña de 6 px en el borde (10 al señalarla) con el color de la sesión actual. El panel lateral de 312 px (clic derecho o F2) comparte fondo y borde, con radio 18. La ventana tiene tamaño fijo y se recorta a lo visible.

## Tipografía

Segoe UI y Segoe UI Semibold del sistema. Cuerpo 14, secundario 12, título 20, buscador 18.

## Forma y composición

- Panel de 960 × 620 como máximo, centrado en la pantalla del ratón; radio 12, borde de 1 px, sombra desplazada y suave.
- Cabecera (buscador), cuerpo (detalle a la izquierda, sesiones en 300 px a la derecha) y pie (estado y guardar).
- Controles con radio 6; filas de sesión de 46 px con radio 8.
- Las teclas se dibujan junto a su acción (`theme::keycap`). Los iconos se dibujan con trazos, no con caracteres.

## Movimiento

Entrada de 240 ms con salida cúbica y salida de 180 ms que arranca y frena con suavidad: opacidad y desplazamiento (48 px el dock desde el borde, 18 px el panel central). Entre dock y ajustes, la vista actual sale antes de que entre la otra. En 200 ms el panel del dock entra y sale, y el anillo se cierra sobre la sesión elegida. Cada fotograma avanza como mucho 1/45 s, para que uno lento no salte la animación. El anillo cambia al pulsar, sin esperar al programa. Se hacen aunque Windows tenga las suyas desactivadas, porque se pidieron; se quitan en **Ajustes → General → Animaciones**.
