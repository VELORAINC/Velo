use clap::{Parser, Subcommand};
use miette::{Context, IntoDiagnostic, miette};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(name = "velorac", version, about = "Velora compiler v0.1")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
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

fn main() -> miette::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Check { input } => {
            let _ = compile_to_ir(&input)?;
            println!("ok: {}", input.display());
        }
        Commands::EmitIr { input, out } => {
            let ir = compile_to_ir(&input)?;
            let out = out.unwrap_or_else(|| input.with_extension("ll"));
            fs::write(&out, ir).into_diagnostic().wrap_err("failed to write IR")?;
            println!("wrote {}", out.display());
        }
        Commands::Build { input, out, emit_ir } => {
            let ir = compile_to_ir(&input)?;
            let out = out.unwrap_or_else(|| input.with_extension(""));
            let out = if out.as_os_str().is_empty() { PathBuf::from("a.out") } else { out };
            if emit_ir {
                let ir_path = out.with_extension("ll");
                fs::write(&ir_path, &ir).into_diagnostic()?;
            }
            build_binary(&ir, &out)?;
            println!("built {}", out.display());
        }
        Commands::Run { input } => {
            let ir = compile_to_ir(&input)?;
            let tmp = PathBuf::from("/tmp/opencode").join(format!("velora-run-{}", std::process::id()));
            build_binary(&ir, &tmp)?;
            let status = Command::new(&tmp).status().into_diagnostic().wrap_err("failed to run binary")?;
            let _ = fs::remove_file(&tmp);
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
    }
    Ok(())
}

fn compile_to_ir(input: &Path) -> miette::Result<String> {
    let src = fs::read_to_string(input).into_diagnostic().wrap_err_with(|| format!("failed to read {}", input.display()))?;
    let tokens = velora_lexer::Lexer::new(&src).tokenize().map_err(|e| miette!("{}: {}", input.display(), e))?;
    let program = velora_parser::Parser::new(tokens).parse_program().map_err(|e| miette!("{}: {}", input.display(), e))?;
    let mut analyzer = velora_sema::Analyzer::new();
    analyzer.analyze(&program).map_err(|e| miette!("{}: {}", input.display(), e))?;
    let ir = velora_codegen::Codegen::new().generate(&program).map_err(|e| miette!("{}: {}", input.display(), e))?;
    Ok(ir)
}

fn build_binary(ir: &str, out: &Path) -> miette::Result<()> {
    let tmp_dir = PathBuf::from("/tmp/opencode");
    fs::create_dir_all(&tmp_dir).into_diagnostic()?;
    let ir_path = tmp_dir.join(format!("velora-{}.ll", std::process::id()));
    fs::write(&ir_path, ir).into_diagnostic().wrap_err("failed to write temp IR")?;

    let runtime = find_runtime()?;
    let status = Command::new("clang")
        .arg("-O0")
        .arg("-Wno-override-module")
        .arg(&ir_path)
        .arg(&runtime)
        .arg("-o")
        .arg(out)
        .status()
        .into_diagnostic()
        .wrap_err("failed to invoke clang")?;

    let _ = fs::remove_file(&ir_path);
    if !status.success() {
        return Err(miette!("clang failed while building {}", out.display()));
    }
    Ok(())
}

fn find_runtime() -> miette::Result<PathBuf> {
    if let Some(rt) = std::env::var_os("VELORA_RUNTIME") {
        let p = PathBuf::from(rt);
        if p.is_file() {
            return Ok(p.canonicalize().into_diagnostic()?);
        }
    }

    let mut candidates: Vec<PathBuf> = vec![PathBuf::from("runtime/velora_runtime.c")];

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("runtime/velora_runtime.c"));
            candidates.push(dir.join("../share/velora/runtime/velora_runtime.c"));
            candidates.push(dir.join("../../runtime/velora_runtime.c"));
            candidates.push(dir.join("../../../runtime/velora_runtime.c"));
        }
    }

    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/share/velora/runtime/velora_runtime.c"));
    }

    candidates.push(PathBuf::from("/usr/local/share/velora/runtime/velora_runtime.c"));
    candidates.push(PathBuf::from("/usr/share/velora/runtime/velora_runtime.c"));

    for c in candidates {
        if c.is_file() {
            return Ok(c.canonicalize().into_diagnostic()?);
        }
    }
    Err(miette!(
        "could not find runtime/velora_runtime.c; set VELORA_RUNTIME or install Velora runtime"
    ))
}
