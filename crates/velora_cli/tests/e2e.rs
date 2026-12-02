use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn velorac() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_velorac"))
}

fn runtime_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../runtime/velora_runtime.c")
        .canonicalize()
        .expect("runtime path")
}

fn tmp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("velora-{name}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create tmp dir");
    dir
}

fn write_vl(dir: &Path, name: &str, src: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, src).expect("write vl");
    path
}

fn run_vl(file: &Path) -> std::process::Output {
    Command::new(velorac())
        .arg("run")
        .arg(file)
        .env("VELORA_RUNTIME", runtime_path())
        .output()
        .expect("run velorac")
}

#[test]
fn runs_hello_example() {
    let dir = tmp_dir("hello");
    let file = write_vl(
        &dir,
        "hello.vl",
        r#"
fn main() {
    const greeting: String = "Hello, Velora"
    var x: Int = 10
    var y: Int = 20
    show(greeting)
    if x < y {
        y = y + x
        show(y)
    }
    while y > 0 {
        y = y - 10
        show(y)
    }
}
"#,
    );
    let out = run_vl(&file);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Hello, Velora\n30\n20\n10\n0\n"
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
    var ok: Bool = true
    var n: Int = 3
    if ok {
        show(n == 3)
        show(n != 4)
        show(n < 4)
        show(n >= 3)
    }
    ok = !ok
    show(ok)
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
fn rejects_const_assignment() {
    let dir = tmp_dir("const");
    let file = write_vl(
        &dir,
        "const.vl",
        r#"
fn main() {
    const x: Int = 1
    x = 2
}
"#,
    );
    let out = run_vl(&file);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("cannot assign to const"), "stderr: {stderr}");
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
    var x: Int = "hello"
}
"#,
    );
    let out = run_vl(&file);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("type mismatch"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}
