# Validación de Velo 0.2

**B01–B15 aprobadas (15/15), incluida la regresión A01–A17 (17/17), en
Velo 0.2 y 0.2.1.**
Se ejecutaron con la CLI instalada desde una compilación limpia en Linux
x86-64 (glibc 2.43), Clang 21.1.8, GCC 15.2.0 y GNU `ar` 2.46.

## Reproducir

Desde la raíz del repositorio:

```sh
work=$(mktemp -d)
cmake -S . -B "$work/build"
cmake --build "$work/build" -j 4
cmake --install "$work/build" --prefix "$work/install"
PYTHONDONTWRITEBYTECODE=1 python3 Tests/acceptance_02.py \
    "$work/install/bin/velo" --work-dir "$work/cases"
```

El ejecutor indica qué comandos se llaman y comprueba sus códigos y resultados.
`--work-dir` conserva los proyectos de prueba, el LLVM IR y los artefactos de
compilación. Para ejecutar una fila, añade su ID antes de `--work-dir`.

| ID | Comandos | Resultado verificado |
| --- | --- | --- |
| B01 | Matriz `Tests/acceptance.py` con la CLI 0.2 | A01–A17 conservan sus resultados, diagnósticos y códigos de salida. |
| B02 | `Run`, `Check` | Inferencia y tipos explícitos con `Identity`; se rechazan argumentos parciales, indeducibles y contradictorios (`E0351`–`E0353`). |
| B03 | `Run`, `Check` | `Box[Int]` obtiene el tipo de campo correcto y conserva el valor original al modificar una copia; carga o aridad incorrectas y tipo omitido se rechazan. |
| B04 | `Run`, `Check` | El genérico guarda, recupera y devuelve `T`; se rechazan aritmética, igualdad y especialización que crece sin límite. |
| B05 | `Build` de biblioteca; `Run`, `Check` del consumidor | `libTools.a` y `Tools.vlm` funcionan sin `Sources/`. El IR del consumidor declara la función nativa y define una especialización nueva `linkonce_odr`; el auxiliar privado devuelve `E0337` al intentar importarlo. |
| B06 | `Build`, `Run`, `Check`, `nm` | Dos bibliotecas distintas comparten una especialización y el ejecutable contiene un único símbolo en ambos órdenes. Se distingue la función homónima de cada paquete y `E0621` identifica el `.vlm` con formato o destino incompatible. |
| B07 | `Run` | Métodos sobre receptores constantes y temporales; el método genérico usa su tipo concreto y la actualización no cambia el receptor original. |
| B08 | `Run`, `Check` | Método exportado accesible desde otro módulo; se rechazan métodos privados, nombres duplicados, colisiones con campos y receptor incorrecto. |
| B09 | `Run`, `Check` | Variantes vacías y con datos, copia de payloads compuestos y mapas vacíos con contexto; variante inexistente y carga incompatible se rechazan. |
| B10 | `Run`, `Check` | La tupla heterogénea se desestructura con tipos distintos y `(42)` sigue siendo agrupación; se rechaza aridad incompatible. |
| B11 | `Run`, `Check` | El valor de `match` se evalúa una vez; se comprueban patrones anidados, comodines, ámbito, exhaustividad y alcance de brazos. |
| B12 | `Run` | Exactitud binary64, `PrecisionLoss`, límite negativo exacto y `ToFloat` sin cambios. |
| B13 | `Run`, `Check` | `Get` distingue valor presente de índices inválidos; `Concat` conserva el orden y las entradas; los tipos incompatibles y un índice directo inválido se rechazan. |
| B14 | `Run`, `Check` | `if let` conserva su comportamiento y `match` distingue las tres rutas de `Result[Option[Int], String]`. Se detectan un hueco y un brazo cubierto por la unión de dos anteriores. |
| B15 | `Run`, `Format`, `Format --check` | Argumentos de tipo, índices e inicializadores genéricos conviven con `enum`, `match` y `case` como identificadores. Formatear preserva el comportamiento. |

## Distribuir una biblioteca

`velo Build` genera `Build/lib<Nombre>.a` y `Build/<Nombre>.vlm`. Distribuye
ambos, junto con `Package.vl`, además de las dependencias locales declaradas
según corresponda. El consumidor usa la misma sintaxis de dependencia local
que en 0.1. Con `Sources/` presente, el compilador usa las fuentes para
desarrollo; sin ellas, carga el módulo compilado y enlaza la biblioteca nativa.

Velo 0.2.1 usa el formato 2: el módulo binario registra compilador, destino,
identidad de paquete, versiones resueltas y el SHA-256 del archivo estático
final. Contiene declaraciones y cuerpos del AST
validado; el consumidor vuelve a comprobar la semántica antes de especializar.
El formato no promete portabilidad entre compiladores. Un archivo que no
coincide con el formato, compilador, destino o dependencias aceptadas requiere
recompilar la biblioteca. Si se conserva un `.vlm` de formato 1 de Velo 0.2,
hay que reconstruir y distribuir juntos **ambos archivos**, `.a` y `.vlm`;
los proyectos con fuentes compatibles se pueden recompilar directamente.

Las pruebas de 0.2.1 intercambian primero solo el `.a` y después solo el
`.vlm` de dos bibliotecas con la misma firma y versión. En ambos casos,
`Build` devuelve 1 con `E0623` antes de enlazar y no genera un ejecutable
nuevo. Restaurar la pareja original permite ejecutar el consumidor.

El ejecutable de Velo llama a los inicializadores después de inicializar el
runtime, también cuando las definiciones están en una biblioteca nativa.

## Pruebas de estrés de 0.2.1

```sh
PYTHONDONTWRITEBYTECODE=1 python3 Tests/stress_02.py \
    "$work/install/bin/velo" --work-dir "$work/stress"
```

Observaciones de una ejecución en el mismo entorno, medidas por GNU `time`.
Se comprueban los resultados y diagnósticos; los tiempos y la memoria no son
umbrales de aceptación.

| Caso | Resultado | Tiempo | RSS máximo |
| --- | --- | --- | --- |
| Cadena finita de 32 expansiones de tipo | `Run` → 0 | 0,51 s | 77.652 KiB |
| Expansión que duplica el tipo en cada llamada | `Check` → 1, `E0354` | 0,13 s | 19.184 KiB |
| Cobertura exhaustiva en una tupla anidada de 48 posiciones | `Run` → 0 | 0,92 s | 95.212 KiB |
| El mismo patrón sin caso final | `Check` → 1, `E0347` | 0,21 s | 23.952 KiB |
| El mismo patrón con un brazo ya cubierto | `Check` → 1, `E0346` | 0,24 s | 24.752 KiB |

Antes de la corrección, la expansión que duplicaba el tipo abortó con
`std::bad_alloc` (código 134) al reproducirla con un límite local de memoria
virtual de 512 MiB. La versión corregida diagnostica el crecimiento con
`E0354`. No se necesitó cambiar la cobertura de patrones.
