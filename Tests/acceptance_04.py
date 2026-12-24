"""Run the Velo 0.4 protocol acceptance matrix."""

import argparse
import os
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import sys
import tempfile

import acceptance as suite
from acceptance import call, console, local, manifest, source, write


def d01(root):
    subprocess.run([sys.executable, Path(__file__).with_name("acceptance_03.py").resolve(),
                    suite.VELO, "--work-dir", root / "Previous"], check=True, timeout=240)
    console(root, """
        fn protocol(Value: Int) => Int { return Value; }
        fn Main() {
            CoreTesting.AssertEqual(protocol(5), 5);
            var protocol = 5;
            CoreTesting.AssertEqual(protocol, 5);
        }
    """, "import CoreTesting;")
    call(root, "Run")


def d02(root):
    console(root, """
        protocol Describable { fn Describe() => Int; }
        struct Battery: Describable {
            var Level: Int;
            fn Describe(Self: Battery) => Int { Self.Level += 1; return Self.Level; }
        }
        fn Report[T: Describable](Item: T) => Int { return Item.Describe(); }
        fn Main() {
            const Item = Battery { Level: 41 };
            CoreTesting.AssertEqual(Report(Item), 42);
            CoreTesting.AssertEqual(Item.Level, 41);
        }
    """, "import CoreTesting;")
    call(root, "Run")


def d03(root):
    protocol = "protocol Renderable { fn Render(Count: Int, Text: String) => Int; }"
    positive = "fn Render(Self: Item, Copies: Int, Label: String) => Int { return Copies; }"
    console(root, f"""
        {protocol}
        struct Item: Renderable {{ {positive} }}
        fn Use[T: Renderable](Value: T) => Int {{ return Value.Render(7, "copy"); }}
        fn Main() {{ CoreTesting.AssertEqual(Use(Item {{}}), 7); }}
    """, "import CoreTesting;")
    call(root, "Run")
    for method, received in [
        ("", ""),
        ("fn Render(Self: Item, Text: String, Count: Int) => Int { return Count; }", "Render(String, Int) => Int"),
        ("fn Render(Self: Item, Count: Float, Text: String) => Int { return 1; }", "Render(Float, String) => Int"),
        ('fn Render(Self: Item, Count: Int, Text: String) => String { return Text; }', "Render(Int, String) => String"),
    ]:
        source(root, f"{protocol} struct Item: Renderable {{ {method} }} fn Main() {{}}")
        expected = ("E0404", "Render(Int, String) => Int")
        if received:
            expected += (received,)
        call(root, "Check", status=1, contains=expected)


def d04(root):
    manifest(root)
    for input_text, expected in [
        ("protocol Empty {}", ("E0402", "at least one")),
        ("protocol Bad { fn Read(); fn Read(); }", ("E0402", "First declared", "Read")),
        ("protocol Bad { fn Read() {} }", ("E0402", "cannot have a body")),
        ("protocol Bad { fn Read(Self: Int); }", ("E0402", "omit the explicit receiver")),
        ("protocol P { fn Read(); } struct Item: P, P { fn Read(Self: Item) {} }", ("E0403", "Item", "P")),
        ("struct Other {} struct Item: Other {}", ("E0403", "Other", "not a protocol")),
    ]:
        source(root, f"{input_text} fn Main() {{}}")
        call(root, "Check", status=1, contains=expected)


def d05(root):
    definitions = """
        protocol P { fn Number() => Int; }
        struct Item: P { fn Number(Self: Item) => Int { return 42; } }
        struct Wrapped[T]: P {
            const Value: T;
            fn Number(Self: Wrapped[T]) => Int { return 42; }
        }
        fn Read[T: P](Value: T) => Int { return Value.Number(); }
    """
    console(root, definitions + """
        fn Forward[T: P](Value: T) => Int { return Read(Value); }
        fn Main() {
            CoreTesting.AssertEqual(Read(Item {}), 42);
            CoreTesting.AssertEqual(Read[Item](Item {}), 42);
            CoreTesting.AssertEqual(Forward(Item {}), 42);
            CoreTesting.AssertEqual(Read(Wrapped[String] { Value: "stored" }), 42);
        }
    """, "import CoreTesting;")
    call(root, "Run")
    source(root, definitions.replace("Item: P", "Item") + "fn Main() { Read(Item {}); Read[Item](Item {}); }")
    _, err = call(root, "Check", status=1, contains=("E0405", "Read", "Item", "protocol 'P'"))
    assert err.count("E0405") == 2
    source(root, definitions + "fn Extra[T: P](Value: T) => Int { return Value.Other(); } fn Main() {}")
    call(root, "Check", status=1, contains=("E0407", "T", "Other"))


def d06(root):
    manifest(root)
    write(root / "Sources/Reports.vl", """
        module Reports;
        export protocol Seen { fn Number() => Int; }
        protocol Hidden { fn Number() => Int; }
        export fn ReportText[T: Seen](Value: T) => Int { return Value.Number(); }
    """)
    source(root, """
        struct Item: Seen { fn Number(Self: Item) => Int { return 4; } }
        fn Main() { CoreTesting.AssertEqual(ReportText(Item {}), 4); }
    """, "import Reports; import CoreTesting;")
    call(root, "Run")
    call(root, "Lint")
    for name, message in [("Hidden", "private"), ("Missing", "not visible")]:
        source(root, f"fn Call[T: {name}](Value: T) {{}} fn Main() {{}}", "import Reports;")
        call(root, "Check", status=1, contains=("E0401", name, message))
    write(root / "Sources/Other.vl", "module Other; export protocol Seen { fn Number() => Int; }")
    source(root, "fn Call[T: Seen](Value: T) {} fn Main() {}", "import Reports; import Other;")
    call(root, "Check", status=1, contains=("E0401", "Ambiguous", "Seen"))
    source(root, "protocol Private { fn Number() => Int; } export fn Leak[T: Private](Value: T) {} fn Main() {}")
    call(root, "Check", status=1, contains=("E0406", "Private", "Demo"))


def d07(root):
    manifest(root)
    write(root / "Sources/Reports.vl", """
        module Reports;
        export protocol P { fn Number() => Int; }
        export fn Get[T: P](Value: T) => Int { return Value.Number(); }
    """)
    definition = """
        module Models;
        import Reports;
        export struct Item: P { fn Number(Self: Item) => Int { return 42; } }
    """
    models = root / "Sources/Models.vl"
    write(models, definition)
    source(root, "fn Main() { CoreTesting.AssertEqual(Reports.Get(Item {}), 42); }",
           "import Reports; import Models; import CoreTesting;")
    call(root, "Run")
    source(root, "fn Main() { var Value = Item {}; CoreTesting.AssertEqual(Value.Number(), 42); }",
           "import Models; import CoreTesting;")
    call(root, "Check", status=1, contains=("E0408", "Number", "Models", "private"))
    write(models, definition.replace("fn Number", "export fn Number"))
    call(root, "Run")


def package(root):
    library = root / "Reports"
    manifest(library, "Reports", "Library")
    source(library, """
        export protocol Describable { fn Describe() => String; }
        fn Verify() {}
        export fn ReportText[T: Describable](Report: T) => String {
            Verify();
            return Report.Describe();
        }
    """, module="Reports")
    call(library, "Build")
    shutil.move(library / "Sources", root / "LibrarySources")
    client = root / "Client"
    manifest(client, extra=f'Dependencies {{ {local("Reports", "../Reports")} }};')
    source(client, """
        struct Battery: Describable { fn Describe(Self: Battery) => String { return "charged"; } }
        fn Main() { CoreTesting.AssertEqual(ReportText(Battery {}), "charged"); }
    """, "import Reports; import CoreTesting;")
    return library, client


def d08(root):
    library, client = package(root)
    assert (library / "Build/libReports.a").is_file() and not (library / "Sources").exists()
    call(client, "Run")
    ir = (client / "Build/Intermediate/Demo.ll").read_text()
    assert "define linkonce_odr %VeloString* @specialized$" in ir
    assert "declare void @v$Reports$Verify()" in ir
    source(client, "fn Main() { Reports.Verify(); }", "import Reports;")
    call(client, "Check", status=1, contains=("E0337", "Verify"))

    models = root / "Models"
    manifest(models, "Models", "Library", f'Dependencies {{ {local("Reports", "../Reports")} }};')
    source(models, """
        export struct Preset: Describable {
            fn Describe(Self: Preset) => String { return "precompiled"; }
        }
    """, "import Reports;", "Models")
    call(models, "Build")
    shutil.move(models / "Sources", root / "ModelSources")
    manifest(client, extra=f'Dependencies {{ {local("Models", "../Models")} }};')
    source(client, """
        fn Main() { CoreTesting.AssertEqual(Reports.ReportText(Preset {}), "precompiled"); }
    """, "import Models; import Reports; import CoreTesting;")
    call(client, "Run")
    source(client, "fn Main() { var Item = Preset {}; Item.Describe(); }", "import Models;")
    call(client, "Check", status=1, contains=("E0408", "Describe", "Models"))


def d09(root):
    library, client = package(root)
    artifact = library / "Build/Reports.vlm"
    original = artifact.read_bytes()
    offset = len(b"VELOMOD\n")
    artifact.write_bytes(original[:offset] + struct.pack("<Q", 99) + original[offset + 8:])
    call(client, "Build", status=1, contains=("E0409", "Reports.vlm", "Rebuild"))
    assert not (client / "Build").exists()
    target = b"x86_64-pc-linux-gnu"
    alternative = b"aarch64-pc-linux-gnu"
    artifact.write_bytes(original.replace(struct.pack("<Q", len(target)) + target,
                                          struct.pack("<Q", len(alternative)) + alternative, 1))
    call(client, "Check", status=1, contains=("E0409", "Reports.vlm", "target differs"))
    artifact.write_bytes(original)
    call(client, "Run")


def d10(root):
    console(root, """
        protocol P { fn Read() => Int; }
        struct Item: P {}
        fn Use[T: P](Value: T) => Int { return Value.Read(); }
        fn Unsupported(Value: P) {}
        fn Main() { Use(Item {}); Use[Item](Item {}); var Value = Missing; }
    """)
    for command in ("Check", "Build"):
        _, err = call(root, command, status=1, contains=("E0404", "E0318", "Missing", "Unknown type 'P'"))
        assert err.count("E0404") == 1 and "E0405" not in err
    assert not (root / "Build").exists()
    write(root / "Sources/Left.vl", """
        module Left;
        export protocol P { fn Read() => Int; }
        export fn Use[T: P](Value: T) => Int { return Value.Read(); }
    """)
    write(root / "Sources/Right.vl", "module Right; export protocol P { fn Read() => Int; }")
    source(root, """
        struct Item: P { fn Read(Self: Item) => Int { return 42; } }
        fn Main() { Left.Use(Item {}); }
    """, "import Left; import Right;")
    _, err = call(root, "Check", status=1, contains=("E0401", "Ambiguous", "P"))
    assert "E0405" not in err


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
    temporary = None
    if args.work_dir is None:
        temporary = tempfile.TemporaryDirectory(prefix="velo-04-acceptance-")
        directory = Path(temporary.name)
    else:
        directory = args.work_dir.resolve()
        directory.mkdir(parents=True)
    failures = []
    for name in args.cases or [f"D{number:02}" for number in range(1, 11)]:
        if not re.fullmatch(r"D(?:0[1-9]|10)", name):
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
