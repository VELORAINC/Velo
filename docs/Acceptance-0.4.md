# Validación de Velo 0.4

**D01–D10 aprobadas (10/10)** con la CLI instalada desde una compilación
limpia en Linux x86-64 (glibc 2.43), Clang 21.1.8, GCC 15.2.0 y GNU
`ar` 2.46. También pasaron A01–A17, B01–B15, C01–C10, la regresión C11
del parche 0.3.1 y los cinco casos de estrés de 0.2.1.

## Reproducir

Desde la raíz del repositorio:

```sh
work=$(mktemp -d)
cmake -S . -B "$work/build"
cmake --build "$work/build" -j 4
cmake --install "$work/build" --prefix "$work/install"
PYTHONDONTWRITEBYTECODE=1 python3 Tests/acceptance_04.py \
    "$work/install/bin/velo" --work-dir "$work/cases"
PYTHONDONTWRITEBYTECODE=1 python3 Tests/stress_02.py \
    "$work/install/bin/velo" --work-dir "$work/stress"
```

El ejecutor registra los comandos y conserva las fuentes de prueba, el IR y
los artefactos con `--work-dir`. Se puede seleccionar una fila añadiendo su
ID antes de `--work-dir`.

| ID | Comandos | Evidencia verificada |
| --- | --- | --- |
| D01 | Matrices anteriores, `Run` | Pasan A, B y C. `protocol` continúa siendo un identificador válido de función y variable. |
| D02 | `Run` | El método de una estructura conforme modifica su copia del receptor. La estructura constante original conserva su valor. |
| D03 | `Run`, `Check` | Los nombres de parámetros pueden diferir. Se rechazan método ausente, tipos, orden y retorno incorrectos; `E0404` muestra ambas firmas cuando existen. |
| D04 | `Check` | `E0402` para protocolo vacío, requisitos duplicados, cuerpo y receptor explícito; `E0403` para doble adopción y adopción de un nombre que no es protocolo. |
| D05 | `Run`, `Check` | Inferencia, argumentos de tipo explícitos, conformidad en estructuras parametrizadas y paso entre genéricos restringidos. `E0405` exige adopción explícita y `E0407` rechaza métodos no garantizados. |
| D06 | `Run`, `Lint`, `Check` | Un protocolo y su genérico restringido se usan desde un import. `E0401` distingue privado, ausente y ambiguo; `E0406` identifica la restricción privada expuesta por una firma pública. |
| D07 | `Run`, `Check` | Un método privado satisface un requisito público. La llamada directa desde otro módulo falla con `E0408` hasta exportar el método. |
| D08 | `Build`, `Run`, `Check` | Se genera una especialización nueva con una biblioteca sin fuentes y se preserva la privacidad de sus auxiliares. Se consume también una conformidad y su método privado desde otra biblioteca compilada. |
| D09 | `Build`, `Check`, `Run` | Un formato o destino distinto da `E0409`, con el `.vlm` y el compilador y destino que deben usarse para reconstruirlo. El par válido vuelve a funcionar. |
| D10 | `Check`, `Build` | Se diagnostican conformidades inválidas y errores independientes sin repetir los fallos derivados en las llamadas. Se rechaza usar el protocolo como tipo de valor y no se crea un producto inválido. |

## Compatibilidad de artefactos

El formato compilado **5** incorpora los requisitos, las restricciones y las
declaraciones de adopción. El compilador vuelve a validarlos al consumir la
biblioteca y resuelve los métodos durante la especialización. Se conserva
la comprobación SHA-256 de la pareja `.a` y `.vlm`. Los proyectos anteriores
se pueden recompilar desde sus fuentes; genera y distribuye ambos
artefactos con Velo 0.4 para consumirlos sin fuentes.
