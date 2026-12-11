use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn velo() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_velo"))
}

fn runtime_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runtime")
        .canonicalize()
        .expect("runtime path")
}

fn tmp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("velo-{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create tmp dir");
    dir
}

fn write_vl(dir: &Path, name: &str, src: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, src).expect("write vl");
    path
}

fn run_vl(file: &Path) -> std::process::Output {
    Command::new(velo())
        .arg("run")
        .arg(file)
        .env("VELO_RUNTIME", runtime_path())
        .output()
        .expect("run velo")
}

fn check_vl(file: &Path) -> std::process::Output {
    Command::new(velo())
        .arg("check")
        .arg(file)
        .env("VELO_RUNTIME", runtime_path())
        .output()
        .expect("check velo")
}

fn compile_error(file: &Path) -> String {
    let out = check_vl(file);
    assert!(!out.status.success());
    String::from_utf8_lossy(&out.stderr).to_string()
}

#[test]
fn runs_hello_example() {
    let dir = tmp_dir("hello");
    let file = write_vl(
        &dir,
        "hello.vl",
        r#"
fn main() {
    const greeting: String = "Hello, Velo";
    var x: Int = 10;
    var y: Int = 20;

    show(greeting);

    if (x < y) {
        y = y + x;
        show(y);
    }

    while y > 0 {
        y = y - 10;
        show(y);
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Hello, Velo\n30\n20\n10\n0\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_bool_and_comparisons() {
    let dir = tmp_dir("bool");
    let file = write_vl(
        &dir,
        "bool.vl",
        r#"
fn main() {
    var ok: Bool = true;
    var n: Int = 3;

    if (ok) {
        show(n == 3);
        show(n != 4);
        show(n < 4);
        show(n >= 3);
    }

    ok = !ok;
    show(ok);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\ntrue\ntrue\ntrue\nfalse\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_compound_assignment() {
    let dir = tmp_dir("compound");
    let file = write_vl(
        &dir,
        "compound.vl",
        r#"
struct Punto {
    var x: Int;
    var y: Int;
}

fn main() {
    var total = 1;
    total += 4;
    total -= 2;
    total *= 5;
    total /= 3;
    total %= 4;
    show(total);

    var texto = "a";
    texto += "b";
    show(texto);

    var xs: List[Int] = [10, 20];
    xs[0] += 5;
    show(xs[0]);

    var p = Punto(x: 1, y: 2);
    p.x += 9;
    show(p.x);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1\nab\n15\n10\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn compound_assignment_evaluates_subscript_index_once() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run/compound_index.vl");
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        include_str!("../../../tests/run/expected/compound_index.out")
    );
}

#[test]
fn requires_parentheses_in_if_and_return() {
    let dir = tmp_dir("parens");
    let if_file = write_vl(
        &dir,
        "if.vl",
        r#"
fn main() {
    if true {
        show(1);
    }
}
"#,
    );
    let stderr = compile_error(&if_file);
    assert!(stderr.contains("expected '(' after 'if'"), "stderr: {stderr}");

    let return_file = write_vl(
        &dir,
        "return.vl",
        r#"
fn value() => Int {
    return 1;
}

fn main() {
    show(value());
}
"#,
    );
    let stderr = compile_error(&return_file);
    assert!(
        stderr.contains("return values must be wrapped in parentheses"),
        "stderr: {stderr}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_const_assignment() {
    let dir = tmp_dir("const");
    let file = write_vl(
        &dir,
        "const.vl",
        r#"
fn main() {
    const x: Int = 1;
    x = 2;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("cannot assign to const"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3004]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_type_mismatch() {
    let dir = tmp_dir("type");
    let file = write_vl(
        &dir,
        "type.vl",
        r#"
fn main() {
    var x: Int = "hello";
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("type mismatch"), "stderr: {stderr}");
    assert!(stderr.contains("error[E3003]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn main_can_return_exit_code() {
    let dir = tmp_dir("exit");
    let file = write_vl(
        &dir,
        "exit.vl",
        r#"
fn main() => Int {
    return (7);
}
"#,
    );
    let out = run_vl(&file);
    assert_eq!(out.status.code(), Some(7));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn division_by_zero_aborts() {
    let dir = tmp_dir("divzero");
    let file = write_vl(
        &dir,
        "divzero.vl",
        r#"
fn main() {
    var x: Int = 10 / 0;
    show(x);
}
"#,
    );
    let out = run_vl(&file);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("division by zero"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_strings_and_escapes() {
    let dir = tmp_dir("strings");
    let file = write_vl(
        &dir,
        "strings.vl",
        r#"
fn main() {
    show("a" == "a");
    show("a" != "b");
    show("line\nbreak");
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\ntrue\nline\nbreak\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_utf8_text() {
    let dir = tmp_dir("utf8");
    let file = write_vl(
        &dir,
        "utf8.vl",
        r#"
fn main() {
    show("hola, ñandú 🚀");
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hola, ñandú 🚀\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_function_return_in_expression() {
    let dir = tmp_dir("fnret");
    let file = write_vl(
        &dir,
        "fnret.vl",
        r#"
fn add(a: Int, b: Int) => Int {
    return (a + b);
}

fn main() {
    var x: Int = add(2, 3);
    show(x);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "5\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_returns_in_all_branches() {
    let dir = tmp_dir("branches");
    let file = write_vl(
        &dir,
        "branches.vl",
        r#"
fn sign(n: Int) => Int {
    if (n < 0) {
        return (-1);
    } else {
        return (1);
    }
}

fn main() {
    show(sign(-4));
    show(sign(9));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "-1\n1\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_else_if() {
    let dir = tmp_dir("elseif");
    let file = write_vl(
        &dir,
        "elseif.vl",
        r#"
fn main() {
    var n: Int = 2;

    if (n == 1) {
        show(1);
    } else if (n == 2) {
        show(2);
    } else {
        show(3);
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "2\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_out_of_scope_variable() {
    let dir = tmp_dir("scope");
    let file = write_vl(
        &dir,
        "scope.vl",
        r#"
fn main() {
    if (true) {
        var hidden: Int = 1;
        show(hidden);
    }
    show(hidden);
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("undefined variable 'hidden'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3002]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_shadowing() {
    let dir = tmp_dir("shadow");
    let file = write_vl(
        &dir,
        "shadow.vl",
        r#"
fn main() {
    var x: Int = 1;
    if (true) {
        var x: Int = 2;
        show(x);
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("duplicate declaration 'x'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3008]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_missing_return() {
    let dir = tmp_dir("missingret");
    let file = write_vl(
        &dir,
        "missingret.vl",
        r#"
fn value() => Int {
    var x: Int = 1;
}

fn main() {
    show(value());
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("must return a value"), "stderr: {stderr}");
    assert!(stderr.contains("error[E3009]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_integer_overflow_literal() {
    let dir = tmp_dir("overflow");
    let file = write_vl(
        &dir,
        "overflow.vl",
        r#"
fn main() {
    var x: Int = 999999999999999999999999999;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("out of range"), "stderr: {stderr}");
    assert!(stderr.contains("error[E2001]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_missing_semicolon() {
    let dir = tmp_dir("semicolon");
    let file = write_vl(
        &dir,
        "semicolon.vl",
        r#"
fn main() {
    var x: Int = 1
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("expected ';'"), "stderr: {stderr}");
    assert!(stderr.contains("error[E2001]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_old_arrow_syntax() {
    let dir = tmp_dir("arrow");
    let file = write_vl(
        &dir,
        "arrow.vl",
        r#"
fn value() -> Int {
    return (1);
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("use '=>' instead of '->'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E1001]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_comments_and_precedence() {
    let dir = tmp_dir("precedence");
    let file = write_vl(
        &dir,
        "precedence.vl",
        r#"
// arithmetic and comparison precedence
fn main() {
    var x: Int = 2 + 3 * 4;
    show(x);
    show((2 + 3) * 4);
    if (1 + 1 == 2) {
        show("ok");
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "14\n20\nok\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_optionals_end_to_end() {
    let dir = tmp_dir("optionals");
    let file = write_vl(
        &dir,
        "optionals.vl",
        r#"
fn find(ok: Bool) => Int? {
    if (ok) {
        return (42);
    }
    return (nil);
}

fn main() {
    const a: Int? = find(true);
    const b: Int? = find(false);
    show(a);
    show(b);
    show(a!);
    show(a ?? 0);
    show(b ?? 7);
    show(a == nil);
    show(b == nil);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "42\nnil\n42\n42\n7\nfalse\ntrue\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_optional_binding_and_string_optionals() {
    let dir = tmp_dir("iflet");
    let file = write_vl(
        &dir,
        "iflet.vl",
        r#"
fn maybe(ok: Bool) => String? {
    if (ok) {
        return ("value");
    }
    return (nil);
}

fn main() {
    const a: String? = maybe(true);
    const b: String? = maybe(false);

    if (const x = a) {
        show(x);
    } else {
        show("none");
    }

    if (const y = b) {
        show(y);
    } else {
        show("none");
    }

    show(a == b);
    show(a ?? "fallback");
    show(b ?? "fallback");
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "value\nnone\nfalse\nvalue\nfallback\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn force_unwrap_nil_aborts() {
    let dir = tmp_dir("unwrap-nil");
    let file = write_vl(
        &dir,
        "unwrap.vl",
        r#"
fn main() {
    const x: Int? = nil;
    show(x!);
}
"#,
    );
    let out = run_vl(&file);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("unexpectedly found nil"),
        "stderr: {stderr}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_local_type_inference() {
    let dir = tmp_dir("inference");
    let file = write_vl(
        &dir,
        "inference.vl",
        r#"
fn add(a: Int, b: Int) => Int {
    return (a + b);
}

fn main() {
    var x = 10;
    const s = "hello";
    var ok = true;
    const y = add(x, 32);

    show(s);
    show(ok);
    show(y);
    x = x + 1;
    show(x);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "hello\ntrue\n42\n11\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_nil_without_annotation() {
    let dir = tmp_dir("nil-infer");
    let file = write_vl(
        &dir,
        "nil.vl",
        r#"
fn main() {
    var x = nil;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("cannot infer the type of 'nil'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3010]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_double_and_float() {
    let dir = tmp_dir("floats");
    let file = write_vl(
        &dir,
        "floats.vl",
        r#"
fn half(x: Double) => Double {
    return (x / 2.0);
}

fn main() {
    var a: Double = 1.5;
    const b = 2.25;
    var f: Float = 1.5;

    show(a);
    show(b);
    show(f);
    show(a + b);
    show(half(5.0));
    show(a < b);
    show(a == 1.5);
    show(-a);

    var o: Double? = nil;
    show(o);
    o = 2.5;
    show(o);
    show(o!);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "1.5\n2.25\n1.5\n3.75\n2.5\ntrue\ntrue\n-1.5\nnil\n2.5\n2.5\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_mixed_numeric_variables() {
    let dir = tmp_dir("mixed-numeric");
    let file = write_vl(
        &dir,
        "mixed.vl",
        r#"
fn main() {
    var i: Int = 1;
    var d: Double = 1.0;
    show(i + d);
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("type mismatch"), "stderr: {stderr}");
    assert!(stderr.contains("error[E3003]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_for_in_ranges_and_loop_control() {
    let dir = tmp_dir("for-in");
    let file = write_vl(
        &dir,
        "for.vl",
        r#"
fn main() {
    var sum = 0;
    for i in 0..<5 {
        sum = sum + i;
    }
    show(sum);

    for i in 1...3 {
        show(i);
    }

    for i in 0..<10 {
        if (i == 2) {
            continue;
        }
        if (i == 5) {
            break;
        }
        show(i);
    }

    const r = 2..<4;
    for i in r {
        show(i * 10);
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "10\n1\n2\n3\n0\n1\n3\n4\n20\n30\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_break_outside_loop() {
    let dir = tmp_dir("break-outside");
    let file = write_vl(
        &dir,
        "break.vl",
        r#"
fn main() {
    break;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("'break' outside of a loop"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3016]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_for_in_over_non_range() {
    let dir = tmp_dir("for-non-range");
    let file = write_vl(
        &dir,
        "for.vl",
        r#"
fn main() {
    for i in 5 {
        show(i);
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("requires a range of Int"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3015]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_match_and_repeat_while() {
    let dir = tmp_dir("match");
    let file = write_vl(
        &dir,
        "match.vl",
        r#"
fn classify(n: Int) => String {
    match n {
        when 0: return ("cero");
        when 1...5: return ("bajo");
        when 6..<10: return ("medio");
        when _: return ("alto");
    }
}

fn main() {
    show(classify(0));
    show(classify(3));
    show(classify(7));
    show(classify(42));

    var flag = true;
    match flag {
        when true: show("si");
        when false: show("no");
    }

    var total = 0;
    repeat {
        total = total + 1;
        show("rep {total}");
    } while total < 2;

    var pair = (2, "dos");
    match pair {
        when (1, "uno"): show("uno");
        when (2, "dos"): show("dos");
        default: show("otro");
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "cero\nbajo\nmedio\nalto\nsi\nrep 1\nrep 2\ndos\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_labeled_break_and_continue() {
    let dir = tmp_dir("labels");
    let file = write_vl(
        &dir,
        "labels.vl",
        r#"
fn main() {
    var visited = 0;
    outer: for i in 0..<4 {
        for j in 0..<4 {
            if (j == 2) {
                continue outer;
            }
            if (i == 3) {
                break outer;
            }
            visited = visited + 1;
        }
    }
    show(visited);

    var stopped = false;
    tag: while true {
        break tag;
    }
    show(stopped);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "6\nfalse\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_map_iteration() {
    let dir = tmp_dir("map-iteration");
    let file = write_vl(
        &dir,
        "map.vl",
        r#"
fn main() {
    var ages: Map[String, Int] = ["ana": 30, "luis": 25];
    var total = 0;
    for (name, age) in ages {
        total = total + age;
        show("{name}:{age}");
    }
    show(total);

    for entry in ages {
        show("{entry.0}={entry.1}");
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "ana:30\nluis:25\n55\nana=30\nluis=25\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_string_iteration() {
    let dir = tmp_dir("string-iteration");
    let file = write_vl(
        &dir,
        "string.vl",
        r#"
fn main() {
    var out = "";
    for c in "hola" {
        out = out + String(c);
    }
    show(out);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hola\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_string_iteration_with_two_bindings() {
    let dir = tmp_dir("string-bindings");
    let file = write_vl(
        &dir,
        "string.vl",
        r#"
fn main() {
    for (a, b) in "hola" {
        show(a);
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("a String loop binds exactly one Character"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3015]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_map_iteration_with_three_bindings() {
    let dir = tmp_dir("map-bindings");
    let file = write_vl(
        &dir,
        "map.vl",
        r#"
fn main() {
    var ages: Map[String, Int] = ["ana": 30];
    for (a, b, c) in ages {
        show(a);
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("binds either one tuple or two variables"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3015]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_non_exhaustive_match() {
    let dir = tmp_dir("match-exhaustive");
    let file = write_vl(
        &dir,
        "match.vl",
        r#"
fn main() {
    var x = 4;
    match x {
        when 1: show("uno");
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("is not exhaustive"), "stderr: {stderr}");
    assert!(stderr.contains("error[E3027]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_fallthrough_in_last_match_arm() {
    let dir = tmp_dir("fallthrough-last");
    let file = write_vl(
        &dir,
        "match.vl",
        r#"
fn main() {
    var x = 1;
    match x {
        when 1: show("uno"); fallthrough;
        default: show("fin"); fallthrough;
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("'fallthrough' cannot appear in the last match arm"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3025]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_unknown_loop_label() {
    let dir = tmp_dir("label-unknown");
    let file = write_vl(
        &dir,
        "labels.vl",
        r#"
fn main() {
    outer: while true {
        break missing;
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("no enclosing loop or match labeled 'missing'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3016]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_continue_to_match_label() {
    let dir = tmp_dir("continue-match");
    let file = write_vl(
        &dir,
        "labels.vl",
        r#"
fn main() {
    var x = 1;
    tag: match x {
        when 1: continue tag;
        default: show("otro");
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("'continue' target 'tag' is not a loop"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3016]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_function_parameters() {
    let dir = tmp_dir("function-params");
    let file = write_vl(
        &dir,
        "functions.vl",
        r#"
fn saludar(a nombre: String) => String {
    return ("Hola, " + nombre);
}

fn con_default(a: Int, b: Int = 10) => Int {
    return (a + b);
}

fn promedio(xs: Int...) => Double {
    var total = 0;
    for x in xs {
        total = total + x;
    }
    return (Double(total) / Double(count(xs)));
}

fn incrementar(x: inout Int) {
    x = x + 1;
}

fn main() {
    show(saludar(a: "Ana"));
    show(con_default(5));
    show(con_default(a: 5, b: 7));
    show(promedio(1, 2, 3));
    var n = 10;
    incrementar(&n);
    show(n);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Hola, Ana\n15\n12\n2.0\n11\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_function_values_and_closures() {
    let dir = tmp_dir("closures");
    let file = write_vl(
        &dir,
        "closures.vl",
        r#"
fn doble(x: Int) => Int {
    return (x * 2);
}

fn aplicar(x: Int, f: (Int) => Int) => Int {
    return (f(x));
}

fn make_adder(n: Int) => (Int) => Int {
    return ({ (x: Int) => x + n });
}

fn main() {
    var f: (Int) => Int = doble;
    show(f(21));
    show(aplicar(x: 5, f: doble));
    show(aplicar(x: 5) { (v: Int) => v + 10 });

    var base = 100;
    var sumar_base: (Int) => Int = { (x: Int) => x + base };
    base = 1;
    show(sumar_base(5));

    var contador = 0;
    var inc: () => Void = { () => contador = contador + 1; };
    inc();
    inc();
    show(contador);

    fn triple(x: Int) => Int {
        return (x * 3);
    }
    show(triple(4));

    var add7 = make_adder(7);
    show(add7(8));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "42\n10\n15\n6\n2\n12\n15\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_missing_argument_label() {
    let dir = tmp_dir("missing-label");
    let file = write_vl(
        &dir,
        "labels.vl",
        r#"
fn saludar(a nombre: String) => String {
    return (nombre);
}

fn main() {
    show(saludar("Ana"));
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("missing argument label 'a:'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3007]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_inout_on_const() {
    let dir = tmp_dir("inout-const");
    let file = write_vl(
        &dir,
        "inout.vl",
        r#"
fn incrementar(x: inout Int) {
    x = x + 1;
}

fn main() {
    const n = 1;
    incrementar(&n);
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("cannot pass const 'n' as 'inout'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3004]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_unknown_closure_capture() {
    let dir = tmp_dir("closure-capture");
    let file = write_vl(
        &dir,
        "capture.vl",
        r#"
fn main() {
    var f: (Int) => Int = { [missing] (x: Int) => x + 1 };
    show(f(1));
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("cannot capture unknown variable 'missing'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3002]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_local_imports() {
    let dir = tmp_dir("imports");
    write_vl(
        &dir,
        "util.vl",
        r#"
fn doble(x: Int) => Int {
    return (x * 2);
}
"#,
    );
    let file = write_vl(
        &dir,
        "main.vl",
        r#"
import "util.vl";

fn main() {
    show(doble(21));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "42\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_circular_imports() {
    let dir = tmp_dir("import-cycle");
    write_vl(
        &dir,
        "a.vl",
        r#"
import "b.vl";
fn a() => Int { return (1); }
"#,
    );
    write_vl(
        &dir,
        "b.vl",
        r#"
import "a.vl";
fn b() => Int { return (2); }
"#,
    );
    let file = write_vl(
        &dir,
        "main.vl",
        r#"
import "a.vl";
fn main() { show(a()); }
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("circular import"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_logical_operators_and_short_circuit() {
    let dir = tmp_dir("logical");
    let file = write_vl(
        &dir,
        "logical.vl",
        r#"
fn has(m: Map[String, Int], k: String) => Bool {
    return (m[k] != nil);
}

fn main() {
    show(true && false);
    show(true || false);
    show(1 < 2 && 3 < 4);

    var x: Int? = nil;
    if (x != nil && x! > 0) {
        show("positivo");
    } else {
        show("sin valor");
    }

    var m: Map[String, Int] = ["a": 3];
    show(has(m, "a"));
    show(has(m, "b"));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "false\ntrue\ntrue\nsin valor\ntrue\nfalse\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_main_as_value() {
    let dir = tmp_dir("main-value");
    let file = write_vl(
        &dir,
        "main.vl",
        r#"
fn main() {
    var f: () => Void = main;
    f();
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("'main' is the entry point and cannot be used as a value"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3007]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_arithmetic_precedence_conversions_and_recursion() {
    let dir = tmp_dir("basics");
    let file = write_vl(
        &dir,
        "basics.vl",
        r#"
fn fact(n: Int) => Int {
    if (n <= 1) {
        return (1);
    }
    return (n * fact(n - 1));
}

fn main() {
    show(2 + 3 * 4);
    show((2 + 3) * 4);
    show(10 % 3);
    show(Int8(127) +% Int8(1));
    show(Int(3.9));
    show(Double(7) / 2.0);
    show(fact(5));

    var c: Char = 'A';
    show(c);
    show(Char(66));
    show(Int(c));
    show(String(c));

    var name = "Velo";
    show("Hola, {name}! {1 + 2}");
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "14\n20\n1\n-128\n3\n3.5\n120\nA\nB\n65\nA\nHola, Velo! 3\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_structs_and_value_semantics() {
    let dir = tmp_dir("structs");
    let file = write_vl(
        &dir,
        "structs.vl",
        r#"
struct Point {
    var x: Int;
    var y: Int;

    fn sum(a other: Point) => Point {
        return (Point(x: x + other.x, y: y + other.y));
    }

    mutating fn move(dx: Int) {
        x = x + dx;
    }
}

fn main() {
    var p = Point(x: 1, y: 2);
    var q = p;
    q.move(dx: 5);
    show(p.x);
    show(q.x);

    var r = p.sum(a: q);
    show(r.x);
    show(r.y);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n6\n7\n4\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_struct_init_methods_and_captured_self() {
    let dir = tmp_dir("struct-init");
    let file = write_vl(
        &dir,
        "structs.vl",
        r#"
struct Counter {
    var value: Int;

    init(start: Int = 0) {
        self.value = start;
    }

    fn get() => Int {
        return (value);
    }

    mutating fn add(n: Int) {
        value = value + n;
    }

    mutating fn bumper() => () => Void {
        return ({ () => value = value + 1; });
    }
}

fn main() {
    var c = Counter(start: 5);
    c.add(n: 2);
    var bump = c.bumper();
    bump();
    bump();
    show(c.get());

    var d = Counter();
    show(d.get());
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "9\n0\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_non_mutating_field_assignment() {
    let dir = tmp_dir("struct-mutating");
    let file = write_vl(
        &dir,
        "structs.vl",
        r#"
struct P {
    var x: Int;
    fn bad() => Int {
        x = 3;
        return (x);
    }
}

fn main() {
    var p = P(x: 1);
    show(p.bad());
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("cannot mutate field 'x' from a non-mutating method"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3029]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_unknown_struct_field() {
    let dir = tmp_dir("struct-field");
    let file = write_vl(
        &dir,
        "structs.vl",
        r#"
struct P {
    var x: Int;
}

fn main() {
    var p = P(x: 1);
    show(p.y);
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("struct 'P' has no field 'y'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3028]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_list_and_map_mutation() {
    let dir = tmp_dir("collections-mutation");
    let file = write_vl(
        &dir,
        "collections.vl",
        r#"
fn main() {
    var xs: List[Int] = [1, 2];
    append(xs, 3);
    xs[0] = 9;
    show(xs);
    show(count(xs));

    var m: Map[String, Int] = ["a": 1];
    m["a"] = 2;
    m["b"] = 3;
    show(count(m));
    show(m["b"]!);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "[9, 2, 3]\n3\n2\n3\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_tuple_patterns_and_nested_closures() {
    let dir = tmp_dir("tuples-closures");
    let file = write_vl(
        &dir,
        "patterns.vl",
        r#"
fn classify(pair: (Int, Int)) => String {
    match pair {
        when (0, _): return ("eje-y");
        when (_, 0): return ("eje-x");
        when _: return ("otro");
    }
}

fn main() {
    show(classify(pair: (0, 5)));
    show(classify(pair: (5, 0)));
    show(classify(pair: (5, 5)));

    var a = 1;
    var make = { (x: Int) => { (y: Int) => x + y + a } };
    var add2 = make(2);
    show(add2(3));
    a = 10;
    show(add2(3));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "eje-y\neje-x\notro\n6\n15\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_imported_structs() {
    let dir = tmp_dir("struct-import");
    write_vl(
        &dir,
        "point.vl",
        r#"
struct Point {
    var x: Int;
    var y: Int;
    fn sum(a other: Point) => Point {
        return (Point(x: x + other.x, y: y + other.y));
    }
}
"#,
    );
    let file = write_vl(
        &dir,
        "main.vl",
        r#"
import "point.vl";

fn main() {
    var p = Point(x: 1, y: 2);
    var q = Point(x: 3, y: 4);
    var r = p.sum(a: q);
    show(r.x);
    show(r.y);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "4\n6\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_method_defaults_and_variadics() {
    let dir = tmp_dir("method-variadic");
    let file = write_vl(
        &dir,
        "methods.vl",
        r#"
struct Math {
    fn sum(base: Int, xs: Int...) => Int {
        var total = base;
        for x in xs {
            total = total + x;
        }
        return (total);
    }
}

fn main() {
    var m = Math();
    show(m.sum(base: 10, 1, 2, 3));
    show(m.sum(base: 5));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "16\n5\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_duplicate_function() {
    let dir = tmp_dir("duplicate-function");
    let file = write_vl(
        &dir,
        "duplicate.vl",
        r#"
fn f() => Int { return (1); }
fn f() => Int { return (2); }

fn main() {
    show(f());
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("duplicate declaration 'f'"),
        "stderr: {stderr}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_enums_and_associated_values() {
    let dir = tmp_dir("enums");
    let file = write_vl(
        &dir,
        "enums.vl",
        r#"
enum Token {
    case number(Int);
    case word(String);
    case end;

    fn label() => String {
        match self {
            when Token.number(n): return ("num {n}");
            when Token.word(w): return ("word {w}");
            when Token.end: return ("end");
        }
    }
}

fn main() {
    var tokens: List[Token] = [Token.number(7), Token.word("hola"), Token.end];
    for token in tokens {
        show(token);
        show(token.label());
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "number\nnum 7\nword\nword hola\nend\nend\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_class_inheritance_and_dynamic_dispatch() {
    let dir = tmp_dir("classes");
    let file = write_vl(
        &dir,
        "classes.vl",
        r#"
class A {
    var x: Int;
    init(x: Int) { self.x = x; }
    fn value() => Int { return (x); }
    fn label() => String { return ("A"); }
}

class B: A {
    var y: Int;
    init(x: Int, y: Int) {
        super.init(x: x);
        self.y = y;
    }
    override fn value() => Int { return (x + y); }
    override fn label() => String { return (super.label() + "B"); }
}

fn main() {
    var a: A = B(x: 1, y: 2);
    show(a.value());
    show(a.label());
    show(a.x);
    var b = a as! B;
    show(b.y);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3\nAB\n1\n2\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_casting_and_optional_chaining() {
    let dir = tmp_dir("casting");
    let file = write_vl(
        &dir,
        "casting.vl",
        r#"
class A {
    var name: String;
    init(name: String) { self.name = name; }
    fn hello() => String { return ("hola " + name); }
}

class B: A {
}

fn main() {
    var a: A? = B(name: "Velo");
    show(a?.name);
    show(a?.hello());
    show(a is B);
    show(a is A);

    var none: A? = nil;
    show(none?.hello());
    show(none is B);

    var b = a as? B;
    show(b != nil);
    var c = a!;
    show(c.name);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Velo\nhola Velo\ntrue\ntrue\nnil\nfalse\ntrue\nVelo\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_missing_override() {
    let dir = tmp_dir("missing-override");
    let file = write_vl(
        &dir,
        "override.vl",
        r#"
class A {
    fn value() => Int { return (1); }
}
class B: A {
    fn value() => Int { return (2); }
}
fn main() {
    show(B().value());
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("add 'override'"), "stderr: {stderr}");
    assert!(stderr.contains("error[E3031]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_non_exhaustive_enum_match() {
    let dir = tmp_dir("enum-exhaustive");
    let file = write_vl(
        &dir,
        "enums.vl",
        r#"
enum Color {
    case red;
    case blue;
}
fn main() {
    var c = Color.red;
    match c {
        when Color.red: show("rojo");
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("is not exhaustive"), "stderr: {stderr}");
    assert!(stderr.contains("error[E3027]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_generic_functions_and_types() {
    let dir = tmp_dir("generics");
    let file = write_vl(
        &dir,
        "generics.vl",
        r#"
struct Box<T> {
    var value: T;
    init(value: T) { self.value = value; }
    fn get() => T { return (value); }
}

enum Maybe<T> {
    case none;
    case some(T);
    fn is_some() => Bool {
        match self {
            when Maybe.some(_): return (true);
            when Maybe.none: return (false);
        }
    }
}

class Holder<T> {
    var value: T;
    init(value: T) { self.value = value; }
    fn get() => T { return (value); }
}

fn identity<T>(x: T) => T { return (x); }

fn main() {
    var b = Box<Int>(value: 5);
    show(b.get());
    var h = Holder<String>(value: "hola");
    show(h.get());
    var m: Maybe<Int> = Maybe.some(7);
    show(m.is_some());
    match m {
        when Maybe.some(n): show(n);
        when Maybe.none: show("nada");
    }
    show(identity("x"));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "5\nhola\ntrue\n7\nx\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_protocols_and_dynamic_dispatch() {
    let dir = tmp_dir("protocols");
    let file = write_vl(
        &dir,
        "protocols.vl",
        r#"
protocol Shape {
    var name: String { get };
    fn area() => Double;
}

struct Circle: Shape {
    var name: String;
    var r: Double;
    init(name: String, r: Double) { self.name = name; self.r = r; }
    fn area() => Double { return (3.0 * r * r); }
}

struct Square: Shape {
    var name: String;
    var side: Double;
    init(name: String, side: Double) { self.name = name; self.side = side; }
    fn area() => Double { return (side * side); }
}

fn main() {
    var shapes: List[Shape] = [
        Circle(name: "c", r: 2.0),
        Square(name: "s", side: 3.0),
    ];
    for shape in shapes {
        show(shape.name);
        show(shape.area());
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "c\n12.0\ns\n9.0\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_protocol_constraints_and_associated_types() {
    let dir = tmp_dir("assoc");
    let file = write_vl(
        &dir,
        "associated.vl",
        r#"
protocol Container {
    associatedtype Item;
    fn first() => Item;
}

struct Box: Container {
    var value: Int;
    init(value: Int) { self.value = value; }
    fn first() => Int { return (value); }
}

fn show_first<C: Container>(c: C) {
    show(c.first());
}

fn main() {
    show_first(Box(value: 9));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "9\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_extensions_with_conformance() {
    let dir = tmp_dir("extensions");
    let file = write_vl(
        &dir,
        "extensions.vl",
        r#"
protocol Doubler {
    fn doubled() => Int;
}

struct Number {
    var value: Int;
    init(value: Int) { self.value = value; }
}

extension Number: Doubler {
    fn doubled() => Int { return (value * 2); }
}

extension Number {
    fn tripled() => Int { return (value * 3); }
}

fn main() {
    var n = Number(value: 4);
    show(n.doubled());
    show(n.tripled());
    var d: Doubler = n;
    show(d.doubled());
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "8\n12\n8\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_missing_protocol_requirement() {
    let dir = tmp_dir("protocol-missing");
    let file = write_vl(
        &dir,
        "protocol.vl",
        r#"
protocol P {
    fn value() => Int;
}
struct S: P {
}
fn main() {
    var s = S();
    show(1);
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("does not satisfy protocol 'P': missing method 'value'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3036]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_non_conforming_generic_constraint() {
    let dir = tmp_dir("generic-constraint");
    let file = write_vl(
        &dir,
        "constraint.vl",
        r#"
protocol P {
    fn value() => Int;
}
struct S {
    var x: Int;
    init(x: Int) { self.x = x; }
}
fn use_p<T: P>(x: T) => Int { return (x.value()); }
fn main() {
    show(use_p(S(x: 1)));
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(
        stderr.contains("does not conform to 'P'"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("error[E3037]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_generic_type_conformance() {
    let dir = tmp_dir("generic-conformance");
    let file = write_vl(
        &dir,
        "generic.vl",
        r#"
protocol P {
    var name: String { get set };
    fn value() => Int;
}

struct Box<T>: P {
    var name: String;
    var v: T;
    init(name: String, v: T) {
        self.name = name;
        self.v = v;
    }
    fn value() => Int { return (1); }
}

fn main() {
    var b = Box<Int>(name: "b", v: 3);
    var p: P = b;
    show(p.name);
    p.name = "x";
    show(p.name);
    show(p.value());
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "b\nx\n1\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_extern_functions() {
    let dir = tmp_dir("ffi");
    let file = write_vl(
        &dir,
        "ffi.vl",
        r#"
extern fn labs(x: Int) => Int;

fn main() {
    show(labs(-42));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "42\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn links_separate_velo_libraries_and_passes_c_owned_handles() {
    let dir = tmp_dir("library-abi");
    let first = write_vl(&dir, "First.vl", r#"
fn shared() => Int { return (7); }
@c_export fn text_size(text: String) => Int { return (count(text)); }
@c_export fn list_size(values: List[Int]) => Int { return (count(values)); }
@c_export fn first_number() => Int { return (shared()); }
@c_struct
struct Wide {
    var x: Int;
    var y: Double;
    var z: Int;
}
@c_export fn adjust(value: Wide) => Wide {
    return (Wide(x: value.x + 1, y: value.y + 0.5, z: value.z * 2));
}
"#);
    let second = write_vl(&dir, "Second.vl", r#"
fn shared() => Int { return (11); }
@c_export fn second_number() => Int { return (shared()); }
"#);
    let archives = [dir.join("libfirst.a"), dir.join("libsecond.a")];
    for (source, archive) in [first, second].iter().zip(&archives) {
        let output = Command::new(velo()).arg("build").arg("--lib").arg(source)
            .arg("-o").arg(archive).env("VELO_RUNTIME", runtime_path()).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
    let symbols = Command::new("nm").arg("-u").arg(&archives[0]).output().unwrap();
    assert!(String::from_utf8_lossy(&symbols.stdout).contains(" U velo_rt_abi_v2"));

    let host = write_vl(&dir, "host.c", r#"
#include "velo_rt.h"
#include <assert.h>

extern int64_t text_size(velo_string);
extern int64_t list_size(velo_list);
extern int64_t first_number(void);
extern int64_t second_number(void);
typedef struct { int64_t x; double y; int64_t z; } Wide;
extern Wide adjust(Wide);

int main(void) {
    int64_t values[] = {1, 2, 3};
    VeloString* text = velo_string_handle_new("a\0b", 3);
    VeloList* list = velo_list_handle_new(values, 3, sizeof(values[0]));
    assert(text && list);
    assert(velo_string_handle_retain(text) == text);
    assert(velo_list_handle_retain(list) == list);
    velo_string_handle_release(text);
    velo_list_handle_release(list);
    assert(text_size(velo_string_handle_view(text)) == 3);
    assert(list_size(velo_list_handle_view(list)) == 3);
    assert(first_number() == 7 && second_number() == 11);
    const Wide wide = adjust((Wide){3, 1.0, 2});
    assert(wide.x == 4 && wide.y == 1.5 && wide.z == 4);
    velo_string_handle_release(text);
    velo_list_handle_release(list);
    return 0;
}
"#);
    let host_binary = dir.join("host");
    let output = Command::new("clang").arg("-I").arg(runtime_path().join("include"))
        .arg(host).args(&archives).arg("-o").arg(&host_binary).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(Command::new(host_binary).status().unwrap().success());

    write_vl(&dir, "Package.vl", r#"
fn package_entry() => String { return ("Main.vl"); }
fn package_pkg_config() => List[String] { return (["libfirst", "libsecond"]); }
"#);
    write_vl(&dir, "Main.vl", r#"
extern fn first_number() => Int;
extern fn second_number() => Int;
@c_struct
struct Wide {
    var x: Int;
    var y: Double;
    var z: Int;
}
extern fn adjust(value: Wide) => Wide;
fn main() {
    show(first_number() + second_number());
    const result = adjust(Wide(x: 3, y: 1.0, z: 2));
    show(result.x + result.z);
}
"#);
    let output = Command::new(velo()).arg("run").arg(&dir).env("PKG_CONFIG_PATH", &dir)
        .env("VELO_RUNTIME", runtime_path()).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, b"18\n8\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn builds_c_export_library() {
    let dir = tmp_dir("ffi-lib");
    let file = write_vl(
        &dir,
        "lib.vl",
        r#"
@c_export
fn velo_sum(a: Int, b: Int) => Int {
    return (a + b);
}
"#,
    );
    let archive = dir.join("libvelo.a");
    let out = Command::new(velo())
        .arg("build")
        .arg("--lib")
        .arg(&file)
        .arg("-o")
        .arg(&archive)
        .env("VELO_RUNTIME", runtime_path())
        .output()
        .expect("build library");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(archive.is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn check_json_reports_diagnostics() {
    let dir = tmp_dir("json-diag");
    let file = write_vl(
        &dir,
        "bad.vl",
        r#"
fn main() {
    var x: Int = "hola";
}
"#,
    );
    let out = Command::new(velo())
        .arg("check")
        .arg("--json")
        .arg(&file)
        .output()
        .expect("check json");
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"diagnostics\""));
    assert!(text.contains("\"code\":\"E3003\""));
    assert!(text.contains("\"line\":3"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn recovers_multiple_parse_errors() {
    let dir = tmp_dir("parser-recovery");
    let file = write_vl(
        &dir,
        "bad.vl",
        r#"
fn main() {
    var x = ;
}
fn other() {
    var y = ;
}
"#,
    );
    let out = Command::new(velo())
        .arg("check")
        .arg("--json")
        .arg(&file)
        .output()
        .expect("check json");
    let text = String::from_utf8_lossy(&out.stdout);
    assert_eq!(text.matches("\"code\":\"E2001\"").count(), 2, "{text}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn package_build_links_native_dependencies_and_exports_metadata() {
    let dir = tmp_dir("native-link");
    fs::create_dir(dir.join("include dir")).unwrap();
    fs::write(dir.join("include dir/native.h"), "double cos(double);\n").unwrap();
    fs::write(
        dir.join("native-test.pc"),
        "Name: native-test\nDescription: Native test fixture\nVersion: 1\nLibs: -lm\n",
    ).unwrap();
    write_vl(&dir, "Package.vl", r#"
fn package_entry() => String { return ("Main.vl"); }
fn package_link_libraries() => List[String] { return (["m"]); }
fn package_link_paths() => List[String] { return (["."]); }
fn package_include_paths() => List[String] { return (["include dir"]); }
fn package_headers() => List[String] { return (["native.h"]); }
fn package_pkg_config() => List[String] { return (["native-test"]); }
fn package_rpath() => List[String] { return (["$ORIGIN"]); }
"#);
    write_vl(&dir, "Main.vl", r#"
extern fn cos(value: Double) => Double;
@c_export fn native_cos(value: Double) => Double {
    return (cos(value));
}
fn main() { show(native_cos(0.0)); }
"#);
    let build = |args: &[&str]| {
        Command::new(velo()).arg("build").arg(&dir).args(args)
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .env("VELO_RUNTIME", runtime_path()).env("PKG_CONFIG_PATH", &dir)
            .output().unwrap()
    };
    let output = build(&[]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(Command::new(dir.join("Main")).status().unwrap().success());

    let library = dir.join("libnative.a");
    let output = build(&["--lib", "-o", library.to_str().unwrap()]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let metadata = Command::new("pkg-config").arg("--libs").arg(library.with_extension("pc"))
        .output().unwrap();
    assert!(metadata.status.success(), "{}", String::from_utf8_lossy(&metadata.stderr));
    let libs = String::from_utf8(metadata.stdout).unwrap();
    assert!(libs.contains(library.to_str().unwrap()), "{libs}");
    assert!(libs.contains("-lm"), "{libs}");
    assert!(libs.contains("-Wl,-rpath=$ORIGIN"), "{libs}");

    fs::remove_file(dir.join("include dir/native.h")).unwrap();
    let output = build(&[]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("native header check failed") && error.contains("native.h"), "{error}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn builds_package_manifest() {
    let dir = tmp_dir("package");
    write_vl(
        &dir,
        "Package.vl",
        r#"
fn package_name() => String { return ("Demo"); }
fn package_entry() => String { return ("Main.vl"); }
fn package_version() => String { return ("0.1.0"); }
fn package_modules() => List[String] { return (["EditorCore"]); }
fn package_dependencies() => List[String] { return (["SyntaxEngine"]); }
"#,
    );
    write_vl(
        &dir,
        "Main.vl",
        r#"
module EditorCore {
    public fn greeting() => String {
        return ("hola proyecto");
    }
}

import EditorCore;

fn main() {
    show(greeting());
}
"#,
    );
    let out = Command::new(velo())
        .arg("build")
        .current_dir(&dir)
        .env("VELO_RUNTIME", runtime_path())
        .output()
        .expect("build package");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let binary = dir.join("Main");
    assert!(binary.is_file());
    let run = Command::new(&binary).output().expect("run package");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "hola proyecto\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn builds_declared_package_targets_with_profiles() {
    let dir = tmp_dir("package-targets");
    write_vl(&dir, "Package.vl", r#"
fn package_name() => String { return ("Demo"); }
fn package_version() => String { return ("0.2.3"); }
fn package_entry() => String { return ("Main.vl"); }
fn package_targets() => List[String] { return (["executable", "library"]); }
fn package_modules() => List[String] { return (["Helper"]); }
"#);
    write_vl(&dir, "Helper.vl", "fn answer() => Int { return (42); }");
    write_vl(&dir, "Main.vl", r#"
import "Helper.vl";
@c_export fn native_answer() => Int { return (answer()); }
fn main() { show(native_answer()); }
"#);
    let build = |args: &[&str]| {
        Command::new(velo()).arg("build").arg(&dir).args(args)
            .env("VELO_RUNTIME", runtime_path()).output().unwrap()
    };
    let output = build(&["--profile", "debug"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let program = Command::new(dir.join("Main")).output().unwrap();
    assert_eq!(program.stdout, b"42\n");

    let output = build(&["--target", "library", "--release", "--json"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(dir.join("libDemo.a").is_file());
    assert!(fs::read_to_string(dir.join("libDemo.pc")).unwrap().contains("Version: 0.2.3"));

    let output = build(&["--target", "library", "--profile", "release"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn package_manifest_declares_modules_and_dependencies() {
    let dir = tmp_dir("package-metadata");
    write_vl(
        &dir,
        "Package.vl",
        r#"
fn package_name() => String { return ("Demo"); }
fn package_entry() => String { return ("Main.vl"); }
fn package_modules() => List[String] { return (["EditorCore", "SyntaxEngine"]); }
fn package_dependencies() => List[String] { return (["core"]); }
"#,
    );
    write_vl(&dir, "Main.vl", "fn main() {}\n");
    let package = velo_driver::resolve_package(Some(&dir)).expect("package");
    assert_eq!(package.name, "Demo");
    assert_eq!(package.modules, vec!["EditorCore", "SyntaxEngine"]);
    assert_eq!(package.dependencies, vec!["core"]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn formats_source() {
    let dir = tmp_dir("fmt");
    let file = write_vl(
        &dir,
        "fmt.vl",
        "fn main(){var x:Int=1;if x<2{show(\"si\");}else{show(\"no\");}}\n",
    );
    let out = Command::new(velo())
        .arg("fmt")
        .arg(&file)
        .output()
        .expect("fmt");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let formatted = fs::read_to_string(&file).expect("formatted");
    assert!(formatted.contains("fn main() {"));
    assert!(formatted.contains("    var x: Int = 1;"));
    assert!(formatted.contains("        show(\"si\");"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn lists_symbols_json() {
    let dir = tmp_dir("symbols");
    let file = write_vl(
        &dir,
        "symbols.vl",
        r#"
// Saluda.
fn hello(name: String) => String {
    return (name);
}

struct Point {
    var x: Int;
}
"#,
    );
    let out = Command::new(velo())
        .arg("symbols")
        .arg(&file)
        .output()
        .expect("symbols");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"name\":\"hello\""));
    assert!(text.contains("\"signature\":\"fn hello(name: String) => String\""));
    assert!(text.contains("\"docs\":\"Saluda.\""));
    assert!(text.contains("\"kind\":\"struct\""));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn discovers_legacy_fixtures_in_the_default_tests_directory() {
    let dir = tmp_dir("legacy-tests");
    let fixtures = dir.join("Tests");
    fs::create_dir(&fixtures).unwrap();
    write_vl(&fixtures, "Case.vl", "fn main() { show(42); }");
    fs::write(fixtures.join("Case.out"), "42\n").unwrap();
    let result = Command::new(velo()).arg("test").current_dir(&dir)
        .env("VELO_RUNTIME", runtime_path()).output().unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed, 0 failed"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_test_attribute_on_main() {
    let dir = tmp_dir("test-main");
    let file = write_vl(&dir, "Case.vl", "@test fn main() {}");
    assert!(compile_error(&file).contains("'@test' cannot annotate the main entry point"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn discovers_filters_and_isolates_attributed_tests() {
    let dir = tmp_dir("test-runner");
    let nested = dir.join("Tests").join("Nested");
    fs::create_dir_all(&nested).unwrap();
    write_vl(&nested, "Cases.vl", r#"
@test fn first() {
    expect(!path_exists("state.txt"));
    write_file("state.txt", "first");
    assert_eq(21 + 21, 42);
}
@test fn second() {
    assert(!path_exists("state.txt"), "each test gets its own working directory");
    assert_ne("first", "second");
    write_file("state.txt", "second");
}
@test fn failure() {
    expect(false, "intentional failure");
}
"#);
    let run = |args: &[&str]| {
        Command::new(velo()).arg("test").args(args).current_dir(&dir)
            .env("VELO_RUNTIME", runtime_path())
            .env("VELO_STDLIB", runtime_path().join("../stdlib"))
            .output().unwrap()
    };
    let output = run(&["--filter", "first"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed, 0 failed"));
    let output = run(&["--json"]);
    assert!(!output.status.success());
    let json = String::from_utf8_lossy(&output.stdout);
    assert!(json.contains("\"passed\":2,\"failed\":1"), "{json}");
    assert!(json.contains("intentional failure"), "{json}");
    assert!(!dir.join("state.txt").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn typed_pointers_share_memory_with_c() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run/ffi_pointers.vl");
    let output = run_vl(&file);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, include_bytes!("../../../tests/run/expected/ffi_pointers.out"));
}

#[test]
fn native_callbacks_preserve_the_opaque_context() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run/ffi_callback.vl");
    let output = run_vl(&file);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, include_bytes!("../../../tests/run/expected/ffi_callback.out"));
}

#[test]
fn combines_c_flags_with_bitwise_operators() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run/ffi_flags.vl");
    let output = run_vl(&file);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, include_bytes!("../../../tests/run/expected/ffi_flags.out"));
}

#[test]
fn rejects_non_integer_bitwise_operands() {
    let dir = tmp_dir("bitwise-types");
    let file = write_vl(&dir, "Case.vl", "fn main() { show(1.0 | 2.0); }");
    assert!(compile_error(&file).contains("bitwise operators require integer operands"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn passes_and_returns_c_structs_by_value() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/run/ffi_structs.vl");
    let output = run_vl(&file);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(output.stdout, include_bytes!("../../../tests/run/expected/ffi_structs.out"));
}

#[test]
fn runs_file_based_examples() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/run")
        .canonicalize()
        .expect("tests/run directory");

    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("read tests/run")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("vl"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no .vl examples found in tests/run");

    let expected_dir = dir.join("expected");
    for file in files {
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("example file name");
        let expected_path = expected_dir.join(format!("{stem}.out"));
        let expected = fs::read_to_string(&expected_path)
            .unwrap_or_else(|e| panic!("missing expected output {}: {e}", expected_path.display()));
        let out = run_vl(&file);
        assert!(
            out.status.success(),
            "{} failed: {}",
            file.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            expected,
            "unexpected output for {}",
            file.display()
        );
    }
}

fn corpus_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../tests/{name}"))
        .canonicalize()
        .expect("corpus directory")
}

fn corpus_files(name: &str, ext: &str) -> Vec<PathBuf> {
    let dir = corpus_dir(name);
    let mut files: Vec<PathBuf> = Vec::new();
    fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir)
            .expect("read corpus")
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, ext, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
                out.push(path);
            }
        }
    }
    walk(&dir, ext, &mut files);
    files.sort();
    files
}

#[test]
fn lexes_tooling_corpus() {
    for file in corpus_files("lexer", "vl") {
        let out = Command::new(velo())
            .arg("check")
            .arg("--json")
            .arg(&file)
            .output()
            .expect("run check");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            !text.contains("E1001"),
            "{} produced lexer errors: {text}",
            file.display()
        );
    }
}

#[test]
fn parses_tooling_corpus_with_recovery() {
    for file in corpus_files("parser", "vl") {
        let out = Command::new(velo())
            .arg("check")
            .arg("--json")
            .arg(&file)
            .output()
            .expect("run check");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            !text.contains("E2001"),
            "{} produced parser errors: {text}",
            file.display()
        );
        assert!(
            !text.contains("E1001"),
            "{} produced lexer errors: {text}",
            file.display()
        );
    }
}

#[test]
fn sema_corpus_reports_expected_codes() {
    for file in corpus_files("sema", "vl") {
        let expected_code = fs::read_to_string(file.with_extension("err"))
            .expect("expected error code")
            .trim()
            .to_string();
        let out = Command::new(velo())
            .arg("check")
            .arg("--json")
            .arg(&file)
            .output()
            .expect("run check");
        assert!(
            !out.status.success(),
            "{} unexpectedly passed",
            file.display()
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains(&format!("\"code\":\"{expected_code}\"")),
            "{} did not report {expected_code}: {text}",
            file.display()
        );
    }
}

#[test]
fn fail_corpus_reports_expected_codes() {
    for file in corpus_files("fail", "vl") {
        let expected_code = fs::read_to_string(file.with_extension("err"))
            .expect("expected error code")
            .trim()
            .to_string();
        let out = Command::new(velo())
            .arg("check")
            .arg("--json")
            .arg(&file)
            .output()
            .expect("run check");
        assert!(
            !out.status.success(),
            "{} unexpectedly passed",
            file.display()
        );
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            text.contains(&format!("\"code\":\"{expected_code}\"")),
            "{} did not report {expected_code}: {text}",
            file.display()
        );
    }
}

#[test]
fn arc_runs_deinit_and_handles_weak_unowned() {
    let dir = tmp_dir("arc");
    let file = write_vl(
        &dir,
        "arc.vl",
        r#"
class Node {
    var name: String;
    weak var next: Node?;

    init(name: String) {
        self.name = name;
        self.next = nil;
    }

    deinit {
        show("deinit " + name);
    }
}

class Child {
    var name: String;
    unowned var parent: Node;

    init(name: String, parent: Node) {
        self.name = name;
        self.parent = parent;
    }

    deinit {
        show("deinit " + name);
    }
}

fn main() {
    var a = Node(name: "a");
    var b = a;
    show(b.name);
    a.next = b;

    var holder = Node(name: "h");
    if (true) {
        var child = Child(name: "c", parent: holder);
        show(child.parent.name);
    }

    show(holder.next?.name ?? "none");
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "a\nh\ndeinit c\nnone\ndeinit a\ndeinit h\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn arc_releases_owned_arguments_and_returns() {
    let dir = tmp_dir("arc-call");
    let file = write_vl(
        &dir,
        "arc_call.vl",
        r#"
class Value {
    var id: String;
    init(id: String) { self.id = id; }
    deinit { show("deinit " + id); }
}

fn borrow(v: Value) {
    show("borrow " + v.id);
}

fn identity(v: Value) => Value {
    return (v);
}

fn main() {
    borrow(Value(id: "temp"));
    var kept = identity(Value(id: "kept"));
    show(kept.id);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "borrow temp\ndeinit temp\nkept\ndeinit kept\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn arithmetic_overflow_traps_but_wrapping_ops_do_not() {
    let dir = tmp_dir("arith-overflow");
    let file = write_vl(
        &dir,
        "overflow.vl",
        r#"
fn main() {
    var a: Int = 9223372036854775807;
    var b: Int = a + 1;
    show(b);
}
"#,
    );
    let out = run_vl(&file);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("arithmetic overflow"), "stderr: {stderr}");

    let wrap = write_vl(
        &dir,
        "wrap.vl",
        r#"
fn main() {
    var a: Int = 9223372036854775807;
    show(a +% 1);
}
"#,
    );
    let out = run_vl(&wrap);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "-9223372036854775808\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn list_index_out_of_bounds_traps() {
    let dir = tmp_dir("oob");
    let file = write_vl(
        &dir,
        "oob.vl",
        r#"
fn main() {
    var xs: List[Int] = [1, 2, 3];
    show(xs[5]);
}
"#,
    );
    let out = run_vl(&file);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("out of range"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn stdlib_string_list_and_map_apis() {
    let dir = tmp_dir("apis");
    let file = write_vl(
        &dir,
        "apis.vl",
        r#"
fn main() {
    var xs: List[Int] = [1, 2, 3, 4];
    show(contains(xs, 3));
    show(contains(xs, 9));
    show(index_of(xs, 4));
    show(remove_at(xs, 1));
    insert_at(xs, 0, 9);
    show(xs);

    var names: List[String] = ["ana", "bob"];
    show(contains(names, "bob"));
    show(index_of(names, "zoe"));

    var m: Map[String, Int] = ["a": 1, "b": 2];
    show(contains_key(m, "a"));
    show(contains_key(m, "z"));
    remove_key(m, "a");
    show(m);

    show(uppercase("Hola"));
    show(lowercase("HOLA"));
    show(trim("  hi  "));
    show(has_prefix("velo", "ve"));
    show(has_suffix("velo", "lo"));
    show(contains("velo lang", "lo l"));
    show(index_of("abcabc", "bca"));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\nfalse\n3\n2\n[9, 1, 3, 4]\ntrue\n-1\ntrue\nfalse\n[b: 2]\nHOLA\nhola\nhi\ntrue\ntrue\ntrue\n1\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn prints_structs_classes_and_containers() {
    let dir = tmp_dir("printing");
    let file = write_vl(
        &dir,
        "printing.vl",
        r#"
struct Point {
    var x: Int;
    var y: Int;
}

class Dog {
    var name: String;
    var age: Int;
    init(name: String, age: Int) {
        self.name = name;
        self.age = age;
    }
}

enum Color {
    case red;
    case green;
}

fn main() {
    var p = Point(x: 1, y: 2);
    show(p);
    show(Dog(name: "Rex", age: 3));
    show(Color.green);
    show([p, Point(x: 3, y: 4)]);
    show(["pet": Dog(name: "Milo", age: 5)]);
    show((1, "two", true));
    var maybe: Int? = nil;
    show(maybe);
    show(7);
    show(3.5);
    show('x');
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Point(x: 1, y: 2)\nDog(name: Rex, age: 3)\ngreen\n[Point(x: 1, y: 2), Point(x: 3, y: 4)]\n[pet: Dog(name: Milo, age: 5)]\n(1, two, true)\nnil\n7\n3.5\nx\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn repl_persists_declarations_and_evaluates_expressions() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(velo())
        .arg("repl")
        .env("VELO_RUNTIME", runtime_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn repl");
    {
        let stdin = child.stdin.as_mut().expect("repl stdin");
        stdin
            .write_all(
                b"var x = 2;\nx = x + 3;\nshow(x);\nfn double(n: Int) => Int { return (n * 2); }\nshow(double(7));\n1 + 2\n:quit\n",
            )
            .expect("write repl input");
    }
    let out = child.wait_with_output().expect("wait repl");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains('5'), "stdout: {stdout}");
    assert!(stdout.contains("14"), "stdout: {stdout}");
    assert!(stdout.contains('3'), "stdout: {stdout}");
}

#[test]
fn tokens_json_includes_comments_and_whitespace() {
    let dir = tmp_dir("tokens");
    let file = write_vl(
        &dir,
        "tokens.vl",
        "fn main() {\n    // hola\n    show(1);\n}\n",
    );
    let out = Command::new(velo())
        .arg("tokens")
        .arg(&file)
        .output()
        .expect("run tokens");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"kind\":\"comment\""), "stdout: {stdout}");
    assert!(
        stdout.contains("\"kind\":\"whitespace\""),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("\"kind\":\"keyword\""), "stdout: {stdout}");
    assert!(stdout.contains("\"line\":2"), "stdout: {stdout}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn os_filesystem_env_process_and_json() {
    let dir = tmp_dir("os");
    let file = write_vl(
        &dir,
        "os.vl",
        r#"
fn main() {
    show(env_has("HOME"));
    show(path_exists(env_cwd()));

    const root = path_join(temp_dir(), "velo-e2e-os");
    show(create_dir_all(root));
    const path = path_join(root, "nota.txt");
    show(write_file(path, "hola"));
    show(read_file(path) ?? "missing");
    show(file_size(path) ?? -1);
    show(list_dir(root));
    show(path_name(path));
    show(path_extension(path) ?? "none");
    show(remove_file(path));
    show(remove_dir_all(root));

    const proc = run_process("/bin/sh", ["-c", "printf hi; exit 3"]);
    show(proc.exitCode);
    show(proc.output);

    const root_json = json_parse("{{\"ok\":true,\"items\":[1,2,3]}}");
    show(json_valid(root_json));
    show(json_bool(json_get(root_json, "ok")));
    const items = json_get(root_json, "items");
    show(json_len(items));
    show(json_int(json_at(items, 2)));
    json_free(root_json);

    show(byte_len("año"));
    show(char_count("año"));
    show(display_width("año"));
    show(substring("abcdef", 1, 3));
    show(replace_string("a-b", "-", "+"));
    show(split_string("a,b", ","));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\ntrue\ntrue\ntrue\nhola\n4\n[/tmp/velo-e2e-os/nota.txt]\nnota.txt\ntxt\ntrue\ntrue\n3\nhi\ntrue\ntrue\n3\n3\n4\n3\n3\nbcd\na+b\n[a, b]\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn result_propagation_and_collection_helpers() {
    let dir = tmp_dir("result");
    let file = write_vl(
        &dir,
        "result.vl",
        r#"
fn parse(value: Int) => Result<Int, String> {
    if (value < 0) {
        return (Result.err("negativo"));
    }
    return (Result.ok(value * 2));
}

fn double(value: Int) => Result<Int, String> {
    const n = parse(value)?;
    return (Result.ok(n + 1));
}

fn main() {
    const a = double(4);
    show(a.is_ok());
    show(a.unwrap_or(-1));
    const b = double(-2);
    show(b.is_err());
    show(b.unwrap_or(-1));

    var xs: List[Int] = [3, 1, 2];
    sort(xs);
    show(xs);
    reverse(xs);
    show(xs);

    var sb = StringBuilder();
    sb.append("a");
    sb.append("b");
    show(sb.len());
    show(sb.build());

    var bytes = bytes_from_string("hi");
    bytes.push(33);
    show(bytes.to_hex());
    show(bytes.to_string_lossy());
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\n9\ntrue\n-1\n[1, 2, 3]\n[3, 2, 1]\n2\nab\n686921\nhi!\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn list_iterator_helpers() {
    let dir = tmp_dir("iterators");
    let file = write_vl(
        &dir,
        "iterators.vl",
        r#"
fn main() {
    const xs: List[Int] = [1, 2, 3, 4];
    show(list_map(xs, { (x: Int) => x * 2 }));
    show(list_filter(xs, { (x: Int) => x % 2 == 0 }));
    show(list_fold(xs, 0, { (a: Int, b: Int) => a + b }));
    show(list_find(xs, { (x: Int) => x == 3 }) ?? -1);
    show(list_take(xs, 2));
    show(list_skip(xs, 2));
    show(list_reversed(xs));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "[2, 4, 6, 8]\n[2, 4]\n10\n3\n[1, 2]\n[3, 4]\n[4, 3, 2, 1]\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn set_deque_and_map_helpers() {
    let dir = tmp_dir("collections2");
    let file = write_vl(
        &dir,
        "collections2.vl",
        r#"
fn main() {
    var set = Set<Int>();
    show(set.add(1));
    show(set.add(1));
    show(set.len());
    show(set.to_list());

    var queue = Deque<String>();
    queue.push_back("b");
    queue.push_front("a");
    show(queue.pop_front() ?? "none");
    show(queue.pop_back() ?? "none");

    var map: Map[String, Int] = ["a": 1, "b": 2];
    show(map_keys(map));
    show(map_values(map));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\nfalse\n1\n[1]\na\nb\n[a, b]\n[1, 2]\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn unicode_offsets_lines_and_interning() {
    let dir = tmp_dir("unicode");
    let file = write_vl(
        &dir,
        "unicode.vl",
        r#"
fn main() {
    const text = "año\nmundo";
    show(char_to_byte(text, 1));
    show(byte_to_char(text, 2));
    show(line_count(text));
    show(line_at(text, 1));
    show(is_ascii("abc"));
    show(is_ascii("año"));
    show(is_rtl("שלום"));
    show(normalize_newlines("a\r\nb"));
    const id = intern("archivo.vl");
    show(intern_string(id));
    show(intern("archivo.vl") == id);
    show(slice("abcdef", 2, 3));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "1\n2\n2\nmundo\ntrue\nfalse\ntrue\na\nb\narchivo.vl\ntrue\ncde\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn modules_qualify_and_hide_private_members() {
    let dir = tmp_dir("modules");
    let file = write_vl(
        &dir,
        "modules.vl",
        r#"
import Math;

module Math {
    public struct Point {
        var x: Int;
        var y: Int;
    }

    public fn make(x: Int) => Point {
        return (Point(x: x, y: 0));
    }

    private fn hidden() => Int {
        return (99);
    }

    public fn reveal() => Int {
        return (hidden());
    }
}

fn main() {
    show(Math.make(3));
    show(Math.reveal());
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Math.Point(x: 3, y: 0)\n99\n"
    );

    let bad = write_vl(
        &dir,
        "private.vl",
        r#"
module Math {
    private fn hidden() => Int {
        return (99);
    }
}

fn main() {
    show(Math.hidden());
}
"#,
    );
    let out = run_vl(&bad);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("E3041"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn module_imports_bring_public_members_unqualified() {
    let dir = tmp_dir("module-imports");
    let file = write_vl(
        &dir,
        "imports.vl",
        r#"
module Math {
    public struct Point {
        var x: Int;
        var y: Int;
    }

    public fn make(x: Int) => Point {
        return (Point(x: x, y: 0));
    }

    private fn hidden() => Int {
        return (99);
    }

    public fn reveal() => Int {
        return (hidden());
    }
}

import Math;

fn main() {
    show(make(3));
    show(reveal());
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Math.Point(x: 3, y: 0)\n99\n"
    );

    let symbol = write_vl(
        &dir,
        "symbol.vl",
        r#"
module Math {
    public fn make(x: Int) => Int { return (x + 1); }
    public fn other(x: Int) => Int { return (x + 2); }
}

import Math.make;

fn main() {
    show(make(3));
}
"#,
    );
    let out = run_vl(&symbol);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "4\n");

    let missing = write_vl(
        &dir,
        "symbol-missing.vl",
        r#"
module Math {
    public fn make(x: Int) => Int { return (x + 1); }
    public fn other(x: Int) => Int { return (x + 2); }
}

import Math.make;

fn main() {
    show(other(3));
}
"#,
    );
    let stderr = compile_error(&missing);
    assert!(stderr.contains("E3006"), "stderr: {stderr}");

    let private = write_vl(
        &dir,
        "private-import.vl",
        r#"
module Math {
    private fn hidden() => Int { return (99); }
}

import Math.hidden;

fn main() {
    show(hidden());
}
"#,
    );
    let stderr = compile_error(&private);
    assert!(stderr.contains("E3041"), "stderr: {stderr}");

    let cycle = write_vl(
        &dir,
        "cycle.vl",
        r#"
module A {
    import B;
    public fn a() => Int { return (1); }
}

module B {
    import A;
    public fn b() => Int { return (2); }
}

fn main() {
    show(A.a() + B.b());
}
"#,
    );
    let stderr = compile_error(&cycle);
    assert!(stderr.contains("E3042"), "stderr: {stderr}");

    let scoped = write_vl(
        &dir,
        "scoped.vl",
        r#"
module EditorCore {
    public fn title() => String { return ("doc"); }
}

module App {
    import EditorCore;
    public fn run() => String { return (title()); }
}

fn main() {
    show(App.run());
}
"#,
    );
    let out = run_vl(&scoped);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "doc\n");

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn qualified_generic_types_resolve_through_imports() {
    let dir = tmp_dir("module-generics");
    let file = write_vl(
        &dir,
        "generics.vl",
        r#"
module Boxes {
    public struct Box<T> {
        var value: T;
    }
}

import Boxes;

fn main() {
    var b: Boxes.Box<Int> = Box<Int>(value: 5);
    show(b.value);
    var c: Box<Int> = Box<Int>(value: 7);
    show(c.value);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "5\n7\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn multi_file_modules_import_public_symbols() {
    let dir = tmp_dir("module-project");
    fs::create_dir_all(dir.join("Modules")).expect("modules dir");
    write_vl(
        &dir,
        "Modules/EditorCore.vl",
        r#"
module EditorCore {
    public fn document_name() => String {
        return ("doc");
    }

    private fn secret() => Int {
        return (1);
    }
}
"#,
    );
    write_vl(
        &dir,
        "Modules/SyntaxEngine.vl",
        r#"
module SyntaxEngine {
    public fn highlight(text: String) => String {
        return ("[" + text + "]");
    }
}
"#,
    );
    let file = write_vl(
        &dir,
        "Main.vl",
        r#"
import "Modules/EditorCore.vl";
import "Modules/SyntaxEngine.vl";
import EditorCore;
import SyntaxEngine;

fn main() {
    show(document_name());
    show(highlight("hola"));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "doc\n[hola]\n");

    let bad = write_vl(
        &dir,
        "Private.vl",
        r#"
import "Modules/EditorCore.vl";
import EditorCore;

fn main() {
    show(EditorCore.secret());
}
"#,
    );
    let stderr = compile_error(&bad);
    assert!(stderr.contains("E3041"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_grapheme_offsets_and_zero_copy_slices() {
    let dir = tmp_dir("text");
    let file = write_vl(
        &dir,
        "text.vl",
        r#"
fn main() {
    const flag = "🇪🇸🇫🇷";
    show(grapheme_count(flag));
    show(display_width(flag));
    show(grapheme_to_byte(flag, 1));
    show(byte_to_grapheme(flag, 8));

    const combining = "e" + "\u{0301}";
    show(grapheme_count(combining));
    show(char_count(combining));

    const lines = "a\r\nb\nc";
    show(line_count(lines));
    show(line_at(lines, 1));
    show(slice("abcdef", 2, 3));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "2\n4\n8\n1\n1\n2\n3\nb\ncde\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn derives_hashable_comparable_and_self() {
    let dir = tmp_dir("derivations");
    let file = write_vl(
        &dir,
        "derivations.vl",
        r#"
struct Theme: Equatable, Hashable, Comparable, Clone, Default {
    var dark: Bool;
    var name: String;
}

enum Shape: Equatable {
    case empty;
    case circle(Int);
}

protocol Twin {
    fn twin() => Self;
}

struct Counter: Twin {
    var n: Int;

    fn twin() => Counter {
        return (Counter(n: n + 1));
    }
}

fn main() {
    var m: Map[Theme, Int] = [:];
    m[Theme(dark: true, name: "ni" + "ght")] = 1;
    m[Theme(dark: false, name: "day")] = 2;
    show(count(m));
    show(m[Theme(dark: true, name: "night")]!);
    show(contains_key(m, Theme(dark: false, name: "day")));

    show(Shape.circle(3) == Shape.circle(3));
    show(Shape.circle(3) == Shape.circle(4));
    show(Shape.empty == Shape.empty);

    var xs = [Theme(dark: true, name: "b"), Theme(dark: false, name: "a")];
    sort(xs);
    show(xs[0].name);
    show(xs[1].name);

    var counter = Counter(n: 1);
    show(counter.twin().n);
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "2\n1\ntrue\ntrue\nfalse\ntrue\na\nb\n2\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn structural_equality_for_structs_and_enums() {
    let dir = tmp_dir("equatable");
    let file = write_vl(
        &dir,
        "equatable.vl",
        r#"
struct Point: Equatable {
    var x: Int;
    var y: Int;
}

enum Kind: Equatable {
    case a;
    case b;
}

fn main() {
    show(Point(x: 1, y: 2) == Point(x: 1, y: 2));
    show(Point(x: 1, y: 2) == Point(x: 1, y: 3));
    show(Kind.a == Kind.a);
    show(Kind.a == Kind.b);
    var p = Point(x: 4, y: 5);
    show(clone(p));
}
"#,
    );
    let out = run_vl(&file);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\nfalse\ntrue\nfalse\nPoint(x: 4, y: 5)\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn lexes_and_parses_fuzz_seeds_without_panicking() {
    for file in corpus_files("fuzz", "vl") {
        let check = Command::new(velo())
            .arg("check")
            .arg("--json")
            .arg(&file)
            .output()
            .expect("run check");
        let stderr = String::from_utf8_lossy(&check.stderr);
        assert!(
            !stderr.contains("panicked"),
            "check crashed on {}",
            file.display()
        );
        let stdout = String::from_utf8_lossy(&check.stdout);
        assert!(
            check.status.success() || stdout.contains("\"diagnostics\""),
            "check produced no result for {}: {stdout} {stderr}",
            file.display()
        );
    }
}
