use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::{Parser, Subcommand};
use velo_diag::{diagnostics_json, Diagnostic};
use velo_driver::{BuildProfile, BuildTarget, CompileOptions, Package};

mod test_runner;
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
        #[arg(long, conflicts_with = "target")]
        lib: bool,
        #[arg(long, value_parser = ["executable", "library"])]
        target: Option<String>,
        #[arg(long, value_parser = ["debug", "release"], default_value = "debug", conflicts_with = "release")]
        profile: String,
        #[arg(long)]
        release: bool,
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
    /// Emit the token stream (with trivia) as JSON
    Tokens {
        input: PathBuf,
        /// Accepted for compatibility; tokens are always JSON.
        #[arg(long)]
        json: bool,
    },
    /// Discover and run tests in Tests/ or in the given path
    Test {
        path: Option<PathBuf>,
        #[arg(long)]
        filter: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Start an interactive read-eval-print loop
    Repl,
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
            target,
            profile,
            release,
        } => {
            let package = resolve(input.as_deref())?;
            let target = if lib {
                BuildTarget::Library
            } else if let Some(target) = target {
                BuildTarget::parse(&target).map_err(cli_err)?
            } else {
                package.targets.first().copied().unwrap_or(BuildTarget::Executable)
            };
            if !package.targets.is_empty() && !package.targets.contains(&target) {
                return Err(cli_err(format!("target {target:?} is not declared in package_targets()")));
            }
            let lib = target == BuildTarget::Library;
            let profile = if release || profile == "release" {
                BuildProfile::Release
            } else {
                BuildProfile::Debug
            };
            if json && !lib {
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
            let compilation = match velo_driver::compile(&package.entry, &options) {
                Ok(compilation) => compilation,
                Err(diagnostics) if json => {
                    println!("{}", diagnostics_json(&diagnostics));
                    std::process::exit(1);
                }
                Err(diagnostics) => return Err(cli_err(format_diagnostics(&diagnostics))),
            };
            let out = out.unwrap_or_else(|| default_output(&package, lib));
            if emit_ir {
                let ir_path = out.with_extension("ll");
                fs::write(&ir_path, &compilation.ir).map_err(|e| {
                    cli_err(format!("failed to write IR '{}': {e}", ir_path.display()))
                })?;
            }
            let flags = package.native_link.resolve(&package.root).map_err(cli_err)?
                .with_profile(profile);
            if lib {
                velo_driver::build_library_with_flags(&compilation.ir, &out, &flags).map_err(cli_err)?;
                flags.write_metadata(&out, package.version.as_deref()).map_err(cli_err)?;
            } else {
                velo_driver::build_binary_with_flags(&compilation.ir, &out, &flags).map_err(cli_err)?;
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
            let flags = package.native_link.resolve(&package.root).map_err(cli_err)?;
            velo_driver::build_binary_with_flags(&compilation.ir, &tmp, &flags).map_err(cli_err)?;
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
        Commands::Tokens { input, json: _ } => {
            let json = tools::tokens_json(&input).map_err(cli_err)?;
            println!("{json}");
        }
        Commands::Test { path, filter, json } => {
            let root = path.as_deref().unwrap_or_else(|| Path::new("Tests"));
            let code = if path.is_none() && !root.exists() && filter.is_none() && !json {
                run_tests(None)?
            } else if let Some(code) = test_runner::run(root, filter.as_deref(), json)? {
                code
            } else if filter.is_none() && !json {
                run_tests(path.as_deref())?
            } else {
                return Err(cli_err(format!("no @test functions found under '{}'", root.display())));
            };
            std::process::exit(code);
        }
        Commands::Repl => {
            run_repl()?;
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

fn run_repl() -> Result<(), CliError> {
    use std::io::{BufRead, Write};

    println!("Velo REPL — escribe :help para ayuda, :quit para salir.");
    let stdin = std::io::stdin();
    let mut topdefs = String::new();
    let mut body = String::new();
    let mut pending = String::new();
    let mut counter: u64 = 0;

    loop {
        let prompt = if pending.trim().is_empty() {
            "velo> "
        } else {
            "  ...> "
        };
        print!("{prompt}");
        std::io::stdout().flush().ok();

        let mut line = String::new();
        let read = stdin
            .lock()
            .read_line(&mut line)
            .map_err(|e| cli_err(format!("failed to read input: {e}")))?;
        if read == 0 {
            println!();
            break;
        }

        let trimmed = line.trim();
        if pending.trim().is_empty() {
            match trimmed {
                ":quit" | ":q" | ":exit" => break,
                ":help" | ":h" => {
                    println!(":quit  salir");
                    println!(":reset borrar definiciones");
                    println!("Las declaraciones (var, fn, class, ...) persisten entre líneas.");
                    println!("Las expresiones se evalúan y se muestran automáticamente.");
                    continue;
                }
                ":reset" => {
                    topdefs.clear();
                    body.clear();
                    println!("estado borrado");
                    continue;
                }
                "" => continue,
                _ => {}
            }
        }

        pending.push_str(&line);
        if !repl_balanced(&pending) {
            continue;
        }

        let chunk = pending.trim().to_string();
        pending.clear();
        if chunk.is_empty() {
            continue;
        }

        counter += 1;
        let top = is_top_decl(&chunk);
        let body_decl = is_body_decl(&chunk);
        let control = is_control_statement(&chunk);
        let assignment = is_assignment_like(&chunk);
        let is_expr = !chunk.trim_end().ends_with(';');

        if top {
            let candidate = format!("{topdefs}\n{chunk}\n");
            let src = format!("{candidate}\nfn main() {{ }}\n");
            match repl_check_source(&src, counter) {
                Ok(()) => topdefs = candidate,
                Err(err) => eprintln!("{err}"),
            }
        } else if body_decl || assignment {
            let candidate = format!("{body}\n{chunk}\n");
            let src = format!("{topdefs}\nfn main() {{\n{candidate}\n}}\n");
            match repl_check_source(&src, counter) {
                Ok(()) => body = candidate,
                Err(err) => eprintln!("{err}"),
            }
        } else {
            let extra = if is_expr && !control {
                format!("show({});", chunk.trim_end().trim_end_matches(';'))
            } else {
                chunk.clone()
            };
            let src = format!("{topdefs}\nfn main() {{\n{body}\n{extra}\n}}\n");
            match run_repl_source(&src, counter) {
                Ok(out) => print!("{out}"),
                Err(err) => eprintln!("{err}"),
            }
        }
    }
    Ok(())
}

fn repl_balanced(text: &str) -> bool {
    let mut depth: i64 = 0;
    let mut in_string = false;
    let mut in_char = false;
    let mut escaped = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if in_char {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '\'' {
                in_char = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '\'' => in_char = true,
            '/' if chars.peek() == Some(&'/') => {
                for ch in chars.by_ref() {
                    if ch == '\n' {
                        break;
                    }
                }
            }
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
    }
    depth <= 0
}

fn is_top_decl(chunk: &str) -> bool {
    const KEYS: [&str; 8] = [
        "fn ", "class ", "struct ", "enum ", "protocol ", "extension ", "alias ", "import ",
    ];
    let trimmed = chunk.trim_start();
    KEYS.iter().any(|k| trimmed.starts_with(k))
}

fn is_body_decl(chunk: &str) -> bool {
    let trimmed = chunk.trim_start();
    trimmed.starts_with("var ") || trimmed.starts_with("const ")
}

fn is_assignment_like(chunk: &str) -> bool {
    let trimmed = chunk.trim_start();
    if is_top_decl(trimmed) || is_control_statement(trimmed) {
        return false;
    }
    trimmed.ends_with(';') && trimmed.contains('=') && !trimmed.contains("==")
        && !trimmed.contains("!=") && !trimmed.contains("<=") && !trimmed.contains(">=")
        && !trimmed.contains("=>")
}

fn is_control_statement(chunk: &str) -> bool {
    const KEYS: [&str; 8] = [
        "if ", "while ", "repeat ", "for ", "match ", "return", "show", "{",
    ];
    let trimmed = chunk.trim_start();
    KEYS.iter().any(|k| trimmed.starts_with(k))
}

fn run_repl_source(src: &str, counter: u64) -> Result<String, String> {
    let dir = velo_driver::temp_dir();
    let file = dir.join(format!("repl-{}-{counter}.vl", std::process::id()));
    fs::write(&file, src).map_err(|e| format!("failed to write REPL file: {e}"))?;
    let options = CompileOptions {
        require_main: true,
        with_prelude: true,
    };
    let compilation = match velo_driver::compile(&file, &options) {
        Ok(c) => c,
        Err(diagnostics) => {
            let _ = fs::remove_file(&file);
            return Err(format_diagnostics(&diagnostics));
        }
    };
    let bin = dir.join(format!("repl-{}-{counter}", std::process::id()));
    if let Err(e) = velo_driver::build_binary(&compilation.ir, &bin) {
        let _ = fs::remove_file(&file);
        return Err(e);
    }
    let output = Command::new(&bin)
        .output()
        .map_err(|e| format!("failed to run REPL binary: {e}"))?;
    let _ = fs::remove_file(&file);
    let _ = fs::remove_file(&bin);
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    Ok(text)
}

fn repl_check_source(src: &str, counter: u64) -> Result<(), String> {
    let dir = velo_driver::temp_dir();
    let file = dir.join(format!("repl-check-{}-{counter}.vl", std::process::id()));
    fs::write(&file, src).map_err(|e| format!("failed to write REPL file: {e}"))?;
    let diagnostics = velo_driver::check(&file);
    let _ = fs::remove_file(&file);
    if diagnostics.iter().any(Diagnostic::is_error) {
        Err(format_diagnostics(&diagnostics))
    } else {
        Ok(())
    }
}
