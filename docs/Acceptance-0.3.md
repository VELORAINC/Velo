# Validación de Velo 0.3

**C01–C10 aprobadas (10/10), con las regresiones A01–A17 (17/17) y
B01–B15 (15/15).** Se usó la CLI instalada desde una compilación limpia en
Linux x86-64 (glibc 2.43), Clang 21.1.8, GCC 15.2.0 y GNU `ar` 2.46.
Pasaron también los cinco casos de `Tests/stress_02.py` de Velo 0.2.1.

## Reproducción

Desde la raíz del repositorio:

```sh
work=$(mktemp -d)
cmake -S . -B "$work/build"
cmake --build "$work/build" -j 4
cmake --install "$work/build" --prefix "$work/install"
PYTHONDONTWRITEBYTECODE=1 python3 Tests/acceptance_03.py \
    "$work/install/bin/velo" --work-dir "$work/cases"
```

El ejecutor registra los comandos y resultados. `--work-dir` conserva los
proyectos de prueba, el LLVM IR, la resolución de dependencias y los
artefactos. Añadir un ID antes de `--work-dir` selecciona una fila.

| ID | Comandos | Evidencia verificada |
| --- | --- | --- |
| C01 | `New`, `Check`, `Build`, `Run -- …`, `Test` | `ToneDoctor` usa los dos archivos de `Diagnostics`, recibe un argumento con espacios y UTF-8 y ejecuta sus pruebas. `Build` produce un solo ejecutable. |
| C02 | `Run`, `Check` | Dos carpetas distintas forman el mismo `module Stats`; el IR contiene un solo inicializador para él. Se registra y valida `Spare` aunque nadie lo importe. |
| C03 | `Build` y ejecución nativa en dos directorios limpios | Coinciden la secuencia de inicializadores, la resolución y las salidas. `Alpha` y `Beta` se inicializan antes de `Total`, y este antes de `Demo`. |
| C04 | `Check`, `Build` | Un import ausente identifica archivo y módulo. El ciclo muestra `Alpha -> Beta -> Gamma -> Alpha`. Las colisiones identifican ambos candidatos o el espacio de nombres del SDK. No se genera producto. |
| C05 | `Run`, `Check`, `Build` | Una función privada se comparte dentro de su módulo. Desde otro módulo se rechaza el acceso privado; un import en un archivo no habilita el mismo nombre en otro. |
| C06 | `Build`, `Run`, `Check` | El consumidor enlaza dos bibliotecas sin fuentes, con módulos internos homónimos y una especialización nueva. Se rechazan imports internos y tipos internos en funciones, campos, métodos, variantes y valores públicos. |
| C07 | `Check`, `Build` | `Check` válido no escribe binarios. Ambos comandos fallan con un error de producción y conservan intacto el ejecutable anterior. |
| C08 | `Run` | Se propaga el código 11 y se preservan los argumentos. Un build fallido no ejecuta el binario anterior. `Run` sobre `Library` devuelve 2. |
| C09 | `Build`, `Test` | El directorio configurado `Sources/Specs` y una dependencia de desarrollo se excluyen de producción. `Test` continúa tras el fallo y no inicia `Main`; producción no puede importar esos módulos. |
| C10 | Regresiones, `Check`, `Build` | Pasan las matrices A y B. Se admite XoraOS declarativo y se rechaza el build nativo. `Component` se diagnostica como retirado y se remite a Kodiak. |

## Compatibilidad de bibliotecas compiladas

`Build` conserva el par `lib<Nombre>.a` y `<Nombre>.vlm` de 0.2.1 y
verifica su SHA-256 antes de enlazar. 0.3 usa el formato de módulo **3**
porque los símbolos nativos de módulos internos se separan por paquete.
Para actualizar una biblioteca de 0.2.1, recompila desde sus fuentes y
distribuye juntos los nuevos `.a` y `.vlm`. El consumidor sigue declarando
la dependencia local del mismo modo.

## Parche 0.3.1

`Tests/acceptance_03.py` añade C11. Dos órdenes de nombres producen `42`,
incluso con tipos inferidos; los inicializadores se intercalan por
dependencias sin cambiar el orden de módulos. Las dependencias directas se
ordenan antes de emitir código, con ruta y aparición como desempate. Las
lecturas indirectas o condicionales activan el inicializador de la
declaración antes de acceder al valor. `Check` y `Build` diagnostican ciclos
directos con `E0633`; si un ciclo depende de una ruta ejecutada, `Run`
devuelve 1 con `E1010`.

0.3.1 usa el formato **4** para los símbolos de inicialización individual.
Recompila las bibliotecas de 0.3 y distribuye juntos el `.a` y el `.vlm`.
