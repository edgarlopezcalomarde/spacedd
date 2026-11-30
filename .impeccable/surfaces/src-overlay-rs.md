---
version: 1
slug: "src-overlay-rs"
primary_target: "src/overlay.rs"
related_targets: []
---

# Overlay de sesiones (modo: operate)

Usuario: el autor, en mitad del trabajo o antes de una reunión, con el teclado.
Tarea: ver en qué sesión está, saltar a otra, guardar la actual, editarla, crearla o borrarla.
Estados: sin sesión asignada, al día, con cambios, guardando (leyendo pestañas), error, lista vacía.
Elección del usuario: «Paleta de comandos».

## Direction contract

THESIS: La sesión es un resultado de búsqueda: escribir, elegir, entrar. Rechaza la ventana de ajustes con formularios y pestañas.
OWN-WORLD: Grafito #1b1d21 y #2a2d33, texto #e6e6e6, azul #5aa2ff (el del logo) solo para foco y «al día»; Segoe UI; filas densas; teclas dibujadas junto a cada acción.
STORY: Dónde estoy, a dónde salto, si está guardado.
FIRST VIEWPORT: Panel centrado sobre fondo atenuado. Buscador arriba a todo el ancho; detalle compacto a la izquierda; sesiones a la derecha con la actual marcada; barra inferior con estado y Guardar.
FORM: Paleta de comandos; primera de mi lista, elegida por el usuario; semilla fa38931c.
FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
