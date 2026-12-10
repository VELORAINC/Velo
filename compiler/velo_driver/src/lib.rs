//! Compiler orchestration: manifests, phase order, diagnostics, and linking.
//!
//! The CLI is a thin wrapper over this crate. Editors and future tools should
//! call `velo_driver` directly so they share the exact same pipeline.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use velo_diag::Diagnostic;
use velo_span::Span;

#[derive(Debug, Clone, Default)]
pub struct CompileOptions {
    pub require_main: bool,
    pub with_prelude: bool,
}

#[derive(Debug, Clone)]
pub struct Compilation {
    pub entry: PathBuf,
    pub ir: String,
    pub c_bridge: String,
    pub files: Vec<velo_resolve::LoadedFile>,
}

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub name: Option<String>,
    pub version: Option<String>,
    pub entry: Option<String>,
    pub dependencies: Vec<String>,
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self, String> {
        let src = fs::read_to_string(path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        parse_manifest(&src)
    }
}

fn parse_manifest(src: &str) -> Result<Manifest, String> {
    let mut manifest = Manifest::default();
    let mut section = String::new();
    for (idx, raw) in src.lines().enumerate() {
        let line = strip_comment(raw).trim().to_string();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("velo.toml:{}: expected key = value", idx + 1));
        };
        let key = key.trim();
        let value = parse_value(value.trim(), idx + 1)?;
        match (section.as_str(), key) {
            ("package", "name") => manifest.name = Some(value),
            ("package", "version") => manifest.version = Some(value),
            ("package", "entry") => manifest.entry = Some(value),
            ("dependencies", name) => manifest.dependencies.push(format!("{name} = {value}")),
            _ => {}
        }
    }
    Ok(manifest)
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_value(value: &str, line: usize) -> Result<String, String> {
    if let Some(rest) = value.strip_prefix('"') {
        let end = rest.find('"').ok_or_else(|| format!("velo.toml:{line}: unterminated string"))?;
        return Ok(rest[..end].to_string());
    }
    if value.starts_with('[') {
        return Ok(value.to_string());
    }
    Ok(value.trim_matches('\'').to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildTarget {
    Executable,
    Library,
}

impl BuildTarget {
    pub fn parse(target: &str) -> Result<Self, String> {
        match target {
            "executable" => Ok(Self::Executable),
            "library" => Ok(Self::Library),
            _ => Err(format!("unknown build target '{target}'; expected executable or library")),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum BuildProfile {
    #[default]
    Debug,
    Release,
}

impl BuildProfile {
    fn clang_flags(self) -> &'static [&'static str] {
        match self {
            Self::Debug => &["-O0", "-g"],
            Self::Release => &["-O2"],
        }
    }
}

#[derive(Debug, Clone)]
pub struct Package {
    pub root: PathBuf,
    pub entry: PathBuf,
    pub name: String,
    pub manifest: Option<Manifest>,
    /// Modules declared by `package_modules()` in `Package.vl`.
    pub modules: Vec<String>,
    /// Internal dependencies declared by `package_dependencies()`.
    pub dependencies: Vec<String>,
    pub native_link: NativeLink,
    pub version: Option<String>,
    pub targets: Vec<BuildTarget>,
}

/// Resolve the entry file. With no input, read `velo.toml` (preferred) or the
/// legacy `Package.vl` from the current directory.
pub fn resolve_package(input: Option<&Path>) -> Result<Package, String> {
    if let Some(input) = input {
        if input.is_dir() {
            return package_from_dir(input);
        }
        let root = input
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = input
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "main".into());
        return Ok(Package {
            root,
            entry: input.to_path_buf(),
            name,
            manifest: None,
            version: None,
            native_link: NativeLink::default(),
            targets: Vec::new(),
            modules: Vec::new(),
            dependencies: Vec::new(),
        });
    }
    package_from_dir(Path::new("."))
}

fn package_from_dir(dir: &Path) -> Result<Package, String> {
    let manifest_path = dir.join("velo.toml");
    if manifest_path.is_file() {
        let manifest = Manifest::load(&manifest_path)?;
        let entry = manifest.entry.clone().unwrap_or_else(|| "main.vl".into());
        let path = dir.join(entry);
        if !path.is_file() {
            return Err(format!("entry '{}' from velo.toml was not found", path.display()));
        }
        let name = manifest
            .name
            .clone()
            .unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().to_string());
        return Ok(Package {
            root: dir.to_path_buf(),
            entry: path,
            name,
            dependencies: manifest.dependencies.clone(),
            version: manifest.version.clone(),
            manifest: Some(manifest),
            native_link: NativeLink::default(),
            targets: Vec::new(),
            modules: Vec::new(),
        });
    }

    let package = dir.join("Package.vl");
    if !package.is_file() {
        return Err("no input file and no velo.toml in the current directory".into());
    }
    let src = fs::read_to_string(&package).map_err(|e| format!("failed to read Package.vl: {e}"))?;
    let tokens = velo_lexer::Lexer::new(&src)
        .tokenize()
        .map_err(|e| format!("Package.vl:{}:{}: {}", e.line, e.col, e.message))?;
    let program = velo_parser::Parser::new(tokens)
        .parse_program()
        .map_err(|e| format!("Package.vl:{}:{}: {}", e.line, e.col, e.message))?;
    let entry = program
        .functions
        .iter()
        .find(|f| f.name == "package_entry")
        .and_then(string_return)
        .ok_or_else(|| "Package.vl must define package_entry() returning a String".to_string())?;
    let path = dir.join(entry);
    if !path.is_file() {
        return Err(format!("entry '{}' from Package.vl was not found", path.display()));
    }
    let version = program.functions.iter().find(|f| f.name == "package_version")
        .map(|function| string_return(function).ok_or_else(|| {
            "Package.vl: package_version() must return a literal String".to_string()
        }))
        .transpose()?;
    let name = program
        .functions
        .iter()
        .find(|f| f.name == "package_name")
        .and_then(string_return)
        .unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().to_string());
    let modules = program
        .functions
        .iter()
        .find(|f| f.name == "package_modules")
        .and_then(string_list_return)
        .unwrap_or_default();
    let dependencies = program
        .functions
        .iter()
        .find(|f| f.name == "package_dependencies")
        .and_then(string_list_return)
        .unwrap_or_default();
    let manifest_list = |name: &str| {
        program.functions.iter().find(|f| f.name == name).map_or_else(
            || Ok(Vec::new()),
            |function| string_list_return(function).ok_or_else(|| {
                format!("Package.vl: {name}() must return a literal List[String]")
            }),
        )
    };
    let targets = manifest_list("package_targets")?.iter()
        .map(|target| BuildTarget::parse(target))
        .collect::<Result<Vec<_>, _>>()?;
    let native_link = NativeLink {
        libraries: manifest_list("package_link_libraries")?,
        library_paths: manifest_list("package_link_paths")?,
        include_paths: manifest_list("package_include_paths")?,
        packages: manifest_list("package_pkg_config")?,
        rpaths: manifest_list("package_rpath")?,
        headers: manifest_list("package_headers")?,
    };
    Ok(Package {
        root: dir.to_path_buf(),
        entry: path,
        name,
        manifest: None,
        modules,
        dependencies,
        native_link,
        version,
        targets,
    })
}

fn string_list_return(function: &velo_ast::Function) -> Option<Vec<String>> {
    for stmt in function.body.statements.iter().rev() {
        if let velo_ast::Stmt::Return {
            value: Some(velo_ast::Expr::ArrayLiteral(items, _)),
            ..
        } = stmt
        {
            let mut values = Vec::new();
            for item in items {
                if let velo_ast::Expr::String(value, _) = item {
                    values.push(value.clone());
                } else {
                    return None;
                }
            }
            return Some(values);
        }
    }
    None
}

fn string_return(function: &velo_ast::Function) -> Option<String> {
    for stmt in function.body.statements.iter().rev() {
        if let velo_ast::Stmt::Return {
            value: Some(velo_ast::Expr::String(value, _)),
            ..
        } = stmt
        {
            return Some(value.clone());
        }
    }
    None
}

pub fn default_prelude() -> Option<PathBuf> {
    if std::env::var_os("VELO_NO_PRELUDE").is_some() {
        return None;
    }
    if let Some(stdlib) = std::env::var_os("VELO_STDLIB") {
        let path = PathBuf::from(stdlib).join("prelude.vl");
        if path.is_file() {
            return Some(path);
        }
    }
    let mut candidates = vec![PathBuf::from("stdlib/prelude.vl")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("stdlib/prelude.vl"));
            candidates.push(dir.join("../stdlib/prelude.vl"));
            candidates.push(dir.join("../../stdlib/prelude.vl"));
            candidates.push(dir.join("../../../stdlib/prelude.vl"));
            candidates.push(dir.join("../../../../stdlib/prelude.vl"));
            candidates.push(dir.join("../share/velo/stdlib/prelude.vl"));
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/share/velo/stdlib/prelude.vl"));
    }
    candidates.push(PathBuf::from("/usr/local/share/velo/stdlib/prelude.vl"));
    candidates.push(PathBuf::from("/usr/share/velo/stdlib/prelude.vl"));
    candidates.into_iter().find(|path| path.is_file())
}

fn load_program(entry: &Path, with_prelude: bool) -> Result<velo_resolve::LoadedProgram, Vec<Diagnostic>> {
    let prelude = if with_prelude { default_prelude() } else { None };
    let options = velo_resolve::LoadOptions { prelude };
    velo_resolve::load_with(entry, &options).map_err(|e| {
        vec![Diagnostic::error(
            e.path.display().to_string(),
            e.code,
            e.message,
            Span::new(0, 0, e.line, e.col),
        )]
    })
}

/// Runs lexing, parsing, imports, and semantic analysis, then lowers to MIR and
/// LLVM IR.
pub fn compile(entry: &Path, options: &CompileOptions) -> Result<Compilation, Vec<Diagnostic>> {
    let loaded = load_program(entry, options.with_prelude)?;
    compile_loaded(entry, options, loaded)
}

pub fn compile_test(entry: &Path, test: &str) -> Result<Compilation, Vec<Diagnostic>> {
    use velo_ast::{Block, Expr, Function, Stmt, Type};

    let options = CompileOptions { require_main: true, with_prelude: true };
    let mut loaded = load_program(entry, options.with_prelude)?;
    let span = loaded.program.functions.iter().find(|function| function.name == test && function.is_test)
        .map(|function| function.span)
        .ok_or_else(|| vec![Diagnostic::error(entry.display().to_string(), "E0005",
            format!("unknown test '{test}'"), Span::default())])?;
    loaded.program.functions.retain(|function| function.name != "main");
    loaded.program.functions.push(Function {
        name: "main".into(),
        generic_params: Vec::new(),
        params: Vec::new(),
        return_type: Type::Void,
        body: Block {
            statements: vec![Stmt::Expr(Expr::Call {
                callee: test.into(),
                type_args: Vec::new(),
                args: Vec::new(),
                span,
            })],
            span,
        },
        c_export: false,
        is_test: false,
        c_convention: false,
        span,
    });
    compile_loaded(entry, &options, loaded)
}

fn compile_loaded(
    entry: &Path,
    options: &CompileOptions,
    loaded: velo_resolve::LoadedProgram,
) -> Result<Compilation, Vec<Diagnostic>> {
    let mut analyzer = velo_sema::Analyzer::new();
    let analyzed = if options.require_main {
        analyzer.analyze(&loaded.program)
    } else {
        analyzer.analyze_library(&loaded.program)
    };
    let typed = analyzed.map_err(|e| {
        vec![Diagnostic::error(
            entry.display().to_string(),
            e.code,
            e.message,
            Span::new(0, 0, e.line, e.col),
        )]
    })?;

    let mir = velo_mir::MirProgram::lower(&typed);
    let generated = velo_codegen_llvm::Codegen::new()
        .generate(&mir)
        .map_err(|e| {
            vec![Diagnostic::error(
                entry.display().to_string(),
                "E9001",
                e.to_string(),
                Span::new(0, 0, 1, 1),
            )]
        })?;

    Ok(Compilation {
        entry: entry.to_path_buf(),
        ir: generated.ir,
        c_bridge: generated.c_bridge,
        files: loaded.files,
    })
}

/// Type-check without emitting code, collecting as many parser errors as the
/// recovery strategy finds.
pub fn check(entry: &Path) -> Vec<Diagnostic> {
    let file = entry.display().to_string();
    let src = match fs::read_to_string(entry) {
        Ok(src) => src,
        Err(e) => {
            return vec![Diagnostic::error(
                file,
                "E0001",
                format!("failed to read file: {e}"),
                Span::default(),
            )];
        }
    };
    let tokens = match velo_lexer::Lexer::new(&src).tokenize() {
        Ok(tokens) => tokens,
        Err(e) => {
            return vec![Diagnostic::error(
                file,
                "E1001",
                e.message,
                Span::new(0, 0, e.line, e.col),
            )];
        }
    };
    let (_, parse_errors) = velo_parser::Parser::new(tokens).parse_program_recover();
    if !parse_errors.is_empty() {
        return parse_errors
            .into_iter()
            .map(|e| Diagnostic::error(file.clone(), "E2001", e.message, Span::new(0, 0, e.line, e.col)))
            .collect();
    }
    let loaded = match load_program(entry, true) {
        Ok(loaded) => loaded,
        Err(diagnostics) => return diagnostics,
    };
    let mut analyzer = velo_sema::Analyzer::new();
    let typed = match analyzer.analyze(&loaded.program) {
        Ok(typed) => typed,
        Err(e) => {
            return vec![Diagnostic::error(
                file,
                e.code,
                e.message,
                Span::new(0, 0, e.line, e.col),
            )];
        }
    };
    let mir = velo_mir::MirProgram::lower(&typed);
    match velo_codegen_llvm::Codegen::new().generate(&mir) {
        Ok(_) => Vec::new(),
        Err(e) => vec![Diagnostic::error(
            file,
            "E9001",
            e.to_string(),
            Span::new(0, 0, 1, 1),
        )],
    }
}

/// Renders diagnostics as source snippets.
pub fn render_diagnostics(diagnostics: &[Diagnostic], sources: &[velo_resolve::LoadedFile]) -> String {
    let mut out = String::new();
    for diagnostic in diagnostics {
        let source = sources
            .iter()
            .find(|f| f.path.display().to_string() == diagnostic.file)
            .map(|f| velo_span::SourceFile::new(0, f.path.clone(), f.source.clone()));
        match source {
            Some(source) => out.push_str(&diagnostic.render(&source)),
            None => out.push_str(&diagnostic.to_string()),
        }
        out.push('\n');
    }
    out
}

#[derive(Debug, Clone)]
pub struct BuildOutput {
    pub path: PathBuf,
    pub ir: Option<String>,
}

impl Compilation {
    pub fn write_ir(&self, out: &Path) -> Result<(), String> {
        fs::write(out, &self.ir)
            .map_err(|e| format!("failed to write IR '{}': {e}", out.display()))?;
        if !self.c_bridge.is_empty() {
            let bridge = out.with_extension("ffi.c");
            fs::write(&bridge, &self.c_bridge)
                .map_err(|e| format!("failed to write C bridge '{}': {e}", bridge.display()))?;
        }
        Ok(())
    }

    pub fn build_binary(&self, out: &Path, flags: &NativeFlags) -> Result<(), String> {
        build_binary_with_bridge(&self.ir, &self.c_bridge, out, flags)
    }

    pub fn build_library(&self, out: &Path, flags: &NativeFlags) -> Result<(), String> {
        build_library_with_bridge(&self.ir, &self.c_bridge, out, flags)
    }
}

pub fn emit_ir(entry: &Path, out: &Path, options: &CompileOptions) -> Result<(), Vec<Diagnostic>> {
    compile(entry, options)?.write_ir(out)
        .map_err(|e| vec![Diagnostic::error(out.display().to_string(), "E0004", e, Span::default())])
}

#[derive(Debug, Clone, Default)]
pub struct NativeLink {
    libraries: Vec<String>,
    library_paths: Vec<String>,
    include_paths: Vec<String>,
    packages: Vec<String>,
    rpaths: Vec<String>,
    headers: Vec<String>,
}

#[derive(Default)]
pub struct NativeFlags {
    profile: BuildProfile,
    compile: Vec<String>,
    link: Vec<String>,
}

impl NativeLink {
    pub fn resolve(&self, root: &Path) -> Result<NativeFlags, String> {
        let root = root.canonicalize()
            .map_err(|e| format!("cannot resolve package root '{}': {e}", root.display()))?;
        let mut flags = NativeFlags::default();
        for path in &self.include_paths {
            let path = root.join(path);
            if !path.is_dir() {
                return Err(format!("native include directory '{}' does not exist", path.display()));
            }
            flags.compile.push(format!("-I{}", path.display()));
        }
        flags.link.extend(self.library_paths.iter().map(|path| {
            format!("-L{}", root.join(path).display())
        }));
        for path in &self.rpaths {
            let path = if path.starts_with("$ORIGIN") {
                PathBuf::from(path)
            } else {
                root.join(path)
            };
            flags.link.push(format!("-Wl,-rpath={}", path.display()));
        }
        flags.link.extend(self.libraries.iter().map(|name| format!("-l{name}")));
        if !self.packages.is_empty() {
            flags.compile.extend(pkg_config("--cflags", &self.packages)?);
            flags.link.extend(pkg_config("--libs", &self.packages)?);
        }
        if !self.headers.is_empty() {
            let mut cmd = Command::new("clang");
            cmd.args(&flags.compile).args(["-fsyntax-only", "-x", "c", "-"]);
            for header in &self.headers {
                cmd.arg("-include").arg(header);
            }
            let output = cmd.stdin(std::process::Stdio::null()).output()
                .map_err(|e| format!("could not check native headers: {e}"))?;
            if !output.status.success() {
                return Err(format!("native header check failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()));
            }
        }
        Ok(flags)
    }
}

fn pkg_config(option: &str, packages: &[String]) -> Result<Vec<String>, String> {
    if packages.iter().any(|package| package.starts_with('-')) {
        return Err("Package.vl: pkg-config package names cannot start with '-'".into());
    }
    let output = Command::new("pkg-config").arg(option).args(packages).output()
        .map_err(|e| format!("could not run pkg-config for {}: {e}", packages.join(", ")))?;
    if !output.status.success() {
        return Err(format!("pkg-config failed for {}: {}", packages.join(", "),
            String::from_utf8_lossy(&output.stderr).trim()));
    }
    let stdout = String::from_utf8(output.stdout)
        .map_err(|_| "pkg-config returned non-UTF-8 flags".to_string())?;
    split_pkg_config_flags(&stdout)
}

fn split_pkg_config_flags(flags: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut arg = String::new();
    let mut quote = None;
    let mut chars = flags.chars();
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some(delimiter), ch) if delimiter == ch => quote = None,
            (None, '\'' | '"') => quote = Some(ch),
            (None | Some('"'), '\\') => {
                arg.push(chars.next().ok_or("unfinished escape in pkg-config flags")?);
            }
            (None, ch) if ch.is_whitespace() => {
                if !arg.is_empty() {
                    args.push(std::mem::take(&mut arg));
                }
            }
            _ => arg.push(ch),
        }
    }
    if quote.is_some() {
        return Err("unclosed quote in pkg-config flags".into());
    }
    if !arg.is_empty() {
        args.push(arg);
    }
    Ok(args)
}

impl NativeFlags {
    pub fn with_profile(mut self, profile: BuildProfile) -> Self {
        self.profile = profile;
        self
    }

    /// A pkg-config file lets consumers retrieve the archive's native flags.
    pub fn write_metadata(&self, archive: &Path, version: Option<&str>) -> Result<(), String> {
        let archive = archive.canonicalize()
            .map_err(|e| format!("cannot resolve archive '{}': {e}", archive.display()))?;
        let path = archive.with_extension("pc");
        let name = archive.file_stem().unwrap_or_default().to_string_lossy();
        let escape = |value: &str| {
            value.replace('\\', "\\\\").replace(' ', "\\ ").replace('#', "\\#")
        };
        let libs = std::iter::once(archive.to_string_lossy().into_owned())
            .chain(self.link.iter().cloned())
            .map(|arg| escape(&arg)).collect::<Vec<_>>().join(" ");
        let cflags = self.compile.iter().map(|arg| escape(arg)).collect::<Vec<_>>().join(" ");
        let version = version.unwrap_or("0");
        fs::write(&path, format!("Name: {name}\nDescription: Velo static library\nVersion: {version}\nLibs: {libs}\nCflags: {cflags}\n"))
            .map_err(|e| format!("cannot write '{}': {e}", path.display()))
    }
}

pub fn build_binary(ir: &str, out: &Path) -> Result<(), String> {
    build_binary_with_flags(ir, out, &NativeFlags::default())
}

pub fn build_binary_with_flags(ir: &str, out: &Path, flags: &NativeFlags) -> Result<(), String> {
    build_binary_with_bridge(ir, "", out, flags)
}

fn build_binary_with_bridge(ir: &str, bridge: &str, out: &Path, flags: &NativeFlags) -> Result<(), String> {
    let tmp_dir = temp_dir();
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("failed to create temp dir: {e}"))?;
    let ir_path = tmp_dir.join(format!("velo-{}.ll", std::process::id()));
    fs::write(&ir_path, ir).map_err(|e| format!("failed to write temp IR: {e}"))?;

    let (sources, includes) = find_runtime()?;
    let mut cmd = Command::new("clang");
    cmd.args(flags.profile.clang_flags()).arg("-Wno-override-module").arg(&ir_path);
    let bridge_path = ir_path.with_extension("ffi.c");
    if !bridge.is_empty() {
        fs::write(&bridge_path, bridge).map_err(|e| format!("failed to write C bridge: {e}"))?;
        cmd.arg(&bridge_path);
    }
    for source in &sources {
        cmd.arg(source);
    }
    for include in &includes {
        cmd.arg("-I").arg(include);
    }
    cmd.args(&flags.compile).args(&flags.link).arg("-o").arg(out);
    let output = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "clang not found; install clang to build Velo programs".to_string()
        } else {
            format!("failed to invoke clang: {e}")
        }
    })?;

    let _ = fs::remove_file(&ir_path);
    if !bridge.is_empty() {
        let _ = fs::remove_file(&bridge_path);
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "clang failed while building '{}':\n{}",
            out.display(),
            stderr.trim()
        ));
    }
    Ok(())
}

pub fn build_library(ir: &str, out: &Path) -> Result<(), String> {
    build_library_with_flags(ir, out, &NativeFlags::default())
}

pub fn build_library_with_flags(ir: &str, out: &Path, flags: &NativeFlags) -> Result<(), String> {
    build_library_with_bridge(ir, "", out, flags)
}

fn build_library_with_bridge(ir: &str, bridge: &str, out: &Path, flags: &NativeFlags) -> Result<(), String> {
    let tmp_dir = temp_dir();
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("failed to create temp dir: {e}"))?;
    let ir_path = tmp_dir.join(format!("velo-lib-{}.ll", std::process::id()));
    fs::write(&ir_path, ir).map_err(|e| format!("failed to write temp IR: {e}"))?;
    let (mut sources, includes) = find_runtime()?;
    let bridge_path = ir_path.with_extension("ffi.c");
    if !bridge.is_empty() {
        fs::write(&bridge_path, bridge).map_err(|e| format!("failed to write C bridge: {e}"))?;
        sources.push(bridge_path.clone());
    }
    let mut objects = Vec::new();

    let mut cmd = Command::new("clang");
    cmd.args(flags.profile.clang_flags()).arg("-Wno-override-module").arg("-c").arg(&ir_path);
    for include in &includes {
        cmd.arg("-I").arg(include);
    }
    let obj = tmp_dir.join(format!("velo-lib-{}.o", std::process::id()));
    cmd.args(&flags.compile).arg("-o").arg(&obj);
    let status = cmd.status().map_err(|e| format!("failed to invoke clang: {e}"))?;
    if !status.success() {
        return Err("clang failed while compiling library IR".into());
    }
    objects.push(obj);

    for (idx, source) in sources.iter().enumerate() {
        let rt_obj = tmp_dir.join(format!("velo-rt-{}-{idx}.o", std::process::id()));
        let mut cmd = Command::new("clang");
        cmd.args(flags.profile.clang_flags()).arg("-c").arg(source).arg("-o").arg(&rt_obj);
        for include in &includes {
            cmd.arg("-I").arg(include);
        }
        cmd.args(&flags.compile);
        let status = cmd.status().map_err(|e| format!("failed to invoke clang: {e}"))?;
        if !status.success() {
            return Err(format!("clang failed while compiling '{}'", source.display()));
        }
        objects.push(rt_obj);
    }

    let mut cmd = Command::new("ar");
    cmd.arg("rcs").arg(out);
    // Replace the archive instead of accumulating stale members.
    let _ = fs::remove_file(out);
    for object in &objects {
        cmd.arg(object);
    }
    let status = cmd.status().map_err(|e| format!("failed to invoke ar: {e}"))?;
    if !bridge.is_empty() {
        let _ = fs::remove_file(&bridge_path);
    }
    for path in std::iter::once(&ir_path).chain(objects.iter()) {
        let _ = fs::remove_file(path);
    }
    if !status.success() {
        return Err(format!("ar failed while creating '{}'", out.display()));
    }
    Ok(())
}

pub fn temp_dir() -> PathBuf {
    std::env::temp_dir().join("velo")
}

/// Finds runtime C sources and include directories.
///
/// `VELO_RUNTIME` may point to a directory (`runtime/`) or to a single C file
/// for backwards compatibility.
pub fn find_runtime() -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    if let Some(value) = std::env::var_os("VELO_RUNTIME") {
        let path = PathBuf::from(value);
        let found = runtime_from_path(&path)?;
        validate_runtime(&found.0)?;
        return Ok(found);
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("runtime"));
            candidates.push(dir.join("../../runtime"));
            candidates.push(dir.join("../../../runtime"));
            candidates.push(dir.join("../share/velo/runtime"));
        }
    }
    candidates.push(PathBuf::from("runtime"));
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/share/velo/runtime"));
    }
    candidates.push(PathBuf::from("/usr/local/share/velo/runtime"));
    candidates.push(PathBuf::from("/usr/share/velo/runtime"));

    for candidate in candidates {
        if candidate.is_dir() || candidate.is_file() {
            if let Ok(found) = runtime_from_path(&candidate) {
                validate_runtime(&found.0)?;
                return Ok(found);
            }
        }
    }
    Err("could not find the Velo runtime; set VELO_RUNTIME or install the runtime".into())
}

/// Checks that the discovered runtime defines the symbols the current backend
/// relies on, so a stale installed runtime fails with a clear message instead
/// of an undefined-symbol linker error.
fn validate_runtime(sources: &[PathBuf]) -> Result<(), String> {
    const REQUIRED: [&str; 7] = [
        "velo_rt_abi_v2",
        "velo_string_next_char",
        "velo_retain",
        "velo_release",
        "velo_weak_load",
        "velo_panic_overflow",
        "velo_list_len",
    ];
    let mut text = String::new();
    for source in sources {
        text.push_str(&fs::read_to_string(source).unwrap_or_default());
    }
    let missing: Vec<&str> = REQUIRED
        .iter()
        .copied()
        .filter(|symbol| !text.contains(symbol))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let location = sources
        .first()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "<unknown>".to_string());
    Err(format!(
        "the Velo runtime at '{}' is missing required symbols: {}. Set VELO_RUNTIME to a runtime that matches this compiler",
        location,
        missing.join(", ")
    ))
}

fn runtime_from_path(path: &Path) -> Result<(Vec<PathBuf>, Vec<PathBuf>), String> {
    if path.is_file() {
        let dir = path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        let include = dir.join("include");
        let includes = if include.is_dir() { vec![include] } else { Vec::new() };
        return Ok((vec![path.to_path_buf()], includes));
    }
    if path.is_dir() {
        let mut sources = Vec::new();
        let src_dir = path.join("src");
        if src_dir.is_dir() {
            let mut entries: Vec<_> = fs::read_dir(&src_dir)
                .map_err(|e| format!("failed to read '{}': {e}", src_dir.display()))?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|p| p.extension().map(|e| e == "c").unwrap_or(false))
                .collect();
            entries.sort();
            sources.extend(entries);
        }
        if sources.is_empty() {
            let legacy = path.join("velo_runtime.c");
            if legacy.is_file() {
                sources.push(legacy);
            }
        }
        if sources.is_empty() {
            return Err(format!("no runtime C sources found in '{}'", path.display()));
        }
        let include = path.join("include");
        let includes = if include.is_dir() { vec![include] } else { Vec::new() };
        return Ok((sources, includes));
    }
    Err(format!("VELO_RUNTIME path does not exist: {}", path.display()))
}

/// Runs a compiled program and returns its exit code.
pub fn run_binary(path: &Path) -> Result<i32, String> {
    let status = Command::new(path)
        .status()
        .map_err(|e| format!("failed to run binary: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

/// Everything discovered while loading a project, used by tests and tools.
#[derive(Debug, Default)]
pub struct ProjectIndex {
    pub packages: HashSet<String>,
}
