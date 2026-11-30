# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Aplicación nativa de escritorio para Windows 11 en Rust; interfaz con egui/eframe. No es una web: el valor de Platform solo indica que no aplican las guías de iOS ni Android.

## Users

Una sola persona (su autor) que trabaja con dos pantallas y muchísimas ventanas y pestañas, y a quien meten en reuniones improvisadas en las que debe enseñar algo concreto sin exponer lo demás.

## Product Purpose

Organizar ventanas y pestañas en espacios y sesiones de trabajo, y cambiar entre ellos al instante. Éxito: abrir el overlay, ver en qué sesión se está, saltar a otra o guardar la actual sin pensar.

## Positioning

Una sesión se crea a partir de lo que ya está abierto (programas, pestañas y posiciones), se oculta todo lo demás al entrar y nada se cierra al cambiar. Consume muy pocos recursos en segundo plano.

## Operating Context

Se usa en mitad del trabajo y a veces con la pantalla compartida en una reunión. El overlay se muestra y oculta con un atajo, encima de lo que haya. A la derecha va la lista de sesiones, con la actual destacada, o indicando que el espacio actual no pertenece a ninguna.

## Capabilities and Constraints

- Listar, abrir, cambiar, crear, renombrar, editar, guardar y eliminar sesiones desde el overlay.
- Guardado manual (atajo y botón) con un estado visible de «al día» o «con cambios sin guardar». Leer las direcciones exige recorrer las pestañas, por lo que no se guarda en tiempo real.
- En segundo plano: memoria mínima y sin uso de CPU en reposo. La interfaz solo existe mientras se usa.
- Textos en español.

## Product Principles

1. Cambiar de contexto es instantáneo y nunca destruye nada.
2. Nada privado asoma por accidente.
3. El estado (dónde estoy, qué está guardado) se ve sin buscarlo.
4. Lo que se puede hacer con ratón se puede hacer con teclado.

## Accessibility & Inclusion

Manejo completo con teclado y texto legible a las escalas habituales de Windows. Sin requisitos específicos adicionales.
