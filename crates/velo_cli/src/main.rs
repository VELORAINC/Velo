use clap::{Parser, Subcommand};
use std::collections::HashSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use velo_ast::{
    Alias, ClassDecl, EnumDecl, ExtensionDecl, Function, Program, ProtocolDecl, StructDecl,
};

#[derive(Parser)]
#[command(name = "veloc", version, about = "Velo compiler v0.1")]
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
    /// Compile a .vl file to a native Linux binary
    Build {
        input: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        emit_ir: bool,
    },
    /// Type-check a .vl file
    Check { input: PathBuf },
    /// Compile and run a .vl file
    Run { input: PathBuf },
    /// Emit LLVM IR
    EmitIr {
        input: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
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
        Commands::Check { input } => {
            let _ = compile_to_ir(&input)?;
            println!("ok: {}", input.display());
        }
        Commands::EmitIr { input, out } => {
            let ir = compile_to_ir(&input)?;
            let out = out.unwrap_or_else(|| input.with_extension("ll"));
            fs::write(&out, ir)
                .map_err(|e| cli_err(format!("failed to write IR '{}': {e}", out.display())))?;
            println!("wrote {}", out.display());
        }
        Commands::Build {
            input,
            out,
            emit_ir,
        } => {
            let ir = compile_to_ir(&input)?;
            let out = out.unwrap_or_else(|| input.with_extension(""));
            let out = if out.as_os_str().is_empty() {
                PathBuf::from("a.out")
            } else {
                out
            };
            if emit_ir {
                let ir_path = out.with_extension("ll");
                fs::write(&ir_path, &ir).map_err(|e| {
                    cli_err(format!("failed to write IR '{}': {e}", ir_path.display()))
                })?;
            }
            build_binary(&ir, &out)?;
            println!("built {}", out.display());
        }
        Commands::Run { input } => {
            let ir = compile_to_ir(&input)?;
            let tmp = temp_dir().join(format!("velo-run-{}", std::process::id()));
            build_binary(&ir, &tmp)?;
            let status = Command::new(&tmp)
                .status()
                .map_err(|e| cli_err(format!("failed to run binary: {e}")))?;
            let _ = fs::remove_file(&tmp);
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
    }
    Ok(())
}

fn compile_to_ir(input: &Path) -> Result<String, CliError> {
    let mut stack = Vec::new();
    let mut loaded = HashSet::new();
    let program = load_program(input, &mut stack, &mut loaded)?;
    let src = fs::read_to_string(input)
        .map_err(|e| cli_err(format!("failed to read '{}': {e}", input.display())))?;
    let mut analyzer = velo_sema::Analyzer::new();
    let typed = analyzer.analyze(&program).map_err(|e| {
        cli_err(render_source_error(
            &input.display().to_string(),
            &src,
            e.line,
            e.col,
            &e.message,
            e.code,
        ))
    })?;
    let ir = velo_codegen::Codegen::new()
        .generate(&typed)
        .map_err(|e| cli_err(format!("{}: {}", input.display(), e)))?;
    Ok(ir)
}

/// Parse `input` and every file it imports, returning one flattened program.
/// Imported files are loaded relative to the importing file and each file is
/// included at most once.
fn load_program(
    input: &Path,
    stack: &mut Vec<PathBuf>,
    loaded: &mut HashSet<PathBuf>,
) -> Result<Program, CliError> {
    let canonical = input
        .canonicalize()
        .map_err(|e| cli_err(format!("failed to read '{}': {e}", input.display())))?;
    if stack.iter().any(|path| path == &canonical) {
        return Err(cli_err(format!("circular import of '{}'", input.display())));
    }
    if loaded.contains(&canonical) {
        return Ok(Program {
            imports: Vec::new(),
            aliases: Vec::new(),
            structs: Vec::new(),
            enums: Vec::new(),
            classes: Vec::new(),
            protocols: Vec::new(),
            extensions: Vec::new(),
            functions: Vec::new(),
        });
    }

    stack.push(canonical.clone());
    let src = fs::read_to_string(input)
        .map_err(|e| cli_err(format!("failed to read '{}': {e}", input.display())))?;
    let tokens = velo_lexer::Lexer::new(&src).tokenize().map_err(|e| {
        cli_err(render_source_error(
            &input.display().to_string(),
            &src,
            e.line,
            e.col,
            &e.message,
            "E1001",
        ))
    })?;
    let parsed = velo_parser::Parser::new(tokens)
        .parse_program()
        .map_err(|e| {
            cli_err(render_source_error(
                &input.display().to_string(),
                &src,
                e.line,
                e.col,
                &e.message,
                "E2001",
            ))
        })?;

    let mut aliases: Vec<Alias> = Vec::new();
    let mut structs: Vec<StructDecl> = Vec::new();
    let mut enums: Vec<EnumDecl> = Vec::new();
    let mut classes: Vec<ClassDecl> = Vec::new();
    let mut protocols: Vec<ProtocolDecl> = Vec::new();
    let mut extensions: Vec<ExtensionDecl> = Vec::new();
    let mut functions: Vec<Function> = Vec::new();
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    for import in &parsed.imports {
        let dep_path = parent.join(&import.path);
        let dep = load_program(&dep_path, stack, loaded)?;
        aliases.extend(dep.aliases);
        structs.extend(dep.structs);
        enums.extend(dep.enums);
        classes.extend(dep.classes);
        protocols.extend(dep.protocols);
        extensions.extend(dep.extensions);
        functions.extend(dep.functions);
    }
    aliases.extend(parsed.aliases);
    structs.extend(parsed.structs);
    enums.extend(parsed.enums);
    classes.extend(parsed.classes);
    protocols.extend(parsed.protocols);
    extensions.extend(parsed.extensions);
    functions.extend(parsed.functions);

    stack.pop();
    loaded.insert(canonical);
    Ok(Program {
        imports: Vec::new(),
        aliases,
        structs,
        enums,
        classes,
        protocols,
        extensions,
        functions,
    })
}

fn temp_dir() -> PathBuf {
    std::env::temp_dir().join("velo")
}

fn build_binary(ir: &str, out: &Path) -> Result<(), CliError> {
    let tmp_dir = temp_dir();
    fs::create_dir_all(&tmp_dir).map_err(|e| cli_err(format!("failed to create temp dir: {e}")))?;
    let ir_path = tmp_dir.join(format!("velo-{}.ll", std::process::id()));
    fs::write(&ir_path, ir).map_err(|e| cli_err(format!("failed to write temp IR: {e}")))?;

    let runtime = find_runtime()?;
    let output = Command::new("clang")
        .arg("-O0")
        .arg("-Wno-override-module")
        .arg(&ir_path)
        .arg(&runtime)
        .arg("-o")
        .arg(out)
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                cli_err("clang not found; install clang to build Velo programs")
            } else {
                cli_err(format!("failed to invoke clang: {e}"))
            }
        })?;

    let _ = fs::remove_file(&ir_path);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(cli_err(format!(
            "clang failed while building '{}':\n{}",
            out.display(),
            stderr.trim()
        )));
    }
    Ok(())
}

fn find_runtime() -> Result<PathBuf, CliError> {
    if let Some(rt) = std::env::var_os("VELO_RUNTIME") {
        let p = PathBuf::from(rt);
        if p.is_file() {
            return p
                .canonicalize()
                .map_err(|e| cli_err(format!("invalid VELO_RUNTIME: {e}")));
        }
        return Err(cli_err(format!(
            "VELO_RUNTIME points to a missing file: {}",
            p.display()
        )));
    }

    let mut candidates: Vec<PathBuf> = vec![PathBuf::from("runtime/velo_runtime.c")];

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("runtime/velo_runtime.c"));
            candidates.push(dir.join("../share/velo/runtime/velo_runtime.c"));
            candidates.push(dir.join("../../runtime/velo_runtime.c"));
            candidates.push(dir.join("../../../runtime/velo_runtime.c"));
        }
    }

    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/share/velo/runtime/velo_runtime.c"));
    }

    candidates.push(PathBuf::from(
        "/usr/local/share/velo/runtime/velo_runtime.c",
    ));
    candidates.push(PathBuf::from("/usr/share/velo/runtime/velo_runtime.c"));

    for c in candidates {
        if c.is_file() {
            return c
                .canonicalize()
                .map_err(|e| cli_err(format!("invalid runtime path: {e}")));
        }
    }
    Err(cli_err(
        "could not find runtime/velo_runtime.c; set VELO_RUNTIME or install the Velo runtime",
    ))
}

fn render_source_error(
    file: &str,
    src: &str,
    line: usize,
    col: usize,
    message: &str,
    code: &str,
) -> String {
    let line_text = src.lines().nth(line.saturating_sub(1)).unwrap_or("");
    let line_no = line.to_string();
    let gutter = " ".repeat(line_no.len());
    let caret_pad = " ".repeat(col.saturating_sub(1));
    format!(
        "error[{code}]: {message}\n{gutter}--> {file}:{line}:{col}\n{gutter} |\n{line_no} | {line_text}\n{gutter} | {caret_pad}^"
    )
}
