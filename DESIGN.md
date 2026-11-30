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

Columna de 96 px pegada al borde derecho, centrada en vertical, con marcas de 40 px y el nombre debajo. Las acciones (nueva, ajustes, ocultar) son casillas iguales con la marca en contorno. Un solo panel lateral de 312 px para editar (clic derecho o F2), crear o avisar. La ventana tiene tamaño fijo y se recorta a lo visible: no tapa clics ni parpadea al abrir paneles.

En el dock el guardado se indica sobre la propia casilla, en la esquina de la marca: un arco que gira y, al terminar, una señal de acento con un anillo que se expande (1,4 s). Borrar o guardar no abre paneles; solo errores y advertencias.

## Logo

Cubo con caras azules translúcidas, aristas claras y vértices brillantes en el azul de acento. Lo dibuja `assets/logo.py` en cada tamaño: en los pequeños, caras más opacas y trazos más gruesos.

## Tipografía

Segoe UI y Segoe UI Semibold del sistema. Cuerpo 14, secundario 12, título 20, buscador 18.

## Forma y composición

- Panel de 960 × 620 como máximo, centrado en la pantalla del ratón; radio 12, borde de 1 px, sombra desplazada y suave.
- Cabecera (buscador), cuerpo (detalle a la izquierda, sesiones en 300 px a la derecha) y pie (estado y guardar).
- Controles con radio 6; filas de sesión de 46 px con radio 8.
- Las teclas se dibujan junto a su acción (`theme::keycap`). Los iconos se dibujan con trazos, no con caracteres.

## Movimiento

Entrada de 240 ms con salida cúbica y salida de 180 ms que arranca y frena con suavidad: opacidad y desplazamiento (48 px el dock desde el borde, 18 px el panel central). Entre dock y ajustes, la vista actual sale antes de que entre la otra. En 200 ms el panel del dock entra y sale, y el anillo se cierra sobre la sesión elegida. Cada fotograma avanza como mucho 1/45 s, para que uno lento no salte la animación. El anillo cambia al pulsar, sin esperar al programa. Se hacen aunque Windows tenga las suyas desactivadas, porque se pidieron; se quitan en **Ajustes → General → Animaciones**.
