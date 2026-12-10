use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use velo_diag::escape_json;

use crate::{cli_err, collect_vl_files, format_diagnostics, CliError};

struct TestResult {
    name: String,
    passed: bool,
    message: String,
}

struct TestDirectory(PathBuf);

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(root: &Path, filter: Option<&str>, json: bool) -> Result<Option<i32>, CliError> {
    let mut files = Vec::new();
    collect_vl_files(root, &mut files)?;
    files.sort();
    let mut results = Vec::new();
    let mut discovered = 0;

    let package = root.ancestors()
        .map(|path| if path.as_os_str().is_empty() { Path::new(".") } else { path })
        .find(|path| path.join("Package.vl").is_file() || path.join("velo.toml").is_file())
        .map(|path| velo_driver::resolve_package(Some(path)))
        .transpose().map_err(cli_err)?;
    let flags = package.map(|package| package.native_link.resolve(&package.root))
        .transpose().map_err(cli_err)?.unwrap_or_default();

    for file in files {
        let source = fs::read_to_string(&file)
            .map_err(|e| cli_err(format!("failed to read '{}': {e}", file.display())))?;
        let program = match parse(&source) {
            Ok(program) => program,
            Err(_) if file.with_extension("err").is_file() => continue,
            Err(message) => {
                results.push(TestResult {
                    name: file.display().to_string(),
                    passed: false,
                    message,
                });
                continue;
            }
        };

        for test in program.functions.iter().filter(|function| function.is_test) {
            discovered += 1;
            let name = format!("{}::{}", file.display(), test.name);
            if filter.is_some_and(|filter| !name.contains(filter)) {
                continue;
            }
            let outcome = run_one(&file, &test.name, &flags);
            results.push(TestResult {
                name,
                passed: outcome.is_ok(),
                message: outcome.err().unwrap_or_default(),
            });
        }
    }

    if discovered == 0 && results.is_empty() {
        return Ok(None);
    }
    let passed = results.iter().filter(|test| test.passed).count();
    let failed = results.len() - passed;
    if json {
        let tests = results.iter().map(|test| format!(
            "{{\"name\":\"{}\",\"passed\":{},\"message\":\"{}\"}}",
            escape_json(&test.name), test.passed, escape_json(&test.message)
        )).collect::<Vec<_>>().join(",");
        println!("{{\"passed\":{passed},\"failed\":{failed},\"tests\":[{tests}]}}");
    } else {
        for test in &results {
            if test.passed {
                println!("ok   {}", test.name);
            } else {
                println!("FAIL {}: {}", test.name, test.message);
            }
        }
        println!("\n{passed} passed, {failed} failed");
    }
    Ok(Some(i32::from(failed != 0)))
}

fn parse(source: &str) -> Result<velo_ast::Program, String> {
    let tokens = velo_lexer::Lexer::new(source).tokenize()
        .map_err(|e| format!("{}:{}: {}", e.line, e.col, e.message))?;
    velo_parser::Parser::new(tokens).parse_program()
        .map_err(|e| format!("{}:{}: {}", e.line, e.col, e.message))
}

fn run_one(file: &Path, name: &str, flags: &velo_driver::NativeFlags) -> Result<(), String> {
    let compilation = velo_driver::compile_test(file, name)
        .map_err(|diagnostics| format_diagnostics(&diagnostics))?;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?.as_nanos();
    let root = std::env::temp_dir().join(format!("velo-test-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).map_err(|e| format!("cannot create test directory: {e}"))?;
    let temp = TestDirectory(root);
    let binary = temp.0.join("test");
    velo_driver::build_binary_with_flags(&compilation.ir, &binary, flags)?;
    let source = file.canonicalize().map_err(|e| e.to_string())?;
    let output = Command::new(&binary).current_dir(&temp.0)
        .env("VELO_TEST_SOURCE_DIR", source.parent().unwrap_or_else(|| Path::new(".")))
        .output().map_err(|e| format!("cannot execute test: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{}\n{}{}", output.status, String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)).trim().to_string())
    }
}
