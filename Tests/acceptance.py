"""Run the Velo 0.1 acceptance matrix with the official CLI on Linux x86-64."""

import argparse
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
from textwrap import dedent


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(dedent(text).lstrip("\n"), encoding="utf-8")


def call(directory, *args, status=0, contains=(), stdin=None):
    command = [str(VELO), *args]
    print(f"  {directory}: {command!r} -> {status}", flush=True)
    result = subprocess.run(command, cwd=directory, input=stdin, capture_output=True, timeout=30)
    stdout = result.stdout.decode("utf-8")
    stderr = result.stderr.decode("utf-8")
    if result.returncode != status or not all(value in stdout + stderr for value in contains):
        raise AssertionError(f"exit {result.returncode}: stdout={stdout!r}, stderr={stderr!r}")
    return stdout, stderr


def manifest(root, name="Demo", kind="Console", extra="", platforms="Linux(v1.0)"):
    entry = 'EntryPoint: "Sources/Main.vl"' if kind == "Console" else f'PublicModule: "{name}"'
    write(root / "Package.vl", f"""
        import PackageTool;
        package {{
            Name: "{name}", Version: "0.1.0", Type: "{kind}", {entry},
            Platforms {{ {platforms} }};
            {extra}
        }};
    """)


def source(root, body, imports="", module="Demo"):
    write(root / "Sources/Main.vl", f"module {module};\n{imports}\n{dedent(body)}")


def console(root, body, imports=""):
    manifest(root)
    source(root, body, imports)


def local(name, path, version="0.1.0"):
    return f'{name} {{ Version: "{version}", Path: "{path}" }}'


def a01(root):
    call(root, "New", "Demo", "-Console")
    demo = root / "Demo"
    source(demo, """
        fn Main() {
            for Argument in Process.Arguments() { Console.WriteLine(Argument); }
        }
    """, "import Core;")
    out, err = call(demo, "Run", "--", "dos palabras", "it's UTF-8: ñ", "")
    assert out.splitlines()[1:] == ["dos palabras", "it's UTF-8: ñ", ""] and not err
    assert os.access(demo / "Build/Demo", os.X_OK)
    call(demo, "Run", "--", b"\xff", status=1, contains=("E1001",))
    source(demo, "fn Main() => Int { return 7; }")
    call(demo, "Run", status=7)


def a02(root):
    call(root, "New", "Tools", "-Library")
    library = root / "Tools"
    call(library, "Check")
    call(library, "Test", contains=("PASS Hello returns greeting",))
    write(library / "Sources/Tools.vl", """
        module Tools;
        import Internal;
        export const Base: Int = Internal.Start;
        export struct Measure { var Count: Int; }
        export fn Get() => Int { return Base + 1; }
        fn Hidden() => Int { return 99; }
    """)
    write(library / "Sources/Internal.vl", "module Internal;\nexport const Start: Int = 41;")
    call(library, "Build")
    archive = library / "Build/libTools.a"
    assert archive.read_bytes().startswith(b"!<arch>\n")
    consumer = root / "Consumer"
    generated = (library / "Package.vl").read_text()
    package_version = re.search(r'\bVersion:\s*"([^"]+)"', generated).group(1)
    manifest(consumer, extra=f'Dependencies {{ {local("Tools", "../Tools", package_version)} }};')
    source(consumer, """
        var Total: Int = Tools.Get();
        fn Main() {
            var Value = Measure { Count: Total };
            Console.WriteLine(Core.ToString(Value.Count));
        }
    """, "import Core; import Tools;")
    call(consumer, "Run", contains=("\n42\n",))
    source(consumer, "fn Main() { Tools.Hidden(); }", "import Tools;")
    call(consumer, "Check", status=1, contains=("E0337",))
    source(consumer, "fn Main() {}", "import Internal;")
    call(consumer, "Check", status=1, contains=("E0337",))


def a03(root):
    results = []
    for name in ("First", "Second"):
        demo = root / name
        manifest(demo, extra="Dependencies { Core(v1.0) };", platforms="Linux(v1.0), XoraOS(v1.0)")
        source(demo, 'fn Main() { Console.WriteLine(Process.Arguments()[0]); }', "import Core;")
        call(demo, "Build")
        ir = demo / "Build/Intermediate/Demo.ll"
        assert "define i32 @main" in ir.read_text()
        assert list((demo / "Build").iterdir()) and not list(demo.rglob("*XoraOS*"))
        process = subprocess.run([demo / "Build/Demo", "same"], cwd=demo, capture_output=True, timeout=10)
        lock = (demo / ".Velo/ResolvedDependencies.vl").read_text()
        results.append((process.returncode, process.stdout, process.stderr, lock))
    assert results[0] == results[1] and results[0][:3] == (0, b"same\n", b"")
    xora = root / "Xora"
    manifest(xora, platforms="XoraOS(v1.0)")
    source(xora, "fn Main() {}")
    call(xora, "Check")
    call(xora, "Build", status=1, contains=("E0604",))
    call(xora, "Test", status=1, contains=("E0604",))
    assert not (xora / "Build").exists()


def a04(root):
    console(root, r"""
        /* Café */
        fn Count() => Int {
            var Total = 0;
            for Value in [1, 2, 3, 4] {
                if Value == 1 { continue; }
                elif Value == 4 { break; }
                else { Total += Value; }
            }
            while Total < 6 { Total += 1; }
            return Total;
        }
        fn Main() {
            // Escape de Unicode e interpolación.
            var Number = Count();
            var Flag = True;
            var Decimal = 2.5;
            var Letter = '\u{F1}';
            var Text = "café";
            Console.WriteLine("{Number} {Flag} {Decimal} {Letter} {Text} {{ok}}\t\"x\"");
        }
    """, "import Core;")
    call(root, "Run", contains=('6 True 2.5 ñ café {ok}\t"x"\n',))
    for invalid in [r'var X = "\q";', 'var X = 1 < 2 < 3;', 'var X = "{Missing}";', 'var X = "{1 + 2}";']:
        source(root, f"fn Main() {{ {invalid} }}")
        _, err = call(root, "Check", status=1)
        assert re.search(r"Main\.vl:\d+:\d+: error E\d{4}:", err)
    (root / "Sources/Main.vl").write_bytes(b'module Demo; fn Main() { var Text = "\xff"; }')
    call(root, "Check", status=1, contains=("E0009",))


def a05(root):
    console(root, """
        struct Box { var Data: List[Option[Int]]; }
        fn Read(Value: Box) => Option[Int] { return Value.Data[0]; }
        fn Main() {
            var Value = Box { Data: [Some(7)] };
            if let Some(Number) = Read(Value) { Console.WriteLine(Core.ToString(Number)); }
        }
    """, "import Core;")
    call(root, "Run", contains=("\n7\n",))
    for body in [
        'fn Bad() => Int { return "wrong"; } fn Main() {}',
        'fn Main() { if True { var Inside = 1; } var Outside = Inside; }',
        'fn Main() { var Mixed = 1 + 2.5; }',
        'fn Main() { var Items: List[Int, Int] = []; }',
    ]:
        source(root, body)
        call(root, "Check", status=1, contains=("error E",))


def a06(root):
    console(root, """
        struct Box { var Data: List[Int]; const Fixed: Int; }
        fn Change(Value: Box, Items: List[Int], MapValue: Map[String, Int]) {
            Value.Data[0] = 30;
            Items[0] = 60;
            MapValue = CoreCollections.Insert(MapValue, "a", 90);
        }
        fn Main() {
            var Items = [1];
            var Original = Box { Data: Items, Fixed: 7 };
            var Copy = Original;
            Copy.Data[0] = 3;
            var Other = Items;
            Other[0] = 6;
            var Mapping = ["a": 2];
            var Changed = CoreCollections.Insert(Mapping, "a", 9);
            Change(Original, Items, Mapping);
            CoreTesting.AssertEqual(Original.Data, [1]);
            CoreTesting.AssertEqual(Copy.Data, [3]);
            CoreTesting.AssertEqual(Items, [1]);
            CoreTesting.AssertEqual(Other, [6]);
            CoreTesting.AssertEqual(Mapping, ["a": 2]);
            CoreTesting.AssertEqual(Changed, ["a": 9]);
        }
    """, "import CoreTesting; import CoreCollections;")
    call(root, "Run")
    source(root, """
        struct Box { const Count: Int; }
        fn Main() {
            const Items = [1]; Items[0] = 2;
            var Value = Box { Count: 1 }; Value.Count = 2;
        }
    """)
    _, err = call(root, "Check", status=1)
    assert err.count("E0311") == 2


def a07(root):
    console(root, """
        struct Box { var Items: List[Int]; }
        fn Main() {
            var Empty: List[Int] = [];
            var EmptyMap: Map[String, Int] = [];
            CoreTesting.AssertEqual(CoreCollections.Length(Empty), 0);
            CoreTesting.AssertEqual(CoreCollections.Length(EmptyMap), 0);
            var Original = Box { Items: [4] };
            var Wrapped = Some(Original);
            var Copy = Wrapped;
            if let Some(Value) = Copy { var Mutable = Value; Mutable.Items[0] = 9; }
            if let Some(Value) = Wrapped { CoreTesting.AssertEqual(Value.Items[0], 4); }
            var Success: Result[Box, TextError] = Ok(Original);
            if let Ok(Value) = Success { var Mutable = Value; Mutable.Items[0] = 8; }
            if let Ok(Value) = Success { CoreTesting.AssertEqual(Value.Items[0], 4); }
            var Failure: Result[Int, String] = Err("no");
            if let Err(Value) = Failure { CoreTesting.AssertEqual(Value, "no"); }
            var Values = ["a": 4];
            if let Some(Value) = Values["a"] { CoreTesting.AssertEqual(Value, 4); }
            if let None = Values["b"] { Console.WriteLine("absent"); }
        }
    """, "import Core; import CoreCollections; import CoreTesting; import CoreErrors;")
    call(root, "Run", contains=("\nabsent\n",))
    source(root, "fn Main() { var Items = [1]; var X = Items[-1]; }")
    call(root, "Run", status=1, contains=("E1002",))
    source(root, "fn Main() { if let Some(X) = Some(1) {} var Y = X; }")
    call(root, "Check", status=1, contains=("E0318",))
    source(root, 'fn Main() { var M = ["a": 1]; M["a"] = 2; }')
    call(root, "Check", status=1, contains=("E0310",))


def a08(root):
    console(root, """
        fn Main() {
            CoreTesting.AssertEqual(-9223372036854775808 + 9223372036854775807, -1);
            CoreTesting.AssertEqual(-7 / 3, -2);
            CoreTesting.AssertEqual(-7 % 3, -1);
        }
    """, "import CoreTesting;")
    call(root, "Run")
    for expression, code in [
        ("1 / 0", "E1003"), ("1 % 0", "E1003"), ("-Min", "E1004"),
        ("Max + 1", "E1004"), ("Min - 1", "E1004"), ("Max * 2", "E1004"),
        ("Min / -1", "E1004"),
    ]:
        source(root, f"""
            fn Main() {{
                var Min = -9223372036854775808;
                var Max = 9223372036854775807;
                var Value = {expression};
            }}
        """)
        call(root, "Run", status=1, contains=(code, "Main.vl:"))
    source(root, "fn Main() { var Value = 9223372036854775808; }")
    call(root, "Check", status=1, contains=("E0316",))


def a09(root):
    console(root, """
        fn Main() {
            var Nan = 0.0 / 0.0;
            var Inf = 1.0 / 0.0;
            CoreTesting.AssertFalse(Nan == Nan);
            CoreTesting.AssertTrue(Nan != Nan);
            CoreTesting.AssertEqual(Core.ToString(Inf), "Infinity");
            CoreTesting.AssertEqual(Core.ToString(CoreMath.Min(Nan, 1.0)), "NaN");
            CoreTesting.AssertEqual(Core.ToString(CoreMath.Min(1.0, Nan)), "NaN");
            CoreTesting.AssertEqual(Core.ToString(CoreMath.Max(Nan, 1.0)), "NaN");
            CoreTesting.AssertEqual(Core.ToString(CoreMath.Max(1.0, Nan)), "NaN");
            CoreTesting.AssertEqual(CoreMath.Round(2.5), 3.0);
            CoreTesting.AssertEqual(CoreMath.Round(-2.5), -3.0);
            CoreTesting.AssertEqual(Core.ToFloat(9007199254740993), 9007199254740992.0);
            if let Ok(Value) = Core.ToInt(-9223372036854775808.0) {
                CoreTesting.AssertEqual(Value, -9223372036854775808);
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = Core.ToInt(9223372036854775808.0) {
                CoreTesting.AssertEqual(Error.Code, "OutOfRange");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = Core.ToInt(Inf) {
                CoreTesting.AssertEqual(Error.Code, "NonFinite");
            } else { CoreTesting.AssertTrue(False); }
        }
    """, "import Core; import CoreMath; import CoreTesting;")
    call(root, "Run")


def a10(root):
    console(root, """
        fn Main() {
            var Zero = 0;
            CoreTesting.AssertEqual(1 + 2 * 3, 7);
            CoreTesting.AssertEqual(10 - 3 - 2, 5);
            CoreTesting.AssertEqual((1 + 2) * 3, 9);
            CoreTesting.AssertTrue(True or False and False);
            CoreTesting.AssertFalse(False and (1 / Zero == 0));
            CoreTesting.AssertTrue(True or (1 / Zero == 0));
        }
    """, "import CoreTesting;")
    call(root, "Run")


def a11(root):
    demo = root / "App"
    source(demo, "fn Main() {}")
    manifest(demo, extra="Dependencies { Core(v1.0) };")
    call(demo, "Build")
    lock = (demo / ".Velo/ResolvedDependencies.vl").read_text()
    assert 'dependency Core version "v1.0"' in lock
    for extra, code in [
        ('Name: "Again"', "E0407"), ('Mystery: "no"', "E0408"),
        ("Build {", "E0400"),
        (f'Dependencies {{ {local("Missing", "../Missing")} }};', "E0501"),
    ]:
        manifest(demo, extra=extra)
        call(demo, "Check", status=1, contains=(code,))
    write(demo / "Package.vl", "import PackageTool; package { Name: \"App\" };")
    call(demo, "Check", status=1, contains=("E0412", "required"))
    library = root / "Libs/Tools"
    other = root / "Sibling"
    manifest(library, "Tools", "Library", f'Dependencies {{ {local("Sibling", "../../Sibling")} }};')
    source(library, "export fn Value() => Int { return Sibling.Value(); }", "import Sibling;", "Tools")
    manifest(other, "Sibling", "Library")
    source(other, "export fn Value() => Int { return 42; }", module="Sibling")
    manifest(demo, extra=f'Dependencies {{ {local("Tools", "../Libs/Tools", "1.0.0")} }};')
    call(demo, "Check", status=1, contains=("E0504",))
    manifest(demo, extra=f'Dependencies {{ {local("Tools", "../Libs/Tools")} }};')
    source(demo, "fn Main() { CoreTesting.AssertEqual(Tools.Value(), 42); }", "import Tools; import CoreTesting;")
    call(demo, "Run")
    source(demo, "fn Main() {}", module="Tools")
    call(demo, "Check", status=1, contains=("E0338",))
    manifest(other, "Sibling", "Library", f'Dependencies {{ {local("Tools", "../Libs/Tools")} }};')
    call(demo, "Check", status=1, contains=("E0505",))


def a12(root):
    console(root, """
        fn Main() {
            if let Ok(Unit) = Console.Write("first") {} else { CoreTesting.AssertTrue(False); }
            if let Ok(Unit) = Console.WriteLine("second") {} else { CoreTesting.AssertTrue(False); }
            CoreTesting.AssertEqual(Process.Arguments(), ["arg"]);
            if let Ok(Line) = Console.ReadLine() {
                if let Some(Value) = Line { CoreTesting.AssertEqual(Value, ""); }
                else { CoreTesting.AssertTrue(False); }
            } else { CoreTesting.AssertTrue(False); }
            if let Ok(Line) = Console.ReadLine() {
                if let None = Line {} else { CoreTesting.AssertTrue(False); }
            } else { CoreTesting.AssertTrue(False); }
            CoreTesting.AssertEqual(Core.ToString(7), "7");
            CoreTesting.AssertEqual(Core.ToString(2.5), "2.5");
            CoreTesting.AssertEqual(Core.ToString(True), "True");
            CoreTesting.AssertEqual(Core.ToString('ñ'), "ñ");
            CoreTesting.AssertEqual(Core.ToString("text"), "text");
            CoreTesting.AssertEqual(Core.ToFloat(7), 7.0);
            if let Ok(Value) = Core.ToInt(-1.9) { CoreTesting.AssertEqual(Value, -1); }
            else { CoreTesting.AssertTrue(False); }
            CoreTesting.AssertEqual(CoreText.Length("é🌞"), 2);
            CoreTesting.AssertTrue(CoreText.Contains("café", "fé"));
            CoreTesting.AssertFalse(CoreText.Contains("café", "CAF"));
            CoreTesting.AssertTrue(CoreText.StartsWith("café", "ca"));
            CoreTesting.AssertTrue(CoreText.EndsWith("café", "fé"));
            CoreTesting.AssertEqual(CoreText.Trim("  café　"), "café");
            if let Ok(Parts) = CoreText.Split(",a,,", ",") {
                CoreTesting.AssertEqual(Parts, ["", "a", "", ""]);
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreText.Split("x", "") {
                CoreTesting.AssertEqual(Error.Code, "EmptySeparator");
                CoreTesting.AssertTrue(CoreText.Length(Error.Message) > 0);
            } else { CoreTesting.AssertTrue(False); }
            if let Ok(Value) = CoreText.ParseInt("-7") { CoreTesting.AssertEqual(Value, -7); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreText.ParseInt("7x") { CoreTesting.AssertEqual(Error.Code, "InvalidNumber"); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreText.ParseInt("9223372036854775808") {
                CoreTesting.AssertEqual(Error.Code, "OutOfRange");
            } else { CoreTesting.AssertTrue(False); }
            if let Ok(Value) = CoreText.ParseFloat("+1.5e2") { CoreTesting.AssertEqual(Value, 150.0); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreText.ParseFloat("NaN") { CoreTesting.AssertEqual(Error.Code, "InvalidNumber"); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreText.ParseFloat("1e999") { CoreTesting.AssertEqual(Error.Code, "OutOfRange"); }
            else { CoreTesting.AssertTrue(False); }
            var Items = [1, 2];
            CoreTesting.AssertEqual(CoreCollections.Length(Items), 2);
            CoreTesting.AssertEqual(CoreCollections.Append(Items, 3), [1, 2, 3]);
            CoreTesting.AssertEqual(CoreCollections.RemoveAt(Items, 0), [2]);
            CoreTesting.AssertEqual(Items, [1, 2]);
            var Values = ["x": 1, "y": 2];
            CoreTesting.AssertEqual(CoreCollections.Length(Values), 2);
            CoreTesting.AssertEqual(CoreCollections.Insert(Values, "x", 3), ["x": 3, "y": 2]);
            CoreTesting.AssertEqual(CoreCollections.Remove(Values, "y"), ["x": 1]);
            CoreTesting.AssertEqual(CoreCollections.Remove(Values, "z"), Values);
            CoreTesting.AssertTrue(CoreCollections.ContainsKey(Values, "x"));
            CoreTesting.AssertFalse(CoreCollections.ContainsKey(Values, "z"));
            if let Ok(Unit) = CoreFileSystem.CreateDirectory("data") {} else { CoreTesting.AssertTrue(False); }
            if let Ok(Unit) = CoreFileSystem.WriteText("data/z", "é") {} else { CoreTesting.AssertTrue(False); }
            if let Ok(Unit) = CoreFileSystem.WriteText("data/a", "") {} else { CoreTesting.AssertTrue(False); }
            if let Ok(Text) = CoreFileSystem.ReadText("data/z") { CoreTesting.AssertEqual(Text, "é"); }
            else { CoreTesting.AssertTrue(False); }
            if let Ok(Names) = CoreFileSystem.ListDirectory("data") { CoreTesting.AssertEqual(Names, ["a", "z"]); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.CreateDirectory("data") {
                CoreTesting.AssertEqual(Error.Code, "AlreadyExists");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.ReadText("absent") { CoreTesting.AssertEqual(Error.Code, "NotFound"); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.ReadText("invalid") {
                CoreTesting.AssertEqual(Error.Code, "InvalidEncoding");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.ReadText("data") { CoreTesting.AssertEqual(Error.Code, "IsDirectory"); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.ListDirectory("data/a") {
                CoreTesting.AssertEqual(Error.Code, "NotDirectory");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.WriteText("data", "x") {
                CoreTesting.AssertEqual(Error.Code, "IsDirectory");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.CreateDirectory("") {
                CoreTesting.AssertEqual(Error.Code, "InvalidPath");
            } else { CoreTesting.AssertTrue(False); }
            CoreTesting.AssertEqual(CoreMath.Abs(-2), 2);
            CoreTesting.AssertEqual(CoreMath.Abs(-2.5), 2.5);
            CoreTesting.AssertEqual(CoreMath.Min(2, 1), 1);
            CoreTesting.AssertEqual(CoreMath.Min(2.0, 1.0), 1.0);
            CoreTesting.AssertEqual(CoreMath.Max(2, 1), 2);
            CoreTesting.AssertEqual(CoreMath.Max(2.0, 1.0), 2.0);
            CoreTesting.AssertEqual(CoreMath.Floor(-2.1), -3.0);
            CoreTesting.AssertEqual(CoreMath.Ceil(-2.1), -2.0);
            CoreTesting.AssertEqual(CoreMath.Round(2.5), 3.0);
            if let Ok(Value) = CoreMath.Sqrt(9.0) { CoreTesting.AssertEqual(Value, 3.0); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreMath.Sqrt(-1.0) { CoreTesting.AssertEqual(Error.Code, "DomainError"); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreMath.Sqrt(1.0 / 0.0) { CoreTesting.AssertEqual(Error.Code, "NonFinite"); }
            else { CoreTesting.AssertTrue(False); }
        }
    """, "import Core; import CoreText; import CoreCollections; import CoreFileSystem; import CoreMath; import CoreTesting;")
    (root / "invalid").write_bytes(b"\xff")
    call(root, "Run", "--", "arg", stdin=b"\n", contains=("\nfirstsecond\n",))
    source(root, """
        fn Main() {
            if let Err(Error) = Console.ReadLine() {
                CoreTesting.AssertEqual(Error.Code, "InvalidEncoding");
            } else { CoreTesting.AssertTrue(False); }
        }
    """, "import Core; import CoreTesting;")
    call(root, "Run", stdin=b"\xff\n")
    source(root, """
        fn Main() {
            if let Err(Error) = Console.Write("x") {
                CoreTesting.AssertEqual(Error.Code, "IOFailure");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = Console.WriteLine("x") {
                CoreTesting.AssertEqual(Error.Code, "IOFailure");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = Console.ReadLine() {
                CoreTesting.AssertEqual(Error.Code, "IOFailure");
            } else { CoreTesting.AssertTrue(False); }
        }
    """, "import Core; import CoreTesting;")
    call(root, "Build")
    print("  Build/Demo with directory stdin and /dev/full stdout -> 0", flush=True)
    with open("/dev/full", "wb") as full:
        directory_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
        try:
            process = subprocess.run([root / "Build/Demo"], cwd=root, stdin=directory_fd,
                                     stdout=full, stderr=subprocess.PIPE, timeout=10)
        finally:
            os.close(directory_fd)
    assert process.returncode == 0, process.stderr
    invalid_entry = os.fsencode(root / "data") + b"/\xff"
    with open(invalid_entry, "wb"):
        pass
    blocked = root / "blocked"
    blocked.touch(mode=0)
    source(root, """
        fn Main() {
            if let Err(Error) = CoreFileSystem.ListDirectory("data") {
                CoreTesting.AssertEqual(Error.Code, "InvalidEncoding");
            } else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = CoreFileSystem.WriteText("/dev/full", "x") {
                CoreTesting.AssertEqual(Error.Code, "IOFailure");
            } else { CoreTesting.AssertTrue(False); }
        }
    """, "import CoreFileSystem; import CoreTesting;")
    call(root, "Run")
    if os.geteuid() != 0:
        source(root, """
            fn Main() {
                if let Err(Error) = CoreFileSystem.ReadText("blocked") {
                    CoreTesting.AssertEqual(Error.Code, "PermissionDenied");
                } else { CoreTesting.AssertTrue(False); }
            }
        """, "import CoreFileSystem; import CoreTesting;")
        call(root, "Run")
    for expression, code in [
        ("CoreCollections.RemoveAt([1], 1)", "E1002"),
        ("CoreMath.Abs(-9223372036854775808)", "E1004"),
        ("CoreTesting.AssertTrue(False)", "E1005"),
        ("CoreTesting.AssertFalse(True)", "E1005"),
    ]:
        source(root, f"fn Main() {{ {expression}; }}", "import CoreCollections; import CoreMath; import CoreTesting;")
        call(root, "Run", status=1, contains=(code,))


def a13(root):
    console(root, "fn Main() {}")
    call(root, "Check")
    assert not (root / "Build").exists() and not (root / ".Velo").exists()
    source(root, """
        fn Main() {
            var First: Int = Missing + 1;
            var Second: Bool = 2;
        }
    """)
    for command in ("Check", "Build"):
        _, err = call(root, command, status=1)
        diagnostics = re.findall(r"Main\.vl:(\d+):\d+: error E\d{4}:", err)
        assert diagnostics == ["5", "6"], err
    assert not (root / "Build").exists() and not (root / ".Velo").exists()


def a14(root):
    console(root, "fn Main() {}")
    first = root / "Tests/First.vl"
    write(first, """
        module First;
        import CoreTesting;
        test "fails" { CoreTesting.AssertEqual(1, 2); }
    """)
    write(root / "Tests/Second.vl", """
        module Second;
        import CoreTesting;
        test "passes" { CoreTesting.AssertTrue(True); }
    """)
    out, _ = call(root, "Test", status=1, contains=("FAIL fails", "E1005", "PASS passes"))
    assert out.index("FAIL fails") < out.index("PASS passes")
    write(first, """
        module First;
        import CoreTesting;
        test "succeeds" { CoreTesting.AssertFalse(False); }
    """)
    call(root, "Test", contains=("PASS succeeds", "PASS passes"))
    manifest(root, extra='Tests { Directory: "Specs", Enabled: True };')
    shutil.move(root / "Tests", root / "Specs")
    call(root, "Test", contains=("PASS succeeds", "PASS passes"))
    manifest(root, extra='Tests { Directory: "Specs", Enabled: False };')
    call(root, "Test", contains=("Tests are disabled",))


def a15(root):
    package = root / "Package.vl"
    main = root / "Sources/Main.vl"
    write(package, 'import PackageTool;package{/*manifest*/Name:"Demo",Version:"0.1.0",Type:"Console",EntryPoint:"Sources/Main.vl",Platforms{Linux(v1.0)};};')
    write(main, r'''
        module Demo;import Core;import CoreText;//line
        fn Main(){var V=1+2;/*block*/if not False{Console.WriteLine("{{ok}} {V}\t");}else{Console.WriteLine("no");}}
    ''')
    initial = (package.read_bytes(), main.read_bytes())
    call(root, "Format", "--check", status=1, contains=("Would format:",))
    assert (package.read_bytes(), main.read_bytes()) == initial
    call(root, "Format")
    formatted = (package.read_bytes(), main.read_bytes())
    assert formatted != initial
    assert b"/*manifest*/" in formatted[0] and b"};" in formatted[0]
    assert all(text in formatted[1] for text in (b"//line", b"/*block*/", b"{{ok}} {V}\\t", b"} else", b"1 + 2", b"not False"))
    assert formatted[1].index(b"import Core;") < formatted[1].index(b"import CoreText;")
    call(root, "Format")
    call(root, "Format", "--check")
    assert (package.read_bytes(), main.read_bytes()) == formatted
    call(root, "Check")
    broken = b"module Demo; fn Main( {\n"
    main.write_bytes(broken)
    call(root, "Format", "Sources/Main.vl", status=1, contains=("Main.vl:", "error E"))
    assert main.read_bytes() == broken


def a16(root):
    console(root, 'fn Main() { var bad_name = 1; Console.WriteLine(Core.ToString(bad_name)); }',
            "import Core; import CoreText;")
    main = root / "Sources/Main.vl"
    initial = main.read_bytes()
    _, err = call(root, "Lint", status=1, contains=("W0001", "bad_name", "W0002", "Unused import 'CoreText'"))
    assert "Unused import 'Core'" not in err and main.read_bytes() == initial
    call(root, "Check")
    source(root, "fn Main() {}", "import Core;")
    call(root, "Lint", status=1, contains=("Unused import 'Core'",))


def a17(root):
    for args in [(), ("NoSuchCommand",), ("Build", "--bad"), ("Run", "x", "--"), ("Format", "--bad"),
                 ("New", "Demo", "-Console", "-Library")]:
        call(root, *args, status=2)
    manifest(root, kind="Application")
    call(root, "Build", status=1, contains=("reserved",))
    assert not (root / "Build").exists()
    console(root, "fn Main() { match 1 {} }")
    call(root, "Check", status=1, contains=("error E",))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("velo", type=Path)
    parser.add_argument("cases", nargs="*", help="acceptance IDs; defaults to A01–A17")
    parser.add_argument("--work-dir", type=Path, help="keep fixtures and artifacts in a new directory")
    args = parser.parse_args()
    VELO = args.velo.resolve(strict=True)
    assert platform.system() == "Linux" and platform.machine() == "x86_64"
    os.environ.setdefault("VELO_RUNTIME_C", str(Path(__file__).resolve().parents[1] / "Sources/Runtime/runtime.c"))
    print(platform.platform())
    for command in ([str(VELO), "Version"], ["clang", "--version"], ["cc", "--version"], ["ar", "--version"]):
        version = subprocess.check_output(command, text=True).splitlines()[0]
        print(version)
    temp = None
    if args.work_dir is None:
        temp = tempfile.TemporaryDirectory(prefix="velo-acceptance-")
        directory = Path(temp.name)
    else:
        directory = args.work_dir.resolve()
        directory.mkdir(parents=True)
    failures = []
    for name in args.cases or [f"A{number:02}" for number in range(1, 18)]:
        case = globals().get(name.lower())
        if not re.fullmatch(r"A(?:0[1-9]|1[0-7])", name) or case is None:
            parser.error(f"unknown case: {name}")
        path = directory / ("A01 spaces" if name == "A01" else name)
        path.mkdir()
        try:
            case(path)
            print(f"PASS {name}", flush=True)
        except (AssertionError, OSError, subprocess.TimeoutExpired) as error:
            print(f"FAIL {name}: {error}", flush=True)
            failures.append(name)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))
