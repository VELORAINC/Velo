use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn veloc() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_veloc"))
}

fn runtime_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runtime/velo_runtime.c")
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
    Command::new(veloc())
        .arg("run")
        .arg(file)
        .env("VELO_RUNTIME", runtime_path())
        .output()
        .expect("run veloc")
}

fn check_vl(file: &Path) -> std::process::Output {
    Command::new(veloc())
        .arg("check")
        .arg(file)
        .env("VELO_RUNTIME", runtime_path())
        .output()
        .expect("check veloc")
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
function main() {
    constant greeting: Text = "Hello, Velo";
    mutable x: Integer = 10;
    mutable y: Integer = 20;

    show(greeting);

    if x < y {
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
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Hello, Velo\n30\n20\n10\n0\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn supports_boolean_and_comparisons() {
    let dir = tmp_dir("bool");
    let file = write_vl(
        &dir,
        "bool.vl",
        r#"
function main() {
    mutable ok: Boolean = true;
    mutable n: Integer = 3;

    if ok {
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
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "true\ntrue\ntrue\ntrue\nfalse\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_constant_assignment() {
    let dir = tmp_dir("const");
    let file = write_vl(
        &dir,
        "const.vl",
        r#"
function main() {
    constant x: Integer = 1;
    x = 2;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("cannot assign to constant"), "stderr: {stderr}");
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
function main() {
    mutable x: Integer = "hello";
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
function main() => Integer {
    return 7;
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
function main() {
    mutable x: Integer = 10 / 0;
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
fn supports_text_and_escapes() {
    let dir = tmp_dir("strings");
    let file = write_vl(
        &dir,
        "strings.vl",
        r#"
function main() {
    show("a" == "a");
    show("a" != "b");
    show("line\nbreak");
}
"#,
    );
    let out = run_vl(&file);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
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
function main() {
    show("hola, ñandú 🚀");
}
"#,
    );
    let out = run_vl(&file);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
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
function add(a: Integer, b: Integer) => Integer {
    return a + b;
}

function main() {
    mutable x: Integer = add(2, 3);
    show(x);
}
"#,
    );
    let out = run_vl(&file);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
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
function sign(n: Integer) => Integer {
    if n < 0 {
        return -1;
    } else {
        return 1;
    }
}

function main() {
    show(sign(-4));
    show(sign(9));
}
"#,
    );
    let out = run_vl(&file);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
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
function main() {
    mutable n: Integer = 2;

    if n == 1 {
        show(1);
    } else if n == 2 {
        show(2);
    } else {
        show(3);
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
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
function main() {
    if true {
        mutable hidden: Integer = 1;
        show(hidden);
    }
    show(hidden);
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("undefined variable 'hidden'"), "stderr: {stderr}");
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
function main() {
    mutable x: Integer = 1;
    if true {
        mutable x: Integer = 2;
        show(x);
    }
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("duplicate declaration 'x'"), "stderr: {stderr}");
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
function value() => Integer {
    mutable x: Integer = 1;
}

function main() {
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
function main() {
    mutable x: Integer = 999999999999999999999999999;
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
function main() {
    mutable x: Integer = 1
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
function value() -> Integer {
    return 1;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("use '=>' instead of '->'"), "stderr: {stderr}");
    assert!(stderr.contains("error[E1001]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_old_function_keyword() {
    let dir = tmp_dir("oldfn");
    let file = write_vl(
        &dir,
        "oldfn.vl",
        r#"
fn main() {
    show("old");
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("use 'function' instead of 'fn'"), "stderr: {stderr}");
    assert!(stderr.contains("error[E2001]"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_old_variable_keyword() {
    let dir = tmp_dir("oldvar");
    let file = write_vl(
        &dir,
        "oldvar.vl",
        r#"
function main() {
    var x: Integer = 1;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("use 'mutable' instead of 'var'"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_old_type_names() {
    let dir = tmp_dir("oldtype");
    let file = write_vl(
        &dir,
        "oldtype.vl",
        r#"
function main() {
    mutable x: Int = 1;
}
"#,
    );
    let stderr = compile_error(&file);
    assert!(stderr.contains("use 'Integer' instead of 'Int'"), "stderr: {stderr}");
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
function main() {
    mutable x: Integer = 2 + 3 * 4;
    show(x);
    show((2 + 3) * 4);
    if 1 + 1 == 2 {
        show("ok");
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "14\n20\nok\n");
    let _ = fs::remove_dir_all(dir);
}
