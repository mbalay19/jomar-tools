# jomar-tools

Herramientas internas de Jomar para el diagnóstico y mantenimiento de los
equipos Windows. La primera es **jomar-diag**, un diagnóstico portable que se
ejecuta desde un pen sin instalar nada.

> Este documento está en construcción: se completará con las instrucciones
> de uso y de compilación cuando la herramienta esté terminada.

## Estructura

- `crates/jomar-core`: librería compartida por todas las herramientas.
- `apps/jomar-diag`: la herramienta de diagnóstico.

## Icono de jomar-diag

El icono del ejecutable es `apps/jomar-diag/assets/jomar.ico`, que contiene
siete resoluciones. Cada una se rasteriza directamente desde un SVG de la
misma carpeta, sin escalar entre imágenes:

| Resolución               | SVG de origen  |
|--------------------------|----------------|
| 16 px                    | `jomar-16.svg` |
| 24 px                    | `jomar-24.svg` |
| 32 px                    | `jomar-32.svg` |
| 48, 64, 128 y 256 px     | `jomar.svg`    |

`jomar.svg` es el dibujo maestro. Los tres SVG pequeños son el mismo dibujo
con los bordes ajustados a píxeles enteros y la letra algo mayor, para que
se lea bien en la barra de tareas. Si se cambia cualquiera de ellos hay que
volver a generar `jomar.ico` con las siete resoluciones; `build.rs` se
limita a incrustar el `.ico` en el ejecutable.
