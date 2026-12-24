"""Run the Velo 0.3 project acceptance matrix in Linux x86-64."""

import argparse
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile

import acceptance as suite
from acceptance import call, local, manifest, source, write


def c01(root):
    call(root, "New", "ToneDoctor", "-Console")
    project = root / "ToneDoctor"
    source(project, """
        fn Main() {
            Console.WriteLine(Diagnostics.Summary());
            Console.WriteLine(Process.Arguments()[0]);
        }
    """, "import Core; import Diagnostics;", "ToneDoctor")
    write(project / "Sources/Diagnostics/Battery.vl", """
        module Diagnostics;
        fn Battery() => String { return "charged"; }
    """)
    write(project / "Sources/Diagnostics/Connection.vl", """
        module Diagnostics;
        export fn Summary() => String { return Battery(); }
    """)
    write(project / "Tests/DiagnosticsTests.vl", """
        module DiagnosticsTests;
        import CoreTesting;
        import Diagnostics;
        test "battery" { CoreTesting.AssertEqual(Diagnostics.Summary(), "charged"); }
    """)
    call(project, "Check")
    call(project, "Build")
    assert {path.name for path in (project / "Build").iterdir()} == {"Intermediate", "ToneDoctor"}
    call(project, "Run", "--", "two words UTF-8 ñ", contains=("\ncharged\ntwo words UTF-8 ñ\n",))
    call(project, "Test", contains=("PASS battery",))


def c02(root):
    manifest(root)
    source(root, "fn Main() { CoreTesting.AssertEqual(Stats.Score(), 42); }",
           "import Stats; import CoreTesting;")
    write(root / "Sources/First/Number.vl", "module Stats; const Base: Int = 41;")
    write(root / "Sources/Other/Place/Calculation.vl", """
        module Stats;
        export fn Score() => Int { return Base + 1; }
    """)
    unused = root / "Sources/Other/Spare.vl"
    write(unused, "module Spare; fn Value() => Int { return 7; }")
    call(root, "Run")
    ir = (root / "Build/Intermediate/Demo.ll").read_text()
    assert ir.count("define void @init$Stats()") == 1 and "@v$Spare$Value" in ir
    write(unused, 'module Spare; fn Value() => Int { return "wrong"; }')
    call(root, "Check", status=1, contains=("Spare.vl", "E0308"))


def c03(root):
    observed = []
    for name in ("One", "Two"):
        project = root / name
        manifest(project, extra="Dependencies { Core(v1.0) };")
        source(project, """
            fn Main() { Console.WriteLine(Core.ToString(Total.Score)); }
        """, "import Core; import Total;")
        modules = [
            ("ZZ/Alpha.vl", "module Alpha; export const Score: Int = 20;"),
            ("AA/Beta.vl", "module Beta; export const Score: Int = 22;"),
            ("A/Total.vl", "module Total; import Beta; import Alpha; export const Score: Int = Alpha.Score + Beta.Score;"),
            ("Noise.vl", "module Noise; fn Independent() {}"),
        ]
        for path, program in (modules if name == "One" else reversed(modules)):
            write(project / "Sources" / path, program)
        call(project, "Build")
        ir = (project / "Build/Intermediate/Demo.ll").read_text()
        entry = ir.split("define i32 @main", 1)[1]
        sequence = re.findall(r"call void @init\$(\w+)\(\)", entry)
        assert set(sequence) == {"Alpha", "Beta", "Total", "Noise", "Demo"}
        assert sequence.index("Alpha") < sequence.index("Total") < sequence.index("Demo")
        assert sequence.index("Beta") < sequence.index("Total")
        result = subprocess.run([project / "Build/Demo"], cwd=project, capture_output=True, timeout=10)
        lock = (project / ".Velo/ResolvedDependencies.vl").read_text()
        observed.append((sequence, lock, result.returncode, result.stdout, result.stderr))
    assert observed[0] == observed[1] and observed[0][2:] == (0, b"42\n", b"")


def c04(root):
    missing = root / "Missing"
    manifest(missing)
    source(missing, "fn Main() {}", "import Absent;")
    call(missing, "Build", status=1, contains=("E0333", "Absent", "Main.vl"))
    assert not (missing / "Build").exists()

    cycle = root / "Cycle"
    manifest(cycle)
    source(cycle, "fn Main() {}", "import Alpha;")
    for module, dependency in [("Alpha", "Beta"), ("Beta", "Gamma"), ("Gamma", "Alpha")]:
        write(cycle / "Sources" / f"{module}.vl", f"module {module}; import {dependency};")
    for command in ("Check", "Build"):
        call(cycle, command, status=1, contains=("E1008", "Alpha -> Beta -> Gamma -> Alpha", "Gamma.vl"))
    assert not (cycle / "Build").exists()

    library = root / "Tools"
    manifest(library, "Tools", "Library")
    write(library / "Sources/Dependency.vl", "module Tools; export fn Value() => Int { return 1; }")
    collision = root / "Collision"
    manifest(collision, extra=f'Dependencies {{ {local("Tools", "../Tools")} }};')
    source(collision, "fn Main() {}", module="Tools")
    call(collision, "Build", status=1, contains=("E0338", "Main.vl", "Dependency.vl"))
    assert not (collision / "Build").exists()
    manifest(collision, "Product", "Library", f'Dependencies {{ {local("Tools", "../Tools")} }};')
    write(collision / "Sources/Public.vl", "module Product; export fn Value() => Int { return 42; }")
    call(collision, "Check", status=1, contains=("E0338", "Main.vl", "Dependency.vl"))

    sdk = root / "SdkCollision"
    manifest(sdk)
    source(sdk, "fn Main() {}", module="Core")
    call(sdk, "Check", status=1, contains=("E0338", "SDK namespace 'Core'"))


def c05(root):
    manifest(root)
    source(root, "fn Main() { CoreTesting.AssertEqual(Stats.Total(), 42); }", "import Stats; import CoreTesting;")
    write(root / "Sources/Private.vl", """
        module Stats;
        fn Private() => Int { return 40; }
    """)
    value = root / "Sources/Deep/Value.vl"
    write(value, "module Stats; export fn Total() => Int { return Private() + 2; }")
    call(root, "Run")
    source(root, "fn Main() { Stats.Private(); }", "import Stats;")
    call(root, "Check", status=1, contains=("E0337", "Private"))

    source(root, "fn Main() { Stats.Total(); }", "import Stats;")
    write(root / "Sources/Other.vl", "module Other; export fn Value() => Int { return 2; }")
    write(root / "Sources/Private.vl", """
        module Stats;
        import Other;
        fn Private() => Int { return 40 + Other.Value() - 2; }
    """)
    write(value, "module Stats; export fn Total() => Int { return Private() + Other.Value(); }")
    call(root, "Check", status=1, contains=("E0335", "Other", "Value.vl"))
    write(value, "module Stats; import Other; export fn Total() => Int { return Private() + Other.Value(); }")
    call(root, "Build")


def c06(root):
    for name, number in [("Tools", 20), ("Extras", 22)]:
        library = root / name
        manifest(library, name, "Library")
        source(library, """
            export fn Score() => Int { return Storage.Value; }
            export fn Identity[T](Value: T) => T {
                CoreTesting.AssertTrue(Storage.Value > 0);
                return Value;
            }
        """, "import Storage; import CoreTesting;", name)
        write(library / "Sources/Internal/Storage.vl", f"""
            module Storage;
            export const Value: Int = {number};
            export struct Hidden {{ const Value: Int; }}
        """)
        call(library, "Build")
        assert (library / "Build" / f"lib{name}.a").is_file()
        assert (library / "Build" / f"{name}.vlm").is_file()
        shutil.move(library / "Sources", root / f"{name}Sources")

    client = root / "Client"
    libs = f'{local("Tools", "../Tools")}, {local("Extras", "../Extras")}'
    manifest(client, extra=f"Dependencies {{ {libs} }};")
    source(client, """
        fn Main() {
            CoreTesting.AssertEqual(Tools.Score() + Extras.Score(), 42);
            CoreTesting.AssertEqual(Tools.Identity[String]("specialized"), "specialized");
        }
    """, "import Tools; import Extras; import CoreTesting;")
    call(client, "Run")
    assert "define linkonce_odr %VeloString* @specialized$" in (client / "Build/Intermediate/Demo.ll").read_text()
    source(client, "fn Main() {}", "import Storage;")
    call(client, "Check", status=1, contains=("E0337", "Storage", "private"))

    library = root / "Tools"
    shutil.move(root / "ToolsSources", library / "Sources")
    for program in [
        "export fn Leak(Value: List[Hidden]) => Int { return 0; }",
        "export struct Surface { const Slot: Hidden; }",
        "export enum Surface { Exposed(Hidden); }",
        "export const Surface = Hidden { Value: 1 };",
        "export struct Surface { export fn Leak(Self: Surface) => Hidden { return Hidden { Value: 1 }; } }",
    ]:
        source(library, program, "import Storage;", "Tools")
        call(library, "Check", status=1, contains=("E0632", "Hidden", "Storage"))
    write(library / "Sources/PrivateBuilder.vl", """
        module Tools;
        import Storage;
        fn Make() => Hidden { return Hidden { Value: 1 }; }
    """)
    source(library, "export const Surface = Make();", module="Tools")
    call(library, "Check", status=1, contains=("E0632", "Hidden", "Storage"))


def c07(root):
    manifest(root)
    source(root, "fn Main() {}")
    call(root, "Check")
    assert not (root / "Build").exists()
    call(root, "Build")
    product = root / "Build/Demo"
    before = (product.read_bytes(), product.stat().st_mtime_ns)
    write(root / "Sources/Invalid.vl", "module Invalid; fn Value() { var X = Missing; }")
    for command in ("Check", "Build"):
        call(root, command, status=1, contains=("Invalid.vl", "E0318"))
        assert before == (product.read_bytes(), product.stat().st_mtime_ns)


def c08(root):
    project = root / "Console"
    manifest(project)
    source(project, """
        fn Main() => Int {
            Console.WriteLine(Process.Arguments()[0]);
            Console.WriteLine("previous executable ran");
            return 11;
        }
    """, "import Core;")
    call(project, "Run", "--", "preserved argument", status=11,
         contains=("preserved argument", "previous executable ran"))
    assert (project / "Build/Demo").exists()
    source(project, "fn Main() { var Value = Missing; }")
    out, err = call(project, "Run", status=1, contains=("E0318",))
    assert "previous executable ran" not in out + err

    library = root / "Library"
    manifest(library, "Tools", "Library")
    source(library, "export fn Value() => Int { return 7; }", module="Tools")
    call(library, "Run", status=2, contains=("E0611",))
    assert not (library / "Build").exists()


def c09(root):
    dev = root / "Dev"
    manifest(dev, "TestKit", "Library")
    source(dev, "export fn Value() => Int { return 42; }", module="TestKit")
    project = root / "Project"
    manifest(project, extra=f"""
        DevDependencies {{ {local("TestKit", "../Dev")} }};
        Tests {{ Directory: "Sources/Specs" }};
    """)
    source(project, 'fn Main() { Console.WriteLine("production Main ran"); }', "import Core;")
    write(project / "Sources/Production.vl", "module Production; export fn Value() => Int { return 42; }")
    write(project / "Sources/Specs/Helpers.vl", """
        module Helpers;
        import TestKit;
        export fn Expected() => Int { return TestKit.Value(); }
    """)
    write(project / "Sources/Specs/Spec.vl", """
        module Spec;
        import CoreTesting;
        import Helpers;
        import Production;
        test "first fails" { CoreTesting.AssertEqual(1, 2); }
        test "next passes" { CoreTesting.AssertEqual(Helpers.Expected(), Production.Value()); }
    """)
    call(project, "Build")
    product = project / "Build/Intermediate/Demo.ll"
    assert "TestKit" not in product.read_text() and "@test$" not in product.read_text()
    assert "TestKit" not in (project / ".Velo/ResolvedDependencies.vl").read_text()
    out, err = call(project, "Test", status=1, contains=("FAIL first fails", "PASS next passes"))
    assert "production Main ran" not in out + err
    assert out.index("FAIL first fails") < out.index("PASS next passes")
    assert "TestKit" in (project / "Build/Intermediate/Demo.tests.ll").read_text()

    for name in ("Helpers", "TestKit"):
        source(project, "fn Main() {}", f"import {name};")
        call(project, "Test", status=1, contains=("E0631", name))
        call(project, "Build", status=1, contains=("E0333", name))


def c10(root):
    subprocess.run([sys.executable, Path(__file__).with_name("acceptance_02.py").resolve(),
                    suite.VELO, "--work-dir", root / "Previous"], check=True, timeout=240)
    xora = root / "Xora"
    manifest(xora, platforms="XoraOS(v1.0)")
    source(xora, "fn Main() {}")
    call(xora, "Check")
    call(xora, "Build", status=1, contains=("E0604",))
    assert not (xora / "Build").exists()
    reserved = root / "Component"
    manifest(reserved, kind="Component")
    call(reserved, "Check", status=1, contains=("removed", "Kodiak"))


def c11(root):
    for name, consumer, provider in [("Forward", "A.vl", "Z.vl"), ("Reverse", "Z.vl", "A.vl")]:
        project = root / name
        manifest(project)
        source(project, "fn Main() { CoreTesting.AssertEqual(Stats.Total, 42); }",
               "import Stats; import CoreTesting;")
        write(project / "Sources" / consumer, "module Stats; export const Total = Base + 2;")
        write(project / "Sources" / provider, "module Stats; const Base = 40;")
        call(project, "Check")
        call(project, "Run")

    indirect = root / "Indirect"
    manifest(indirect)
    source(indirect, "fn Main() { CoreTesting.AssertEqual(Stats.Total, 42); }",
           "import Stats; import CoreTesting;")
    write(indirect / "Sources/A.vl", """
        module Stats;
        export const Total: Int = Through() + 2;
        fn Through() => Int { return Read(); }
    """)
    write(indirect / "Sources/Z.vl", """
        module Stats;
        const Base: Int = 40;
        fn Read() => Int { return Base; }
    """)
    call(indirect, "Run")
    write(indirect / "Sources/Z.vl", "module Stats; fn Read() => Int { return Total; }")
    call(indirect, "Run", status=1, contains=("E1010", "Stats.Total", "A.vl"))

    interleaved = root / "Interleaved"
    manifest(interleaved)
    source(interleaved, "fn Main() { CoreTesting.AssertEqual(Stats.Total, 42); }",
           "import Stats; import CoreTesting;")
    write(interleaved / "Sources/A.vl", """
        module Stats;
        const Base = 20;
        export const Total = Middle + 12;
    """)
    write(interleaved / "Sources/B.vl", """
        module Stats;
        const Middle = Base + 10;
        const Independent = False and Later;
        const Later: Bool = not Independent;
    """)
    call(interleaved, "Run")
    ir = (interleaved / "Build/Intermediate/Demo.ll").read_text()
    initialization = ir.split("define void @init$Stats()", 1)[1].split("}", 1)[0]
    assert initialization.index("Stats$Base") < initialization.index("Stats$Middle") < initialization.index("Stats$Total")
    write(interleaved / "Sources/B.vl", "module Stats; const Middle = Total;")
    call(interleaved, "Check", status=1, contains=("E0633", "Total -> Middle -> Total"))
    call(interleaved, "Build", status=1, contains=("E0633", "Total -> Middle -> Total"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("velo", type=Path)
    parser.add_argument("cases", nargs="*")
    parser.add_argument("--work-dir", type=Path)
    args = parser.parse_args()
    suite.VELO = args.velo.resolve(strict=True)
    assert platform.system() == "Linux" and platform.machine() == "x86_64"
    os.environ.setdefault("VELO_RUNTIME_C", str(Path(__file__).resolve().parents[1] / "Sources/Runtime/runtime.c"))
    print(platform.platform(), flush=True)
    for command in ([suite.VELO, "Version"], ["clang", "--version"], ["cc", "--version"], ["ar", "--version"]):
        print(subprocess.check_output(command, text=True).splitlines()[0], flush=True)
    temp = None
    if args.work_dir is None:
        temp = tempfile.TemporaryDirectory(prefix="velo-03-acceptance-")
        directory = Path(temp.name)
    else:
        directory = args.work_dir.resolve()
        directory.mkdir(parents=True)
    failures = []
    for name in args.cases or [f"C{number:02}" for number in range(1, 12)]:
        if not re.fullmatch(r"C(?:0[1-9]|1[01])", name):
            parser.error(f"unknown case: {name}")
        path = directory / name
        path.mkdir()
        try:
            globals()[name.lower()](path)
            print(f"PASS {name}", flush=True)
        except (AssertionError, OSError, subprocess.SubprocessError) as error:
            print(f"FAIL {name}: {error}", flush=True)
            failures.append(name)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))


if __name__ == "__main__":
    main()
