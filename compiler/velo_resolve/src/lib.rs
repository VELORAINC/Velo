//! Module and import resolution.
//!
//! This phase runs before type checking. It loads the entry file, follows
//! `import "path.vl";` declarations, flattens them into a single [`Program`],
//! and rejects import cycles. Keeping it separate from `velo_sema` makes
//! module errors independent from type errors and leaves room for a richer
//! module system later.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use velo_ast::*;
use velo_span::Span;

#[derive(Debug, Clone)]
pub struct ResolveError {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    pub code: &'static str,
    pub message: String,
}

impl ResolveError {
    fn new(
        path: &Path,
        line: usize,
        col: usize,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.to_path_buf(),
            line,
            col,
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedFile {
    pub path: PathBuf,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct LoadedProgram {
    pub program: Program,
    pub files: Vec<LoadedFile>,
}

#[derive(Debug, Clone, Default)]
pub struct LoadOptions {
    /// Optional `prelude.vl` loaded before the entry file.
    pub prelude: Option<PathBuf>,
}

/// Loads `entry` and every file it imports into one flattened program.
pub fn load(entry: &Path) -> Result<LoadedProgram, ResolveError> {
    load_with(entry, &LoadOptions::default())
}

pub fn load_with(entry: &Path, options: &LoadOptions) -> Result<LoadedProgram, ResolveError> {
    let mut loader = Loader::default();
    let mut program = empty_program();
    if let Some(prelude) = &options.prelude {
        if prelude.is_file() {
            merge(&mut program, loader.load_file(prelude)?);
        }
    }
    merge(&mut program, loader.load_file(entry)?);
    Ok(LoadedProgram {
        program,
        files: loader.files,
    })
}

#[derive(Default)]
struct Loader {
    stack: Vec<PathBuf>,
    loaded: HashSet<PathBuf>,
    files: Vec<LoadedFile>,
}

impl Loader {
    fn load_file(&mut self, input: &Path) -> Result<Program, ResolveError> {
        let canonical = input.canonicalize().map_err(|e| {
            ResolveError::new(
                input,
                1,
                1,
                "E0002",
                format!("failed to read '{}': {e}", input.display()),
            )
        })?;
        if self.stack.iter().any(|path| path == &canonical) {
            return Err(ResolveError::new(
                input,
                1,
                1,
                "E0003",
                format!("circular import of '{}'", input.display()),
            ));
        }
        if self.loaded.contains(&canonical) {
            return Ok(empty_program());
        }

        self.stack.push(canonical.clone());
        let source = fs::read_to_string(&canonical).map_err(|e| {
            ResolveError::new(
                &canonical,
                1,
                1,
                "E0002",
                format!("failed to read '{}': {e}", canonical.display()),
            )
        })?;
        self.files.push(LoadedFile {
            path: canonical.clone(),
            source: source.clone(),
        });

        let tokens = velo_lexer::Lexer::new(&source)
            .tokenize()
            .map_err(|e| ResolveError::new(&canonical, e.line, e.col, "E1001", e.message))?;
        let parsed = velo_parser::Parser::new(tokens)
            .parse_program()
            .map_err(|e| ResolveError::new(&canonical, e.line, e.col, "E2001", e.message))?;

        let mut program = empty_program();
        let parent = canonical
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        for import in &parsed.imports {
            if import.path.starts_with("module:") {
                continue;
            }
            let dep_path = parent.join(&import.path);
            let dep = self.load_file(&dep_path)?;
            merge(&mut program, dep);
        }
        merge(&mut program, parsed);

        self.stack.pop();
        self.loaded.insert(canonical);
        Ok(program)
    }
}

fn merge(into: &mut Program, from: Program) {
    into.imports.extend(from.imports);
    into.modules.extend(from.modules);
    into.private_items.extend(from.private_items);
    into.aliases.extend(from.aliases);
    into.structs.extend(from.structs);
    into.enums.extend(from.enums);
    into.classes.extend(from.classes);
    into.protocols.extend(from.protocols);
    into.extensions.extend(from.extensions);
    into.extern_functions.extend(from.extern_functions);
    into.functions.extend(from.functions);
}

fn empty_program() -> Program {
    Program {
        imports: Vec::new(),
        modules: Vec::new(),
        private_items: Vec::new(),
        aliases: Vec::new(),
        structs: Vec::new(),
        enums: Vec::new(),
        classes: Vec::new(),
        protocols: Vec::new(),
        extensions: Vec::new(),
        extern_functions: Vec::new(),
        functions: Vec::new(),
    }
}

/// Top-level names discovered before type checking.
#[derive(Debug, Default)]
pub struct NameTable {
    pub functions: HashMap<String, Span>,
    pub types: HashMap<String, Span>,
    pub aliases: HashMap<String, Span>,
}

/// Collects top-level declarations. Duplicate type names are reported here so
/// later phases can assume a unique namespace.
pub fn collect_names(program: &Program) -> Result<NameTable, ResolveError> {
    let mut table = NameTable::default();
    for f in &program.functions {
        table.functions.entry(f.name.clone()).or_insert(f.span);
    }
    for a in &program.aliases {
        table.aliases.entry(a.name.clone()).or_insert(a.span);
    }
    let mut insert_type = |name: &str, span: Span| -> Result<(), ResolveError> {
        if table.types.insert(name.to_string(), span).is_some() {
            return Err(ResolveError::new(
                Path::new("<input>"),
                span.line,
                span.col,
                "E3020",
                format!("duplicate type declaration '{name}'"),
            ));
        }
        Ok(())
    };
    for s in &program.structs {
        insert_type(&s.name, s.span)?;
    }
    for e in &program.enums {
        insert_type(&e.name, e.span)?;
    }
    for c in &program.classes {
        insert_type(&c.name, c.span)?;
    }
    for p in &program.protocols {
        insert_type(&p.name, p.span)?;
    }
    Ok(table)
}
