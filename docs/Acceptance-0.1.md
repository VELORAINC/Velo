# Cierre de aceptación de Velo 0.1

**Velo 0.1.4: A01–A17 aprobadas (17/17).** Se usó una compilación limpia,
instalada en un prefijo temporal, en Linux x86-64 (glibc 2.43), con Clang
21.1.8, GCC 15.2.0, GNU `ar` 2.46 y un usuario sin privilegios.

## Reproducción

Desde la raíz del repositorio:

```sh
work=$(mktemp -d)
cmake -S . -B "$work/build"
cmake --build "$work/build" -j 4
cmake --install "$work/build" --prefix "$work/install"
python3 Tests/acceptance.py "$work/install/bin/velo" --work-dir "$work/cases"
```

El ejecutor registra las invocaciones y el resultado de cada fila. Con
`--work-dir` conserva los proyectos, ejecutables, bibliotecas, manifiestos
resueltos e IR que generó. Para repetir una fila, añade su ID (por ejemplo,
`A12`) antes de `--work-dir` y usa un directorio nuevo.

| ID | Comandos ejercitados | Resultado verificado |
| --- | --- | --- |
| A01 | `New Demo -Console`, `Run -- …`, `Run` | Ejecutable nativo; argumentos con espacios, comilla, UTF-8 y cadena vacía intactos; `Main` devuelve 0 o propaga 7; UTF-8 inválido produce `E1001`. |
| A02 | `New Tools -Library`, `Check`, `Test`, `Build`, `Run` en el consumidor | `Build/libTools.a` tiene cabecera de biblioteca; el consumidor imprime `42`; declaración y módulo privados producen `E0337`. |
| A03 | `Build` dos veces en directorios limpios; `Check`, `Build` y `Test` para XoraOS | Se inspeccionan ambos IR y se comparan resolución, salida estándar, salida de error y código de salida. XoraOS se valida; solicitudes nativas devuelven 1 con `E0604` y sin artefacto. |
| A04 | `Run`, `Check` | UTF-8, escapes, interpolación, comentarios y control de flujo producen la salida esperada; literal, comparación encadenada, interpolación y codificación inválidas reportan ubicación. |
| A05 | `Run`, `Check` | Campo con tipo anidado y retorno válido funcionan; se rechazan retorno incompatible, alcance inválido, mezcla numérica y aridad incorrecta. |
| A06 | `Run`, `Check` | Copias y parámetros de estructura, lista y mapa conservan el original; dos destinos `const` se rechazan con `E0311`. |
| A07 | `Run`, `Check` | Literales vacíos tipados, `if let` y payloads compuestos funcionan; índice fuera de rango devuelve 1 con `E1002`; se rechazan la fuga de ámbito y la escritura directa por índice de mapa. |
| A08 | `Run`, `Check` | Límites de `Int`, cociente `-2`, resto `-1`, diagnósticos `E1003`/`E1004` y literal fuera de rango `E0316`. |
| A09 | `Run` | `NaN`, infinito, empates de redondeo, `Min`/`Max` con `NaN` en ambas posiciones y conversiones límite verificados con aserciones. |
| A10 | `Run` | Se preservan precedencia, agrupación izquierda y cortocircuito frente a división por cero. |
| A11 | `Check`, `Build`, `Run` | Resolución del SDK en `.Velo/ResolvedDependencies.vl`, dependencia transitiva con ruta relativa propia y diagnósticos por manifiesto inválido, ausencia, versión incompatible, nombre ambiguo y ciclo. |
| A12 | `Run`, `Build`, ejecución directa con descriptores de error | Se ejercitan todas las firmas públicas; se distingue línea vacía de EOF y se verifican UTF-8, errores recuperables de E/S, texto y matemáticas, y fallos fatales de índices y aserciones. |
| A13 | `Check`, `Build` | `Check` válido no escribe artefactos; fuente inválida produce dos diagnósticos localizados, sin cascada ni artefacto nuevo; ambos comandos devuelven 1. |
| A14 | `Test` | `FAIL` seguido de `PASS`, salida agregada 1, conjunto correcto con salida 0 y configuración de directorio/activación respetada. |
| A15 | `Format --check`, `Format`, `Check`, `Format Sources/Main.vl` | Fuente y manifiesto son idempotentes; se conservan comentarios, orden de imports y literales; comprobación y error sintáctico no modifican el archivo. |
| A16 | `Lint`, `Check` | `W0001` por PascalCase y `W0002` por import sin uso; `Core` se reconoce al usar `Console` y recibe advertencia si no se usa. Los archivos quedan intactos. |
| A17 | Invocaciones inválidas, `Build`, `Check` | Uso incorrecto devuelve 2; tipo reservado y sintaxis `match` devuelven 1 con diagnóstico. |

La escritura por índice de lista se admite en destinos mutables. Las
consultas por clave de mapa devuelven `Option` y se actualizan mediante
`CoreCollections.Insert`. La convención de valores compuestos y el orden de
inicialización están en [ABI.md](ABI.md).
