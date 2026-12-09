use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::{Parser, Subcommand};
use velo_diag::{diagnostics_json, Diagnostic};
use velo_driver::{CompileOptions, Package};

mod tools;

#[derive(Parser)]
#[command(name = "velo", version, about = "Velo compiler v0.1")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug)]
struct CliError(String);

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CliError {}

fn cli_err(msg: impl Into<String>) -> CliError {
    CliError(msg.into())
}

#[derive(Subcommand)]
enum Commands {
    /// Compile a project or a .vl file
    Build {
        input: Option<PathBuf>,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        emit_ir: bool,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        lib: bool,
    },
    /// Type-check a project or a .vl file
    Check {
        input: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Compile and run a .vl file
    Run { input: Option<PathBuf> },
    /// Emit LLVM IR
    EmitIr {
        input: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Format a Velo file (use '-' for stdin)
    Fmt {
        input: Option<PathBuf>,
        #[arg(long)]
        check: bool,
    },
    /// List symbols and signatures as JSON
    Symbols { input: Option<PathBuf> },
    /// Run the file-based test suite (expected stdout in expected/<name>.out)
    Test { path: Option<PathBuf> },
}

fn main() {
    if let Err(e) = run_cli() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run_cli() -> Result<(), CliError> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Check { input, json } => {
            let package = resolve(input.as_deref())?;
            let diagnostics = velo_driver::check(&package.entry);
            if json {
                println!("{}", diagnostics_json(&diagnostics));
                if diagnostics.iter().any(Diagnostic::is_error) {
                    std::process::exit(1);
                }
            } else if diagnostics.is_empty() {
                println!("ok: {}", package.entry.display());
            } else {
                return Err(cli_err(format_diagnostics(&diagnostics)));
            }
        }
        Commands::EmitIr { input, out } => {
            let package = resolve(Some(&input))?;
            let out = out.unwrap_or_else(|| input.with_extension("ll"));
            emit_ir(&package, &out)?;
            println!("wrote {}", out.display());
        }
        Commands::Build {
            input,
            out,
            emit_ir,
            json,
            lib,
        } => {
            let package = resolve(input.as_deref())?;
            if json {
                let diagnostics = velo_driver::check(&package.entry);
                if diagnostics.iter().any(Diagnostic::is_error) {
                    println!("{}", diagnostics_json(&diagnostics));
                    std::process::exit(1);
                }
            }
            let options = CompileOptions {
                require_main: !lib,
                with_prelude: true,
            };
            let compilation = velo_driver::compile(&package.entry, &options)
                .map_err(|d| cli_err(format_diagnostics(&d)))?;
            let out = out.unwrap_or_else(|| default_output(&package, lib));
            if emit_ir {
                let ir_path = out.with_extension("ll");
                fs::write(&ir_path, &compilation.ir).map_err(|e| {
                    cli_err(format!("failed to write IR '{}': {e}", ir_path.display()))
                })?;
            }
            if lib {
                velo_driver::build_library(&compilation.ir, &out).map_err(cli_err)?;
            } else {
                velo_driver::build_binary(&compilation.ir, &out).map_err(cli_err)?;
            }
            println!("built {}", out.display());
        }
        Commands::Run { input } => {
            let package = resolve(input.as_deref())?;
            let options = CompileOptions {
                require_main: true,
                with_prelude: true,
            };
            let compilation = velo_driver::compile(&package.entry, &options)
                .map_err(|d| cli_err(format_diagnostics(&d)))?;
            let tmp = velo_driver::temp_dir().join(format!("velo-run-{}", std::process::id()));
            velo_driver::build_binary(&compilation.ir, &tmp).map_err(cli_err)?;
            let code = velo_driver::run_binary(&tmp).map_err(cli_err)?;
            let _ = fs::remove_file(&tmp);
            if code != 0 {
                std::process::exit(code);
            }
        }
        Commands::Fmt { input, check } => {
            let path = input.unwrap_or_else(|| PathBuf::from("-"));
            let src = if path == Path::new("-") {
                let mut buf = String::new();
                use std::io::Read;
                std::io::stdin()
                    .read_to_string(&mut buf)
                    .map_err(|e| cli_err(format!("failed to read stdin: {e}")))?;
                buf
            } else {
                fs::read_to_string(&path)
                    .map_err(|e| cli_err(format!("failed to read '{}': {e}", path.display())))?
            };
            let formatted = tools::format_source(&src).map_err(cli_err)?;
            if check {
                if formatted != src {
                    std::process::exit(1);
                }
            } else if path == Path::new("-") {
                print!("{formatted}");
            } else {
                fs::write(&path, formatted)
                    .map_err(|e| cli_err(format!("failed to write '{}': {e}", path.display())))?;
            }
        }
        Commands::Symbols { input } => {
            let package = resolve(input.as_deref())?;
            let json = tools::symbols_json(&package.entry).map_err(cli_err)?;
            println!("{json}");
        }
        Commands::Test { path } => {
            let code = run_tests(path.as_deref())?;
            std::process::exit(code);
        }
    }
    Ok(())
}

fn resolve(input: Option<&Path>) -> Result<Package, CliError> {
    velo_driver::resolve_package(input).map_err(cli_err)
}

fn default_output(package: &Package, lib: bool) -> PathBuf {
    if lib {
        return package.root.join(format!("lib{}.a", package.name));
    }
    if package.manifest.is_some() {
        package.root.join(&package.name)
    } else {
        package.entry.with_extension("")
    }
}

fn emit_ir(package: &Package, out: &Path) -> Result<(), CliError> {
    let options = CompileOptions {
        require_main: true,
        with_prelude: true,
    };
    let compilation = velo_driver::compile(&package.entry, &options)
        .map_err(|d| cli_err(format_diagnostics(&d)))?;
    fs::write(out, compilation.ir)
        .map_err(|e| cli_err(format!("failed to write IR '{}': {e}", out.display())))
}

fn format_diagnostics(diagnostics: &[Diagnostic]) -> String {
    diagnostics
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect_vl_files(root: &Path, out: &mut Vec<PathBuf>) -> Result<(), CliError> {
    if !root.exists() {
        return Ok(());
    }
    if root.is_file() {
        if root.extension().and_then(|e| e.to_str()) == Some("vl") {
            out.push(root.to_path_buf());
        }
        return Ok(());
    }
    let entries = fs::read_dir(root)
        .map_err(|e| cli_err(format!("failed to read '{}': {e}", root.display())))?;
    for entry in entries.filter_map(Result::ok) {
        collect_vl_files(&entry.path(), out)?;
    }
    Ok(())
}

fn run_tests(path: Option<&Path>) -> Result<i32, CliError> {
    let root = path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("tests"));
    let mut files = Vec::new();
    collect_vl_files(&root, &mut files)?;
    files.sort();
    if files.is_empty() {
        return Err(cli_err(format!("no .vl tests found under '{}'", root.display())));
    }

    let temp = velo_driver::temp_dir().join(format!("velo-test-{}", std::process::id()));
    fs::create_dir_all(&temp).map_err(|e| cli_err(format!("failed to create temp dir: {e}")))?;

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    for (idx, file) in files.iter().enumerate() {
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("test");

        let expected_error = file.with_extension("err");
        if expected_error.is_file() {
            let expected_code = fs::read_to_string(&expected_error)
                .map_err(|e| cli_err(format!("failed to read '{}': {e}", expected_error.display())))?
                .trim()
                .to_string();
            let diagnostics = velo_driver::check(file);
            let matched = diagnostics.iter().any(|d| d.code == expected_code);
            if matched {
                passed += 1;
                println!("ok   {} ({expected_code})", file.display());
            } else {
                failed += 1;
                println!(
                    "FAIL {} (expected {expected_code}, got: {})",
                    file.display(),
                    format_diagnostics(&diagnostics)
                );
            }
            continue;
        }

        let expected_path = expected_output_for(file, &root);
        let Some(expected_path) = expected_path else {
            skipped += 1;
            continue;
        };
        let expected = fs::read_to_string(&expected_path).map_err(|e| {
            cli_err(format!("failed to read '{}': {e}", expected_path.display()))
        })?;
        let options = CompileOptions {
            require_main: true,
            with_prelude: true,
        };
        let compilation = match velo_driver::compile(file, &options) {
            Ok(c) => c,
            Err(diagnostics) => {
                failed += 1;
                println!("FAIL {}: {}", file.display(), format_diagnostics(&diagnostics));
                continue;
            }
        };
        let binary = temp.join(format!("test-{idx}-{stem}"));
        if let Err(e) = velo_driver::build_binary(&compilation.ir, &binary) {
            failed += 1;
            println!("FAIL {}: {e}", file.display());
            continue;
        }
        let output = Command::new(&binary)
            .output()
            .map_err(|e| cli_err(format!("failed to run '{}': {e}", binary.display())))?;
        let actual = String::from_utf8_lossy(&output.stdout);
        if output.status.success() && actual == expected {
            passed += 1;
            println!("ok   {}", file.display());
        } else {
            failed += 1;
            println!(
                "FAIL {}\n--- expected ---\n{}--- actual ---\n{}",
                file.display(),
                expected,
                actual
            );
        }
    }
    let _ = fs::remove_dir_all(&temp);
    println!("\n{passed} passed, {failed} failed, {skipped} skipped");
    Ok(if failed == 0 { 0 } else { 1 })
}

fn expected_output_for(file: &Path, root: &Path) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_str()?;
    let candidates = [
        root.join("expected").join(format!("{stem}.out")),
        file.parent()?.join("expected").join(format!("{stem}.out")),
        file.with_extension("out"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}
