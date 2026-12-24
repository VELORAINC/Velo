"""Run B01–B15 for Velo 0.2 using the official CLI on Linux x86-64."""

import argparse
import hashlib
import os
from pathlib import Path
import platform
import re
import shutil
import struct
import subprocess
import tempfile

import acceptance as suite
from acceptance import call, console, local, manifest, source, write


def b01(root):
    subprocess.run(
        [sys_executable, Path(suite.__file__).resolve(), suite.VELO, "--work-dir", root / "LegacyCases"],
        check=True, timeout=180,
    )


def b02(root):
    console(root, """
        fn Identity[T](Value: T) => T { return Value; }
        fn Main() {
            CoreTesting.AssertEqual(Identity(42), 42);
            CoreTesting.AssertEqual(Identity[String]("Velora"), "Velora");
        }
    """, "import CoreTesting;")
    call(root, "Run")
    for definitions, invocation, diagnostic in [
        ("fn Choose[T, U](Value: T) => T { return Value; }", "Choose(1)", "E0353"),
        ("fn Choose[T, U](Value: T, Other: U) => T { return Value; }", 'Choose[Int](1, "x")', "E0351"),
        ("fn Choose[T](A: T, B: T) => T { return A; }", "Choose(1, 1.0)", "E0352"),
    ]:
        source(root, f"{definitions} fn Main() {{ var Answer: Int = {invocation}; }}")
        call(root, "Check", status=1, contains=(diagnostic,))


def b03(root):
    console(root, """
        struct Box[T] { var Value: T; }
        fn Main() {
            var Item = Box[Int] { Value: 42 };
            const Copy = Item;
            Item.Value += 1;
            CoreTesting.AssertEqual(Item.Value, 43);
            CoreTesting.AssertEqual(Copy.Value, 42);
        }
    """, "import CoreTesting;")
    call(root, "Run")
    for expression, code in [
        ('Box[Int] { Value: "wrong" }', "E0305"),
        ("Box[Int, String] { Value: 42 }", "E0301"),
        ("Box { Value: 42 }", "E0301"),
    ]:
        source(root, f"struct Box[T] {{ const Value: T; }} fn Main() {{ var Item = {expression}; }}")
        call(root, "Check", status=1, contains=(code,))


def b04(root):
    console(root, """
        struct Box[T] { const Value: T; }
        fn Store[T](Value: T) => T {
            var Boxed = Box[T] { Value: Value };
            return Boxed.Value;
        }
        fn Empty[T](Value: T) => Map[String, T] { return []; }
        fn Main() {
            CoreTesting.AssertEqual(Store("value"), "value");
            CoreTesting.AssertEqual(CoreCollections.Length(Empty(5)), 0);
        }
    """, "import CoreTesting; import CoreCollections;")
    call(root, "Run")
    source(root, "fn Add[T](A: T, B: T) => T { return A + B; } fn Main() { Add(1, 2); }")
    call(root, "Check", status=1, contains=("E0323",))
    source(root, "fn Equal[T](A: T, B: T) => Bool { return A == B; } fn Main() {}")
    call(root, "Check", status=1, contains=("E0350",))
    source(root, "fn Recurse[T](Value: T) { Recurse([Value]); } fn Main() { Recurse(1); }")
    call(root, "Check", status=1, contains=("E0354",))
    source(root, "fn Expand[T](Value: T) { Expand((Value, Value)); } fn Main() { Expand(1); }")
    call(root, "Check", status=1, contains=("E0354", "too large"))


def library(root, name, declaration, imports="", dependencies=()):
    manifest(root, name, "Library", f"Dependencies {{ {', '.join(dependencies)} }};")
    source(root, declaration, imports, name)
    call(root, "Build")
    assert (root / "Build" / f"lib{name}.a").read_bytes().startswith(b"!<arch>\n")
    assert (root / "Build" / f"{name}.vlm").read_bytes().startswith(b"VELOMOD\n")
    shutil.move(root / "Sources", root.parent / f"{name}-original")


def b05(root):
    tools = root / "Tools"
    library(tools, "Tools", """
        fn Helper() => Int { return 7; }
        export fn Native() => Int { return Helper(); }
        export fn Identity[T](Value: T) => T {
            CoreTesting.AssertEqual(Helper(), 7);
            return Value;
        }
    """, "import CoreTesting;")
    client = root / "Client"
    manifest(client, extra=f'Dependencies {{ {local("Tools", "../Tools")} }};')
    source(client, """
        fn Main() {
            CoreTesting.AssertEqual(Tools.Native(), 7);
            CoreTesting.AssertEqual(Tools.Identity[Float](7.5), 7.5);
        }
    """, "import CoreTesting; import Tools;")
    assert not (tools / "Sources").exists()
    assert b"specialized$" not in (tools / "Build/Intermediate/Tools.ll").read_bytes()
    call(client, "Run")
    ir = (client / "Build/Intermediate/Demo.ll").read_text()
    assert "define linkonce_odr double @specialized$" in ir
    assert "declare i64 @v$Tools$Native()" in ir
    assert "define i64 @v$Tools$Native()" not in ir

    archive = tools / "Build/libTools.a"
    artifact = tools / "Build/Tools.vlm"
    original_archive = archive.read_bytes()
    original_module = artifact.read_bytes()
    assert hashlib.sha256(original_archive).hexdigest().encode() in original_module
    alternate = root / "Alternate/Tools"
    library(alternate, "Tools", """
        export fn Native() => Int { return 8; }
        export fn Identity[T](Value: T) => T { return Value; }
    """)
    verifier = root / "Verifier"
    manifest(verifier, extra=f'Dependencies {{ {local("Tools", "../Tools")} }};')
    source(verifier, "fn Main() { Tools.Native(); }", "import Tools;")
    mismatch = ("E0623", "Tools.vlm", "libTools.a", "same library build")
    shutil.copyfile(alternate / "Build/libTools.a", archive)
    call(verifier, "Build", status=1, contains=mismatch)
    assert not (verifier / "Build").exists()
    archive.write_bytes(original_archive)
    shutil.copyfile(alternate / "Build/Tools.vlm", artifact)
    call(verifier, "Build", status=1, contains=mismatch)
    assert not (verifier / "Build").exists()
    artifact.write_bytes(original_module)
    call(verifier, "Run")

    source(client, "fn Main() { Tools.Helper(); }", "import Tools;")
    call(client, "Check", status=1, contains=("E0337", "private"))


def b06(root):
    shared = root / "Shared"
    library(shared, "Shared", "export fn Identity[T](Value: T) => T { return Value; }")
    for name, number in (("First", 20), ("Second", 22)):
        library(root / name, name, f"""
            fn Identity[T](Value: T) => Int {{ return {number}; }}
            export fn Use() => Int {{ return Shared.Identity(Identity(True)); }}
        """, "import Shared;", (local("Shared", "../Shared"),))
    def native_symbols(path):
        symbols = subprocess.check_output(["nm", "--defined-only", "-g", path], text=True)
        return re.findall(r"\b[WT] (specialized\$\S+)", symbols)

    common = set(native_symbols(root / "First/Build/libFirst.a")) & set(native_symbols(root / "Second/Build/libSecond.a"))
    assert len(common) == 1, common
    for order in (("First", "Second"), ("Second", "First")):
        root_app = root / f"App{order[0]}"
        deps = ", ".join(local(name, f"../{name}") for name in order)
        manifest(root_app, extra=f"Dependencies {{ {deps} }};")
        source(root_app, "fn Main() { CoreTesting.AssertEqual(First.Use() + Second.Use(), 42); }",
               "import First; import Second; import CoreTesting;")
        call(root_app, "Run")
        assert all(native_symbols(root_app / "Build/Demo").count(symbol) == 1 for symbol in common)
    artifact = shared / "Build/Shared.vlm"
    original = artifact.read_bytes()
    format_offset = len(b"VELOMOD\n")
    artifact.write_bytes(original[:format_offset] + struct.pack("<Q", 1) + original[format_offset + 8:])
    call(root / "AppFirst", "Check", status=1, contains=("Shared.vlm", "unsupported format version", "resulting pair"))
    artifact.write_bytes(original[:format_offset] + struct.pack("<Q", 99) + original[format_offset + 8:])
    call(root / "AppFirst", "Build", status=1, contains=("Shared.vlm", "unsupported format version", "Rebuild"))
    target = b"x86_64-pc-linux-gnu"
    artifact.write_bytes(original.replace(struct.pack("<Q", len(target)) + target,
                                          struct.pack("<Q", len(b"aarch64-pc-linux-gnu")) + b"aarch64-pc-linux-gnu", 1))
    call(root / "AppFirst", "Check", status=1, contains=("Shared.vlm", "target differs"))
    artifact.write_bytes(original)


def b07(root):
    console(root, """
        struct Product {
            var Price: Int;
            fn Get(Self: Product) => Int { return Self.Price; }
            fn WithPrice(Self: Product, Price: Int) => Product {
                Self.Price = Price;
                return Self;
            }
        }
        struct Box[T] {
            const Value: T;
            fn Get(Self: Box[T]) => T { return Self.Value; }
        }
        fn Main() {
            const Item = Product { Price: 10 };
            CoreTesting.AssertEqual(Item.Get(), 10);
            CoreTesting.AssertEqual(Item.WithPrice(5).Get(), 5);
            CoreTesting.AssertEqual(Item.Get(), 10);
            CoreTesting.AssertEqual((Product { Price: 9 }).Get(), 9);
            CoreTesting.AssertEqual((Box[String] { Value: "test" }).Get(), "test");
        }
    """, "import CoreTesting;")
    call(root, "Run")


def b08(root):
    manifest(root)
    write(root / "Sources/Tools.vl", """
        module Tools;
        export struct Item {
            const Value: Int;
            export fn Get(Self: Item) => Int { return Self.Value; }
            fn Hidden(Self: Item) => Int { return Self.Value; }
        }
    """)
    source(root, "fn Main() { var X = Item { Value: 3 }; CoreTesting.AssertEqual(X.Get(), 3); }",
           "import Tools; import CoreTesting;")
    call(root, "Run")
    source(root, "fn Main() { var X = Item { Value: 3 }; X.Hidden(); }", "import Tools;")
    call(root, "Check", status=1, contains=("Hidden", "private"))
    for members, code in [
        ("fn Read(Self: Box) {} fn Read(Self: Box) {}", "E0348"),
        ("var Read: Int; fn Read(Self: Box) {}", "E0348"),
        ("fn Read(Value: Int) {}", "E0349"),
    ]:
        source(root, f"struct Box {{ {members} }} fn Main() {{}}")
        call(root, "Check", status=1, contains=(code,))


def b09(root):
    console(root, """
        enum Status { Ready; Failed(List[Int], String); Empty(Map[String, Int]); }
        fn Main() {
            var Items = [4];
            var Original = Status.Failed(Items, "oops");
            var Copy = Original;
            Items[0] = 6;
            CoreTesting.AssertEqual(Copy, Status.Failed([4], "oops"));
            CoreTesting.AssertEqual(Status.Ready, Status.Ready);
            match Status.Empty([]) {
                case Status.Empty(Items) { CoreTesting.AssertEqual(CoreCollections.Length(Items), 0); }
                case _ { CoreTesting.AssertTrue(False); }
            }
        }
    """, "import CoreTesting; import CoreCollections;")
    call(root, "Run")
    for variant, diagnostic in [("Status.Missing", "E0343"), ("Status.Failed(1)", "E0305")]:
        source(root, f"enum Status {{ Ready; Failed(String); }} fn Main() {{ var V = {variant}; }}")
        call(root, "Check", status=1, contains=(diagnostic,))


def b10(root):
    console(root, """
        fn Main() {
            var Pair: (Int, String) = (42, "Velora");
            match Pair {
                case (Number, Name) {
                    CoreTesting.AssertEqual(Number, (42));
                    CoreTesting.AssertEqual(Name, "Velora");
                }
            }
        }
    """, "import CoreTesting;")
    call(root, "Run")
    source(root, 'fn Main() { var Pair: (Int, String) = (1, "x", False); }')
    call(root, "Check", status=1, contains=("E0305",))


def b11(root):
    console(root, """
        enum Outcome { Good(Option[Int]); Bad; }
        var Calls: Int = 0;
        fn Next() => Outcome {
            Calls += 1;
            return Outcome.Good(Some(42));
        }
        fn Main() {
            match Next() {
                case Outcome.Good(Some(Number)) { CoreTesting.AssertEqual(Number, 42); }
                case Outcome.Good(None) { CoreTesting.AssertTrue(False); }
                case _ { CoreTesting.AssertTrue(False); }
            }
            CoreTesting.AssertEqual(Calls, 1);
        }
    """, "import CoreTesting;")
    call(root, "Run")
    for arms, after, code in [
        ("case Some(Value) {}", "", "E0347"),
        ("case _ {} case Some(Value) {}", "", "E0346"),
        ("case Some(Value) {} case None {}", "var Other = Value;", "E0318"),
    ]:
        source(root, f"fn Main() {{ var Number: Option[Int] = Some(1); match Number {{ {arms} }} {after} }}")
        call(root, "Check", status=1, contains=(code,))


def b12(root):
    console(root, """
        fn Main() {
            if let Ok(Value) = Core.ToFloatExact(9007199254740992) { CoreTesting.AssertEqual(Value, 9007199254740992.0); }
            else { CoreTesting.AssertTrue(False); }
            if let Ok(Value) = Core.ToFloatExact(-9223372036854775808) { CoreTesting.AssertEqual(Value, -9223372036854775808.0); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = Core.ToFloatExact(9007199254740993) { CoreTesting.AssertEqual(Error.Code, "PrecisionLoss"); }
            else { CoreTesting.AssertTrue(False); }
            if let Err(Error) = Core.ToFloatExact(9223372036854775807) { CoreTesting.AssertEqual(Error.Code, "PrecisionLoss"); }
            else { CoreTesting.AssertTrue(False); }
            CoreTesting.AssertEqual(Core.ToFloat(9007199254740993), 9007199254740992.0);
        }
    """, "import Core; import CoreTesting;")
    call(root, "Run")


def b13(root):
    console(root, """
        fn Main() {
            var Left = [1];
            var Right = [2, 3];
            var Items = CoreCollections.Concat(Left, Right);
            CoreTesting.AssertEqual(Items, [1, 2, 3]);
            CoreTesting.AssertEqual(Left, [1]);
            CoreTesting.AssertEqual(Right, [2, 3]);
            CoreTesting.AssertEqual(CoreCollections.Get(Items, 1), Some(2));
            CoreTesting.AssertEqual(CoreCollections.Get(Items, -1), None);
            CoreTesting.AssertEqual(CoreCollections.Get(Items, 3), None);
        }
    """, "import CoreCollections; import CoreTesting;")
    call(root, "Run")
    source(root, 'fn Main() { CoreCollections.Concat([1], ["x"]); }', "import CoreCollections;")
    call(root, "Check", status=1, contains=("E0305",))
    source(root, "fn Main() { var ListValue = [1]; var Value = ListValue[-1]; }")
    call(root, "Run", status=1, contains=("E1002",))


def b14(root):
    console(root, """
        fn Unwrap(Value: Result[Option[Int], String]) => Int {
            match Value {
                case Ok(Some(Number)) { return Number; }
                case Ok(None) { return 5; }
                case Err(_) { return 0; }
            }
        }
        fn Main() {
            var Present: Result[Option[Int], String] = Ok(Some(3));
            if let Ok(Inner) = Present { CoreTesting.AssertEqual(Inner, Some(3)); }
            CoreTesting.AssertEqual(Unwrap(Present), 3);
            CoreTesting.AssertEqual(Unwrap(Ok(None)), 5);
            CoreTesting.AssertEqual(Unwrap(Err("not found")), 0);
        }
    """, "import CoreTesting;")
    call(root, "Run")
    for middle, diagnostic in [("", "E0347"), ("case Ok(_) {}", "E0346")]:
        first = "case Ok(Some(N)) {}" if not middle else "case Ok(Some(N)) {} case Ok(None) {}"
        source(root, f"""
            fn Main() {{
                var V: Result[Option[Int], String] = Ok(None);
                match V {{ {first} {middle} case Err(_) {{}} }}
            }}
        """)
        call(root, "Check", status=1, contains=(diagnostic,))


def b15(root):
    console(root, """
        struct Box[T] { const Value: T; }
        fn Identity[T](Value: T) => T { return Value; }
        fn match(case: Int) => Int { return case; }
        fn Main() {
            var enum = [4, 7];
            var case = 1;
            var Number = match(enum[case]);
            var Stored = Box[Int] { Value: Identity[Int](Number) };
            CoreTesting.AssertEqual(Stored.Value, 7);
            match (Stored.Value, "context") { case (Value, _) { CoreTesting.AssertEqual(Value, 7); } }
        }
    """, "import CoreTesting;")
    call(root, "Run")
    call(root, "Format")
    call(root, "Format", "--check")
    call(root, "Run")


if __name__ == "__main__":
    from sys import executable as sys_executable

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
        temp = tempfile.TemporaryDirectory(prefix="velo-02-acceptance-")
        directory = Path(temp.name)
    else:
        directory = args.work_dir.resolve()
        directory.mkdir(parents=True)
    failures = []
    for name in args.cases or [f"B{number:02}" for number in range(1, 16)]:
        if not re.fullmatch(r"B(?:0[1-9]|1[0-5])", name):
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
