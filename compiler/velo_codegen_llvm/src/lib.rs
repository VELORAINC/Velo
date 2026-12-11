use std::collections::HashMap;
use std::fmt::Write as _;
use thiserror::Error;
use velo_ast::*;
use velo_hir::*;

mod c_bridge;
use c_bridge::CBridge;

#[derive(Debug, Error)]
pub enum CodegenError {
    #[error("{0}")]
    Message(String),
}

pub struct Generated {
    pub ir: String,
    pub c_bridge: String,
}

pub struct Codegen {
    c_bridge: Option<CBridge>,
    tmp: usize,
    str_consts: Vec<(String, String)>, // name, value
    str_count: usize,
    loop_count: usize,
    match_count: usize,
    if_count: usize,
    scopes: Vec<HashMap<String, VarInfo>>,
    functions: HashMap<String, TypedFunction>,
    extern_fns: HashMap<String, TypedExternFn>,
    structs: HashMap<String, TypedStruct>,
    enums: HashMap<String, TypedEnum>,
    classes: HashMap<String, TypedClass>,
    protocols: HashMap<String, TypedProtocol>,
    conformances: Vec<Conformance>,
    class_slots: HashMap<String, Vec<String>>,
    /// Enclosing loops and matches, used by `break`/`continue` and labels.
    control_stack: Vec<ControlFrame>,
    /// For each enclosing match arm, the body label reached by `fallthrough`.
    fallthrough_stack: Vec<Option<String>>,
    /// Class-typed locals/params owned by the current function; released before
    /// every `return`. `(cell pointer, type)`.
    owned: Vec<(String, Type)>,
    /// Cell pointers that escaped into a closure; ownership transfers to the
    /// closure environment, so block/function teardown must not release them.
    escaped: Vec<String>,
    /// Stack of `owned` lengths at each enclosing loop body, used by
    /// `break`/`continue` to release locals allocated during the iteration.
    loop_bases: Vec<usize>,
    /// Heap cells of `weak` locals in the current function (loaded through
    /// `velo_weak_load`).
    weak_cells: Vec<String>,
    /// Heap cells of `unowned` locals (borrowed raw references).
    unowned_cells: Vec<String>,
    /// Return type of the function currently being emitted, used by `?`.
    current_return: Option<Type>,
    /// Synthesized structural helpers (equality/comparison) keyed by symbol.
    helpers: HashMap<String, String>,
    assignment_index: Option<String>,
}

#[derive(Clone)]
struct ControlFrame {
    label: Option<String>,
    break_target: String,
    continue_target: Option<String>,
}

#[derive(Clone)]
struct VarInfo {
    ptr: String,
    ty: Type,
}

impl Codegen {
    pub fn new() -> Self {
        Self {
            c_bridge: None,
            tmp: 0,
            str_consts: Vec::new(),
            str_count: 0,
            loop_count: 0,
            match_count: 0,
            if_count: 0,
            scopes: Vec::new(),
            functions: HashMap::new(),
            extern_fns: HashMap::new(),
            structs: HashMap::new(),
            enums: HashMap::new(),
            classes: HashMap::new(),
            protocols: HashMap::new(),
            conformances: Vec::new(),
            class_slots: HashMap::new(),
            control_stack: Vec::new(),
            fallthrough_stack: Vec::new(),
            owned: Vec::new(),
            escaped: Vec::new(),
            loop_bases: Vec::new(),
            weak_cells: Vec::new(),
            unowned_cells: Vec::new(),
            current_return: None,
            helpers: HashMap::new(),
            assignment_index: None,
        }
    }

    pub fn generate(mut self, program: &velo_mir::MirProgram) -> Result<Generated, CodegenError> {
        let program = program.hir();
        self.c_bridge = Some(CBridge::new(program)?);
        for f in &program.functions {
            self.functions.insert(f.name.clone(), f.clone());
        }
        for e in &program.extern_functions {
            self.extern_fns.insert(e.name.clone(), e.clone());
        }
        for s in &program.structs {
            self.structs.insert(s.name.clone(), s.clone());
        }
        for e in &program.enums {
            self.enums.insert(e.name.clone(), e.clone());
        }
        for c in &program.classes {
            self.classes.insert(c.name.clone(), c.clone());
        }
        for p in &program.protocols {
            self.protocols.insert(p.name.clone(), p.clone());
        }
        self.conformances = program.conformances.clone();
        self.build_class_slots(program);

        let mut body = String::new();
        for f in &program.functions {
            self.emit_function(f, &mut body)?;
            self.emit_c_export_bridge(f, &mut body);
        }
        for closure in &program.closures {
            self.emit_closure(closure, &mut body)?;
        }
        for s in &program.structs {
            for m in &s.methods {
                self.emit_method(s, m, &mut body)?;
            }
            if let Some(init) = &s.init {
                self.emit_init(s, init, &mut body)?;
            }
            if let Some(sub) = &s.subscript {
                self.emit_subscript(&s.name, false, sub, &mut body)?;
            }
        }
        for e in &program.enums {
            for m in &e.methods {
                self.emit_enum_method(e, m, &mut body)?;
            }
        }
        for c in &program.classes {
            for m in &c.methods {
                self.emit_class_method(c, m, &mut body)?;
            }
            if let Some(init) = &c.init {
                self.emit_class_init(c, init, &mut body)?;
            }
            if let Some(deinit) = &c.deinit {
                self.emit_class_deinit(c, deinit, &mut body)?;
            }
            self.emit_class_destroy(c, &mut body)?;
            if let Some(sub) = &c.subscript {
                self.emit_subscript(&c.name, true, sub, &mut body)?;
            }
        }
        for conf in self.conformances.clone() {
            self.emit_witness(&conf, &mut body)?;
        }
        for f in &program.functions {
            if f.name != "main" {
                self.emit_thunk(f, &mut body);
            }
        }

        let mut helper_names: Vec<String> = self.helpers.keys().cloned().collect();
        helper_names.sort();
        for name in helper_names {
            if let Some(text) = self.helpers.get(&name) {
                body.push_str(text);
                body.push('\n');
            }
        }

        let mut pre = String::new();
        writeln!(pre, "; Velo v0.1 generated LLVM IR").unwrap();
        writeln!(pre, "target triple = \"x86_64-pc-linux-gnu\"").unwrap();
        writeln!(pre).unwrap();
        writeln!(pre, "%velo_string = type {{ i8*, i64 }}").unwrap();
        writeln!(pre, "%velo_list = type {{ i8*, i64, i64, i64 }}").unwrap();
        writeln!(pre, "%velo_map = type {{ i8*, i64, i64, i64 }}").unwrap();
        writeln!(pre, "%velo_closure = type {{ i8*, i8* }}").unwrap();
        writeln!(pre, "%velo_proto = type {{ i8*, i8* }}").unwrap();
        for s in &program.structs {
            let fields = s
                .fields
                .iter()
                .map(|f| llvm_type(&f.ty))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(pre, "%struct.{} = type {{ {} }}", s.name, fields).unwrap();
        }
        for e in &program.enums {
            let payload = e
                .cases
                .iter()
                .map(|c| {
                    c.associated
                        .iter()
                        .map(|ty| static_size(ty, &self.structs, &self.enums, &self.classes))
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(0);
            let payload = if payload == 0 {
                1
            } else {
                (payload + 7) / 8 * 8
            };
            writeln!(pre, "%enum.{} = type {{ i32, [{} x i8] }}", e.name, payload).unwrap();
        }
        for c in &program.classes {
            // Header: meta pointer, strong count, weak count, then fields.
            let mut fields = vec!["i8*".to_string(), "i64".to_string(), "i64".to_string()];
            fields.extend(c.all_fields.iter().map(|f| llvm_type(&f.ty)));
            writeln!(pre, "%class.{} = type {{ {} }}", c.name, fields.join(", ")).unwrap();
        }
        writeln!(pre).unwrap();
        for c in &program.classes {
            self.write_class_metadata(c, &mut pre);
        }
        writeln!(pre).unwrap();
        for e in &program.extern_functions {
            if let Some(name) = self.c_bridge.as_ref().and_then(|bridge| bridge.name_for(&e.name)) {
                let arity = e.params.len() + usize::from(e.return_type != Type::Void);
                let params = vec!["i8*"; arity].join(", ");
                writeln!(pre, "declare void @{name}({params})").unwrap();
                continue;
            }
            if matches!(e.name.as_str(), "malloc" | "free") {
                let valid = match (e.name.as_str(), e.params.as_slice()) {
                    ("malloc", [size]) => !size.inout && llvm_type(&size.ty) == "i64"
                        && e.return_type.is_pointer(),
                    ("free", [ptr]) => !ptr.inout && ptr.ty.is_pointer()
                        && e.return_type == Type::Void,
                    _ => false,
                };
                if !valid {
                    return Err(CodegenError::Message(format!("incompatible C declaration for '{}'", e.name)));
                }
                continue;
            }
            let params: Vec<String> = e
                .params
                .iter()
                .map(|p| {
                    if p.inout {
                        format!("{}*", llvm_type(&p.ty))
                    } else if extern_byval(&p.ty) {
                        format!("ptr byval({}) align 8", llvm_type(&p.ty))
                    } else {
                        llvm_type(&p.ty)
                    }
                })
                .collect();
            writeln!(
                pre,
                "declare {} @{}({})",
                llvm_type(&e.return_type),
                e.name,
                params.join(", ")
            )
            .unwrap();
        }
        writeln!(pre, "declare void @velo_rt_abi_v2()").unwrap();
        writeln!(pre, "declare i8* @malloc(i64)").unwrap();
        writeln!(pre, "declare void @free(i8*)").unwrap();
        writeln!(pre, "declare void @velo_retain(i8*)").unwrap();
        writeln!(pre, "declare void @velo_release(i8*)").unwrap();
        writeln!(pre, "declare i8* @velo_weak_load(i8*)").unwrap();
        writeln!(pre, "declare i8* @velo_weak_init(i8*)").unwrap();
        writeln!(pre, "declare void @velo_weak_release(i8*)").unwrap();
        writeln!(pre, "declare i1 @velo_class_is(i8*, i64)").unwrap();
        writeln!(pre, "declare void @velo_panic_bad_cast()").unwrap();
        writeln!(pre, "declare void @velo_show_int(i64)").unwrap();
        writeln!(pre, "declare void @velo_show_uint(i64)").unwrap();
        writeln!(pre, "declare void @velo_show_double(double)").unwrap();
        writeln!(pre, "declare void @velo_show_float(float)").unwrap();
        writeln!(pre, "declare void @velo_show_bool(i1)").unwrap();
        writeln!(pre, "declare void @velo_show_char(i32)").unwrap();
        writeln!(pre, "declare void @velo_show_string(%velo_string)").unwrap();
        writeln!(pre, "declare void @velo_show_nil()").unwrap();
        writeln!(pre, "declare void @velo_show_optional_int(i1, i64)").unwrap();
        writeln!(pre, "declare void @velo_show_optional_double(i1, double)").unwrap();
        writeln!(pre, "declare void @velo_show_optional_float(i1, float)").unwrap();
        writeln!(pre, "declare void @velo_show_optional_bool(i1, i1)").unwrap();
        writeln!(
            pre,
            "declare void @velo_show_optional_string(i1, %velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i1 @velo_string_eq(%velo_string, %velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i32 @velo_string_compare(%velo_string, %velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i32 @velo_string_next_char(%velo_string, i64*)"
        )
        .unwrap();
        writeln!(pre, "declare void @velo_panic_div_zero()").unwrap();
        writeln!(pre, "declare void @velo_panic_nil_unwrap()").unwrap();
        writeln!(pre, "declare void @velo_panic_overflow()").unwrap();
        for width in ["i8", "i16", "i32", "i64"] {
            for prefix in ["s", "u"] {
                for opname in ["add", "sub", "mul"] {
                    writeln!(
                        pre,
                        "declare {{ {}, i1 }} @llvm.{}{}.with.overflow.{}({}, {})",
                        width, prefix, opname, width, width, width
                    )
                    .unwrap();
                }
            }
        }
        writeln!(pre).unwrap();
        writeln!(
            pre,
            "declare %velo_string @velo_string_concat(%velo_string, %velo_string)"
        )
        .unwrap();
        writeln!(pre, "declare %velo_string @velo_to_string_int(i64)").unwrap();
        writeln!(pre, "declare %velo_string @velo_to_string_uint(i64)").unwrap();
        writeln!(pre, "declare %velo_string @velo_to_string_double(double)").unwrap();
        writeln!(pre, "declare %velo_string @velo_to_string_float(float)").unwrap();
        writeln!(pre, "declare %velo_string @velo_to_string_bool(i1)").unwrap();
        writeln!(pre, "declare %velo_string @velo_to_string_char(i32)").unwrap();
        writeln!(pre, "declare void @velo_list_init(%velo_list*)").unwrap();
        writeln!(pre, "declare void @velo_list_append(%velo_list*, i8*, i64)").unwrap();
        writeln!(pre, "declare i8* @velo_list_at(%velo_list*, i64)").unwrap();
        writeln!(pre, "declare i64 @velo_list_len(%velo_list*)").unwrap();
        writeln!(pre, "declare void @velo_list_sort(%velo_list*, i32, i64)").unwrap();
        writeln!(pre, "declare void @velo_list_sort_use(i8*)").unwrap();
        writeln!(pre, "declare void @velo_key_eq_use(i8*)").unwrap();
        writeln!(pre, "declare void @velo_list_reverse(%velo_list*)").unwrap();
        writeln!(pre, "declare void @velo_list_remove_at(%velo_list*, i64)").unwrap();
        writeln!(
            pre,
            "declare void @velo_list_insert_at(%velo_list*, i64, i8*, i64)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i64 @velo_list_index_of(%velo_list*, i8*, i64, i32)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i1 @velo_list_contains(%velo_list*, i8*, i64, i32)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare void @velo_map_remove(%velo_map*, i8*, i64, i64, i32)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i1 @velo_map_contains(%velo_map*, i8*, i64, i64, i32)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i1 @velo_string_has_prefix(%velo_string, %velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i1 @velo_string_has_suffix(%velo_string, %velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i1 @velo_string_contains(%velo_string, %velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i64 @velo_string_index_of(%velo_string, %velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare %velo_string @velo_string_uppercase(%velo_string)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare %velo_string @velo_string_lowercase(%velo_string)"
        )
        .unwrap();
        writeln!(pre, "declare %velo_string @velo_string_trim(%velo_string)").unwrap();
        writeln!(pre, "declare void @velo_map_init(%velo_map*)").unwrap();
        writeln!(
            pre,
            "declare void @velo_map_set(%velo_map*, i8*, i8*, i64, i64, i32)"
        )
        .unwrap();
        writeln!(
            pre,
            "declare i8* @velo_map_get(%velo_map*, i8*, i64, i64, i32)"
        )
        .unwrap();
        writeln!(pre, "declare i8* @velo_map_entry_key(%velo_map*, i64)").unwrap();
        writeln!(pre, "declare i8* @velo_map_entry_val(%velo_map*, i64, i64)").unwrap();
        writeln!(pre, "declare i64 @velo_map_len(%velo_map*)").unwrap();
        writeln!(pre).unwrap();

        for (name, value) in &self.str_consts {
            let bytes = value.as_bytes();
            let mut esc = String::new();
            for b in bytes {
                if *b >= 32 && *b < 127 && *b != b'"' && *b != b'\\' {
                    esc.push(*b as char);
                } else {
                    write!(esc, "\\{:02X}", b).unwrap();
                }
            }
            write!(esc, "\\00").unwrap();
            writeln!(
                pre,
                "@{} = private unnamed_addr constant [{} x i8] c\"{}\"",
                name,
                bytes.len() + 1,
                esc
            )
            .unwrap();
        }
        if !self.str_consts.is_empty() {
            writeln!(pre).unwrap();
        }

        pre.push_str(&body);
        Ok(Generated { ir: pre, c_bridge: self.c_bridge.unwrap().source })
    }

    fn build_class_slots(&mut self, program: &TypedProgram) {
        let mut done: Vec<String> = Vec::new();
        for _ in 0..program.classes.len() + 1 {
            for c in &program.classes {
                if done.contains(&c.name) {
                    continue;
                }
                let mut slots = match &c.superclass {
                    Some(parent) if done.contains(parent) => self.class_slots[parent].clone(),
                    Some(_) => continue,
                    None => Vec::new(),
                };
                for m in &c.methods {
                    if m.is_override {
                        if !slots.iter().any(|slot| slot == &m.name) {
                            slots.push(m.name.clone());
                        }
                    } else {
                        slots.push(m.name.clone());
                    }
                }
                self.class_slots.insert(c.name.clone(), slots);
                done.push(c.name.clone());
            }
        }
    }

    fn write_class_metadata(&self, c: &TypedClass, out: &mut String) {
        let slots = self.class_slots.get(&c.name).cloned().unwrap_or_default();
        let mut entries = Vec::new();
        for slot in &slots {
            let mut cursor = Some(c.name.clone());
            let mut implementation: Option<(String, TypedMethod)> = None;
            while let Some(name) = cursor {
                if let Some(method) = self.classes[&name].methods.iter().find(|m| &m.name == slot) {
                    implementation = Some((name.clone(), method.clone()));
                    break;
                }
                cursor = self.classes[&name].superclass.clone();
            }
            entries.push(match implementation {
                Some((owner, method)) => {
                    let sig = closure_fn_type(
                        &method
                            .params
                            .iter()
                            .map(|p| p.ty.clone())
                            .collect::<Vec<_>>(),
                        &method.return_type,
                    );
                    format!("i8* bitcast ({}* @{}_{} to i8*)", sig, owner, method.name)
                }
                None => "i8* null".to_string(),
            });
        }
        let parent = match &c.superclass {
            Some(parent) => {
                let slots = self.class_slots.get(parent).map(|s| s.len()).unwrap_or(0);
                format!(
                    "i8* bitcast ({{ i64, i8*, i8*, [{} x i8*] }}* @__velo_meta_{} to i8*)",
                    slots, parent
                )
            }
            None => "i8* null".to_string(),
        };
        let destroy = format!(
            "i8* bitcast (void (i8*)* @__velo_destroy_{} to i8*)",
            c.name
        );
        writeln!(
            out,
            "@__velo_meta_{} = internal global {{ i64, i8*, i8*, [{} x i8*] }} {{ i64 {}, {}, {}, [{} x i8*] [{}] }}",
            c.name,
            slots.len(),
            c.class_id,
            parent,
            destroy,
            slots.len(),
            entries.join(", ")
        )
        .unwrap();
    }

    fn emit_function(&mut self, f: &TypedFunction, out: &mut String) -> Result<(), CodegenError> {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.control_stack.clear();
        self.fallthrough_stack.clear();
        self.tmp = 0;

        let is_main = f.name == "main";
        self.current_return = Some(f.return_type.clone());
        let llvm_ret = llvm_type(&f.return_type);
        let params: Vec<String> = f
            .params
            .iter()
            .map(|p| {
                if p.inout {
                    format!("{}* %{}", llvm_type(&p.ty), p.name)
                } else if f.c_export && extern_byval(&p.ty) {
                    format!("ptr byval({}) align 8 %{}", llvm_type(&p.ty), p.name)
                } else {
                    format!("{} %{}", llvm_type(&p.ty), p.name)
                }
            })
            .collect();

        let fn_name = self.function_name(&f.name).to_string();
        let sig_ret = if is_main && f.return_type == Type::Int {
            "i32".to_string()
        } else if is_main && f.return_type == Type::Void {
            "i32".to_string()
        } else {
            llvm_ret.clone()
        };
        writeln!(
            out,
            "define {}{} @{}({}) {{",
            if is_main || (f.c_export && fn_name == f.name) { "" } else { "internal " },
            sig_ret,
            fn_name,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        if is_main || f.c_export {
            writeln!(out, "  call void @velo_rt_abi_v2()").unwrap();
        }

        for p in &f.params {
            if p.inout || (f.c_export && extern_byval(&p.ty)) {
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr: format!("%{}", p.name),
                        ty: p.ty.clone(),
                    },
                );
            } else if f.c_export {
                // Exported parameters do not escape into closures; keep them on
                // the stack so `@c_export` calls do not allocate per invocation.
                let ptr = self.emit_box_stack(&p.ty, &format!("%{}", p.name), out);
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr,
                        ty: p.ty.clone(),
                    },
                );
            } else {
                let ptr = self.emit_box(&p.ty, &format!("%{}", p.name), out);
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr,
                        ty: p.ty.clone(),
                    },
                );
            }
        }

        let terminated = self.emit_block(&f.body, out, &f.return_type, is_main)?;
        if !terminated {
            self.emit_release_all_owned(out);
            if is_main {
                writeln!(out, "  ret i32 0").unwrap();
            } else if f.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                writeln!(
                    out,
                    "  ret {} {}",
                    llvm_type(&f.return_type),
                    default_value(&f.return_type)
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn function_name<'a>(&'a self, name: &'a str) -> &'a str {
        self.c_bridge.as_ref().and_then(|bridge| bridge.export_names(name))
            .map_or(name, |(implementation, _)| implementation)
    }

    fn emit_c_export_bridge(&mut self, function: &TypedFunction, out: &mut String) {
        let Some((implementation, bridge)) = self.c_bridge.as_ref()
            .and_then(|bridge| bridge.export_names(&function.name))
        else {
            return;
        };
        let mut params = Vec::new();
        let mut operands = Vec::new();
        let returns_value = function.return_type != Type::Void;
        let ret = llvm_type(&function.return_type);
        if returns_value {
            params.push(format!("{ret}* %result"));
        }
        for (index, param) in function.params.iter().enumerate() {
            let ty = llvm_type(&param.ty);
            params.push(format!("{ty}* %arg{index}"));
            if param.inout {
                operands.push(format!("{ty}* %arg{index}"));
            } else {
                operands.push(format!("{ty} %value{index}"));
            }
        }
        writeln!(out, "define hidden void @{bridge}({}) {{", params.join(", ")).unwrap();
        for (index, param) in function.params.iter().enumerate().filter(|(_, param)| !param.inout) {
            let ty = llvm_type(&param.ty);
            writeln!(out, "  %value{index} = load {ty}, {ty}* %arg{index}").unwrap();
        }
        let args = operands.join(", ");
        if returns_value {
            writeln!(out, "  %value = call {ret} @{implementation}({args})").unwrap();
            writeln!(out, "  store {ret} %value, {ret}* %result").unwrap();
        } else {
            writeln!(out, "  call void @{implementation}({args})").unwrap();
        }
        writeln!(out, "  ret void
}}
").unwrap();
    }

    fn emit_thunk(&mut self, f: &TypedFunction, out: &mut String) {
        let fn_name = self.function_name(&f.name).to_string();
        let mut params = vec!["i8* %__env".to_string()];
        let mut args = Vec::new();
        let mut temporaries = String::new();
        for (i, p) in f.params.iter().enumerate() {
            let lty = llvm_type(&p.ty);
            if p.inout {
                params.push(format!("{}* %a{i}", lty));
                args.push(format!("{}* %a{i}", lty));
            } else {
                params.push(format!("{} %a{i}", lty));
                if f.c_export && extern_byval(&p.ty) {
                    writeln!(temporaries, "  %slot{i} = alloca {lty}").unwrap();
                    writeln!(temporaries, "  store {lty} %a{i}, {lty}* %slot{i}").unwrap();
                    args.push(format!("ptr byval({lty}) align 8 %slot{i}"));
                } else {
                    args.push(format!("{} %a{i}", lty));
                }
            }
        }
        writeln!(
            out,
            "define internal {} @__velo_thunk_{}({}) {{",
            llvm_type(&f.return_type),
            f.name,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        out.push_str(&temporaries);
        if f.return_type == Type::Void {
            writeln!(out, "  call void @{}({})", fn_name, args.join(", ")).unwrap();
            writeln!(out, "  ret void").unwrap();
        } else {
            let result = self.fresh("%thunkres");
            writeln!(
                out,
                "  {} = call {} @{}({})",
                result,
                llvm_type(&f.return_type),
                fn_name,
                args.join(", ")
            )
            .unwrap();
            writeln!(out, "  ret {} {}", llvm_type(&f.return_type), result).unwrap();
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
    }

    fn emit_closure(
        &mut self,
        closure: &TypedClosure,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.control_stack.clear();
        self.fallthrough_stack.clear();
        self.tmp = 0;

        let mut params = vec!["i8* %__env".to_string()];
        for p in &closure.params {
            params.push(format!("{} %{}", llvm_type(&p.ty), p.name));
        }
        writeln!(
            out,
            "define internal {} @__velo_closure_{}({}) {{",
            llvm_type(&closure.return_type),
            closure.id,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();

        if !closure.captures.is_empty() {
            let cap_tys: Vec<String> = closure
                .captures
                .iter()
                .map(|(_, ty)| format!("{}*", llvm_type(ty)))
                .collect();
            let env_ty = format!("{{ {} }}", cap_tys.join(", "));
            let env_ptr = self.fresh("%envp");
            writeln!(out, "  {} = bitcast i8* %__env to {}*", env_ptr, env_ty).unwrap();
            for (i, (name, ty)) in closure.captures.iter().enumerate() {
                let field = self.fresh("%cap");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                    field, env_ty, env_ty, env_ptr, i
                )
                .unwrap();
                let cell = self.fresh("%capcell");
                writeln!(
                    out,
                    "  {} = load {}*, {}** {}",
                    cell,
                    llvm_type(ty),
                    llvm_type(ty),
                    field
                )
                .unwrap();
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr: cell,
                        ty: ty.clone(),
                    },
                );
            }
        }

        for p in &closure.params {
            let ptr = self.emit_box(&p.ty, &format!("%{}", p.name), out);
            self.declare(
                p.name.clone(),
                VarInfo {
                    ptr,
                    ty: p.ty.clone(),
                },
            );
        }

        let terminated = self.emit_block(&closure.body, out, &closure.return_type, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            if closure.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                writeln!(
                    out,
                    "  ret {} {}",
                    llvm_type(&closure.return_type),
                    default_value(&closure.return_type)
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn reset_function_state(&mut self) {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.control_stack.clear();
        self.fallthrough_stack.clear();
        self.owned.clear();
        self.escaped.clear();
        self.loop_bases.clear();
        self.weak_cells.clear();
        self.unowned_cells.clear();
        self.current_return = None;
        self.tmp = 0;
    }

    /// True when evaluating `e` yields a class reference the caller owns (+1),
    /// as opposed to borrowing one from a variable, field, or parameter.
    fn expr_owned(&self, e: &TypedExpr) -> bool {
        match &e.kind {
            TypedExprKind::ConstructClass { .. } => true,
            TypedExprKind::Call { callee, .. } => self
                .functions
                .get(callee)
                .map(|f| is_managed(&f.return_type))
                .unwrap_or(false),
            TypedExprKind::MethodCall { .. }
            | TypedExprKind::SuperMethodCall { .. }
            | TypedExprKind::OptionalMethodCall { .. }
            | TypedExprKind::CallValue { .. } => is_managed(&e.ty),
            TypedExprKind::Group(inner) => self.expr_owned(inner),
            TypedExprKind::InjectOptional(inner) => self.expr_owned(inner),
            _ => false,
        }
    }

    fn emit_retain_class(&mut self, ty: &Type, value: &str, out: &mut String) {
        match ty {
            Type::ClassRef(_) => {
                let raw = self.bitcast_to_i8(value, ty, out);
                writeln!(out, "  call void @velo_retain(i8* {})", raw).unwrap();
            }
            Type::Optional(inner) if is_class_type(inner) => {
                let agg = llvm_type(ty);
                let has = self.fresh("%rhas");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, value).unwrap();
                let ptr = self.fresh("%rptr");
                writeln!(out, "  {} = extractvalue {} {}, 1", ptr, agg, value).unwrap();
                let raw = self.bitcast_to_i8(&ptr, inner, out);
                let sel = self.fresh("%rsel");
                writeln!(out, "  {} = select i1 {}, i8* {}, i8* null", sel, has, raw).unwrap();
                writeln!(out, "  call void @velo_retain(i8* {})", sel).unwrap();
            }
            _ => {}
        }
    }

    fn emit_release_class(&mut self, ty: &Type, value: &str, out: &mut String) {
        match ty {
            Type::ClassRef(_) => {
                let raw = self.bitcast_to_i8(value, ty, out);
                writeln!(out, "  call void @velo_release(i8* {})", raw).unwrap();
            }
            Type::Optional(inner) if is_class_type(inner) => {
                let agg = llvm_type(ty);
                let has = self.fresh("%rhas");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, value).unwrap();
                let ptr = self.fresh("%rptr");
                writeln!(out, "  {} = extractvalue {} {}, 1", ptr, agg, value).unwrap();
                let raw = self.bitcast_to_i8(&ptr, inner, out);
                let sel = self.fresh("%rsel");
                writeln!(out, "  {} = select i1 {}, i8* {}, i8* null", sel, has, raw).unwrap();
                writeln!(out, "  call void @velo_release(i8* {})", sel).unwrap();
            }
            _ => {}
        }
    }

    /// Release owned class locals from `base` onward, skipping escaped ones.
    fn emit_release_since(&mut self, base: usize, out: &mut String) {
        let items: Vec<(String, Type)> = self.owned[base..].to_vec();
        for (ptr, ty) in items {
            if self.escaped.iter().any(|e| e == &ptr) {
                continue;
            }
            let lty = llvm_type(&ty);
            let value = self.fresh("%ownval");
            writeln!(out, "  {} = load {}, {}* {}", value, lty, lty, ptr).unwrap();
            self.emit_release_class(&ty, &value, out);
        }
    }

    /// Release every owned class local still live in the current function.
    fn emit_release_all_owned(&mut self, out: &mut String) {
        self.emit_release_since(0, out);
    }

    /// Storage qualifier of a class field, if it can be found.
    fn class_field_storage(&self, struct_name: &str, field_name: &str) -> Storage {
        self.classes
            .get(struct_name)
            .and_then(|c| {
                c.all_fields
                    .iter()
                    .find(|f| f.name == field_name)
                    .map(|f| f.storage)
            })
            .unwrap_or(Storage::Strong)
    }

    /// Given a stored `Optional(ClassRef)` value, reload it through
    /// `velo_weak_load` so a deallocated object becomes `nil`.
    fn emit_weak_load_optional(
        &mut self,
        field_ty: &Type,
        value: &str,
        out: &mut String,
    ) -> String {
        let inner = match field_ty {
            Type::Optional(inner) if is_class_type(inner) => inner.as_ref().clone(),
            _ => return value.to_string(),
        };
        let inner_ty = llvm_type(&inner);
        let agg = llvm_type(field_ty);
        let ptr = self.fresh("%weakptr");
        writeln!(out, "  {} = extractvalue {} {}, 1", ptr, agg, value).unwrap();
        let as_i8 = self.bitcast_to_i8(&ptr, &inner, out);
        let loaded = self.fresh("%weakload");
        writeln!(
            out,
            "  {} = call i8* @velo_weak_load(i8* {})",
            loaded, as_i8
        )
        .unwrap();
        let casted = self.fresh("%weakcast");
        writeln!(out, "  {} = bitcast i8* {} to {}", casted, loaded, inner_ty).unwrap();
        let has = self.fresh("%weakhas");
        writeln!(out, "  {} = icmp ne i8* {}, null", has, loaded).unwrap();
        let p1 = self.fresh("%weakopt");
        writeln!(
            out,
            "  {} = insertvalue {} undef, {} {}, 1",
            p1, agg, inner_ty, casted
        )
        .unwrap();
        let p2 = self.fresh("%weakopt");
        writeln!(out, "  {} = insertvalue {} {}, i1 {}, 0", p2, agg, p1, has).unwrap();
        p2
    }

    /// Apply the weak-load transform to a loaded field value when its storage
    /// is `weak`; otherwise return it unchanged.
    fn apply_field_load(
        &mut self,
        storage: Storage,
        field_ty: &Type,
        value: &str,
        out: &mut String,
    ) -> String {
        if storage == Storage::Weak {
            self.emit_weak_load_optional(field_ty, value, out)
        } else {
            value.to_string()
        }
    }

    /// Store `value` into a field according to its storage qualifier. Handles
    /// strong retain/release, weak count bookkeeping, and unowned raw stores.
    fn store_field_value(
        &mut self,
        storage: Storage,
        field_ty: &Type,
        field_ptr: &str,
        value: &str,
        owned: bool,
        out: &mut String,
    ) {
        let fty = llvm_type(field_ty);
        match storage {
            Storage::Strong => {
                if is_managed(field_ty) {
                    if !owned {
                        self.emit_retain_class(field_ty, value, out);
                    }
                    let old = self.fresh("%oldfield");
                    writeln!(out, "  {} = load {}, {}* {}", old, fty, fty, field_ptr).unwrap();
                    self.emit_release_class(field_ty, &old, out);
                }
            }
            Storage::Weak => {
                let inner = match field_ty {
                    Type::Optional(inner) if is_class_type(inner) => inner.as_ref().clone(),
                    _ => {
                        writeln!(out, "  store {} {}, {}* {}", fty, value, fty, field_ptr).unwrap();
                        return;
                    }
                };
                let old = self.fresh("%oldweak");
                writeln!(out, "  {} = load {}, {}* {}", old, fty, fty, field_ptr).unwrap();
                let old_ptr = self.fresh("%oldweakptr");
                writeln!(out, "  {} = extractvalue {} {}, 1", old_ptr, fty, old).unwrap();
                let old_i8 = self.bitcast_to_i8(&old_ptr, &inner, out);
                writeln!(out, "  call void @velo_weak_release(i8* {})", old_i8).unwrap();
                let new_ptr = self.fresh("%newweakptr");
                writeln!(out, "  {} = extractvalue {} {}, 1", new_ptr, fty, value).unwrap();
                let new_i8 = self.bitcast_to_i8(&new_ptr, &inner, out);
                writeln!(out, "  call i8* @velo_weak_init(i8* {})", new_i8).unwrap();
            }
            Storage::Unowned => {}
        }
        writeln!(out, "  store {} {}, {}* {}", fty, value, fty, field_ptr).unwrap();
    }

    fn emit_method(
        &mut self,
        s: &TypedStruct,
        m: &TypedMethod,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.reset_function_state();
        let mut params = vec![format!("%struct.{}* %self", s.name)];
        for p in &m.params {
            if p.inout {
                params.push(format!("{}* %{}", llvm_type(&p.ty), p.name));
            } else {
                params.push(format!("{} %{}", llvm_type(&p.ty), p.name));
            }
        }
        writeln!(
            out,
            "define internal {} @{}_{}({}) {{",
            llvm_type(&m.return_type),
            s.name,
            m.name,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        self.declare(
            "self".to_string(),
            VarInfo {
                ptr: "%self".into(),
                ty: Type::Named(s.name.clone(), Vec::new()),
            },
        );
        for p in &m.params {
            if p.inout {
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr: format!("%{}", p.name),
                        ty: p.ty.clone(),
                    },
                );
            } else {
                let ptr = self.emit_box(&p.ty, &format!("%{}", p.name), out);
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr,
                        ty: p.ty.clone(),
                    },
                );
            }
        }
        let terminated = self.emit_block(&m.body, out, &m.return_type, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            if m.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                writeln!(
                    out,
                    "  ret {} {}",
                    llvm_type(&m.return_type),
                    default_value(&m.return_type)
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_init(
        &mut self,
        s: &TypedStruct,
        init: &TypedInit,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.reset_function_state();
        let mut params = vec![format!("%struct.{}* %self", s.name)];
        for p in &init.params {
            if p.inout {
                params.push(format!("{}* %{}", llvm_type(&p.ty), p.name));
            } else {
                params.push(format!("{} %{}", llvm_type(&p.ty), p.name));
            }
        }
        writeln!(
            out,
            "define internal void @__velo_init_{}({}) {{",
            s.name,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        self.declare(
            "self".to_string(),
            VarInfo {
                ptr: "%self".into(),
                ty: Type::Named(s.name.clone(), Vec::new()),
            },
        );
        for p in &init.params {
            if p.inout {
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr: format!("%{}", p.name),
                        ty: p.ty.clone(),
                    },
                );
            } else {
                let ptr = self.emit_box(&p.ty, &format!("%{}", p.name), out);
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr,
                        ty: p.ty.clone(),
                    },
                );
            }
        }
        let terminated = self.emit_block(&init.body, out, &Type::Void, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            writeln!(out, "  ret void").unwrap();
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_enum_method(
        &mut self,
        e: &TypedEnum,
        m: &TypedMethod,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.reset_function_state();
        let mut params = vec![format!("%enum.{}* %self", e.name)];
        for p in &m.params {
            if p.inout {
                params.push(format!("{}* %{}", llvm_type(&p.ty), p.name));
            } else {
                params.push(format!("{} %{}", llvm_type(&p.ty), p.name));
            }
        }
        writeln!(
            out,
            "define internal {} @{}_{}({}) {{",
            llvm_type(&m.return_type),
            e.name,
            m.name,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        self.declare(
            "self".to_string(),
            VarInfo {
                ptr: "%self".into(),
                ty: Type::Enum(e.name.clone()),
            },
        );
        for p in &m.params {
            if p.inout {
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr: format!("%{}", p.name),
                        ty: p.ty.clone(),
                    },
                );
            } else {
                let ptr = self.emit_box(&p.ty, &format!("%{}", p.name), out);
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr,
                        ty: p.ty.clone(),
                    },
                );
            }
        }
        let terminated = self.emit_block(&m.body, out, &m.return_type, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            if m.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                writeln!(
                    out,
                    "  ret {} {}",
                    llvm_type(&m.return_type),
                    default_value(&m.return_type)
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_class_method(
        &mut self,
        c: &TypedClass,
        m: &TypedMethod,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.reset_function_state();
        let lty = format!("%class.{}", c.name);
        let mut params = vec!["i8* %selfraw".to_string()];
        for p in &m.params {
            if p.inout {
                params.push(format!("{}* %{}", llvm_type(&p.ty), p.name));
            } else {
                params.push(format!("{} %{}", llvm_type(&p.ty), p.name));
            }
        }
        writeln!(
            out,
            "define internal {} @{}_{}({}) {{",
            llvm_type(&m.return_type),
            c.name,
            m.name,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        let selfobj = self.fresh("%selfobj");
        writeln!(out, "  {} = bitcast i8* %selfraw to {}*", selfobj, lty).unwrap();
        let selfslot = self.fresh("%selfslot");
        writeln!(out, "  {} = alloca {}*", selfslot, lty).unwrap();
        writeln!(out, "  store {}* {}, {}** {}", lty, selfobj, lty, selfslot).unwrap();
        self.declare(
            "self".to_string(),
            VarInfo {
                ptr: selfslot,
                ty: Type::ClassRef(c.name.clone()),
            },
        );
        for p in &m.params {
            if p.inout {
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr: format!("%{}", p.name),
                        ty: p.ty.clone(),
                    },
                );
            } else {
                let ptr = self.emit_box(&p.ty, &format!("%{}", p.name), out);
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr,
                        ty: p.ty.clone(),
                    },
                );
            }
        }
        let terminated = self.emit_block(&m.body, out, &m.return_type, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            if m.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                writeln!(
                    out,
                    "  ret {} {}",
                    llvm_type(&m.return_type),
                    default_value(&m.return_type)
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_class_init(
        &mut self,
        c: &TypedClass,
        init: &TypedInit,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.reset_function_state();
        let lty = format!("%class.{}", c.name);
        let mut params = vec![format!("{}* %self", lty)];
        for p in &init.params {
            if p.inout {
                params.push(format!("{}* %{}", llvm_type(&p.ty), p.name));
            } else {
                params.push(format!("{} %{}", llvm_type(&p.ty), p.name));
            }
        }
        writeln!(
            out,
            "define internal void @__velo_init_{}({}) {{",
            c.name,
            params.join(", ")
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        let selfslot = self.fresh("%selfslot");
        writeln!(out, "  {} = alloca {}*", selfslot, lty).unwrap();
        writeln!(out, "  store {}* %self, {}** {}", lty, lty, selfslot).unwrap();
        self.declare(
            "self".to_string(),
            VarInfo {
                ptr: selfslot,
                ty: Type::ClassRef(c.name.clone()),
            },
        );
        for p in &init.params {
            if p.inout {
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr: format!("%{}", p.name),
                        ty: p.ty.clone(),
                    },
                );
            } else {
                let ptr = self.emit_box(&p.ty, &format!("%{}", p.name), out);
                self.declare(
                    p.name.clone(),
                    VarInfo {
                        ptr,
                        ty: p.ty.clone(),
                    },
                );
            }
        }
        let terminated = self.emit_block(&init.body, out, &Type::Void, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            writeln!(out, "  ret void").unwrap();
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_class_deinit(
        &mut self,
        c: &TypedClass,
        deinit: &TypedDeinit,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        self.reset_function_state();
        let lty = format!("%class.{}", c.name);
        writeln!(
            out,
            "define internal void @__velo_deinit_{}({}* %self) {{",
            c.name, lty
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        let selfslot = self.fresh("%selfslot");
        writeln!(out, "  {} = alloca {}*", selfslot, lty).unwrap();
        writeln!(out, "  store {}* %self, {}** {}", lty, lty, selfslot).unwrap();
        self.declare(
            "self".to_string(),
            VarInfo {
                ptr: selfslot,
                ty: Type::ClassRef(c.name.clone()),
            },
        );
        let terminated = self.emit_block(&deinit.body, out, &Type::Void, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            writeln!(out, "  ret void").unwrap();
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    /// Emit the destructor for a class: run `deinit`, release owned fields, and
    /// (for the root class) free the object or leave a dead header for weak
    /// references. Subclasses chain to their parent destructor.
    fn emit_class_destroy(&mut self, c: &TypedClass, out: &mut String) -> Result<(), CodegenError> {
        let lty = format!("%class.{}", c.name);
        writeln!(out, "define internal void @__velo_destroy_{}(i8* %obj) {{", c.name).unwrap();
        writeln!(out, "entry:").unwrap();
        let selfp = self.fresh("%self");
        writeln!(out, "  {} = bitcast i8* %obj to {}*", selfp, lty).unwrap();

        if c.deinit.is_some() {
            writeln!(
                out,
                "  call void @__velo_deinit_{}({}* {})",
                c.name, lty, selfp
            )
            .unwrap();
        }

        for f in &c.fields {
            if f.storage != Storage::Strong {
                continue;
            }
            let idx = c
                .all_fields
                .iter()
                .position(|af| af.name == f.name)
                .unwrap_or(0);
            self.emit_release_owned_field(&lty, &selfp, idx, &f.ty, out)?;
        }

        if let Some(parent) = &c.superclass {
            writeln!(out, "  call void @__velo_destroy_{}(i8* %obj)", parent).unwrap();
            writeln!(out, "  ret void").unwrap();
        } else {
            let weakp = self.fresh("%weakptr");
            writeln!(
                out,
                "  {} = getelementptr {}, {}* {}, i32 0, i32 2",
                weakp, lty, lty, selfp
            )
            .unwrap();
            let weakv = self.fresh("%weakval");
            writeln!(out, "  {} = load i64, i64* {}", weakv, weakp).unwrap();
            let zero = self.fresh("%weakzero");
            writeln!(out, "  {} = icmp eq i64 {}, 0", zero, weakv).unwrap();
            let freel = self.fresh("freel");
            let deadl = self.fresh("deadl");
            writeln!(out, "  br i1 {}, label %{}, label %{}", zero, freel, deadl).unwrap();
            writeln!(out, "{}:", freel).unwrap();
            writeln!(out, "  call void @free(i8* %obj)").unwrap();
            writeln!(out, "  ret void").unwrap();
            writeln!(out, "{}:", deadl).unwrap();
            let metap = self.fresh("%metap");
            writeln!(out, "  {} = bitcast i8* %obj to i8**", metap).unwrap();
            writeln!(out, "  store i8* null, i8** {}", metap).unwrap();
            writeln!(out, "  ret void").unwrap();
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    /// Release a strong class-typed field stored at `index` in `lty`.
    fn emit_release_owned_field(
        &mut self,
        lty: &str,
        selfp: &str,
        index: usize,
        ty: &Type,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        match ty {
            Type::ClassRef(_) => {
                let fp = self.fresh("%fldp");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                    fp,
                    lty,
                    lty,
                    selfp,
                    index + 3
                )
                .unwrap();
                let fv = self.fresh("%fldv");
                writeln!(
                    out,
                    "  {} = load {}, {}* {}",
                    fv,
                    llvm_type(ty),
                    llvm_type(ty),
                    fp
                )
                .unwrap();
                let as_i8 = self.bitcast_to_i8(&fv, ty, out);
                writeln!(out, "  call void @velo_release(i8* {})", as_i8).unwrap();
            }
            Type::Optional(inner) if matches!(**inner, Type::ClassRef(_)) => {
                let fp = self.fresh("%fldp");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                    fp,
                    lty,
                    lty,
                    selfp,
                    index + 3
                )
                .unwrap();
                let oty = llvm_type(ty);
                let opt = self.fresh("%fldo");
                writeln!(out, "  {} = load {}, {}* {}", opt, oty, oty, fp).unwrap();
                let has = self.fresh("%fldh");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, oty, opt).unwrap();
                let val = self.fresh("%fldval");
                writeln!(out, "  {} = extractvalue {} {}, 1", val, oty, opt).unwrap();
                let vi8 = self.bitcast_to_i8(&val, inner, out);
                let sel = self.fresh("%fldsel");
                writeln!(out, "  {} = select i1 {}, i8* {}, i8* null", sel, has, vi8).unwrap();
                writeln!(out, "  call void @velo_release(i8* {})", sel).unwrap();
            }
            _ => {}
        }
        Ok(())
    }

    fn emit_witness(&mut self, conf: &Conformance, out: &mut String) -> Result<(), CodegenError> {
        let protocol = self
            .protocols
            .get(&conf.protocol_name)
            .cloned()
            .ok_or_else(|| {
                CodegenError::Message(format!("unknown protocol '{}'", conf.protocol_name))
            })?;
        let type_ident = conf.type_name.replace('.', "_");
        let proto_ident = conf.protocol_name.replace('.', "_");
        let assoc: HashMap<String, Type> = conf.associated.iter().cloned().collect();
        let concrete_self = Type::Named(conf.type_name.clone(), Vec::new());
        let mut entries = Vec::new();

        for (index, slot) in protocol.slots.iter().enumerate() {
            match slot {
                ProtocolSlot::Method { name, params, ret } => {
                    let params: Vec<Type> = params
                        .iter()
                        .map(|t| substitute_self_type(&substitute_type(t, &assoc), &concrete_self))
                        .collect();
                    let ret = substitute_self_type(&substitute_type(ret, &assoc), &concrete_self);
                    let thunk = format!("__velo_wit_{}_{}_m{}", type_ident, proto_ident, index);
                    let mut thunk_params = vec!["i8* %self".to_string()];
                    for (i, ty) in params.iter().enumerate() {
                        thunk_params.push(format!("{} %p{}", llvm_type(ty), i));
                    }
                    writeln!(
                        out,
                        "define internal {} @{}({}) {{",
                        llvm_type(&ret),
                        thunk,
                        thunk_params.join(", ")
                    )
                    .unwrap();
                    writeln!(out, "entry:").unwrap();
                    let mut call_args = Vec::new();
                    if conf.is_class {
                        call_args.push("i8* %self".to_string());
                    } else {
                        let selfty = format!("%struct.{}*", conf.type_name);
                        let obj = self.fresh("%witobj");
                        writeln!(out, "  {} = bitcast i8* %self to {}", obj, selfty).unwrap();
                        call_args.push(format!("{} {}", selfty, obj));
                    }
                    for (i, ty) in params.iter().enumerate() {
                        call_args.push(format!("{} %p{}", llvm_type(ty), i));
                    }
                    let (callee, concrete_ret) = if conf.is_class {
                        let (owner, method) = self
                            .find_class_method_owner(&conf.type_name, name)
                            .ok_or_else(|| {
                            CodegenError::Message(format!(
                                "class '{}' has no method '{}' for protocol '{}'",
                                conf.type_name, name, conf.protocol_name
                            ))
                        })?;
                        (format!("{}_{}", owner, method.name), method.return_type)
                    } else {
                        let ret = self
                            .structs
                            .get(&conf.type_name)
                            .and_then(|s| s.methods.iter().find(|m| m.name == *name))
                            .map(|m| m.return_type.clone())
                            .or_else(|| {
                                self.enums
                                    .get(&conf.type_name)
                                    .and_then(|e| e.methods.iter().find(|m| m.name == *name))
                                    .map(|m| m.return_type.clone())
                            })
                            .ok_or_else(|| {
                                CodegenError::Message(format!(
                                    "type '{}' has no method '{}' for protocol '{}'",
                                    conf.type_name, name, conf.protocol_name
                                ))
                            })?;
                        (format!("{}_{}", conf.type_name, name), ret)
                    };
                    if concrete_ret == Type::Void {
                        writeln!(out, "  call void @{}({})", callee, call_args.join(", ")).unwrap();
                        writeln!(out, "  ret void").unwrap();
                    } else {
                        let dst = self.fresh("%witret");
                        writeln!(
                            out,
                            "  {} = call {} @{}({})",
                            dst,
                            llvm_type(&concrete_ret),
                            callee,
                            call_args.join(", ")
                        )
                        .unwrap();
                        writeln!(out, "  ret {} {}", llvm_type(&ret), dst).unwrap();
                    }
                    writeln!(out, "}}").unwrap();
                    writeln!(out).unwrap();
                    let sig = closure_fn_type(&params, &ret);
                    entries.push(format!("i8* bitcast ({}* @{} to i8*)", sig, thunk));
                }
                ProtocolSlot::PropertyGet { name, ty } => {
                    let ty = substitute_self_type(&substitute_type(ty, &assoc), &concrete_self);
                    let thunk = format!("__velo_wit_{}_{}_g{}", type_ident, proto_ident, index);
                    writeln!(out, "define internal {} @{}(i8* %self) {{", llvm_type(&ty), thunk).unwrap();
                    writeln!(out, "entry:").unwrap();
                    let (lty, index_in_type, offset) = if conf.is_class {
                        let c = self.classes.get(&conf.type_name).ok_or_else(|| {
                            CodegenError::Message(format!("unknown class '{}'", conf.type_name))
                        })?;
                        let idx = c
                            .all_fields
                            .iter()
                            .position(|f| &f.name == name)
                            .ok_or_else(|| {
                                CodegenError::Message(format!(
                                    "class '{}' has no property '{}'",
                                    conf.type_name, name
                                ))
                            })?;
                        (format!("%class.{}", conf.type_name), idx, 3)
                    } else {
                        let s = self.structs.get(&conf.type_name).ok_or_else(|| {
                            CodegenError::Message(format!("unknown struct '{}'", conf.type_name))
                        })?;
                        let idx =
                            s.fields
                                .iter()
                                .position(|f| &f.name == name)
                                .ok_or_else(|| {
                                    CodegenError::Message(format!(
                                        "struct '{}' has no property '{}'",
                                        conf.type_name, name
                                    ))
                                })?;
                        (format!("%struct.{}", conf.type_name), idx, 0)
                    };
                    let obj = self.fresh("%witobj");
                    writeln!(out, "  {} = bitcast i8* %self to {}*", obj, lty).unwrap();
                    let field = self.fresh("%witfield");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field,
                        lty,
                        lty,
                        obj,
                        index_in_type + offset
                    )
                    .unwrap();
                    let value = self.fresh("%witval");
                    writeln!(
                        out,
                        "  {} = load {}, {}* {}",
                        value,
                        llvm_type(&ty),
                        llvm_type(&ty),
                        field
                    )
                    .unwrap();
                    writeln!(out, "  ret {} {}", llvm_type(&ty), value).unwrap();
                    writeln!(out, "}}").unwrap();
                    writeln!(out).unwrap();
                    entries.push(format!(
                        "i8* bitcast ({} (i8*)* @{} to i8*)",
                        llvm_type(&ty),
                        thunk
                    ));
                }
                ProtocolSlot::PropertySet { name, ty } => {
                    let ty = substitute_self_type(&substitute_type(ty, &assoc), &concrete_self);
                    let thunk = format!("__velo_wit_{}_{}_s{}", type_ident, proto_ident, index);
                    writeln!(
                        out,
                        "define internal void @{}(i8* %self, {} %value) {{",
                        thunk,
                        llvm_type(&ty)
                    )
                    .unwrap();
                    writeln!(out, "entry:").unwrap();
                    let (lty, index_in_type, offset) = if conf.is_class {
                        let c = self.classes.get(&conf.type_name).ok_or_else(|| {
                            CodegenError::Message(format!("unknown class '{}'", conf.type_name))
                        })?;
                        let idx = c
                            .all_fields
                            .iter()
                            .position(|f| &f.name == name)
                            .ok_or_else(|| {
                                CodegenError::Message(format!(
                                    "class '{}' has no property '{}'",
                                    conf.type_name, name
                                ))
                            })?;
                        (format!("%class.{}", conf.type_name), idx, 3)
                    } else {
                        let s = self.structs.get(&conf.type_name).ok_or_else(|| {
                            CodegenError::Message(format!("unknown struct '{}'", conf.type_name))
                        })?;
                        let idx =
                            s.fields
                                .iter()
                                .position(|f| &f.name == name)
                                .ok_or_else(|| {
                                    CodegenError::Message(format!(
                                        "struct '{}' has no property '{}'",
                                        conf.type_name, name
                                    ))
                                })?;
                        (format!("%struct.{}", conf.type_name), idx, 0)
                    };
                    let obj = self.fresh("%witobj");
                    writeln!(out, "  {} = bitcast i8* %self to {}*", obj, lty).unwrap();
                    let field = self.fresh("%witfield");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field,
                        lty,
                        lty,
                        obj,
                        index_in_type + offset
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "  store {} %value, {}* {}",
                        llvm_type(&ty),
                        llvm_type(&ty),
                        field
                    )
                    .unwrap();
                    writeln!(out, "  ret void").unwrap();
                    writeln!(out, "}}").unwrap();
                    writeln!(out).unwrap();
                    entries.push(format!(
                        "i8* bitcast (void (i8*, {})* @{} to i8*)",
                        llvm_type(&ty),
                        thunk
                    ));
                }
            }
        }

        writeln!(
            out,
            "@__velo_witness_{}_{} = internal global [{} x i8*] [{}]",
            type_ident,
            proto_ident,
            entries.len(),
            entries.join(", ")
        )
        .unwrap();
        writeln!(out).unwrap();
        Ok(())
    }

    fn emit_subscript(
        &mut self,
        owner_name: &str,
        is_class: bool,
        sub: &TypedSubscript,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        let self_ty = if is_class {
            format!("%class.{}", owner_name)
        } else {
            format!("%struct.{}", owner_name)
        };
        let self_var_ty = if is_class {
            Type::ClassRef(owner_name.to_string())
        } else {
            Type::Named(owner_name.to_string(), Vec::new())
        };

        // Getter.
        self.reset_function_state();
        writeln!(
            out,
            "define internal {} @{}_subscript_get({}* %self, {} %__index) {{",
            llvm_type(&sub.return_type),
            owner_name,
            self_ty,
            llvm_type(&sub.param.ty)
        )
        .unwrap();
        writeln!(out, "entry:").unwrap();
        self.declare_self_pointer(&self_ty, &self_var_ty, out, is_class);
        let index_ptr = self.emit_box(&sub.param.ty, "%__index", out);
        self.declare(
            sub.param.name.clone(),
            VarInfo {
                ptr: index_ptr,
                ty: sub.param.ty.clone(),
            },
        );
        let terminated = self.emit_block(&sub.get_body, out, &sub.return_type, false)?;
        if !terminated {
            self.emit_release_all_owned(out);
            if sub.return_type == Type::Void {
                writeln!(out, "  ret void").unwrap();
            } else {
                writeln!(
                    out,
                    "  ret {} {}",
                    llvm_type(&sub.return_type),
                    default_value(&sub.return_type)
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();
        writeln!(out).unwrap();

        if let Some(set_body) = &sub.set_body {
            self.reset_function_state();
            writeln!(
                out,
                "define internal void @{}_subscript_set({}* %self, {} %__index, {} %__new) {{",
                owner_name,
                self_ty,
                llvm_type(&sub.param.ty),
                llvm_type(&sub.return_type)
            )
            .unwrap();
            writeln!(out, "entry:").unwrap();
            self.declare_self_pointer(&self_ty, &self_var_ty, out, is_class);
            let index_ptr = self.emit_box(&sub.param.ty, "%__index", out);
            self.declare(
                sub.param.name.clone(),
                VarInfo {
                    ptr: index_ptr,
                    ty: sub.param.ty.clone(),
                },
            );
            let new_ptr = self.emit_box(&sub.return_type, "%__new", out);
            self.declare(
                "newValue".to_string(),
                VarInfo {
                    ptr: new_ptr,
                    ty: sub.return_type.clone(),
                },
            );
            let terminated = self.emit_block(set_body, out, &Type::Void, false)?;
            if !terminated {
                self.emit_release_all_owned(out);
                writeln!(out, "  ret void").unwrap();
            }
            writeln!(out, "}}").unwrap();
            writeln!(out).unwrap();
        }
        Ok(())
    }

    fn declare_self_pointer(
        &mut self,
        self_ty: &str,
        self_var_ty: &Type,
        out: &mut String,
        is_class: bool,
    ) {
        if is_class {
            let slot = self.fresh("%selfslot");
            writeln!(out, "  {} = alloca {}*", slot, self_ty).unwrap();
            writeln!(out, "  store {}* %self, {}** {}", self_ty, self_ty, slot).unwrap();
            self.declare(
                "self".to_string(),
                VarInfo {
                    ptr: slot,
                    ty: self_var_ty.clone(),
                },
            );
        } else {
            self.declare(
                "self".to_string(),
                VarInfo {
                    ptr: "%self".into(),
                    ty: self_var_ty.clone(),
                },
            );
        }
    }

    fn emit_block(
        &mut self,
        block: &TypedBlock,
        out: &mut String,
        ret_ty: &Type,
        is_main: bool,
    ) -> Result<bool, CodegenError> {
        let base = self.owned.len();
        self.scopes.push(HashMap::new());
        let result = self.emit_block_stmts(block, out, ret_ty, is_main);
        if matches!(&result, Ok(false)) {
            self.emit_release_since(base, out);
        }
        self.owned.truncate(base);
        self.scopes.pop();
        result
    }

    fn emit_block_stmts(
        &mut self,
        block: &TypedBlock,
        out: &mut String,
        ret_ty: &Type,
        is_main: bool,
    ) -> Result<bool, CodegenError> {
        let mut terminated = false;
        for s in &block.statements {
            if terminated {
                break;
            }
            terminated = self.emit_stmt(s, out, ret_ty, is_main)?;
        }
        Ok(terminated)
    }

    fn emit_stmt(
        &mut self,
        stmt: &TypedStmt,
        out: &mut String,
        ret_ty: &Type,
        is_main: bool,
    ) -> Result<bool, CodegenError> {
        match stmt {
            TypedStmt::VarDecl {
                name,
                ty,
                init,
                storage,
                ..
            } => {
                let owned = self.expr_owned(init);
                let val = self.emit_expr(init, out)?;
                let ptr = match storage {
                    Storage::Strong => {
                        if is_managed(ty) && !owned {
                            self.emit_retain_class(ty, &val, out);
                        }
                        let ptr = self.emit_box(ty, &val, out);
                        if is_managed(ty) {
                            self.owned.push((ptr.clone(), ty.clone()));
                        }
                        ptr
                    }
                    Storage::Weak => {
                        if let Type::Optional(inner) = ty {
                            if is_class_type(inner) {
                                let inner_ty = llvm_type(inner);
                                let agg = llvm_type(ty);
                                let p = self.fresh("%weakinitptr");
                                writeln!(out, "  {} = extractvalue {} {}, 1", p, agg, val).unwrap();
                                let as_i8 = self.bitcast_to_i8(&p, inner, out);
                                writeln!(out, "  call i8* @velo_weak_init(i8* {})", as_i8).unwrap();
                            }
                        }
                        let ptr = self.emit_box(ty, &val, out);
                        self.weak_cells.push(ptr.clone());
                        ptr
                    }
                    Storage::Unowned => {
                        let ptr = self.emit_box(ty, &val, out);
                        self.unowned_cells.push(ptr.clone());
                        ptr
                    }
                };
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr,
                        ty: ty.clone(),
                    },
                );
                Ok(false)
            }
            TypedStmt::TupleDecl {
                names, types, init, ..
            } => {
                let val = self.emit_expr(init, out)?;
                let agg_ty = llvm_type(&init.ty);
                for (i, (name, elem_ty)) in names.iter().zip(types.iter()).enumerate() {
                    let elem = self.fresh("%tup");
                    writeln!(out, "  {} = extractvalue {} {}, {}", elem, agg_ty, val, i).unwrap();
                    let ptr = self.emit_box(elem_ty, &elem, out);
                    self.declare(
                        name.clone(),
                        VarInfo {
                            ptr,
                            ty: elem_ty.clone(),
                        },
                    );
                }
                Ok(false)
            }
            TypedStmt::Assign { name, value, .. } => {
                let owned = self.expr_owned(value);
                let val = self.emit_expr(value, out)?;
                let (var_ptr, var_ty) = self
                    .lookup(name)
                    .map(|var| (var.ptr.clone(), var.ty.clone()))
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {name}")))?;
                let lty = llvm_type(&var_ty);
                if self.weak_cells.iter().any(|c| c == &var_ptr) {
                    if let Type::Optional(inner) = &var_ty {
                        if is_class_type(inner) {
                            let old = self.fresh("%oldweak");
                            writeln!(out, "  {} = load {}, {}* {}", old, lty, lty, var_ptr)
                                .unwrap();
                            let old_ptr = self.fresh("%oldweakptr");
                            writeln!(out, "  {} = extractvalue {} {}, 1", old_ptr, lty, old)
                                .unwrap();
                            let old_i8 = self.bitcast_to_i8(&old_ptr, inner, out);
                            writeln!(out, "  call void @velo_weak_release(i8* {})", old_i8)
                                .unwrap();
                            let new_ptr = self.fresh("%newweakptr");
                            writeln!(out, "  {} = extractvalue {} {}, 1", new_ptr, lty, val)
                                .unwrap();
                            let new_i8 = self.bitcast_to_i8(&new_ptr, inner, out);
                            writeln!(out, "  call i8* @velo_weak_init(i8* {})", new_i8).unwrap();
                        }
                    }
                } else if self.unowned_cells.iter().any(|c| c == &var_ptr) {
                    // Unowned locals borrow their referent; no retain/release.
                } else if is_managed(&var_ty) {
                    if !owned {
                        self.emit_retain_class(&var_ty, &val, out);
                    }
                    let old = self.fresh("%oldval");
                    writeln!(out, "  {} = load {}, {}* {}", old, lty, lty, var_ptr).unwrap();
                    self.emit_release_class(&var_ty, &old, out);
                }
                writeln!(out, "  store {} {}, {}* {}", lty, val, lty, var_ptr).unwrap();
                Ok(false)
            }
            TypedStmt::FieldAssign {
                base,
                struct_name,
                index,
                is_class,
                value,
                ..
            } => {
                let owned = self.expr_owned(value);
                let val = self.emit_expr(value, out)?;
                let var_ptr = self
                    .lookup(base)
                    .map(|var| var.ptr.clone())
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {base}")))?;
                if *is_class {
                    let c = self.classes.get(struct_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown class {struct_name}"))
                    })?;
                    let field_ty =
                        c.all_fields
                            .get(*index)
                            .map(|f| f.ty.clone())
                            .ok_or_else(|| {
                                CodegenError::Message(format!(
                                    "class '{}' has no field index {}",
                                    struct_name, index
                                ))
                            })?;
                    let ptr_ty = format!("%class.{}*", c.name);
                    let obj = self.fresh("%obj");
                    writeln!(out, "  {} = load {}, {}* {}", obj, ptr_ty, ptr_ty, var_ptr).unwrap();
                    let lty = format!("%class.{}", c.name);
                    let field_ptr = self.fresh("%fieldptr");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field_ptr,
                        lty,
                        lty,
                        obj,
                        index + 3
                    )
                    .unwrap();
                    let storage = c
                        .all_fields
                        .get(*index)
                        .map(|f| f.storage)
                        .unwrap_or(Storage::Strong);
                    self.store_field_value(storage, &field_ty, &field_ptr, &val, owned, out);
                    Ok(false)
                } else {
                    let field_ty = self
                        .structs
                        .get(struct_name)
                        .and_then(|s| s.fields.get(*index))
                        .map(|f| f.ty.clone())
                        .ok_or_else(|| {
                            CodegenError::Message(format!(
                                "struct '{}' has no field index {}",
                                struct_name, index
                            ))
                        })?;
                    let lty = llvm_type(&Type::Named(struct_name.clone(), Vec::new()));
                    let field_ptr = self.fresh("%fieldptr");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field_ptr, lty, lty, var_ptr, index
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "  store {} {}, {}* {}",
                        llvm_type(&field_ty),
                        val,
                        llvm_type(&field_ty),
                        field_ptr
                    )
                    .unwrap();
                    Ok(false)
                }
            }
            TypedStmt::IndexAssign {
                base,
                base_ty,
                index,
                value,
                ..
            } => {
                let var = self
                    .lookup(base)
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {base}")))?;
                let idx = self.emit_expr(index, out)?;
                let val = self.emit_index_assignment_value(&idx, value, out)?;
                match base_ty {
                    Type::Array(elem) => {
                        if is_managed(elem) {
                            self.emit_retain_class(elem, &val, out);
                        }
                        let elem_ptr = self.fresh("%lsptr");
                        writeln!(
                            out,
                            "  {} = call i8* @velo_list_at(%velo_list* {}, i64 {})",
                            elem_ptr, var.ptr, idx
                        )
                        .unwrap();
                        let typed = self.fresh("%lelem");
                        let elty = llvm_type(elem);
                        writeln!(out, "  {} = bitcast i8* {} to {}*", typed, elem_ptr, elty)
                            .unwrap();
                        writeln!(out, "  store {} {}, {}* {}", elty, val, elty, typed).unwrap();
                    }
                    Type::Dictionary(key, val_ty) => {
                        if is_managed(val_ty) {
                            self.emit_retain_class(val_ty, &val, out);
                        }
                        let key_ptr = self.store_temp_value(key, &idx, out);
                        let val_ptr = self.store_temp_value(val_ty, &val, out);
                        let key_size = self.emit_sizeof(key, out);
                        let val_size = self.emit_sizeof(val_ty, out);
                        let kind = self.key_kind_for(key, out)?;
                        writeln!(
                            out,
                            "  call void @velo_map_set(%velo_map* {}, i8* {}, i8* {}, i64 {}, i64 {}, i32 {})",
                            var.ptr, key_ptr, val_ptr, key_size, val_size, kind
                        )
                        .unwrap();
                    }
                    other => {
                        return Err(CodegenError::Message(format!(
                            "type '{}' does not support subscript assignment",
                            other
                        )));
                    }
                }
                Ok(false)
            }
            TypedStmt::ObjectIndexAssign {
                base,
                container,
                is_class,
                index,
                value,
                ..
            } => {
                let var = self
                    .lookup(base)
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {base}")))?;
                let idx = self.emit_expr(index, out)?;
                let val = self.emit_index_assignment_value(&idx, value, out)?;
                let self_ptr = if *is_class {
                    let ptr_ty = format!("%class.{}*", container);
                    let obj = self.fresh("%obj");
                    writeln!(out, "  {} = load {}, {}* {}", obj, ptr_ty, ptr_ty, var.ptr).unwrap();
                    obj
                } else {
                    var.ptr
                };
                writeln!(
                    out,
                    "  call void @{}_subscript_set({}* {}, {} {}, {} {})",
                    container,
                    if *is_class {
                        format!("%class.{}", container)
                    } else {
                        format!("%struct.{}", container)
                    },
                    self_ptr,
                    llvm_type(&index.ty),
                    idx,
                    llvm_type(&value.ty),
                    val
                )
                .unwrap();
                Ok(false)
            }
            TypedStmt::ProtocolPropertySet {
                base, slot, value, ..
            } => {
                let var = self
                    .lookup(base)
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {base}")))?;
                let base_val = self.fresh("%pbase");
                writeln!(
                    out,
                    "  {} = load %velo_proto, %velo_proto* {}",
                    base_val, var.ptr
                )
                .unwrap();
                let data = self.fresh("%pdata");
                writeln!(out, "  {} = extractvalue %velo_proto {}, 0", data, base_val).unwrap();
                let witness = self.fresh("%pwitness");
                writeln!(
                    out,
                    "  {} = extractvalue %velo_proto {}, 1",
                    witness, base_val
                )
                .unwrap();
                let slots = self.fresh("%pslots");
                writeln!(out, "  {} = bitcast i8* {} to i8**", slots, witness).unwrap();
                let slot_ptr = self.fresh("%pslot");
                writeln!(
                    out,
                    "  {} = getelementptr i8*, i8** {}, i64 {}",
                    slot_ptr, slots, slot
                )
                .unwrap();
                let fnptr = self.fresh("%pfn");
                writeln!(out, "  {} = load i8*, i8** {}", fnptr, slot_ptr).unwrap();
                let sig = format!("void (i8*, {})", llvm_type(&value.ty));
                let target = self.fresh("%ptarget");
                writeln!(out, "  {} = bitcast i8* {} to {}*", target, fnptr, sig).unwrap();
                let val = self.emit_expr(value, out)?;
                writeln!(
                    out,
                    "  call void {}(i8* {}, {} {})",
                    target,
                    data,
                    llvm_type(&value.ty),
                    val
                )
                .unwrap();
                Ok(false)
            }
            TypedStmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let cond_val = self.emit_expr(cond, out)?;
                let id = self.if_count;
                self.if_count += 1;
                let then_l = format!("then{id}");
                let else_l = format!("else{id}");
                let end_l = format!("ifend{id}");
                let else_target = if else_block.is_some() {
                    &else_l
                } else {
                    &end_l
                };
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    cond_val, then_l, else_target
                )
                .unwrap();

                writeln!(out, "{}:", then_l).unwrap();
                let then_term = self.emit_block(then_block, out, ret_ty, is_main)?;
                if !then_term {
                    writeln!(out, "  br label %{}", end_l).unwrap();
                }

                let else_term = if let Some(eb) = else_block {
                    writeln!(out, "{}:", else_l).unwrap();
                    let t = self.emit_block(eb, out, ret_ty, is_main)?;
                    if !t {
                        writeln!(out, "  br label %{}", end_l).unwrap();
                    }
                    t
                } else {
                    false
                };

                if !(then_term && else_term) {
                    writeln!(out, "{}:", end_l).unwrap();
                    Ok(false)
                } else {
                    Ok(true)
                }
            }
            TypedStmt::IfLet {
                name,
                ty,
                value,
                then_block,
                else_block,
                ..
            } => {
                let opt = self.emit_expr(value, out)?;
                let opt_ty = llvm_type(&value.ty);
                let has = self.fresh("%has");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, opt_ty, opt).unwrap();

                let id = self.if_count;
                self.if_count += 1;
                let some_l = format!("some{id}");
                let none_l = format!("none{id}");
                let end_l = format!("ifletend{id}");
                let none_target = if else_block.is_some() {
                    &none_l
                } else {
                    &end_l
                };
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    has, some_l, none_target
                )
                .unwrap();

                writeln!(out, "{}:", some_l).unwrap();
                let payload = self.fresh("%some");
                writeln!(out, "  {} = extractvalue {} {}, 1", payload, opt_ty, opt).unwrap();
                let ptr = self.emit_box(ty, &payload, out);

                self.scopes.push(HashMap::new());
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr,
                        ty: ty.clone(),
                    },
                );
                let then_term = self.emit_block_stmts(then_block, out, ret_ty, is_main)?;
                self.scopes.pop();
                if !then_term {
                    writeln!(out, "  br label %{}", end_l).unwrap();
                }

                let else_term = if let Some(eb) = else_block {
                    writeln!(out, "{}:", none_l).unwrap();
                    let t = self.emit_block(eb, out, ret_ty, is_main)?;
                    if !t {
                        writeln!(out, "  br label %{}", end_l).unwrap();
                    }
                    t
                } else {
                    false
                };

                if !(then_term && else_term) {
                    writeln!(out, "{}:", end_l).unwrap();
                    Ok(false)
                } else {
                    Ok(true)
                }
            }
            TypedStmt::While {
                label, cond, body, ..
            } => {
                let id = self.loop_count;
                self.loop_count += 1;
                let cond_l = format!("loopcond{id}");
                let body_l = format!("loopbody{id}");
                let end_l = format!("loopend{id}");
                writeln!(out, "  br label %{}", cond_l).unwrap();
                writeln!(out, "{}:", cond_l).unwrap();
                let cond_val = self.emit_expr(cond, out)?;
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    cond_val, body_l, end_l
                )
                .unwrap();
                writeln!(out, "{}:", body_l).unwrap();
                self.control_stack.push(ControlFrame {
                    label: label.clone(),
                    break_target: end_l.clone(),
                    continue_target: Some(cond_l.clone()),
                });
                self.loop_bases.push(self.owned.len());
                let body_term = self.emit_block(body, out, ret_ty, is_main);
                self.loop_bases.pop();
                self.control_stack.pop();
                let body_term = body_term?;
                if !body_term {
                    writeln!(out, "  br label %{}", cond_l).unwrap();
                }
                writeln!(out, "{}:", end_l).unwrap();
                Ok(false)
            }
            TypedStmt::RepeatWhile {
                label, body, cond, ..
            } => {
                let id = self.loop_count;
                self.loop_count += 1;
                let body_l = format!("repeatbody{id}");
                let cond_l = format!("repeatcond{id}");
                let end_l = format!("repeatend{id}");
                writeln!(out, "  br label %{}", body_l).unwrap();
                writeln!(out, "{}:", body_l).unwrap();
                self.control_stack.push(ControlFrame {
                    label: label.clone(),
                    break_target: end_l.clone(),
                    continue_target: Some(cond_l.clone()),
                });
                self.loop_bases.push(self.owned.len());
                let body_term = self.emit_block(body, out, ret_ty, is_main);
                self.loop_bases.pop();
                self.control_stack.pop();
                let body_term = body_term?;
                if !body_term {
                    writeln!(out, "  br label %{}", cond_l).unwrap();
                }
                writeln!(out, "{}:", cond_l).unwrap();
                let cond_val = self.emit_expr(cond, out)?;
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    cond_val, body_l, end_l
                )
                .unwrap();
                writeln!(out, "{}:", end_l).unwrap();
                Ok(false)
            }
            TypedStmt::ForIn {
                label,
                bindings,
                binding_tys,
                iterable,
                body,
                ..
            } => {
                if matches!(iterable.ty, Type::Dictionary(_, _)) {
                    return self.emit_map_for_in(
                        label,
                        bindings,
                        binding_tys,
                        iterable,
                        body,
                        ret_ty,
                        is_main,
                        out,
                    );
                }
                if matches!(iterable.ty, Type::String) {
                    return self.emit_string_for_in(
                        label,
                        bindings,
                        binding_tys,
                        iterable,
                        body,
                        ret_ty,
                        is_main,
                        out,
                    );
                }

                let name = bindings.first().ok_or_else(|| {
                    CodegenError::Message("for-in requires a loop variable".into())
                })?;
                let ty = binding_tys.first().ok_or_else(|| {
                    CodegenError::Message("for-in is missing a binding type".into())
                })?;
                let id = self.loop_count;
                self.loop_count += 1;
                let cond_l = format!("forcond{id}");
                let body_l = format!("forbody{id}");
                let inc_l = format!("forinc{id}");
                let end_l = format!("forend{id}");

                let ptr = self.emit_box(ty, &default_value(ty), out);

                let is_list = matches!(iterable.ty, Type::Array(_));

                // `current` holds the loop cursor (an integer index in both
                // cases). For ranges it is the element itself; for lists it is
                // the position used to fetch the next element.
                let current_ptr = self.fresh("%forcur_ptr");
                writeln!(out, "  {} = alloca i64", current_ptr).unwrap();

                let limit = if is_list {
                    let list = self.emit_expr(iterable, out)?;
                    let listp = self.fresh("%forlist");
                    writeln!(out, "  {} = alloca %velo_list", listp).unwrap();
                    writeln!(out, "  store %velo_list {}, %velo_list* {}", list, listp).unwrap();
                    writeln!(out, "  store i64 0, i64* {}", current_ptr).unwrap();
                    Some(listp)
                } else {
                    let range = self.emit_expr(iterable, out)?;
                    let range_ty = llvm_type(&iterable.ty);
                    let start = self.fresh("%range_start");
                    writeln!(out, "  {} = extractvalue {} {}, 0", start, range_ty, range).unwrap();
                    let end = self.fresh("%range_end");
                    writeln!(out, "  {} = extractvalue {} {}, 1", end, range_ty, range).unwrap();
                    writeln!(out, "  store i64 {}, i64* {}", start, current_ptr).unwrap();
                    let limit_ptr = self.fresh("%forlimit");
                    writeln!(out, "  {} = alloca i64", limit_ptr).unwrap();
                    writeln!(out, "  store i64 {}, i64* {}", end, limit_ptr).unwrap();
                    Some(limit_ptr)
                };

                self.scopes.push(HashMap::new());
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr: ptr.clone(),
                        ty: ty.clone(),
                    },
                );

                writeln!(out, "  br label %{}", cond_l).unwrap();
                writeln!(out, "{}:", cond_l).unwrap();
                let current_val = self.fresh("%forcur");
                writeln!(out, "  {} = load i64, i64* {}", current_val, current_ptr).unwrap();
                let current = current_val;
                let in_range = self.fresh("%forin");
                let limit = limit.unwrap();
                if is_list {
                    let len = self.fresh("%forlen");
                    writeln!(
                        out,
                        "  {} = call i64 @velo_list_len(%velo_list* {})",
                        len, limit
                    )
                    .unwrap();
                    writeln!(out, "  {} = icmp slt i64 {}, {}", in_range, current, len).unwrap();
                } else {
                    let end = self.fresh("%forend");
                    writeln!(out, "  {} = load i64, i64* {}", end, limit).unwrap();
                    writeln!(out, "  {} = icmp slt i64 {}, {}", in_range, current, end).unwrap();
                }
                writeln!(
                    out,
                    "  br i1 {}, label %{}, label %{}",
                    in_range, body_l, end_l
                )
                .unwrap();

                writeln!(out, "{}:", body_l).unwrap();
                if is_list {
                    let elem_ty = match &iterable.ty {
                        Type::Array(elem) => elem.as_ref().clone(),
                        _ => unreachable!(),
                    };
                    let elem_ptr = self.fresh("%forptr");
                    writeln!(
                        out,
                        "  {} = call i8* @velo_list_at(%velo_list* {}, i64 {})",
                        elem_ptr, limit, current
                    )
                    .unwrap();
                    let typed = self.fresh("%forelem");
                    let elty = llvm_type(&elem_ty);
                    writeln!(out, "  {} = bitcast i8* {} to {}*", typed, elem_ptr, elty).unwrap();
                    let value = self.fresh("%forval");
                    writeln!(out, "  {} = load {}, {}* {}", value, elty, elty, typed).unwrap();
                    writeln!(out, "  store {} {}, {}* {}", elty, value, elty, ptr).unwrap();
                } else {
                    writeln!(out, "  store i64 {}, i64* {}", current, ptr).unwrap();
                }

                self.control_stack.push(ControlFrame {
                    label: label.clone(),
                    break_target: end_l.clone(),
                    continue_target: Some(inc_l.clone()),
                });
                self.loop_bases.push(self.owned.len());
                let body_term = self.emit_block(body, out, ret_ty, is_main);
                self.loop_bases.pop();
                self.control_stack.pop();
                let body_term = body_term?;
                if !body_term {
                    writeln!(out, "  br label %{}", inc_l).unwrap();
                }

                writeln!(out, "{}:", inc_l).unwrap();
                let next = self.fresh("%fornext");
                writeln!(out, "  {} = add i64 {}, 1", next, current).unwrap();
                writeln!(out, "  store i64 {}, i64* {}", next, current_ptr).unwrap();
                writeln!(out, "  br label %{}", cond_l).unwrap();

                writeln!(out, "{}:", end_l).unwrap();
                self.scopes.pop();
                Ok(false)
            }
            TypedStmt::Match {
                label,
                subject,
                arms,
                ..
            } => {
                let subject_val = self.emit_expr(subject, out)?;
                let subject_ty = subject.ty.clone();
                let id = self.match_count;
                self.match_count += 1;
                let end_l = format!("matchend{id}");
                let body_labels: Vec<String> = (0..arms.len())
                    .map(|i| format!("matcharm{id}_{i}"))
                    .collect();
                let check_labels: Vec<String> = (0..arms.len())
                    .map(|i| format!("matchcheck{id}_{i}"))
                    .collect();

                for (i, arm) in arms.iter().enumerate() {
                    let next = if i + 1 < arms.len() {
                        check_labels[i + 1].clone()
                    } else {
                        end_l.clone()
                    };
                    if i > 0 {
                        writeln!(out, "{}:", check_labels[i]).unwrap();
                    }
                    if arm.is_default {
                        writeln!(out, "  br label %{}", body_labels[i]).unwrap();
                        continue;
                    }

                    let mut conditions = Vec::new();
                    let mut always = false;
                    for pattern in &arm.patterns {
                        match self.emit_pattern_test(pattern, &subject_val, &subject_ty, out)? {
                            None => {
                                always = true;
                                break;
                            }
                            Some(cond) => conditions.push(cond),
                        }
                    }

                    if always {
                        writeln!(out, "  br label %{}", body_labels[i]).unwrap();
                    } else if conditions.is_empty() {
                        writeln!(out, "  br label %{}", next).unwrap();
                    } else {
                        let mut combined = conditions[0].clone();
                        for cond in &conditions[1..] {
                            let dst = self.fresh("%matchor");
                            writeln!(out, "  {} = or i1 {}, {}", dst, combined, cond).unwrap();
                            combined = dst;
                        }
                        writeln!(
                            out,
                            "  br i1 {}, label %{}, label %{}",
                            combined, body_labels[i], next
                        )
                        .unwrap();
                    }
                }

                for (i, arm) in arms.iter().enumerate() {
                    writeln!(out, "{}:", body_labels[i]).unwrap();
                    let fall_target = body_labels.get(i + 1).cloned();
                    self.fallthrough_stack.push(fall_target);
                    self.control_stack.push(ControlFrame {
                        label: label.clone(),
                        break_target: end_l.clone(),
                        continue_target: None,
                    });
                    self.scopes.push(HashMap::new());
                    for pattern in &arm.patterns {
                        self.emit_enum_bindings(pattern, &subject_val, out)?;
                    }
                    let body_term = self.emit_block(&arm.body, out, ret_ty, is_main);
                    self.scopes.pop();
                    self.control_stack.pop();
                    self.fallthrough_stack.pop();
                    let body_term = body_term?;
                    if !body_term {
                        writeln!(out, "  br label %{}", end_l).unwrap();
                    }
                }

                writeln!(out, "{}:", end_l).unwrap();
                Ok(false)
            }
            TypedStmt::Break { label, .. } => {
                let target = self.resolve_break(label)?;
                if let Some(base) = self.loop_bases.last().copied() {
                    self.emit_release_since(base, out);
                }
                writeln!(out, "  br label %{}", target).unwrap();
                Ok(true)
            }
            TypedStmt::Continue { label, .. } => {
                let target = self.resolve_continue(label)?;
                if let Some(base) = self.loop_bases.last().copied() {
                    self.emit_release_since(base, out);
                }
                writeln!(out, "  br label %{}", target).unwrap();
                Ok(true)
            }
            TypedStmt::Fallthrough(span) => {
                let target = self
                    .fallthrough_stack
                    .last()
                    .cloned()
                    .flatten()
                    .ok_or_else(|| {
                        CodegenError::Message(format!(
                            "line {}: 'fallthrough' cannot be used in the last match arm",
                            span.line
                        ))
                    })?;
                writeln!(out, "  br label %{}", target).unwrap();
                Ok(true)
            }
            TypedStmt::Show { value, .. } => {
                let owned = self.expr_owned(value);
                let val = self.emit_expr(value, out)?;
                self.emit_show(&value.ty, &val, out)?;
                if owned && is_managed(&value.ty) {
                    self.emit_release_class(&value.ty, &val, out);
                }
                Ok(false)
            }
            TypedStmt::Return { value, .. } => {
                if let Some(v) = value {
                    let owned = self.expr_owned(v);
                    let val = self.emit_expr(v, out)?;
                    if is_main && ret_ty == &Type::Int {
                        self.emit_release_all_owned(out);
                        let trunc = self.fresh("%r");
                        writeln!(out, "  {} = trunc i64 {} to i32", trunc, val).unwrap();
                        writeln!(out, "  ret i32 {}", trunc).unwrap();
                    } else {
                        if is_managed(ret_ty) && !owned {
                            self.emit_retain_class(ret_ty, &val, out);
                        }
                        self.emit_release_all_owned(out);
                        writeln!(out, "  ret {} {}", llvm_type(ret_ty), val).unwrap();
                    }
                } else if is_main {
                    self.emit_release_all_owned(out);
                    writeln!(out, "  ret i32 0").unwrap();
                } else {
                    self.emit_release_all_owned(out);
                    writeln!(out, "  ret void").unwrap();
                }
                Ok(true)
            }
            TypedStmt::Expr(e) => {
                let owned = self.expr_owned(e);
                let val = self.emit_expr(e, out)?;
                if owned && is_managed(&e.ty) {
                    self.emit_release_class(&e.ty, &val, out);
                }
                Ok(false)
            }
        }
    }

    fn emit_show(&mut self, ty: &Type, val: &str, out: &mut String) -> Result<(), CodegenError> {
        let text = self.emit_format_value(ty, val, out)?;
        writeln!(out, "  call void @velo_show_string(%velo_string {})", text).unwrap();
        Ok(())
    }

    /// Convert a value of any printable type into a `%velo_string` SSA value.
    fn emit_format_value(
        &mut self,
        ty: &Type,
        val: &str,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        match ty {
            Type::Enum(name) => {
                let e = self
                    .enums
                    .get(name)
                    .cloned()
                    .ok_or_else(|| CodegenError::Message(format!("unknown enum {name}")))?;
                let agg = llvm_type(ty);
                let tag = self.fresh("%enumtag");
                writeln!(out, "  {} = extractvalue {} {}, 0", tag, agg, val).unwrap();
                let slot = self.fresh("%enumstr");
                writeln!(out, "  {} = alloca %velo_string", slot).unwrap();
                writeln!(
                    out,
                    "  store %velo_string zeroinitializer, %velo_string* {}",
                    slot
                )
                .unwrap();
                let id = self.if_count;
                self.if_count += 1;
                let end_l = format!("enumstrend{id}");
                for (i, case) in e.cases.iter().enumerate() {
                    let case_l = format!("enumstrcase{id}_{i}");
                    let next_l = if i + 1 == e.cases.len() {
                        format!("enumstrnone{id}")
                    } else {
                        format!("enumstrnext{id}_{i}")
                    };
                    let cond = self.fresh("%enumcase");
                    writeln!(out, "  {} = icmp eq i32 {}, {}", cond, tag, case.tag).unwrap();
                    writeln!(
                        out,
                        "  br i1 {}, label %{}, label %{}",
                        cond, case_l, next_l
                    )
                    .unwrap();
                    writeln!(out, "{}:", case_l).unwrap();
                    let text = self.emit_string_const(&case.name, out)?;
                    writeln!(out, "  store %velo_string {}, %velo_string* {}", text, slot).unwrap();
                    writeln!(out, "  br label %{}", end_l).unwrap();
                    writeln!(out, "{}:", next_l).unwrap();
                }
                let unknown = self.emit_string_const("?", out)?;
                writeln!(
                    out,
                    "  store %velo_string {}, %velo_string* {}",
                    unknown, slot
                )
                .unwrap();
                writeln!(out, "  br label %{}", end_l).unwrap();
                writeln!(out, "{}:", end_l).unwrap();
                let dst = self.fresh("%enumstrval");
                writeln!(out, "  {} = load %velo_string, %velo_string* {}", dst, slot).unwrap();
                Ok(dst)
            }
            Type::String => Ok(val.to_string()),
            Type::Bool => {
                let dst = self.fresh("%fs");
                writeln!(
                    out,
                    "  {} = call %velo_string @velo_to_string_bool(i1 {})",
                    dst, val
                )
                .unwrap();
                Ok(dst)
            }
            Type::Character => {
                let dst = self.fresh("%fs");
                writeln!(
                    out,
                    "  {} = call %velo_string @velo_to_string_char(i32 {})",
                    dst, val
                )
                .unwrap();
                Ok(dst)
            }
            Type::Double => {
                let dst = self.fresh("%fs");
                writeln!(
                    out,
                    "  {} = call %velo_string @velo_to_string_double(double {})",
                    dst, val
                )
                .unwrap();
                Ok(dst)
            }
            Type::Float => {
                let dst = self.fresh("%fs");
                writeln!(
                    out,
                    "  {} = call %velo_string @velo_to_string_float(float {})",
                    dst, val
                )
                .unwrap();
                Ok(dst)
            }
            other if other.is_integer() => {
                let (bits, signed) = other.integer_info().unwrap();
                let lty = llvm_type(other);
                let wide = if bits < 64 {
                    let dst = self.fresh("%fx");
                    let inst = if signed { "sext" } else { "zext" };
                    writeln!(out, "  {} = {} {} {} to i64", dst, inst, lty, val).unwrap();
                    dst
                } else {
                    val.to_string()
                };
                let dst = self.fresh("%fs");
                let fname = if signed {
                    "velo_to_string_int"
                } else {
                    "velo_to_string_uint"
                };
                writeln!(
                    out,
                    "  {} = call %velo_string @{}(i64 {})",
                    dst, fname, wide
                )
                .unwrap();
                Ok(dst)
            }
            Type::Optional(inner) => {
                let agg = llvm_type(ty);
                let has = self.fresh("%has");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, val).unwrap();
                let payload = self.fresh("%val");
                writeln!(out, "  {} = extractvalue {} {}, 1", payload, agg, val).unwrap();

                let id = self.if_count;
                self.if_count += 1;
                let some_l = format!("fmtsome{id}");
                let none_l = format!("fmtnone{id}");
                let end_l = format!("fmtend{id}");
                let slot = self.fresh("%fmtslot");
                writeln!(out, "  {} = alloca %velo_string", slot).unwrap();
                writeln!(out, "  br i1 {}, label %{}, label %{}", has, some_l, none_l).unwrap();
                writeln!(out, "{}:", some_l).unwrap();
                let some_val = self.emit_format_value(inner, &payload, out)?;
                writeln!(
                    out,
                    "  store %velo_string {}, %velo_string* {}",
                    some_val, slot
                )
                .unwrap();
                writeln!(out, "  br label %{}", end_l).unwrap();
                writeln!(out, "{}:", none_l).unwrap();
                let none_val = self.emit_string_const("nil", out)?;
                writeln!(
                    out,
                    "  store %velo_string {}, %velo_string* {}",
                    none_val, slot
                )
                .unwrap();
                writeln!(out, "  br label %{}", end_l).unwrap();
                writeln!(out, "{}:", end_l).unwrap();
                let dst = self.fresh("%fmtopt");
                writeln!(out, "  {} = load %velo_string, %velo_string* {}", dst, slot).unwrap();
                Ok(dst)
            }
            Type::Tuple(items) => {
                let mut acc = self.emit_string_const("(", out)?;
                for (i, item) in items.iter().enumerate() {
                    let agg = llvm_type(ty);
                    let elem = self.fresh("%tup");
                    writeln!(out, "  {} = extractvalue {} {}, {}", elem, agg, val, i).unwrap();
                    if i > 0 {
                        let sep = self.emit_string_const(", ", out)?;
                        acc = self.emit_concat(&acc, &sep, out);
                    }
                    let text = self.emit_format_value(item, &elem, out)?;
                    acc = self.emit_concat(&acc, &text, out);
                }
                let close = self.emit_string_const(")", out)?;
                Ok(self.emit_concat(&acc, &close, out))
            }
            Type::Named(name, _) => {
                let s = self
                    .structs
                    .get(name)
                    .cloned()
                    .ok_or_else(|| CodegenError::Message(format!("unknown struct {name}")))?;
                let agg = llvm_type(ty);
                let mut acc = self.emit_string_const(&format!("{}(", name), out)?;
                for (i, field) in s.fields.iter().enumerate() {
                    if i > 0 {
                        let sep = self.emit_string_const(", ", out)?;
                        acc = self.emit_concat(&acc, &sep, out);
                    }
                    let label = self.emit_string_const(&format!("{}: ", field.name), out)?;
                    acc = self.emit_concat(&acc, &label, out);
                    let elem = self.fresh("%sf");
                    writeln!(out, "  {} = extractvalue {} {}, {}", elem, agg, val, i).unwrap();
                    let text = self.emit_format_value(&field.ty, &elem, out)?;
                    acc = self.emit_concat(&acc, &text, out);
                }
                let close = self.emit_string_const(")", out)?;
                Ok(self.emit_concat(&acc, &close, out))
            }
            Type::ClassRef(name) => {
                let c = self
                    .classes
                    .get(name)
                    .cloned()
                    .ok_or_else(|| CodegenError::Message(format!("unknown class {name}")))?;
                let cty = format!("%class.{}", c.name);
                let mut acc = self.emit_string_const(&format!("{}(", name), out)?;
                for (i, field) in c.all_fields.iter().enumerate() {
                    if i > 0 {
                        let sep = self.emit_string_const(", ", out)?;
                        acc = self.emit_concat(&acc, &sep, out);
                    }
                    let label = self.emit_string_const(&format!("{}: ", field.name), out)?;
                    acc = self.emit_concat(&acc, &label, out);
                    let fptr = self.fresh("%clsf");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        fptr,
                        cty,
                        cty,
                        val,
                        i + 3
                    )
                    .unwrap();
                    let fval = self.fresh("%clsfv");
                    let fty = llvm_type(&field.ty);
                    writeln!(out, "  {} = load {}, {}* {}", fval, fty, fty, fptr).unwrap();
                    let stored = self.apply_field_load(field.storage, &field.ty, &fval, out);
                    let text = self.emit_format_value(&field.ty, &stored, out)?;
                    acc = self.emit_concat(&acc, &text, out);
                }
                let close = self.emit_string_const(")", out)?;
                Ok(self.emit_concat(&acc, &close, out))
            }
            Type::Array(elem) => self.emit_format_list(elem, val, out),
            Type::Dictionary(key, value) => self.emit_format_map(key, value, val, out),
            _ => Err(CodegenError::Message(format!(
                "show() does not support type '{}'",
                ty
            ))),
        }
    }

    fn emit_concat(&mut self, a: &str, b: &str, out: &mut String) -> String {
        let dst = self.fresh("%cat");
        writeln!(
            out,
            "  {} = call %velo_string @velo_string_concat(%velo_string {}, %velo_string {})",
            dst, a, b
        )
        .unwrap();
        dst
    }

    fn emit_format_list(
        &mut self,
        elem: &Type,
        val: &str,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let listp = self.fresh("%fmtlist");
        writeln!(out, "  {} = alloca %velo_list", listp).unwrap();
        writeln!(out, "  store %velo_list {}, %velo_list* {}", val, listp).unwrap();
        let acc = self.fresh("%fmtacc");
        writeln!(out, "  {} = alloca %velo_string", acc).unwrap();
        let open = self.emit_string_const("[", out)?;
        writeln!(out, "  store %velo_string {}, %velo_string* {}", open, acc).unwrap();
        let idx = self.fresh("%fmtidx");
        writeln!(out, "  {} = alloca i64", idx).unwrap();
        writeln!(out, "  store i64 0, i64* {}", idx).unwrap();

        let id = self.loop_count;
        self.loop_count += 1;
        let cond_l = format!("fmtlistcond{id}");
        let body_l = format!("fmtlistbody{id}");
        let end_l = format!("fmtlistend{id}");
        writeln!(out, "  br label %{}", cond_l).unwrap();
        writeln!(out, "{}:", cond_l).unwrap();
        let i = self.fresh("%fmti");
        writeln!(out, "  {} = load i64, i64* {}", i, idx).unwrap();
        let len = self.fresh("%fmtlen");
        writeln!(
            out,
            "  {} = call i64 @velo_list_len(%velo_list* {})",
            len, listp
        )
        .unwrap();
        let in_range = self.fresh("%fmtin");
        writeln!(out, "  {} = icmp slt i64 {}, {}", in_range, i, len).unwrap();
        writeln!(
            out,
            "  br i1 {}, label %{}, label %{}",
            in_range, body_l, end_l
        )
        .unwrap();

        writeln!(out, "{}:", body_l).unwrap();
        let not_first = self.fresh("%fmtnotfirst");
        writeln!(out, "  {} = icmp ne i64 {}, 0", not_first, i).unwrap();
        let sep_l = format!("fmtlistsep{id}");
        let elem_l = format!("fmtlistelem{id}");
        writeln!(
            out,
            "  br i1 {}, label %{}, label %{}",
            not_first, sep_l, elem_l
        )
        .unwrap();
        writeln!(out, "{}:", sep_l).unwrap();
        let sep = self.emit_string_const(", ", out)?;
        let acc_v = self.fresh("%fmtaccv");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_v, acc
        )
        .unwrap();
        let joined = self.emit_concat(&acc_v, &sep, out);
        writeln!(
            out,
            "  store %velo_string {}, %velo_string* {}",
            joined, acc
        )
        .unwrap();
        writeln!(out, "  br label %{}", elem_l).unwrap();

        writeln!(out, "{}:", elem_l).unwrap();
        let elem_ptr = self.fresh("%fmtelemptr");
        writeln!(
            out,
            "  {} = call i8* @velo_list_at(%velo_list* {}, i64 {})",
            elem_ptr, listp, i
        )
        .unwrap();
        let typed = self.fresh("%fmtelem");
        let elty = llvm_type(elem);
        writeln!(out, "  {} = bitcast i8* {} to {}*", typed, elem_ptr, elty).unwrap();
        let elem_val = self.fresh("%fmtelemv");
        writeln!(out, "  {} = load {}, {}* {}", elem_val, elty, elty, typed).unwrap();
        let text = self.emit_format_value(elem, &elem_val, out)?;
        let acc_v2 = self.fresh("%fmtaccv");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_v2, acc
        )
        .unwrap();
        let joined2 = self.emit_concat(&acc_v2, &text, out);
        writeln!(
            out,
            "  store %velo_string {}, %velo_string* {}",
            joined2, acc
        )
        .unwrap();
        let next = self.fresh("%fmtnext");
        writeln!(out, "  {} = add i64 {}, 1", next, i).unwrap();
        writeln!(out, "  store i64 {}, i64* {}", next, idx).unwrap();
        writeln!(out, "  br label %{}", cond_l).unwrap();

        writeln!(out, "{}:", end_l).unwrap();
        let acc_final = self.fresh("%fmtaccfinal");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_final, acc
        )
        .unwrap();
        let close = self.emit_string_const("]", out)?;
        Ok(self.emit_concat(&acc_final, &close, out))
    }

    fn emit_format_map(
        &mut self,
        key_ty: &Type,
        val_ty: &Type,
        val: &str,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let mapp = self.fresh("%fmtmap");
        writeln!(out, "  {} = alloca %velo_map", mapp).unwrap();
        writeln!(out, "  store %velo_map {}, %velo_map* {}", val, mapp).unwrap();
        let acc = self.fresh("%fmtacc");
        writeln!(out, "  {} = alloca %velo_string", acc).unwrap();
        let open = self.emit_string_const("[", out)?;
        writeln!(out, "  store %velo_string {}, %velo_string* {}", open, acc).unwrap();
        let idx = self.fresh("%fmtidx");
        writeln!(out, "  {} = alloca i64", idx).unwrap();
        writeln!(out, "  store i64 0, i64* {}", idx).unwrap();
        let key_size = self.emit_sizeof(key_ty, out);

        let id = self.loop_count;
        self.loop_count += 1;
        let cond_l = format!("fmtmapcond{id}");
        let body_l = format!("fmtmapbody{id}");
        let end_l = format!("fmtmapend{id}");
        writeln!(out, "  br label %{}", cond_l).unwrap();
        writeln!(out, "{}:", cond_l).unwrap();
        let i = self.fresh("%fmti");
        writeln!(out, "  {} = load i64, i64* {}", i, idx).unwrap();
        let len = self.fresh("%fmtlen");
        writeln!(
            out,
            "  {} = call i64 @velo_map_len(%velo_map* {})",
            len, mapp
        )
        .unwrap();
        let in_range = self.fresh("%fmtin");
        writeln!(out, "  {} = icmp slt i64 {}, {}", in_range, i, len).unwrap();
        writeln!(
            out,
            "  br i1 {}, label %{}, label %{}",
            in_range, body_l, end_l
        )
        .unwrap();

        writeln!(out, "{}:", body_l).unwrap();
        let not_first = self.fresh("%fmtnotfirst");
        writeln!(out, "  {} = icmp ne i64 {}, 0", not_first, i).unwrap();
        let sep_l = format!("fmtmapsep{id}");
        let elem_l = format!("fmtmapelem{id}");
        writeln!(
            out,
            "  br i1 {}, label %{}, label %{}",
            not_first, sep_l, elem_l
        )
        .unwrap();
        writeln!(out, "{}:", sep_l).unwrap();
        let sep = self.emit_string_const(", ", out)?;
        let acc_v = self.fresh("%fmtaccv");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_v, acc
        )
        .unwrap();
        let joined = self.emit_concat(&acc_v, &sep, out);
        writeln!(
            out,
            "  store %velo_string {}, %velo_string* {}",
            joined, acc
        )
        .unwrap();
        writeln!(out, "  br label %{}", elem_l).unwrap();

        writeln!(out, "{}:", elem_l).unwrap();
        let key_ptr = self.fresh("%fmtkeyptr");
        writeln!(
            out,
            "  {} = call i8* @velo_map_entry_key(%velo_map* {}, i64 {})",
            key_ptr, mapp, i
        )
        .unwrap();
        let key_typed = self.fresh("%fmtkey");
        let key_lty = llvm_type(key_ty);
        writeln!(
            out,
            "  {} = bitcast i8* {} to {}*",
            key_typed, key_ptr, key_lty
        )
        .unwrap();
        let key_val = self.fresh("%fmtkeyv");
        writeln!(
            out,
            "  {} = load {}, {}* {}",
            key_val, key_lty, key_lty, key_typed
        )
        .unwrap();
        let key_text = self.emit_format_value(key_ty, &key_val, out)?;
        let acc_k = self.fresh("%fmtacck");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_k, acc
        )
        .unwrap();
        let joined_k = self.emit_concat(&acc_k, &key_text, out);
        writeln!(
            out,
            "  store %velo_string {}, %velo_string* {}",
            joined_k, acc
        )
        .unwrap();
        let colon = self.emit_string_const(": ", out)?;
        let acc_c = self.fresh("%fmtaccc");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_c, acc
        )
        .unwrap();
        let joined_c = self.emit_concat(&acc_c, &colon, out);
        writeln!(
            out,
            "  store %velo_string {}, %velo_string* {}",
            joined_c, acc
        )
        .unwrap();

        let val_ptr = self.fresh("%fmtvalptr");
        writeln!(
            out,
            "  {} = call i8* @velo_map_entry_val(%velo_map* {}, i64 {}, i64 {})",
            val_ptr, mapp, i, key_size
        )
        .unwrap();
        let val_typed = self.fresh("%fmtval");
        let val_lty = llvm_type(val_ty);
        writeln!(
            out,
            "  {} = bitcast i8* {} to {}*",
            val_typed, val_ptr, val_lty
        )
        .unwrap();
        let entry_val = self.fresh("%fmtvalv");
        writeln!(
            out,
            "  {} = load {}, {}* {}",
            entry_val, val_lty, val_lty, val_typed
        )
        .unwrap();
        let val_text = self.emit_format_value(val_ty, &entry_val, out)?;
        let acc_vv = self.fresh("%fmtaccvv");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_vv, acc
        )
        .unwrap();
        let joined_v = self.emit_concat(&acc_vv, &val_text, out);
        writeln!(
            out,
            "  store %velo_string {}, %velo_string* {}",
            joined_v, acc
        )
        .unwrap();
        let next = self.fresh("%fmtnext");
        writeln!(out, "  {} = add i64 {}, 1", next, i).unwrap();
        writeln!(out, "  store i64 {}, i64* {}", next, idx).unwrap();
        writeln!(out, "  br label %{}", cond_l).unwrap();

        writeln!(out, "{}:", end_l).unwrap();
        let acc_final = self.fresh("%fmtaccfinal");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            acc_final, acc
        )
        .unwrap();
        let close = self.emit_string_const("]", out)?;
        Ok(self.emit_concat(&acc_final, &close, out))
    }

    fn store_temp_value(&mut self, ty: &Type, val: &str, out: &mut String) -> String {
        let lty = llvm_type(ty);
        let ptr = self.fresh("%tmp");
        writeln!(out, "  {} = alloca {}", ptr, lty).unwrap();
        writeln!(out, "  store {} {}, {}* {}", lty, val, lty, ptr).unwrap();
        ptr
    }

    /// Local variables live in heap cells so closures can share them.
    fn emit_box(&mut self, ty: &Type, value: &str, out: &mut String) -> String {
        let lty = llvm_type(ty);
        let size = self.emit_type_size(ty, out);
        let raw = self.fresh("%boxraw");
        writeln!(out, "  {} = call i8* @malloc(i64 {})", raw, size).unwrap();
        let ptr = self.fresh("%box");
        writeln!(out, "  {} = bitcast i8* {} to {}*", ptr, raw, lty).unwrap();
        writeln!(out, "  store {} {}, {}* {}", lty, value, lty, ptr).unwrap();
        ptr
    }

    fn emit_box_stack(&mut self, ty: &Type, value: &str, out: &mut String) -> String {
        let lty = llvm_type(ty);
        let ptr = self.fresh("%sbox");
        writeln!(out, "  {} = alloca {}", ptr, lty).unwrap();
        writeln!(out, "  store {} {}, {}* {}", lty, value, lty, ptr).unwrap();
        ptr
    }

    /// Address of a mutable list storage for `append`, `remove_at`, `sort`, and
    /// friends. Supports locals (`list`) and fields (`self.items`).
    fn emit_mutable_list_ptr(
        &mut self,
        list: &TypedExpr,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        match &list.kind {
            TypedExprKind::Ident(name) => self
                .lookup(name)
                .map(|var| var.ptr.clone())
                .ok_or_else(|| CodegenError::Message(format!("unknown var {name}"))),
            TypedExprKind::Field {
                base,
                struct_name,
                index,
                is_class,
                ..
            } => {
                if *is_class {
                    let obj = self.emit_expr(base, out)?;
                    let c = self.classes.get(struct_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown class {struct_name}"))
                    })?;
                    let lty = format!("%class.{}", c.name);
                    let ptr = self.fresh("%listfield");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        ptr,
                        lty,
                        lty,
                        obj,
                        index + 3
                    )
                    .unwrap();
                    Ok(ptr)
                } else {
                    let name = match &base.kind {
                        TypedExprKind::Ident(name) => name.clone(),
                        _ => {
                            return Err(CodegenError::Message(
                                "struct list targets must be local fields".into(),
                            ));
                        }
                    };
                    let var = self.lookup(&name).ok_or_else(|| {
                        CodegenError::Message(format!("unknown var {name}"))
                    })?;
                    let lty = llvm_type(&base.ty);
                    let ptr = self.fresh("%listfield");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        ptr, lty, lty, var.ptr, index
                    )
                    .unwrap();
                    Ok(ptr)
                }
            }
            _ => Err(CodegenError::Message(
                "list target must be a variable or field".into(),
            )),
        }
    }

    fn bitcast_to_i8(&mut self, value: &str, ty: &Type, out: &mut String) -> String {
        let dst = self.fresh("%as_i8");
        writeln!(
            out,
            "  {} = bitcast {} {} to i8*",
            dst,
            llvm_type(ty),
            value
        )
        .unwrap();
        dst
    }

    fn find_class_init(&self, class_name: &str) -> Option<(String, TypedInit)> {
        let mut cursor = Some(class_name.to_string());
        while let Some(name) = cursor {
            let c = self.classes.get(&name)?;
            if let Some(init) = &c.init {
                return Some((name, init.clone()));
            }
            cursor = c.superclass.clone();
        }
        None
    }

    fn find_class_method_owner(
        &self,
        class_name: &str,
        method: &str,
    ) -> Option<(String, TypedMethod)> {
        let mut cursor = Some(class_name.to_string());
        while let Some(name) = cursor {
            let c = self.classes.get(&name)?;
            if let Some(m) = c.methods.iter().find(|m| m.name == method) {
                return Some((name, m.clone()));
            }
            cursor = c.superclass.clone();
        }
        None
    }

    fn find_class_method(&self, class_name: &str, method: &str) -> Option<TypedMethod> {
        let mut cursor = Some(class_name.to_string());
        while let Some(name) = cursor {
            let c = self.classes.get(&name)?;
            if let Some(m) = c.methods.iter().find(|m| m.name == method) {
                return Some(m.clone());
            }
            cursor = c.superclass.clone();
        }
        None
    }

    fn emit_sizeof(&mut self, ty: &Type, out: &mut String) -> String {
        let lty = llvm_type(ty);
        let gep = self.fresh("%szp");
        writeln!(
            out,
            "  {} = getelementptr {}, {}* null, i64 1",
            gep, lty, lty
        )
        .unwrap();
        let sz = self.fresh("%sz");
        writeln!(out, "  {} = ptrtoint {}* {} to i64", sz, lty, gep).unwrap();
        sz
    }

    fn emit_lvalue(&mut self, expr: &TypedExpr, _out: &mut String) -> Result<String, CodegenError> {
        match &expr.kind {
            TypedExprKind::Ident(name) => self
                .lookup(name)
                .map(|var| var.ptr.clone())
                .ok_or_else(|| CodegenError::Message(format!("unknown var {name}"))),
            _ => Err(CodegenError::Message(
                "'inout' arguments must be mutable variables".into(),
            )),
        }
    }

    fn emit_index_assignment_value(
        &mut self,
        index: &str,
        value: &TypedExpr,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let previous = self.assignment_index.replace(index.into());
        let result = self.emit_expr(value, out);
        self.assignment_index = previous;
        result
    }

    fn emit_c_bridge_call(
        &mut self,
        bridge: &str,
        args: &[TypedCallArg],
        ret: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let mut operands = Vec::new();
        let result = if *ret == Type::Void {
            None
        } else {
            let slot = self.fresh("%c_result");
            let ty = llvm_type(ret);
            writeln!(out, "  {slot} = alloca {ty}").unwrap();
            let raw = self.fresh("%c_result_raw");
            writeln!(out, "  {raw} = bitcast {ty}* {slot} to i8*").unwrap();
            operands.push(format!("i8* {raw}"));
            Some((slot, ty))
        };
        for arg in args {
            let pointer = if arg.inout {
                let ptr = self.emit_lvalue(&arg.value, out)?;
                let ty = llvm_type(&arg.value.ty);
                let raw = self.fresh("%c_arg_raw");
                writeln!(out, "  {raw} = bitcast {ty}* {ptr} to i8*").unwrap();
                raw
            } else {
                let value = self.emit_expr(&arg.value, out)?;
                self.store_temp_value(&arg.value.ty, &value, out)
            };
            operands.push(format!("i8* {pointer}"));
        }
        writeln!(out, "  call void @{bridge}({})", operands.join(", ")).unwrap();
        if let Some((slot, ty)) = result {
            let value = self.fresh("%c_value");
            writeln!(out, "  {value} = load {ty}, {ty}* {slot}").unwrap();
            Ok(value)
        } else {
            Ok(String::new())
        }
    }

    fn emit_typed_pointer(
        &mut self,
        pointer: &TypedExpr,
        out: &mut String,
    ) -> Result<(String, String), CodegenError> {
        let Type::Pointer(element) = &pointer.ty else {
            return Err(CodegenError::Message("expected a typed pointer".into()));
        };
        let value = self.emit_expr(pointer, out)?;
        let ty = llvm_type(element);
        let ptr = self.fresh("%typed_pointer");
        writeln!(out, "  {ptr} = bitcast i8* {value} to {ty}*").unwrap();
        Ok((ptr, ty))
    }

    fn emit_expr(&mut self, expr: &TypedExpr, out: &mut String) -> Result<String, CodegenError> {
        match &expr.kind {
            TypedExprKind::NullPointer => Ok("null".into()),
            TypedExprKind::PointerCast(value) => self.emit_expr(value, out),
            TypedExprKind::PointerLoad(pointer) => {
                let (ptr, ty) = self.emit_typed_pointer(pointer, out)?;
                let result = self.fresh("%loaded");
                writeln!(out, "  {result} = load {ty}, {ty}* {ptr}").unwrap();
                Ok(result)
            }
            TypedExprKind::PointerStore { pointer, value } => {
                let (ptr, ty) = self.emit_typed_pointer(pointer, out)?;
                let value = self.emit_expr(value, out)?;
                writeln!(out, "  store {ty} {value}, {ty}* {ptr}").unwrap();
                Ok(String::new())
            }
            TypedExprKind::PointerOffset { pointer, offset, subtract } => {
                let (ptr, ty) = self.emit_typed_pointer(pointer, out)?;
                let mut offset = self.emit_expr(offset, out)?;
                if *subtract {
                    let negated = self.fresh("%negative_offset");
                    writeln!(out, "  {negated} = sub i64 0, {offset}").unwrap();
                    offset = negated;
                }
                let shifted = self.fresh("%shifted");
                writeln!(out, "  {shifted} = getelementptr {ty}, {ty}* {ptr}, i64 {offset}").unwrap();
                let result = self.fresh("%pointer");
                writeln!(out, "  {result} = bitcast {ty}* {shifted} to i8*").unwrap();
                Ok(result)
            }
            TypedExprKind::AssignmentIndex => self.assignment_index.clone().ok_or_else(|| {
                CodegenError::Message("missing index for compound assignment".into())
            }),
            TypedExprKind::Int(v) => Ok(v.to_string()),
            TypedExprKind::Float(v) => Ok(format_float_const(*v)),
            TypedExprKind::Char(v) => Ok((*v as u32).to_string()),
            TypedExprKind::Bool(v) => Ok(if *v { "1".into() } else { "0".into() }),
            TypedExprKind::String(s) => self.emit_string_const(s, out),
            TypedExprKind::Interpolation(parts) => {
                let mut acc = self.emit_string_const("", out)?;
                for part in parts {
                    let text = match part {
                        TypedInterpPart::Literal(text) => self.emit_string_const(text, out)?,
                        TypedInterpPart::Expr(e) => {
                            let value = self.emit_expr(e, out)?;
                            self.emit_format_value(&e.ty, &value, out)?
                        }
                    };
                    acc = self.emit_concat(&acc, &text, out);
                }
                Ok(acc)
            }
            TypedExprKind::Tuple(items) => {
                let agg = llvm_type(&expr.ty);
                let mut cur = "undef".to_string();
                for (i, item) in items.iter().enumerate() {
                    let value = self.emit_expr(item, out)?;
                    let next = self.fresh("%tuple");
                    writeln!(
                        out,
                        "  {} = insertvalue {} {}, {} {}, {}",
                        next,
                        agg,
                        cur,
                        llvm_type(&item.ty),
                        value,
                        i
                    )
                    .unwrap();
                    cur = next;
                }
                Ok(cur)
            }
            TypedExprKind::ArrayLiteral(items) => {
                let listp = self.fresh("%list");
                writeln!(out, "  {} = alloca %velo_list", listp).unwrap();
                writeln!(out, "  call void @velo_list_init(%velo_list* {})", listp).unwrap();
                for item in items {
                    let value = self.emit_expr(item, out)?;
                    if is_managed(&item.ty) {
                        self.emit_retain_class(&item.ty, &value, out);
                    }
                    let slot = self.store_temp_value(&item.ty, &value, out);
                    let bytes = self.fresh("%listbytes");
                    writeln!(
                        out,
                        "  {} = bitcast {}* {} to i8*",
                        bytes,
                        llvm_type(&item.ty),
                        slot
                    )
                    .unwrap();
                    let size = self.emit_sizeof(&item.ty, out);
                    writeln!(
                        out,
                        "  call void @velo_list_append(%velo_list* {}, i8* {}, i64 {})",
                        listp, bytes, size
                    )
                    .unwrap();
                }
                let dst = self.fresh("%listv");
                writeln!(out, "  {} = load %velo_list, %velo_list* {}", dst, listp).unwrap();
                Ok(dst)
            }
            TypedExprKind::MapLiteral(entries) => {
                let mapp = self.fresh("%map");
                writeln!(out, "  {} = alloca %velo_map", mapp).unwrap();
                writeln!(out, "  call void @velo_map_init(%velo_map* {})", mapp).unwrap();
                for (key, value) in entries {
                    let key_val = self.emit_expr(key, out)?;
                    let val_val = self.emit_expr(value, out)?;
                    if is_managed(&value.ty) {
                        self.emit_retain_class(&value.ty, &val_val, out);
                    }
                    let key_slot = self.store_temp_value(&key.ty, &key_val, out);
                    let val_slot = self.store_temp_value(&value.ty, &val_val, out);
                    let key_bytes = self.fresh("%keybytes");
                    writeln!(
                        out,
                        "  {} = bitcast {}* {} to i8*",
                        key_bytes,
                        llvm_type(&key.ty),
                        key_slot
                    )
                    .unwrap();
                    let val_bytes = self.fresh("%valbytes");
                    writeln!(
                        out,
                        "  {} = bitcast {}* {} to i8*",
                        val_bytes,
                        llvm_type(&value.ty),
                        val_slot
                    )
                    .unwrap();
                    let key_size = self.emit_sizeof(&key.ty, out);
                    let val_size = self.emit_sizeof(&value.ty, out);
                    let kind = self.key_kind_for(&key.ty, out)?;
                    writeln!(
                        out,
                        "  call void @velo_map_set(%velo_map* {}, i8* {}, i8* {}, i64 {}, i64 {}, i32 {})",
                        mapp, key_bytes, val_bytes, key_size, val_size, kind
                    )
                    .unwrap();
                }
                let dst = self.fresh("%mapv");
                writeln!(out, "  {} = load %velo_map, %velo_map* {}", dst, mapp).unwrap();
                Ok(dst)
            }
            TypedExprKind::TupleIndex { base, index } => {
                let value = self.emit_expr(base, out)?;
                let dst = self.fresh("%tupidx");
                writeln!(
                    out,
                    "  {} = extractvalue {} {}, {}",
                    dst,
                    llvm_type(&base.ty),
                    value,
                    index
                )
                .unwrap();
                Ok(dst)
            }
            TypedExprKind::Subscript { base, index } => {
                let base_val = self.emit_expr(base, out)?;
                let index_val = self.emit_expr(index, out)?;
                match &base.ty {
                    Type::Array(elem) => {
                        let listp = self.store_temp_value(&base.ty, &base_val, out);
                        let elem_ptr = self.fresh("%subptr");
                        writeln!(
                            out,
                            "  {} = call i8* @velo_list_at(%velo_list* {}, i64 {})",
                            elem_ptr, listp, index_val
                        )
                        .unwrap();
                        let typed = self.fresh("%subelem");
                        let elty = llvm_type(elem);
                        writeln!(out, "  {} = bitcast i8* {} to {}*", typed, elem_ptr, elty)
                            .unwrap();
                        let dst = self.fresh("%subval");
                        writeln!(out, "  {} = load {}, {}* {}", dst, elty, elty, typed).unwrap();
                        Ok(dst)
                    }
                    Type::Dictionary(key, value_ty) => {
                        let mapp = self.store_temp_value(&base.ty, &base_val, out);
                        let key_slot = self.store_temp_value(key, &index_val, out);
                        let key_bytes = self.fresh("%subkey");
                        writeln!(
                            out,
                            "  {} = bitcast {}* {} to i8*",
                            key_bytes,
                            llvm_type(key),
                            key_slot
                        )
                        .unwrap();
                        let key_size = self.emit_sizeof(key, out);
                        let val_size = self.emit_sizeof(value_ty, out);
                        let kind = self.key_kind_for(key, out)?;
                        let found = self.fresh("%mapfind");
                        writeln!(
                            out,
                            "  {} = call i8* @velo_map_get(%velo_map* {}, i8* {}, i64 {}, i64 {}, i32 {})",
                            found, mapp, key_bytes, key_size, val_size, kind
                        )
                        .unwrap();
                        let opt_ty = llvm_type(&expr.ty);
                        let is_null = self.fresh("%mapnull");
                        writeln!(out, "  {} = icmp eq i8* {}, null", is_null, found).unwrap();
                        let id = self.if_count;
                        self.if_count += 1;
                        let some_l = format!("mapsome{id}");
                        let none_l = format!("mapnone{id}");
                        let end_l = format!("mapend{id}");
                        writeln!(
                            out,
                            "  br i1 {}, label %{}, label %{}",
                            is_null, none_l, some_l
                        )
                        .unwrap();
                        writeln!(out, "{}:", some_l).unwrap();
                        let typed = self.fresh("%mapval");
                        let vty = llvm_type(value_ty);
                        writeln!(out, "  {} = bitcast i8* {} to {}*", typed, found, vty).unwrap();
                        let value = self.fresh("%mapvalv");
                        writeln!(out, "  {} = load {}, {}* {}", value, vty, vty, typed).unwrap();
                        let opt1 = self.fresh("%opt");
                        writeln!(
                            out,
                            "  {} = insertvalue {} undef, {} {}, 1",
                            opt1, opt_ty, vty, value
                        )
                        .unwrap();
                        let opt2 = self.fresh("%opt");
                        writeln!(out, "  {} = insertvalue {} {}, i1 1, 0", opt2, opt_ty, opt1)
                            .unwrap();
                        writeln!(out, "  br label %{}", end_l).unwrap();
                        writeln!(out, "{}:", none_l).unwrap();
                        writeln!(out, "  br label %{}", end_l).unwrap();
                        writeln!(out, "{}:", end_l).unwrap();
                        let dst = self.fresh("%mapopt");
                        writeln!(
                            out,
                            "  {} = phi {} [ {}, %{} ], [ zeroinitializer, %{} ]",
                            dst, opt_ty, opt2, some_l, none_l
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    other => Err(CodegenError::Message(format!(
                        "type '{}' does not support subscripting",
                        other
                    ))),
                }
            }
            TypedExprKind::ObjectSubscript {
                base,
                container,
                index,
                is_class,
            } => {
                let base_val = self.emit_expr(base, out)?;
                let index_val = self.emit_expr(index, out)?;
                let self_ptr = if *is_class {
                    base_val
                } else {
                    self.store_temp_value(&base.ty, &base_val, out)
                };
                let dst = self.fresh("%subscript");
                writeln!(
                    out,
                    "  {} = call {} @{}_subscript_get({}* {}, {} {})",
                    dst,
                    llvm_type(&expr.ty),
                    container,
                    if *is_class {
                        format!("%class.{}", container)
                    } else {
                        format!("%struct.{}", container)
                    },
                    self_ptr,
                    llvm_type(&index.ty),
                    index_val
                )
                .unwrap();
                Ok(dst)
            }
            TypedExprKind::Convert(inner) => {
                let value = self.emit_expr(inner, out)?;
                self.emit_convert(&inner.ty, &expr.ty, &value, out)
            }
            TypedExprKind::Count(value) => {
                let val = self.emit_expr(value, out)?;
                match &value.ty {
                    Type::Array(_) => {
                        let p = self.store_temp_value(&value.ty, &val, out);
                        let dst = self.fresh("%count");
                        writeln!(
                            out,
                            "  {} = call i64 @velo_list_len(%velo_list* {})",
                            dst, p
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    Type::Dictionary(_, _) => {
                        let p = self.store_temp_value(&value.ty, &val, out);
                        let dst = self.fresh("%count");
                        writeln!(out, "  {} = call i64 @velo_map_len(%velo_map* {})", dst, p)
                            .unwrap();
                        Ok(dst)
                    }
                    Type::String => {
                        let dst = self.fresh("%count");
                        writeln!(out, "  {} = extractvalue %velo_string {}, 1", dst, val).unwrap();
                        Ok(dst)
                    }
                    other => Err(CodegenError::Message(format!(
                        "'count' does not support type '{}'",
                        other
                    ))),
                }
            }
            TypedExprKind::Append { list, value } => {
                let list_ptr = self.emit_mutable_list_ptr(list, out)?;
                let elem_ty = match &list.ty {
                    Type::Array(elem) => elem.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'append' requires a List, found '{}'",
                            other
                        )));
                    }
                };
                let value_val = self.emit_expr(value, out)?;
                // The list owns a reference to managed elements. Element release
                // is not implemented yet, so this keeps appended objects alive
                // (a bounded leak) instead of leaving a dangling pointer.
                if is_managed(&elem_ty) {
                    self.emit_retain_class(&elem_ty, &value_val, out);
                }
                let slot = self.store_temp_value(&elem_ty, &value_val, out);
                let bytes = self.fresh("%appendbytes");
                writeln!(
                    out,
                    "  {} = bitcast {}* {} to i8*",
                    bytes,
                    llvm_type(&elem_ty),
                    slot
                )
                .unwrap();
                let size = self.emit_sizeof(&elem_ty, out);
                writeln!(
                    out,
                    "  call void @velo_list_append(%velo_list* {}, i8* {}, i64 {})",
                    list_ptr, bytes, size
                )
                .unwrap();
                Ok("0".into())
            }
            TypedExprKind::StringCall { method, args } => {
                let mut vals = Vec::new();
                for arg in args {
                    vals.push(self.emit_expr(arg, out)?);
                }
                let dst = self.fresh("%scall");
                match method.as_str() {
                    "uppercase" => {
                        writeln!(
                            out,
                            "  {} = call %velo_string @velo_string_uppercase(%velo_string {})",
                            dst, vals[0]
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    "lowercase" => {
                        writeln!(
                            out,
                            "  {} = call %velo_string @velo_string_lowercase(%velo_string {})",
                            dst, vals[0]
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    "trim" => {
                        writeln!(
                            out,
                            "  {} = call %velo_string @velo_string_trim(%velo_string {})",
                            dst, vals[0]
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    "has_prefix" => {
                        writeln!(
                            out,
                            "  {} = call i1 @velo_string_has_prefix(%velo_string {}, %velo_string {})",
                            dst, vals[0], vals[1]
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    "has_suffix" => {
                        writeln!(
                            out,
                            "  {} = call i1 @velo_string_has_suffix(%velo_string {}, %velo_string {})",
                            dst, vals[0], vals[1]
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    "contains" => {
                        writeln!(
                            out,
                            "  {} = call i1 @velo_string_contains(%velo_string {}, %velo_string {})",
                            dst, vals[0], vals[1]
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    "index_of" => {
                        writeln!(
                            out,
                            "  {} = call i64 @velo_string_index_of(%velo_string {}, %velo_string {})",
                            dst, vals[0], vals[1]
                        )
                        .unwrap();
                        Ok(dst)
                    }
                    other => Err(CodegenError::Message(format!(
                        "unknown string operation '{other}'"
                    ))),
                }
            }
            TypedExprKind::ListRemoveAt { list, index } => {
                let list_ptr = self.emit_mutable_list_ptr(list, out)?;
                let elem = match &list.ty {
                    Type::Array(elem) => elem.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'remove_at' requires a List, found '{}'",
                            other
                        )));
                    }
                };
                let idx = self.emit_expr(index, out)?;
                let elem_ptr = self.fresh("%lrmptr");
                writeln!(
                    out,
                    "  {} = call i8* @velo_list_at(%velo_list* {}, i64 {})",
                    elem_ptr, list_ptr, idx
                )
                .unwrap();
                let typed = self.fresh("%lrmelem");
                let elty = llvm_type(&elem);
                writeln!(out, "  {} = bitcast i8* {} to {}*", typed, elem_ptr, elty).unwrap();
                let value = self.fresh("%lrm");
                writeln!(out, "  {} = load {}, {}* {}", value, elty, elty, typed).unwrap();
                writeln!(
                    out,
                    "  call void @velo_list_remove_at(%velo_list* {}, i64 {})",
                    list_ptr, idx
                )
                .unwrap();
                Ok(value)
            }
            TypedExprKind::ListInsertAt { list, index, value } => {
                let list_ptr = self.emit_mutable_list_ptr(list, out)?;
                let elem = match &list.ty {
                    Type::Array(elem) => elem.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'insert_at' requires a List, found '{}'",
                            other
                        )));
                    }
                };
                let idx = self.emit_expr(index, out)?;
                let val = self.emit_expr(value, out)?;
                if is_managed(&elem) {
                    self.emit_retain_class(&elem, &val, out);
                }
                let slot = self.store_temp_value(&elem, &val, out);
                let bytes = self.fresh("%libytes");
                writeln!(
                    out,
                    "  {} = bitcast {}* {} to i8*",
                    bytes,
                    llvm_type(&elem),
                    slot
                )
                .unwrap();
                let size = self.emit_sizeof(&elem, out);
                writeln!(
                    out,
                    "  call void @velo_list_insert_at(%velo_list* {}, i64 {}, i8* {}, i64 {})",
                    list_ptr, idx, bytes, size
                )
                .unwrap();
                Ok("0".into())
            }
            TypedExprKind::ListIndexOf { list, value } => {
                let elem = match &list.ty {
                    Type::Array(elem) => elem.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'index_of' requires a List, found '{}'",
                            other
                        )));
                    }
                };
                let list_val = self.emit_expr(list, out)?;
                let listp = self.store_temp_value(&list.ty, &list_val, out);
                let val = self.emit_expr(value, out)?;
                let slot = self.store_temp_value(&elem, &val, out);
                let bytes = self.fresh("%liobytes");
                writeln!(
                    out,
                    "  {} = bitcast {}* {} to i8*",
                    bytes,
                    llvm_type(&elem),
                    slot
                )
                .unwrap();
                let size = self.emit_sizeof(&elem, out);
                let kind = self.key_kind_for(&elem, out)?;
                let dst = self.fresh("%lio");
                writeln!(
                    out,
                    "  {} = call i64 @velo_list_index_of(%velo_list* {}, i8* {}, i64 {}, i32 {})",
                    dst, listp, bytes, size, kind
                )
                .unwrap();
                Ok(dst)
            }
            TypedExprKind::ListContains { list, value } => {
                let elem = match &list.ty {
                    Type::Array(elem) => elem.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'contains' requires a List, found '{}'",
                            other
                        )));
                    }
                };
                let list_val = self.emit_expr(list, out)?;
                let listp = self.store_temp_value(&list.ty, &list_val, out);
                let val = self.emit_expr(value, out)?;
                let slot = self.store_temp_value(&elem, &val, out);
                let bytes = self.fresh("%lcbytes");
                writeln!(
                    out,
                    "  {} = bitcast {}* {} to i8*",
                    bytes,
                    llvm_type(&elem),
                    slot
                )
                .unwrap();
                let size = self.emit_sizeof(&elem, out);
                let kind = self.key_kind_for(&elem, out)?;
                let dst = self.fresh("%lcontains");
                writeln!(
                    out,
                    "  {} = call i1 @velo_list_contains(%velo_list* {}, i8* {}, i64 {}, i32 {})",
                    dst, listp, bytes, size, kind
                )
                .unwrap();
                Ok(dst)
            }
            TypedExprKind::ListSort { list } => {
                let elem = match &list.ty {
                    Type::Array(elem) => elem.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'sort' requires a List, found '{}'",
                            other
                        )));
                    }
                };
                let list_ptr = self.emit_mutable_list_ptr(list, out)?;
                let kind = self.sort_kind_for(&elem, out)?;
                let size = self.emit_sizeof(&elem, out);
                writeln!(
                    out,
                    "  call void @velo_list_sort(%velo_list* {}, i32 {}, i64 {})",
                    list_ptr, kind, size
                )
                .unwrap();
                Ok("0".into())
            }
            TypedExprKind::ListReverse { list } => {
                let list_ptr = self.emit_mutable_list_ptr(list, out)?;
                writeln!(
                    out,
                    "  call void @velo_list_reverse(%velo_list* {})",
                    list_ptr
                )
                .unwrap();
                Ok("0".into())
            }
            TypedExprKind::MapRemove { map, key } => {
                let name = match &map.kind {
                    TypedExprKind::Ident(name) => name.clone(),
                    _ => {
                        return Err(CodegenError::Message(
                            "'remove_key' target must be a variable".into(),
                        ));
                    }
                };
                let var = self
                    .lookup(&name)
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {name}")))?;
                let (key_ty, val_ty) = match &map.ty {
                    Type::Dictionary(k, v) => (k.as_ref().clone(), v.as_ref().clone()),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'remove_key' requires a Map, found '{}'",
                            other
                        )));
                    }
                };
                let key_val = self.emit_expr(key, out)?;
                let key_slot = self.store_temp_value(&key_ty, &key_val, out);
                let bytes = self.fresh("%mrbytes");
                writeln!(
                    out,
                    "  {} = bitcast {}* {} to i8*",
                    bytes,
                    llvm_type(&key_ty),
                    key_slot
                )
                .unwrap();
                let key_size = self.emit_sizeof(&key_ty, out);
                let val_size = self.emit_sizeof(&val_ty, out);
                let kind = self.key_kind_for(&key_ty, out)?;
                writeln!(
                    out,
                    "  call void @velo_map_remove(%velo_map* {}, i8* {}, i64 {}, i64 {}, i32 {})",
                    var.ptr, bytes, key_size, val_size, kind
                )
                .unwrap();
                Ok("0".into())
            }
            TypedExprKind::MapContains { map, key } => {
                let (key_ty, val_ty) = match &map.ty {
                    Type::Dictionary(k, v) => (k.as_ref().clone(), v.as_ref().clone()),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'contains_key' requires a Map, found '{}'",
                            other
                        )));
                    }
                };
                let map_val = self.emit_expr(map, out)?;
                let mapp = self.store_temp_value(&map.ty, &map_val, out);
                let key_val = self.emit_expr(key, out)?;
                let key_slot = self.store_temp_value(&key_ty, &key_val, out);
                let bytes = self.fresh("%mcbytes");
                writeln!(
                    out,
                    "  {} = bitcast {}* {} to i8*",
                    bytes,
                    llvm_type(&key_ty),
                    key_slot
                )
                .unwrap();
                let key_size = self.emit_sizeof(&key_ty, out);
                let val_size = self.emit_sizeof(&val_ty, out);
                let kind = self.key_kind_for(&key_ty, out)?;
                let dst = self.fresh("%mcontains");
                writeln!(
                    out,
                    "  {} = call i1 @velo_map_contains(%velo_map* {}, i8* {}, i64 {}, i64 {}, i32 {})",
                    dst, mapp, bytes, key_size, val_size, kind
                )
                .unwrap();
                Ok(dst)
            }
            TypedExprKind::Nil => Ok("zeroinitializer".into()),
            TypedExprKind::Ident(name) => {
                let var = self
                    .lookup(name)
                    .ok_or_else(|| CodegenError::Message(format!("unknown var {name}")))?;
                let lty = llvm_type(&var.ty);
                let dst = self.fresh("%v");
                writeln!(out, "  {} = load {}, {}* {}", dst, lty, lty, var.ptr).unwrap();
                if self.weak_cells.iter().any(|c| c == &var.ptr) {
                    let loaded = self.emit_weak_load_optional(&var.ty, &dst, out);
                    return Ok(loaded);
                }
                Ok(dst)
            }
            TypedExprKind::CFunctionRef(name) => {
                let Type::CFunction(params, ret) = &expr.ty else {
                    return Err(CodegenError::Message("expected a C function type".into()));
                };
                let signature = c_function_type(params, ret);
                let target = self.fresh("%callback");
                writeln!(out, "  {target} = bitcast {signature}* @{name} to i8*").unwrap();
                Ok(target)
            }
            TypedExprKind::FunctionRef(name) => {
                let f = self
                    .functions
                    .get(name)
                    .cloned()
                    .ok_or_else(|| CodegenError::Message(format!("unknown function {name}")))?;
                let param_tys: Vec<Type> = f.params.iter().map(|p| p.ty.clone()).collect();
                let sig = closure_fn_type(&param_tys, &f.return_type);
                let fnptr = self.fresh("%fnptr");
                writeln!(
                    out,
                    "  {} = bitcast {}* @__velo_thunk_{} to i8*",
                    fnptr, sig, name
                )
                .unwrap();
                let partial = self.fresh("%clo");
                writeln!(
                    out,
                    "  {} = insertvalue %velo_closure undef, i8* {}, 0",
                    partial, fnptr
                )
                .unwrap();
                let closure = self.fresh("%clo");
                writeln!(
                    out,
                    "  {} = insertvalue %velo_closure {}, i8* null, 1",
                    closure, partial
                )
                .unwrap();
                Ok(closure)
            }
            TypedExprKind::Closure { id, captures } => {
                let env = if captures.is_empty() {
                    "null".to_string()
                } else {
                    let env_ty = format!(
                        "{{ {} }}",
                        captures
                            .iter()
                            .map(|c| format!("{}*", llvm_type(&c.ty)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    let gep = self.fresh("%envsize_gep");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* null, i64 1",
                        gep, env_ty, env_ty
                    )
                    .unwrap();
                    let size = self.fresh("%envsize");
                    writeln!(out, "  {} = ptrtoint {}* {} to i64", size, env_ty, gep).unwrap();
                    let raw = self.fresh("%envraw");
                    writeln!(out, "  {} = call i8* @malloc(i64 {})", raw, size).unwrap();
                    let envp = self.fresh("%envp");
                    writeln!(out, "  {} = bitcast i8* {} to {}*", envp, raw, env_ty).unwrap();
                    for (i, capture) in captures.iter().enumerate() {
                        let cell = self.emit_lvalue(capture, out)?;
                        let lty = llvm_type(&capture.ty);
                        let field = self.fresh("%cap");
                        writeln!(
                            out,
                            "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                            field, env_ty, env_ty, envp, i
                        )
                        .unwrap();
                        writeln!(out, "  store {}* {}, {}** {}", lty, cell, lty, field).unwrap();
                        if is_managed(&capture.ty) {
                            let val = self.fresh("%capown");
                            writeln!(out, "  {} = load {}, {}* {}", val, lty, lty, cell).unwrap();
                            self.emit_retain_class(&capture.ty, &val, out);
                        }
                    }
                    raw
                };

                let (params, ret) = match &expr.ty {
                    Type::Function(params, ret) => (params.clone(), ret.as_ref().clone()),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "closure expression has non-function type '{}'",
                            other
                        )));
                    }
                };
                let sig = closure_fn_type(&params, &ret);
                let fnptr = self.fresh("%fnptr");
                writeln!(
                    out,
                    "  {} = bitcast {}* @__velo_closure_{} to i8*",
                    fnptr, sig, id
                )
                .unwrap();
                let partial = self.fresh("%clo");
                writeln!(
                    out,
                    "  {} = insertvalue %velo_closure undef, i8* {}, 0",
                    partial, fnptr
                )
                .unwrap();
                let closure = self.fresh("%clo");
                writeln!(
                    out,
                    "  {} = insertvalue %velo_closure {}, i8* {}, 1",
                    closure, partial, env
                )
                .unwrap();
                Ok(closure)
            }
            TypedExprKind::ProtocolBox {
                value,
                protocol,
                type_name,
                is_class,
            } => {
                let val = self.emit_expr(value, out)?;
                let p =
                    self.protocols.get(protocol).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown protocol {protocol}"))
                    })?;
                let data = if *is_class {
                    self.bitcast_to_i8(&val, &value.ty, out)
                } else {
                    let size = static_size(&value.ty, &self.structs, &self.enums, &self.classes);
                    let raw = self.fresh("%boxraw");
                    writeln!(out, "  {} = call i8* @malloc(i64 {})", raw, size).unwrap();
                    let slot = self.fresh("%boxslot");
                    writeln!(
                        out,
                        "  {} = bitcast i8* {} to {}*",
                        slot,
                        raw,
                        llvm_type(&value.ty)
                    )
                    .unwrap();
                    writeln!(
                        out,
                        "  store {} {}, {}* {}",
                        llvm_type(&value.ty),
                        val,
                        llvm_type(&value.ty),
                        slot
                    )
                    .unwrap();
                    raw
                };
                let type_ident = type_name.replace('.', "_");
                let proto_ident = protocol.replace('.', "_");
                let witness = self.fresh("%witness");
                writeln!(
                    out,
                    "  {} = bitcast [{} x i8*]* @__velo_witness_{}_{} to i8*",
                    witness,
                    p.slots.len(),
                    type_ident,
                    proto_ident
                )
                .unwrap();
                let partial = self.fresh("%proto");
                writeln!(
                    out,
                    "  {} = insertvalue %velo_proto undef, i8* {}, 0",
                    partial, data
                )
                .unwrap();
                let result = self.fresh("%proto");
                writeln!(
                    out,
                    "  {} = insertvalue %velo_proto {}, i8* {}, 1",
                    result, partial, witness
                )
                .unwrap();
                Ok(result)
            }
            TypedExprKind::ProtocolMethodCall {
                base,
                protocol,
                slot,
                args,
            } => {
                let base_val = self.emit_expr(base, out)?;
                let data = self.fresh("%pdata");
                writeln!(out, "  {} = extractvalue %velo_proto {}, 0", data, base_val).unwrap();
                let witness = self.fresh("%pwitness");
                writeln!(
                    out,
                    "  {} = extractvalue %velo_proto {}, 1",
                    witness, base_val
                )
                .unwrap();
                let slots = self.fresh("%pslots");
                writeln!(out, "  {} = bitcast i8* {} to i8**", slots, witness).unwrap();
                let slot_ptr = self.fresh("%pslot");
                writeln!(
                    out,
                    "  {} = getelementptr i8*, i8** {}, i64 {}",
                    slot_ptr, slots, slot
                )
                .unwrap();
                let fnptr = self.fresh("%pfn");
                writeln!(out, "  {} = load i8*, i8** {}", fnptr, slot_ptr).unwrap();
                let params: Vec<Type> = args.iter().map(|a| a.value.ty.clone()).collect();
                let sig = closure_fn_type(&params, &expr.ty);
                let target = self.fresh("%ptarget");
                writeln!(out, "  {} = bitcast i8* {} to {}*", target, fnptr, sig).unwrap();
                let mut arg_strs = vec![format!("i8* {}", data)];
                for a in args {
                    let value = self.emit_expr(&a.value, out)?;
                    arg_strs.push(format!("{} {}", llvm_type(&a.value.ty), value));
                }
                let result = self.fresh("%pcall");
                writeln!(
                    out,
                    "  {} = call {} {}({})",
                    result,
                    llvm_type(&expr.ty),
                    target,
                    arg_strs.join(", ")
                )
                .unwrap();
                Ok(result)
            }
            TypedExprKind::ProtocolPropertyGet { base, slot, ty, .. } => {
                let base_val = self.emit_expr(base, out)?;
                let data = self.fresh("%pdata");
                writeln!(out, "  {} = extractvalue %velo_proto {}, 0", data, base_val).unwrap();
                let witness = self.fresh("%pwitness");
                writeln!(
                    out,
                    "  {} = extractvalue %velo_proto {}, 1",
                    witness, base_val
                )
                .unwrap();
                let slots = self.fresh("%pslots");
                writeln!(out, "  {} = bitcast i8* {} to i8**", slots, witness).unwrap();
                let slot_ptr = self.fresh("%pslot");
                writeln!(
                    out,
                    "  {} = getelementptr i8*, i8** {}, i64 {}",
                    slot_ptr, slots, slot
                )
                .unwrap();
                let fnptr = self.fresh("%pfn");
                writeln!(out, "  {} = load i8*, i8** {}", fnptr, slot_ptr).unwrap();
                let sig = format!("{} (i8*)*", llvm_type(ty));
                let target = self.fresh("%ptarget");
                writeln!(out, "  {} = bitcast i8* {} to {}*", target, fnptr, sig).unwrap();
                let result = self.fresh("%pget");
                writeln!(
                    out,
                    "  {} = call {} {}(i8* {})",
                    result,
                    llvm_type(ty),
                    target,
                    data
                )
                .unwrap();
                Ok(result)
            }
            TypedExprKind::Group(inner) => self.emit_expr(inner, out),
            TypedExprKind::Unary { op, expr: inner } => {
                let val = self.emit_expr(inner, out)?;
                let dst = self.fresh("%u");
                match op {
                    UnaryOp::Not => {
                        writeln!(out, "  {} = xor i1 {}, 1", dst, val).unwrap();
                    }
                    UnaryOp::Neg => match &inner.ty {
                        t if t.is_integer() => {
                            let lty = llvm_type(t);
                            let (_, signed) = t.integer_info().unwrap();
                            if !signed {
                                writeln!(out, "  {} = sub {} 0, {}", dst, lty, val).unwrap();
                            } else {
                                let pair = self.fresh("%ov");
                                writeln!(
                                    out,
                                    "  {} = call {{ {}, i1 }} @llvm.ssub.with.overflow.{}({} 0, {} {})",
                                    pair, lty, lty, lty, lty, val
                                )
                                .unwrap();
                                let value = self.fresh("%ovval");
                                writeln!(
                                    out,
                                    "  {} = extractvalue {{ {}, i1 }} {}, 0",
                                    value, lty, pair
                                )
                                .unwrap();
                                let overflowed = self.fresh("%ovf");
                                writeln!(
                                    out,
                                    "  {} = extractvalue {{ {}, i1 }} {}, 1",
                                    overflowed, lty, pair
                                )
                                .unwrap();
                                let id = self.loop_count;
                                self.loop_count += 1;
                                let bad_l = format!("arith_neg_overflow{id}");
                                let ok_l = format!("arith_neg_ok{id}");
                                writeln!(
                                    out,
                                    "  br i1 {}, label %{}, label %{}",
                                    overflowed, bad_l, ok_l
                                )
                                .unwrap();
                                writeln!(out, "{}:", bad_l).unwrap();
                                writeln!(out, "  call void @velo_panic_overflow()").unwrap();
                                writeln!(out, "  unreachable").unwrap();
                                writeln!(out, "{}:", ok_l).unwrap();
                                writeln!(out, "  {} = sub {} {}, 0", dst, lty, value).unwrap();
                            }
                        }
                        Type::Double => {
                            writeln!(out, "  {} = fneg double {}", dst, val).unwrap();
                        }
                        Type::Float => {
                            writeln!(out, "  {} = fneg float {}", dst, val).unwrap();
                        }
                        other => {
                            return Err(CodegenError::Message(format!(
                                "cannot negate type '{}'",
                                other
                            )));
                        }
                    },
                }
                Ok(dst)
            }
            TypedExprKind::Binary { op, left, right } => {
                self.emit_binary(*op, left, right, &expr.ty, out)
            }
            TypedExprKind::Call { callee, args } => {
                let c_abi = self.extern_fns.contains_key(callee)
                    || self.functions.get(callee).is_some_and(|function| function.c_export);
                let (params, ret) = if let Some(f) = self.functions.get(callee) {
                    (f.params.clone(), f.return_type.clone())
                } else if let Some(e) = self.extern_fns.get(callee) {
                    (e.params.clone(), e.return_type.clone())
                } else {
                    return Err(CodegenError::Message(format!("unknown function {callee}")));
                };
                if let Some(bridge) = self.c_bridge.as_ref().and_then(|bridge| bridge.name_for(callee)) {
                    return self.emit_c_bridge_call(&bridge.to_owned(), args, &ret, out);
                }
                let mut arg_strs = Vec::new();
                let mut owned_args: Vec<(Type, String)> = Vec::new();
                for (a, p) in args.iter().zip(params.iter()) {
                    if p.inout {
                        let ptr = self.emit_lvalue(&a.value, out)?;
                        arg_strs.push(format!("{}* {}", llvm_type(&p.ty), ptr));
                    } else if c_abi && extern_byval(&p.ty) {
                        let owns = self.expr_owned(&a.value);
                        let value = self.emit_expr(&a.value, out)?;
                        if owns && is_managed(&a.value.ty) {
                            owned_args.push((a.value.ty.clone(), value.clone()));
                        }
                        let slot = self.store_temp_value(&p.ty, &value, out);
                        arg_strs.push(format!("ptr byval({}) align 8 {}", llvm_type(&p.ty), slot));
                    } else {
                        let owns = self.expr_owned(&a.value);
                        let value = self.emit_expr(&a.value, out)?;
                        if owns && is_managed(&a.value.ty) {
                            owned_args.push((a.value.ty.clone(), value.clone()));
                        }
                        arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                    }
                }
                let target = self.function_name(callee).to_string();
                if ret == Type::Void {
                    writeln!(out, "  call void @{}({})", target, arg_strs.join(", ")).unwrap();
                    for (ty, value) in &owned_args {
                        self.emit_release_class(ty, value, out);
                    }
                    Ok("0".into())
                } else {
                    let dst = self.fresh("%c");
                    writeln!(
                        out,
                        "  {} = call {} @{}({})",
                        dst,
                        llvm_type(&ret),
                        target,
                        arg_strs.join(", ")
                    )
                    .unwrap();
                    for (ty, value) in &owned_args {
                        self.emit_release_class(ty, value, out);
                    }
                    Ok(dst)
                }
            }
            TypedExprKind::CallValue { callee, args } => {
                if let Type::CFunction(params, ret) = &callee.ty {
                    let caller = self.emit_expr(callee, out)?;
                    let target = self.fresh("%cfunc");
                    let signature = c_function_type(params, ret);
                    writeln!(out, "  {target} = bitcast i8* {caller} to {signature}*").unwrap();
                    let mut operands = Vec::new();
                    for argument in args {
                        let value = self.emit_expr(&argument.value, out)?;
                        operands.push(format!("{} {value}", llvm_type(&argument.value.ty)));
                    }
                    let operands = operands.join(", ");
                    if **ret == Type::Void {
                        writeln!(out, "  call void {target}({operands})").unwrap();
                        return Ok(String::new());
                    }
                    let result = self.fresh("%callback_result");
                    writeln!(out, "  {result} = call {} {target}({operands})", llvm_type(ret)).unwrap();
                    return Ok(result);
                }
                let closure = self.emit_expr(callee, out)?;
                let fnptr = self.fresh("%fnptr");
                writeln!(
                    out,
                    "  {} = extractvalue %velo_closure {}, 0",
                    fnptr, closure
                )
                .unwrap();
                let env = self.fresh("%envp");
                writeln!(out, "  {} = extractvalue %velo_closure {}, 1", env, closure).unwrap();
                let (params, ret) = match &callee.ty {
                    Type::Function(params, ret) => (params.clone(), ret.as_ref().clone()),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "call target has non-function type '{}'",
                            other
                        )));
                    }
                };
                let sig = closure_fn_type(&params, &ret);
                let target = self.fresh("%fptr");
                writeln!(out, "  {} = bitcast i8* {} to {}*", target, fnptr, sig).unwrap();
                let mut arg_strs = vec![format!("i8* {}", env)];
                let mut owned_args: Vec<(Type, String)> = Vec::new();
                for (a, p) in args.iter().zip(params.iter()) {
                    let owns = self.expr_owned(&a.value);
                    let value = self.emit_expr(&a.value, out)?;
                    if owns && is_managed(&a.value.ty) {
                        owned_args.push((a.value.ty.clone(), value.clone()));
                    }
                    arg_strs.push(format!("{} {}", llvm_type(p), value));
                }
                if ret == Type::Void {
                    writeln!(out, "  call void {}({})", target, arg_strs.join(", ")).unwrap();
                    for (ty, value) in &owned_args {
                        self.emit_release_class(ty, value, out);
                    }
                    Ok("0".into())
                } else {
                    let dst = self.fresh("%c");
                    writeln!(
                        out,
                        "  {} = call {} {}({})",
                        dst,
                        llvm_type(&ret),
                        target,
                        arg_strs.join(", ")
                    )
                    .unwrap();
                    for (ty, value) in &owned_args {
                        self.emit_release_class(ty, value, out);
                    }
                    Ok(dst)
                }
            }
            TypedExprKind::Construct { struct_name, args } => {
                let s = self.structs.get(struct_name).cloned().ok_or_else(|| {
                    CodegenError::Message(format!("unknown struct {struct_name}"))
                })?;
                let lty = llvm_type(&expr.ty);
                if let Some(init) = &s.init {
                    let ptr = self.fresh("%init");
                    writeln!(out, "  {} = alloca {}", ptr, lty).unwrap();
                    writeln!(out, "  store {} zeroinitializer, {}* {}", lty, lty, ptr).unwrap();
                    let mut arg_strs = vec![format!("{}* {}", lty, ptr)];
                    for (a, p) in args.iter().zip(init.params.iter()) {
                        if p.inout {
                            let target = self.emit_lvalue(&a.value, out)?;
                            arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                        } else {
                            let value = self.emit_expr(&a.value, out)?;
                            arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                        }
                    }
                    writeln!(
                        out,
                        "  call void @__velo_init_{}({})",
                        s.name,
                        arg_strs.join(", ")
                    )
                    .unwrap();
                    let value = self.fresh("%initv");
                    writeln!(out, "  {} = load {}, {}* {}", value, lty, lty, ptr).unwrap();
                    Ok(value)
                } else {
                    if s.fields.is_empty() {
                        return Ok("zeroinitializer".into());
                    }
                    let mut aggregate = "undef".to_string();
                    for (i, (arg, field)) in args.iter().zip(s.fields.iter()).enumerate() {
                        let value = self.emit_expr(&arg.value, out)?;
                        let next = self.fresh("%agg");
                        writeln!(
                            out,
                            "  {} = insertvalue {} {}, {} {}, {}",
                            next,
                            lty,
                            aggregate,
                            llvm_type(&field.ty),
                            value,
                            i
                        )
                        .unwrap();
                        aggregate = next;
                    }
                    Ok(aggregate)
                }
            }
            TypedExprKind::EnumValue {
                enum_name,
                tag,
                args,
                ..
            } => {
                let e =
                    self.enums.get(enum_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown enum {enum_name}"))
                    })?;
                let lty = format!("%enum.{}", e.name);
                if args.is_empty() {
                    let dst = self.fresh("%enumval");
                    writeln!(
                        out,
                        "  {} = insertvalue {} zeroinitializer, i32 {}, 0",
                        dst, lty, tag
                    )
                    .unwrap();
                    return Ok(dst);
                }
                let slot = self.fresh("%enumslot");
                writeln!(out, "  {} = alloca {}", slot, lty).unwrap();
                writeln!(out, "  store {} zeroinitializer, {}* {}", lty, lty, slot).unwrap();
                let tag_ptr = self.fresh("%enumtag");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 0",
                    tag_ptr, lty, lty, slot
                )
                .unwrap();
                writeln!(out, "  store i32 {}, i32* {}", tag, tag_ptr).unwrap();
                let payload_ty = format!(
                    "{{ {} }}",
                    args.iter()
                        .map(|a| llvm_type(&a.ty))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                let payload_ptr = self.fresh("%enumpayload");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 1",
                    payload_ptr, lty, lty, slot
                )
                .unwrap();
                let typed_ptr = self.fresh("%payloadcast");
                writeln!(
                    out,
                    "  {} = bitcast [{} x i8]* {} to {}*",
                    typed_ptr,
                    static_size(
                        &Type::Enum(e.name.clone()),
                        &self.structs,
                        &self.enums,
                        &self.classes
                    )
                    .saturating_sub(4),
                    payload_ptr,
                    payload_ty
                )
                .unwrap();
                let mut aggregate = "undef".to_string();
                for (i, arg) in args.iter().enumerate() {
                    let value = self.emit_expr(arg, out)?;
                    let next = self.fresh("%payloadagg");
                    writeln!(
                        out,
                        "  {} = insertvalue {} {}, {} {}, {}",
                        next,
                        payload_ty,
                        aggregate,
                        llvm_type(&arg.ty),
                        value,
                        i
                    )
                    .unwrap();
                    aggregate = next;
                }
                writeln!(
                    out,
                    "  store {} {}, {}* {}",
                    payload_ty, aggregate, payload_ty, typed_ptr
                )
                .unwrap();
                let dst = self.fresh("%enumval");
                writeln!(out, "  {} = load {}, {}* {}", dst, lty, lty, slot).unwrap();
                Ok(dst)
            }
            TypedExprKind::ConstructClass {
                class_name, args, ..
            } => {
                let c =
                    self.classes.get(class_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown class {class_name}"))
                    })?;
                let lty = format!("%class.{}", c.name);
                let size_gep = self.fresh("%classsize_gep");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* null, i64 1",
                    size_gep, lty, lty
                )
                .unwrap();
                let size = self.fresh("%classsize");
                writeln!(out, "  {} = ptrtoint {}* {} to i64", size, lty, size_gep).unwrap();
                let raw = self.fresh("%classraw");
                writeln!(out, "  {} = call i8* @malloc(i64 {})", raw, size).unwrap();
                let obj = self.fresh("%classobj");
                writeln!(out, "  {} = bitcast i8* {} to {}*", obj, raw, lty).unwrap();
                writeln!(out, "  store {} zeroinitializer, {}* {}", lty, lty, obj).unwrap();
                let meta_slot = self.fresh("%metaslot");
                writeln!(out, "  {} = bitcast {}* {} to i8**", meta_slot, lty, obj).unwrap();
                let slot_count = self.class_slots[&c.name].len();
                writeln!(
                    out,
                    "  store i8* bitcast ({{ i64, i8*, i8*, [{} x i8*] }}* @__velo_meta_{} to i8*), i8** {}",
                    slot_count, c.name, meta_slot
                )
                .unwrap();
                let strong_ptr = self.fresh("%strongptr");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 1",
                    strong_ptr, lty, lty, obj
                )
                .unwrap();
                writeln!(out, "  store i64 1, i64* {}", strong_ptr).unwrap();
                if let Some((owner, init)) = self.find_class_init(&c.name) {
                    let owner_lty = format!("%class.{}", owner);
                    let self_ptr = if owner == c.name {
                        obj.clone()
                    } else {
                        let casted = self.fresh("%parentobj");
                        writeln!(
                            out,
                            "  {} = bitcast {}* {} to {}*",
                            casted, lty, obj, owner_lty
                        )
                        .unwrap();
                        casted
                    };
                    let mut arg_strs = vec![format!("{}* {}", owner_lty, self_ptr)];
                    let mut owned_args: Vec<(Type, String)> = Vec::new();
                    for (a, p) in args.iter().zip(init.params.iter()) {
                        if p.inout {
                            let target = self.emit_lvalue(&a.value, out)?;
                            arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                        } else {
                            let owns = self.expr_owned(&a.value);
                            let value = self.emit_expr(&a.value, out)?;
                            if owns && is_managed(&a.value.ty) {
                                owned_args.push((a.value.ty.clone(), value.clone()));
                            }
                            arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                        }
                    }
                    writeln!(
                        out,
                        "  call void @__velo_init_{}({})",
                        owner,
                        arg_strs.join(", ")
                    )
                    .unwrap();
                    for (ty, value) in &owned_args {
                        self.emit_release_class(ty, value, out);
                    }
                }
                Ok(obj)
            }
            TypedExprKind::Field {
                base,
                struct_name,
                field,
                index,
                is_class,
            } => {
                let value = self.emit_expr(base, out)?;
                if *is_class {
                    let c = self.classes.get(struct_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown class {struct_name}"))
                    })?;
                    let field_ty =
                        c.all_fields
                            .get(*index)
                            .map(|f| f.ty.clone())
                            .ok_or_else(|| {
                                CodegenError::Message(format!(
                                    "class '{}' has no field index {}",
                                    struct_name, index
                                ))
                            })?;
                    let lty = format!("%class.{}", c.name);
                    let field_ptr = self.fresh("%fieldptr");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field_ptr,
                        lty,
                        lty,
                        value,
                        index + 3
                    )
                    .unwrap();
                    let dst = self.fresh("%field");
                    writeln!(
                        out,
                        "  {} = load {}, {}* {}",
                        dst,
                        llvm_type(&field_ty),
                        llvm_type(&field_ty),
                        field_ptr
                    )
                    .unwrap();
                    let storage = self.class_field_storage(struct_name, field);
                    let dst = self.apply_field_load(storage, &field_ty, &dst, out);
                    Ok(dst)
                } else {
                    let s = self.structs.get(struct_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown struct {struct_name}"))
                    })?;
                    let field_ty = s.fields.get(*index).map(|f| f.ty.clone()).ok_or_else(|| {
                        CodegenError::Message(format!(
                            "struct '{}' has no field index {}",
                            struct_name, index
                        ))
                    })?;
                    let slot = self.store_temp_value(&base.ty, &value, out);
                    let lty = llvm_type(&base.ty);
                    let field_ptr = self.fresh("%fieldptr");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field_ptr, lty, lty, slot, index
                    )
                    .unwrap();
                    let dst = self.fresh("%field");
                    writeln!(
                        out,
                        "  {} = load {}, {}* {}",
                        dst,
                        llvm_type(&field_ty),
                        llvm_type(&field_ty),
                        field_ptr
                    )
                    .unwrap();
                    Ok(dst)
                }
            }
            TypedExprKind::MethodCall {
                base,
                struct_name,
                method,
                args,
                is_class,
            } => {
                if *is_class {
                    let m = self.find_class_method(struct_name, method).ok_or_else(|| {
                        CodegenError::Message(format!(
                            "class '{}' has no method '{}'",
                            struct_name, method
                        ))
                    })?;
                    let slot = self.class_slots[struct_name]
                        .iter()
                        .position(|name| name == method)
                        .ok_or_else(|| {
                            CodegenError::Message(format!(
                                "class '{}' has no vtable slot for '{}'",
                                struct_name, method
                            ))
                        })?;
                    let obj = self.emit_expr(base, out)?;
                    let meta_slot = self.fresh("%metaslot");
                    writeln!(
                        out,
                        "  {} = bitcast {} {} to i8**",
                        meta_slot,
                        llvm_type(&base.ty),
                        obj
                    )
                    .unwrap();
                    let meta = self.fresh("%meta");
                    writeln!(out, "  {} = load i8*, i8** {}", meta, meta_slot).unwrap();
                    let slot_ptr = self.fresh("%slotptr");
                    writeln!(
                        out,
                        "  {} = getelementptr i8*, i8** {}, i64 {}",
                        slot_ptr,
                        meta,
                        slot + 3
                    )
                    .unwrap();
                    let fnptr = self.fresh("%fnptr");
                    writeln!(out, "  {} = load i8*, i8** {}", fnptr, slot_ptr).unwrap();
                    let sig = closure_fn_type(
                        &m.params.iter().map(|p| p.ty.clone()).collect::<Vec<_>>(),
                        &m.return_type,
                    );
                    let target = self.fresh("%target");
                    writeln!(out, "  {} = bitcast i8* {} to {}*", target, fnptr, sig).unwrap();
                    let mut arg_strs =
                        vec![format!("i8* {}", self.bitcast_to_i8(&obj, &base.ty, out))];
                    let mut owned_args: Vec<(Type, String)> = Vec::new();
                    for (a, p) in args.iter().zip(m.params.iter()) {
                        if p.inout {
                            let target = self.emit_lvalue(&a.value, out)?;
                            arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                        } else {
                            let owns = self.expr_owned(&a.value);
                            let value = self.emit_expr(&a.value, out)?;
                            if owns && is_managed(&a.value.ty) {
                                owned_args.push((a.value.ty.clone(), value.clone()));
                            }
                            arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                        }
                    }
                    if m.return_type == Type::Void {
                        writeln!(out, "  call void {}({})", target, arg_strs.join(", ")).unwrap();
                        for (ty, value) in &owned_args {
                            self.emit_release_class(ty, value, out);
                        }
                        Ok("0".into())
                    } else {
                        let dst = self.fresh("%call");
                        writeln!(
                            out,
                            "  {} = call {} {}({})",
                            dst,
                            llvm_type(&m.return_type),
                            target,
                            arg_strs.join(", ")
                        )
                        .unwrap();
                        for (ty, value) in &owned_args {
                            self.emit_release_class(ty, value, out);
                        }
                        Ok(dst)
                    }
                } else {
                    let m = self
                        .structs
                        .get(struct_name)
                        .and_then(|s| s.methods.iter().find(|m| &m.name == method).cloned())
                        .or_else(|| {
                            self.enums
                                .get(struct_name)
                                .and_then(|e| e.methods.iter().find(|m| &m.name == method).cloned())
                        })
                        .ok_or_else(|| {
                            CodegenError::Message(format!(
                                "type '{}' has no method '{}'",
                                struct_name, method
                            ))
                        })?;
                    let self_ptr = if m.mutating {
                        self.emit_lvalue(base, out)?
                    } else {
                        let value = self.emit_expr(base, out)?;
                        self.store_temp_value(&base.ty, &value, out)
                    };
                    let mut arg_strs = vec![format!("{}* {}", llvm_type(&base.ty), self_ptr)];
                    let mut owned_args: Vec<(Type, String)> = Vec::new();
                    for (a, p) in args.iter().zip(m.params.iter()) {
                        if p.inout {
                            let target = self.emit_lvalue(&a.value, out)?;
                            arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                        } else {
                            let owns = self.expr_owned(&a.value);
                            let value = self.emit_expr(&a.value, out)?;
                            if owns && is_managed(&a.value.ty) {
                                owned_args.push((a.value.ty.clone(), value.clone()));
                            }
                            arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                        }
                    }
                    let callee = format!("{}_{}", struct_name, m.name);
                    if m.return_type == Type::Void {
                        writeln!(out, "  call void @{}({})", callee, arg_strs.join(", ")).unwrap();
                        for (ty, value) in &owned_args {
                            self.emit_release_class(ty, value, out);
                        }
                        Ok("0".into())
                    } else {
                        let dst = self.fresh("%call");
                        writeln!(
                            out,
                            "  {} = call {} @{}({})",
                            dst,
                            llvm_type(&m.return_type),
                            callee,
                            arg_strs.join(", ")
                        )
                        .unwrap();
                        for (ty, value) in &owned_args {
                            self.emit_release_class(ty, value, out);
                        }
                        Ok(dst)
                    }
                }
            }
            TypedExprKind::OptionalField {
                base,
                struct_name,
                field,
                index,
                is_class,
            } => {
                let base_val = self.emit_expr(base, out)?;
                let inner_ty = match &base.ty {
                    Type::Optional(inner) => inner.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "optional field base has type '{}'",
                            other
                        )));
                    }
                };
                let agg = llvm_type(&base.ty);
                let has = self.fresh("%ophas");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, base_val).unwrap();
                let payload = self.fresh("%oppayload");
                writeln!(out, "  {} = extractvalue {} {}, 1", payload, agg, base_val).unwrap();
                let opt_ty = llvm_type(&expr.ty);
                let slot = self.fresh("%optslot");
                writeln!(out, "  {} = alloca {}", slot, opt_ty).unwrap();
                writeln!(
                    out,
                    "  store {} zeroinitializer, {}* {}",
                    opt_ty, opt_ty, slot
                )
                .unwrap();
                let id = self.if_count;
                self.if_count += 1;
                let some_l = format!("optsome{id}");
                let end_l = format!("optend{id}");
                writeln!(out, "  br i1 {}, label %{}, label %{}", has, some_l, end_l).unwrap();
                writeln!(out, "{}:", some_l).unwrap();
                let (field_ty, field_ptr) = if *is_class {
                    let c = self.classes.get(struct_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown class {struct_name}"))
                    })?;
                    let field_ty =
                        c.all_fields
                            .get(*index)
                            .map(|f| f.ty.clone())
                            .ok_or_else(|| {
                                CodegenError::Message(format!(
                                    "class '{}' has no field index {}",
                                    struct_name, index
                                ))
                            })?;
                    let lty = format!("%class.{}", c.name);
                    let field_ptr = self.fresh("%fieldptr");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field_ptr,
                        lty,
                        lty,
                        payload,
                        index + 3
                    )
                    .unwrap();
                    (field_ty, field_ptr)
                } else {
                    let s = self.structs.get(struct_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown struct {struct_name}"))
                    })?;
                    let field_ty = s.fields.get(*index).map(|f| f.ty.clone()).ok_or_else(|| {
                        CodegenError::Message(format!(
                            "struct '{}' has no field index {}",
                            struct_name, index
                        ))
                    })?;
                    let tmp = self.store_temp_value(&inner_ty, &payload, out);
                    let lty = llvm_type(&inner_ty);
                    let field_ptr = self.fresh("%fieldptr");
                    writeln!(
                        out,
                        "  {} = getelementptr {}, {}* {}, i32 0, i32 {}",
                        field_ptr, lty, lty, tmp, index
                    )
                    .unwrap();
                    (field_ty, field_ptr)
                };
                let value = self.fresh("%optfield");
                writeln!(
                    out,
                    "  {} = load {}, {}* {}",
                    value,
                    llvm_type(&field_ty),
                    llvm_type(&field_ty),
                    field_ptr
                )
                .unwrap();
                let value = if *is_class {
                    let storage = self.class_field_storage(struct_name, field);
                    self.apply_field_load(storage, &field_ty, &value, out)
                } else {
                    value
                };
                let p1 = self.fresh("%optval");
                writeln!(
                    out,
                    "  {} = insertvalue {} undef, {} {}, 1",
                    p1,
                    opt_ty,
                    llvm_type(&field_ty),
                    value
                )
                .unwrap();
                let p2 = self.fresh("%optval");
                writeln!(out, "  {} = insertvalue {} {}, i1 1, 0", p2, opt_ty, p1).unwrap();
                writeln!(out, "  store {} {}, {}* {}", opt_ty, p2, opt_ty, slot).unwrap();
                writeln!(out, "  br label %{}", end_l).unwrap();
                writeln!(out, "{}:", end_l).unwrap();
                let dst = self.fresh("%optres");
                writeln!(out, "  {} = load {}, {}* {}", dst, opt_ty, opt_ty, slot).unwrap();
                Ok(dst)
            }
            TypedExprKind::OptionalMethodCall {
                base,
                struct_name,
                method,
                args,
                is_class,
            } => {
                let base_val = self.emit_expr(base, out)?;
                let inner_ty = match &base.ty {
                    Type::Optional(inner) => inner.as_ref().clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "optional method base has type '{}'",
                            other
                        )));
                    }
                };
                let agg = llvm_type(&base.ty);
                let has = self.fresh("%ophas");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, base_val).unwrap();
                let payload = self.fresh("%oppayload");
                writeln!(out, "  {} = extractvalue {} {}, 1", payload, agg, base_val).unwrap();
                let ret = match &expr.ty {
                    Type::Optional(inner) => inner.as_ref().clone(),
                    Type::Void => Type::Void,
                    other => other.clone(),
                };
                let is_void = ret == Type::Void;
                let opt_ty = if is_void {
                    "void".to_string()
                } else {
                    llvm_type(&expr.ty)
                };
                let slot = if is_void {
                    String::new()
                } else {
                    let s = self.fresh("%optslot");
                    writeln!(out, "  {} = alloca {}", s, opt_ty).unwrap();
                    writeln!(out, "  store {} zeroinitializer, {}* {}", opt_ty, opt_ty, s).unwrap();
                    s
                };
                let id = self.if_count;
                self.if_count += 1;
                let some_l = format!("optsome{id}");
                let end_l = format!("optend{id}");
                writeln!(out, "  br i1 {}, label %{}, label %{}", has, some_l, end_l).unwrap();
                writeln!(out, "{}:", some_l).unwrap();

                let (m_params, m_ret) = if *is_class {
                    let m = self.find_class_method(struct_name, method).ok_or_else(|| {
                        CodegenError::Message(format!(
                            "class '{}' has no method '{}'",
                            struct_name, method
                        ))
                    })?;
                    (m.params.clone(), m.return_type.clone())
                } else {
                    let m = self
                        .structs
                        .get(struct_name)
                        .and_then(|s| s.methods.iter().find(|m| &m.name == method).cloned())
                        .or_else(|| {
                            self.enums
                                .get(struct_name)
                                .and_then(|e| e.methods.iter().find(|m| &m.name == method).cloned())
                        })
                        .ok_or_else(|| {
                            CodegenError::Message(format!(
                                "type '{}' has no method '{}'",
                                struct_name, method
                            ))
                        })?;
                    (m.params.clone(), m.return_type.clone())
                };

                let mut arg_strs = Vec::new();
                if *is_class {
                    let slot_index = self.class_slots[struct_name]
                        .iter()
                        .position(|name| name == method)
                        .ok_or_else(|| {
                            CodegenError::Message(format!(
                                "class '{}' has no vtable slot for '{}'",
                                struct_name, method
                            ))
                        })?;
                    let meta_slot = self.fresh("%metaslot");
                    writeln!(
                        out,
                        "  {} = bitcast {} {} to i8**",
                        meta_slot,
                        llvm_type(&inner_ty),
                        payload
                    )
                    .unwrap();
                    let meta = self.fresh("%meta");
                    writeln!(out, "  {} = load i8*, i8** {}", meta, meta_slot).unwrap();
                    let slot_ptr = self.fresh("%slotptr");
                    writeln!(
                        out,
                        "  {} = getelementptr i8*, i8** {}, i64 {}",
                        slot_ptr,
                        meta,
                        slot_index + 3
                    )
                    .unwrap();
                    let fnptr = self.fresh("%fnptr");
                    writeln!(out, "  {} = load i8*, i8** {}", fnptr, slot_ptr).unwrap();
                    let sig = closure_fn_type(
                        &m_params.iter().map(|p| p.ty.clone()).collect::<Vec<_>>(),
                        &m_ret,
                    );
                    let target = self.fresh("%target");
                    writeln!(out, "  {} = bitcast i8* {} to {}*", target, fnptr, sig).unwrap();
                    arg_strs.push(format!(
                        "i8* {}",
                        self.bitcast_to_i8(&payload, &inner_ty, out)
                    ));
                    for (a, p) in args.iter().zip(m_params.iter()) {
                        if p.inout {
                            let target = self.emit_lvalue(&a.value, out)?;
                            arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                        } else {
                            let value = self.emit_expr(&a.value, out)?;
                            arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                        }
                    }
                    if m_ret == Type::Void {
                        writeln!(out, "  call void {}({})", target, arg_strs.join(", ")).unwrap();
                    } else {
                        let value = self.fresh("%call");
                        writeln!(
                            out,
                            "  {} = call {} {}({})",
                            value,
                            llvm_type(&m_ret),
                            target,
                            arg_strs.join(", ")
                        )
                        .unwrap();
                        let p1 = self.fresh("%optval");
                        writeln!(
                            out,
                            "  {} = insertvalue {} undef, {} {}, 1",
                            p1,
                            opt_ty,
                            llvm_type(&m_ret),
                            value
                        )
                        .unwrap();
                        let p2 = self.fresh("%optval");
                        writeln!(out, "  {} = insertvalue {} {}, i1 1, 0", p2, opt_ty, p1).unwrap();
                        writeln!(out, "  store {} {}, {}* {}", opt_ty, p2, opt_ty, slot).unwrap();
                    }
                } else {
                    let self_ptr = self.store_temp_value(&inner_ty, &payload, out);
                    arg_strs.push(format!("{}* {}", llvm_type(&inner_ty), self_ptr));
                    for (a, p) in args.iter().zip(m_params.iter()) {
                        if p.inout {
                            let target = self.emit_lvalue(&a.value, out)?;
                            arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                        } else {
                            let value = self.emit_expr(&a.value, out)?;
                            arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                        }
                    }
                    let callee = format!("{}_{}", struct_name, method);
                    if m_ret == Type::Void {
                        writeln!(out, "  call void @{}({})", callee, arg_strs.join(", ")).unwrap();
                    } else {
                        let value = self.fresh("%call");
                        writeln!(
                            out,
                            "  {} = call {} @{}({})",
                            value,
                            llvm_type(&m_ret),
                            callee,
                            arg_strs.join(", ")
                        )
                        .unwrap();
                        let p1 = self.fresh("%optval");
                        writeln!(
                            out,
                            "  {} = insertvalue {} undef, {} {}, 1",
                            p1,
                            opt_ty,
                            llvm_type(&m_ret),
                            value
                        )
                        .unwrap();
                        let p2 = self.fresh("%optval");
                        writeln!(out, "  {} = insertvalue {} {}, i1 1, 0", p2, opt_ty, p1).unwrap();
                        writeln!(out, "  store {} {}, {}* {}", opt_ty, p2, opt_ty, slot).unwrap();
                    }
                }
                writeln!(out, "  br label %{}", end_l).unwrap();
                writeln!(out, "{}:", end_l).unwrap();
                if is_void {
                    Ok("0".into())
                } else {
                    let dst = self.fresh("%optres");
                    writeln!(out, "  {} = load {}, {}* {}", dst, opt_ty, opt_ty, slot).unwrap();
                    Ok(dst)
                }
            }
            TypedExprKind::SuperMethodCall {
                parent,
                method,
                args,
            } => {
                let m = self.find_class_method(parent, method).ok_or_else(|| {
                    CodegenError::Message(format!(
                        "superclass '{}' has no method '{}'",
                        parent, method
                    ))
                })?;
                let var = self.lookup("self").ok_or_else(|| {
                    CodegenError::Message("'super' outside a class method".into())
                })?;
                let self_ptr = self.fresh("%selfptr");
                writeln!(
                    out,
                    "  {} = load {}, {}* {}",
                    self_ptr,
                    llvm_type(&var.ty),
                    llvm_type(&var.ty),
                    var.ptr
                )
                .unwrap();
                let self_i8 = self.bitcast_to_i8(&self_ptr, &var.ty, out);
                let mut arg_strs = vec![format!("i8* {}", self_i8)];
                for (a, p) in args.iter().zip(m.params.iter()) {
                    if p.inout {
                        let target = self.emit_lvalue(&a.value, out)?;
                        arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                    } else {
                        let value = self.emit_expr(&a.value, out)?;
                        arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                    }
                }
                let callee = format!("{}_{}", parent, method);
                if m.return_type == Type::Void {
                    writeln!(out, "  call void @{}({})", callee, arg_strs.join(", ")).unwrap();
                    Ok("0".into())
                } else {
                    let dst = self.fresh("%call");
                    writeln!(
                        out,
                        "  {} = call {} @{}({})",
                        dst,
                        llvm_type(&m.return_type),
                        callee,
                        arg_strs.join(", ")
                    )
                    .unwrap();
                    Ok(dst)
                }
            }
            TypedExprKind::SuperInit { parent, args } => {
                let var = self.lookup("self").ok_or_else(|| {
                    CodegenError::Message("'super.init' outside a class initializer".into())
                })?;
                let self_ptr = self.fresh("%selfptr");
                writeln!(
                    out,
                    "  {} = load {}, {}* {}",
                    self_ptr,
                    llvm_type(&var.ty),
                    llvm_type(&var.ty),
                    var.ptr
                )
                .unwrap();
                let parent_ptr = self.fresh("%parentptr");
                let parent_ty = format!("%class.{}*", parent);
                writeln!(
                    out,
                    "  {} = bitcast {} {} to {}",
                    parent_ptr,
                    llvm_type(&var.ty),
                    self_ptr,
                    parent_ty
                )
                .unwrap();
                let parent_init = self.classes.get(parent).and_then(|c| c.init.clone());
                let mut arg_strs = vec![format!("{} {}", parent_ty, parent_ptr)];
                if let Some(init) = &parent_init {
                    for (a, p) in args.iter().zip(init.params.iter()) {
                        if p.inout {
                            let target = self.emit_lvalue(&a.value, out)?;
                            arg_strs.push(format!("{}* {}", llvm_type(&p.ty), target));
                        } else {
                            let value = self.emit_expr(&a.value, out)?;
                            arg_strs.push(format!("{} {}", llvm_type(&p.ty), value));
                        }
                    }
                }
                writeln!(
                    out,
                    "  call void @__velo_init_{}({})",
                    parent,
                    arg_strs.join(", ")
                )
                .unwrap();
                Ok("0".into())
            }
            TypedExprKind::IsClass {
                value, target_id, ..
            } => {
                let obj = self.emit_expr(value, out)?;
                if let Type::Optional(inner) = &value.ty {
                    let inner_ty = (**inner).clone();
                    let agg = llvm_type(&value.ty);
                    let has = self.fresh("%ishas");
                    writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, obj).unwrap();
                    let payload = self.fresh("%ispayload");
                    writeln!(out, "  {} = extractvalue {} {}, 1", payload, agg, obj).unwrap();
                    let slot = self.fresh("%isslot");
                    writeln!(out, "  {} = alloca i1", slot).unwrap();
                    writeln!(out, "  store i1 0, i1* {}", slot).unwrap();
                    let id = self.if_count;
                    self.if_count += 1;
                    let check_l = format!("ischeck{id}");
                    let end_l = format!("isend{id}");
                    writeln!(out, "  br i1 {}, label %{}, label %{}", has, check_l, end_l).unwrap();
                    writeln!(out, "{}:", check_l).unwrap();
                    let meta_slot = self.fresh("%metaslot");
                    writeln!(
                        out,
                        "  {} = bitcast {} {} to i8**",
                        meta_slot,
                        llvm_type(&inner_ty),
                        payload
                    )
                    .unwrap();
                    let meta = self.fresh("%meta");
                    writeln!(out, "  {} = load i8*, i8** {}", meta, meta_slot).unwrap();
                    let is_class = self.fresh("%isclass");
                    writeln!(
                        out,
                        "  {} = call i1 @velo_class_is(i8* {}, i64 {})",
                        is_class, meta, target_id
                    )
                    .unwrap();
                    writeln!(out, "  store i1 {}, i1* {}", is_class, slot).unwrap();
                    writeln!(out, "  br label %{}", end_l).unwrap();
                    writeln!(out, "{}:", end_l).unwrap();
                    let dst = self.fresh("%isres");
                    writeln!(out, "  {} = load i1, i1* {}", dst, slot).unwrap();
                    return Ok(dst);
                }
                let meta_slot = self.fresh("%metaslot");
                writeln!(
                    out,
                    "  {} = bitcast {} {} to i8**",
                    meta_slot,
                    llvm_type(&value.ty),
                    obj
                )
                .unwrap();
                let meta = self.fresh("%meta");
                writeln!(out, "  {} = load i8*, i8** {}", meta, meta_slot).unwrap();
                let is_class = self.fresh("%isclass");
                writeln!(
                    out,
                    "  {} = call i1 @velo_class_is(i8* {}, i64 {})",
                    is_class, meta, target_id
                )
                .unwrap();
                Ok(is_class)
            }
            TypedExprKind::CastClass {
                value,
                target_name,
                target_id,
                mode,
            } => {
                let obj = self.emit_expr(value, out)?;
                let target_ty = format!("%class.{}*", target_name);
                if let Type::Optional(inner) = &value.ty {
                    let inner_ty = (**inner).clone();
                    let agg = llvm_type(&value.ty);
                    let has = self.fresh("%chas");
                    writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, obj).unwrap();
                    let payload = self.fresh("%cpayload");
                    writeln!(out, "  {} = extractvalue {} {}, 1", payload, agg, obj).unwrap();
                    let id = self.if_count;
                    self.if_count += 1;
                    if *mode == CastMode::Forced {
                        let check_l = format!("castcheck{id}");
                        let ok_l = format!("castok{id}");
                        let bad_l = format!("castbad{id}");
                        writeln!(out, "  br i1 {}, label %{}, label %{}", has, check_l, bad_l)
                            .unwrap();
                        writeln!(out, "{}:", check_l).unwrap();
                        let meta_slot = self.fresh("%metaslot");
                        writeln!(
                            out,
                            "  {} = bitcast {} {} to i8**",
                            meta_slot,
                            llvm_type(&inner_ty),
                            payload
                        )
                        .unwrap();
                        let meta = self.fresh("%meta");
                        writeln!(out, "  {} = load i8*, i8** {}", meta, meta_slot).unwrap();
                        let is_class = self.fresh("%can");
                        writeln!(
                            out,
                            "  {} = call i1 @velo_class_is(i8* {}, i64 {})",
                            is_class, meta, target_id
                        )
                        .unwrap();
                        writeln!(
                            out,
                            "  br i1 {}, label %{}, label %{}",
                            is_class, ok_l, bad_l
                        )
                        .unwrap();
                        writeln!(out, "{}:", bad_l).unwrap();
                        writeln!(out, "  call void @velo_panic_bad_cast()").unwrap();
                        writeln!(out, "  unreachable").unwrap();
                        writeln!(out, "{}:", ok_l).unwrap();
                        let casted = self.fresh("%cast");
                        writeln!(
                            out,
                            "  {} = bitcast {} {} to {}",
                            casted,
                            llvm_type(&inner_ty),
                            payload,
                            target_ty
                        )
                        .unwrap();
                        return Ok(casted);
                    }
                    let opt_ty = llvm_type(&expr.ty);
                    let slot = self.fresh("%castslot");
                    writeln!(out, "  {} = alloca {}", slot, opt_ty).unwrap();
                    writeln!(
                        out,
                        "  store {} zeroinitializer, {}* {}",
                        opt_ty, opt_ty, slot
                    )
                    .unwrap();
                    let some_l = format!("castsome{id}");
                    let end_l = format!("castend{id}");
                    writeln!(out, "  br i1 {}, label %{}, label %{}", has, some_l, end_l).unwrap();
                    writeln!(out, "{}:", some_l).unwrap();
                    let meta_slot = self.fresh("%metaslot");
                    writeln!(
                        out,
                        "  {} = bitcast {} {} to i8**",
                        meta_slot,
                        llvm_type(&inner_ty),
                        payload
                    )
                    .unwrap();
                    let meta = self.fresh("%meta");
                    writeln!(out, "  {} = load i8*, i8** {}", meta, meta_slot).unwrap();
                    let is_class = self.fresh("%can");
                    writeln!(
                        out,
                        "  {} = call i1 @velo_class_is(i8* {}, i64 {})",
                        is_class, meta, target_id
                    )
                    .unwrap();
                    let casted = self.fresh("%cast");
                    writeln!(
                        out,
                        "  {} = bitcast {} {} to {}",
                        casted,
                        llvm_type(&inner_ty),
                        payload,
                        target_ty
                    )
                    .unwrap();
                    let p1 = self.fresh("%castopt");
                    writeln!(
                        out,
                        "  {} = insertvalue {} undef, {} {}, 1",
                        p1, opt_ty, target_ty, casted
                    )
                    .unwrap();
                    let p2 = self.fresh("%castopt");
                    writeln!(
                        out,
                        "  {} = insertvalue {} {}, i1 {}, 0",
                        p2, opt_ty, p1, is_class
                    )
                    .unwrap();
                    writeln!(out, "  store {} {}, {}* {}", opt_ty, p2, opt_ty, slot).unwrap();
                    writeln!(out, "  br label %{}", end_l).unwrap();
                    writeln!(out, "{}:", end_l).unwrap();
                    let dst = self.fresh("%castres");
                    writeln!(out, "  {} = load {}, {}* {}", dst, opt_ty, opt_ty, slot).unwrap();
                    return Ok(dst);
                }
                if *mode == CastMode::Static {
                    let dst = self.fresh("%cast");
                    writeln!(
                        out,
                        "  {} = bitcast {} {} to {}",
                        dst,
                        llvm_type(&value.ty),
                        obj,
                        target_ty
                    )
                    .unwrap();
                    return Ok(dst);
                }
                let meta_slot = self.fresh("%metaslot");
                writeln!(
                    out,
                    "  {} = bitcast {} {} to i8**",
                    meta_slot,
                    llvm_type(&value.ty),
                    obj
                )
                .unwrap();
                let meta = self.fresh("%meta");
                writeln!(out, "  {} = load i8*, i8** {}", meta, meta_slot).unwrap();
                let cond = self.fresh("%can");
                writeln!(
                    out,
                    "  {} = call i1 @velo_class_is(i8* {}, i64 {})",
                    cond, meta, target_id
                )
                .unwrap();
                let id = self.if_count;
                self.if_count += 1;
                let some_l = format!("castok{id}");
                let none_l = format!("castbad{id}");
                let end_l = format!("castend{id}");
                if *mode == CastMode::Forced {
                    writeln!(
                        out,
                        "  br i1 {}, label %{}, label %{}",
                        cond, some_l, none_l
                    )
                    .unwrap();
                    writeln!(out, "{}:", none_l).unwrap();
                    writeln!(out, "  call void @velo_panic_bad_cast()").unwrap();
                    writeln!(out, "  unreachable").unwrap();
                    writeln!(out, "{}:", some_l).unwrap();
                    let dst = self.fresh("%cast");
                    writeln!(
                        out,
                        "  {} = bitcast {} {} to {}",
                        dst,
                        llvm_type(&value.ty),
                        obj,
                        target_ty
                    )
                    .unwrap();
                    return Ok(dst);
                }
                let opt_ty = llvm_type(&expr.ty);
                let slot = self.fresh("%castslot");
                writeln!(out, "  {} = alloca {}", slot, opt_ty).unwrap();
                writeln!(
                    out,
                    "  store {} zeroinitializer, {}* {}",
                    opt_ty, opt_ty, slot
                )
                .unwrap();
                writeln!(out, "  br i1 {}, label %{}, label %{}", cond, some_l, end_l).unwrap();
                writeln!(out, "{}:", some_l).unwrap();
                let casted = self.fresh("%cast");
                writeln!(
                    out,
                    "  {} = bitcast {} {} to {}",
                    casted,
                    llvm_type(&value.ty),
                    obj,
                    target_ty
                )
                .unwrap();
                let p1 = self.fresh("%castopt");
                writeln!(
                    out,
                    "  {} = insertvalue {} undef, {} {}, 1",
                    p1, opt_ty, target_ty, casted
                )
                .unwrap();
                let p2 = self.fresh("%castopt");
                writeln!(out, "  {} = insertvalue {} {}, i1 1, 0", p2, opt_ty, p1).unwrap();
                writeln!(out, "  store {} {}, {}* {}", opt_ty, p2, opt_ty, slot).unwrap();
                writeln!(out, "  br label %{}", end_l).unwrap();
                writeln!(out, "{}:", end_l).unwrap();
                let dst = self.fresh("%castres");
                writeln!(out, "  {} = load {}, {}* {}", dst, opt_ty, opt_ty, slot).unwrap();
                Ok(dst)
            }
            TypedExprKind::ForceUnwrap(inner) => {
                let opt = self.emit_expr(inner, out)?;
                let opt_ty = llvm_type(&inner.ty);
                let has = self.fresh("%has");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, opt_ty, opt).unwrap();
                let ok_l = format!("unwrapok{}", self.loop_count);
                self.loop_count += 1;
                let bad_l = format!("unwrapnil{}", self.loop_count);
                self.loop_count += 1;
                writeln!(out, "  br i1 {}, label %{}, label %{}", has, ok_l, bad_l).unwrap();
                writeln!(out, "{}:", bad_l).unwrap();
                writeln!(out, "  call void @velo_panic_nil_unwrap()").unwrap();
                writeln!(out, "  unreachable").unwrap();
                writeln!(out, "{}:", ok_l).unwrap();
                let dst = self.fresh("%unwrapped");
                writeln!(out, "  {} = extractvalue {} {}, 1", dst, opt_ty, opt).unwrap();
                Ok(dst)
            }
            TypedExprKind::TryPropagate(inner) => {
                let value = self.emit_expr(inner, out)?;
                let inner_name = match &inner.ty {
                    Type::Enum(name) => name.clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'?' requires a Result, found '{}'",
                            other
                        )));
                    }
                };
                let ie =
                    self.enums.get(&inner_name).cloned().ok_or_else(|| {
                        CodegenError::Message(format!("unknown enum {inner_name}"))
                    })?;
                let ok_case = ie
                    .cases
                    .iter()
                    .find(|c| c.name == "ok")
                    .cloned()
                    .ok_or_else(|| CodegenError::Message("Result has no 'ok' case".into()))?;
                let err_case = ie
                    .cases
                    .iter()
                    .find(|c| c.name == "err")
                    .cloned()
                    .ok_or_else(|| CodegenError::Message("Result has no 'err' case".into()))?;
                let ret_ty = self
                    .current_return
                    .clone()
                    .ok_or_else(|| CodegenError::Message("'?' outside a function".into()))?;
                let ret_name = match &ret_ty {
                    Type::Enum(name) => name.clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "'?' requires the function to return a Result, found '{}'",
                            other
                        )));
                    }
                };
                let re = self
                    .enums
                    .get(&ret_name)
                    .cloned()
                    .ok_or_else(|| CodegenError::Message(format!("unknown enum {ret_name}")))?;
                let ret_err = re
                    .cases
                    .iter()
                    .find(|c| c.name == "err")
                    .cloned()
                    .ok_or_else(|| CodegenError::Message("Result has no 'err' case".into()))?;
                let err_ty = err_case.associated.first().cloned().unwrap_or(Type::Void);
                let ok_ty = ok_case.associated.first().cloned().unwrap_or(Type::Void);
                let inner_lty = llvm_type(&inner.ty);
                let tag = self.fresh("%trytag");
                writeln!(out, "  {} = extractvalue {} {}, 0", tag, inner_lty, value).unwrap();
                let is_err = self.fresh("%tryerr");
                writeln!(out, "  {} = icmp eq i32 {}, {}", is_err, tag, err_case.tag).unwrap();
                let inner_slot = self.store_temp_value(&inner.ty, &value, out);
                let inner_payload = self.fresh("%trypayload");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 1",
                    inner_payload, inner_lty, inner_lty, inner_slot
                )
                .unwrap();
                let inner_len = static_size(&inner.ty, &self.structs, &self.enums, &self.classes)
                    .saturating_sub(4);
                let err_payload_ty = format!("{{ {} }}", llvm_type(&err_ty));
                let id = self.loop_count;
                self.loop_count += 1;
                let err_l = format!("tryerr{id}");
                let ok_l = format!("tryok{id}");
                let merge_l = format!("trymerge{id}");
                writeln!(out, "  br i1 {}, label %{}, label %{}", is_err, err_l, ok_l).unwrap();

                writeln!(out, "{}:", err_l).unwrap();
                let err_cast = self.fresh("%tryerrc");
                writeln!(
                    out,
                    "  {} = bitcast [{} x i8]* {} to {}*",
                    err_cast, inner_len, inner_payload, err_payload_ty
                )
                .unwrap();
                let err_value = self.fresh("%tryerrv");
                writeln!(
                    out,
                    "  {} = load {}, {}* {}",
                    err_value, err_payload_ty, err_payload_ty, err_cast
                )
                .unwrap();
                let ret_lty = llvm_type(&ret_ty);
                let ret_slot = self.fresh("%tryretslot");
                writeln!(out, "  {} = alloca {}", ret_slot, ret_lty).unwrap();
                writeln!(
                    out,
                    "  store {} zeroinitializer, {}* {}",
                    ret_lty, ret_lty, ret_slot
                )
                .unwrap();
                let ret_tag_ptr = self.fresh("%tryrettag");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 0",
                    ret_tag_ptr, ret_lty, ret_lty, ret_slot
                )
                .unwrap();
                writeln!(out, "  store i32 {}, i32* {}", ret_err.tag, ret_tag_ptr).unwrap();
                let ret_payload = self.fresh("%tryretpayload");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 1",
                    ret_payload, ret_lty, ret_lty, ret_slot
                )
                .unwrap();
                let ret_len = static_size(&ret_ty, &self.structs, &self.enums, &self.classes)
                    .saturating_sub(4);
                let ret_cast = self.fresh("%tryretc");
                writeln!(
                    out,
                    "  {} = bitcast [{} x i8]* {} to {}*",
                    ret_cast, ret_len, ret_payload, err_payload_ty
                )
                .unwrap();
                writeln!(
                    out,
                    "  store {} {}, {}* {}",
                    err_payload_ty, err_value, err_payload_ty, ret_cast
                )
                .unwrap();
                let ret_value = self.fresh("%tryretv");
                writeln!(
                    out,
                    "  {} = load {}, {}* {}",
                    ret_value, ret_lty, ret_lty, ret_slot
                )
                .unwrap();
                self.emit_release_all_owned(out);
                writeln!(out, "  ret {} {}", ret_lty, ret_value).unwrap();

                writeln!(out, "{}:", ok_l).unwrap();
                let ok_payload = self.fresh("%tryokpayload");
                writeln!(
                    out,
                    "  {} = getelementptr {}, {}* {}, i32 0, i32 1",
                    ok_payload, inner_lty, inner_lty, inner_slot
                )
                .unwrap();
                let ok_payload_ty = format!("{{ {} }}", llvm_type(&ok_ty));
                let ok_cast = self.fresh("%tryokc");
                writeln!(
                    out,
                    "  {} = bitcast [{} x i8]* {} to {}*",
                    ok_cast, inner_len, ok_payload, ok_payload_ty
                )
                .unwrap();
                let ok_agg = self.fresh("%tryokagg");
                writeln!(
                    out,
                    "  {} = load {}, {}* {}",
                    ok_agg, ok_payload_ty, ok_payload_ty, ok_cast
                )
                .unwrap();
                let ok_value = self.fresh("%tryokv");
                writeln!(
                    out,
                    "  {} = extractvalue {} {}, 0",
                    ok_value, ok_payload_ty, ok_agg
                )
                .unwrap();
                writeln!(out, "  br label %{}", merge_l).unwrap();
                writeln!(out, "{}:", merge_l).unwrap();
                let phi = self.fresh("%tryphi");
                writeln!(
                    out,
                    "  {} = phi {} [ {}, %{} ]",
                    phi,
                    llvm_type(&ok_ty),
                    ok_value,
                    ok_l
                )
                .unwrap();
                Ok(phi)
            }
            TypedExprKind::InjectOptional(inner) => {
                let payload = self.emit_expr(inner, out)?;
                let opt_ty = llvm_type(&expr.ty);
                let with_payload = self.fresh("%opt");
                writeln!(
                    out,
                    "  {} = insertvalue {} undef, {} {}, 1",
                    with_payload,
                    opt_ty,
                    llvm_type(&inner.ty),
                    payload
                )
                .unwrap();
                let dst = self.fresh("%opt");
                writeln!(
                    out,
                    "  {} = insertvalue {} {}, i1 1, 0",
                    dst, opt_ty, with_payload
                )
                .unwrap();
                Ok(dst)
            }
            TypedExprKind::NilCoalesce { left, right } => {
                self.emit_nil_coalesce(left, right, &expr.ty, out)
            }
            TypedExprKind::Range {
                start,
                end,
                inclusive,
            } => {
                let start_val = self.emit_expr(start, out)?;
                let mut end_val = self.emit_expr(end, out)?;
                if *inclusive {
                    let next = self.fresh("%range_next");
                    writeln!(out, "  {} = add i64 {}, 1", next, end_val).unwrap();
                    end_val = next;
                }
                let range_ty = llvm_type(&expr.ty);
                let with_start = self.fresh("%range");
                writeln!(
                    out,
                    "  {} = insertvalue {} undef, i64 {}, 0",
                    with_start, range_ty, start_val
                )
                .unwrap();
                let dst = self.fresh("%range");
                writeln!(
                    out,
                    "  {} = insertvalue {} {}, i64 {}, 1",
                    dst, range_ty, with_start, end_val
                )
                .unwrap();
                Ok(dst)
            }
        }
    }

    fn emit_logical(
        &mut self,
        op: BinaryOp,
        left: &TypedExpr,
        right: &TypedExpr,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let id = self.if_count;
        self.if_count += 1;
        let rhs_l = format!("logicrhs{id}");
        let end_l = format!("logicend{id}");

        let slot = self.fresh("%logic");
        writeln!(out, "  {} = alloca i1", slot).unwrap();
        let l = self.emit_expr(left, out)?;

        // `&&` stops at false, `||` stops at true.
        let short_value = if op == BinaryOp::And { "0" } else { "1" };
        writeln!(out, "  store i1 {}, i1* {}", short_value, slot).unwrap();
        if op == BinaryOp::And {
            writeln!(out, "  br i1 {}, label %{}, label %{}", l, rhs_l, end_l).unwrap();
        } else {
            writeln!(out, "  br i1 {}, label %{}, label %{}", l, end_l, rhs_l).unwrap();
        }

        writeln!(out, "{}:", rhs_l).unwrap();
        let r = self.emit_expr(right, out)?;
        writeln!(out, "  store i1 {}, i1* {}", r, slot).unwrap();
        writeln!(out, "  br label %{}", end_l).unwrap();

        writeln!(out, "{}:", end_l).unwrap();
        let dst = self.fresh("%logicval");
        writeln!(out, "  {} = load i1, i1* {}", dst, slot).unwrap();
        Ok(dst)
    }

    fn emit_binary(
        &mut self,
        op: BinaryOp,
        left: &TypedExpr,
        right: &TypedExpr,
        result_ty: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            return self.emit_logical(op, left, right, out);
        }
        let l = self.emit_expr(left, out)?;
        let r = self.emit_expr(right, out)?;
        let operand_ty = &left.ty;
        let _ = result_ty;
        match op {
            BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor => {
                let instruction = match op {
                    BinaryOp::BitAnd => "and",
                    BinaryOp::BitOr => "or",
                    _ => "xor",
                };
                let ty = llvm_type(operand_ty);
                let value = self.fresh("%bits");
                writeln!(out, "  {value} = {instruction} {ty} {l}, {r}").unwrap();
                Ok(value)
            }
            BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::AddWrap
            | BinaryOp::SubWrap
            | BinaryOp::MulWrap => {
                let dst = self.fresh("%b");
                match operand_ty {
                    Type::String => {
                        writeln!(
                            out,
                            "  {} = call %velo_string @velo_string_concat(%velo_string {}, %velo_string {})",
                            dst, l, r
                        )
                        .unwrap();
                    }
                    t if t.is_integer() => {
                        let lty = llvm_type(t);
                        let (_, signed) = t.integer_info().unwrap();
                        let wrapped = matches!(
                            op,
                            BinaryOp::AddWrap | BinaryOp::SubWrap | BinaryOp::MulWrap
                        );
                        let inst = match op {
                            BinaryOp::Add | BinaryOp::AddWrap => "add",
                            BinaryOp::Sub | BinaryOp::SubWrap => "sub",
                            _ => "mul",
                        };
                        if wrapped {
                            writeln!(out, "  {} = {} {} {}, {}", dst, inst, lty, l, r).unwrap();
                        } else {
                            let prefix = if signed { "s" } else { "u" };
                            let pair = self.fresh("%ov");
                            writeln!(
                                out,
                                "  {} = call {{ {}, i1 }} @llvm.{}{}.with.overflow.{}({} {}, {} {})",
                                pair, lty, prefix, inst, lty, lty, l, lty, r
                            )
                            .unwrap();
                            let value = self.fresh("%ovval");
                            writeln!(
                                out,
                                "  {} = extractvalue {{ {}, i1 }} {}, 0",
                                value, lty, pair
                            )
                            .unwrap();
                            let overflowed = self.fresh("%ovf");
                            writeln!(
                                out,
                                "  {} = extractvalue {{ {}, i1 }} {}, 1",
                                overflowed, lty, pair
                            )
                            .unwrap();
                            let id = self.loop_count;
                            self.loop_count += 1;
                            let bad_l = format!("arith_overflow{id}");
                            let ok_l = format!("arith_ok{id}");
                            writeln!(
                                out,
                                "  br i1 {}, label %{}, label %{}",
                                overflowed, bad_l, ok_l
                            )
                            .unwrap();
                            writeln!(out, "{}:", bad_l).unwrap();
                            writeln!(out, "  call void @velo_panic_overflow()").unwrap();
                            writeln!(out, "  unreachable").unwrap();
                            writeln!(out, "{}:", ok_l).unwrap();
                            writeln!(out, "  {} = add {} {}, {}", dst, lty, value, 0).unwrap();
                        }
                    }
                    Type::Double | Type::Float => {
                        let lty = llvm_type(operand_ty);
                        let inst = match op {
                            BinaryOp::Add | BinaryOp::AddWrap => "fadd",
                            BinaryOp::Sub | BinaryOp::SubWrap => "fsub",
                            _ => "fmul",
                        };
                        writeln!(out, "  {} = {} {} {}, {}", dst, inst, lty, l, r).unwrap();
                    }
                    other => {
                        return Err(CodegenError::Message(format!(
                            "unsupported arithmetic type '{}'",
                            other
                        )));
                    }
                }
                Ok(dst)
            }
            BinaryOp::Div | BinaryOp::Mod => match operand_ty {
                t if t.is_integer() => {
                    let lty = llvm_type(t);
                    let (_, signed) = t.integer_info().unwrap();
                    let id = self.loop_count;
                    self.loop_count += 1;
                    let ok_l = format!("divok{id}");
                    let bad_l = format!("divzero{id}");
                    let iszero = self.fresh("%dz");
                    writeln!(out, "  {} = icmp eq {} {}, 0", iszero, lty, r).unwrap();
                    writeln!(out, "  br i1 {}, label %{}, label %{}", iszero, bad_l, ok_l).unwrap();
                    writeln!(out, "{}:", bad_l).unwrap();
                    writeln!(out, "  call void @velo_panic_div_zero()").unwrap();
                    writeln!(out, "  unreachable").unwrap();
                    writeln!(out, "{}:", ok_l).unwrap();
                    let dst = self.fresh("%b");
                    let inst = match (matches!(op, BinaryOp::Div), signed) {
                        (true, true) => "sdiv",
                        (true, false) => "udiv",
                        (false, true) => "srem",
                        (false, false) => "urem",
                    };
                    writeln!(out, "  {} = {} {} {}, {}", dst, inst, lty, l, r).unwrap();
                    Ok(dst)
                }
                Type::Double | Type::Float => {
                    let lty = llvm_type(operand_ty);
                    let inst = if matches!(op, BinaryOp::Div) {
                        "fdiv"
                    } else {
                        "frem"
                    };
                    let dst = self.fresh("%b");
                    writeln!(out, "  {} = {} {} {}, {}", dst, inst, lty, l, r).unwrap();
                    Ok(dst)
                }
                other => Err(CodegenError::Message(format!(
                    "unsupported arithmetic type '{}'",
                    other
                ))),
            },
            BinaryOp::Eq | BinaryOp::Neq => {
                if matches!(left.kind, TypedExprKind::Nil)
                    || matches!(right.kind, TypedExprKind::Nil)
                {
                    let has = self.fresh("%nhas");
                    let agg = llvm_type(operand_ty);
                    let subject = if matches!(left.kind, TypedExprKind::Nil) {
                        &r
                    } else {
                        &l
                    };
                    writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, subject).unwrap();
                    // `optional == nil` is `!has`; `optional != nil` is `has`.
                    if matches!(op, BinaryOp::Neq) {
                        return Ok(has);
                    }
                    let dst = self.fresh("%nnot");
                    writeln!(out, "  {} = xor i1 {}, 1", dst, has).unwrap();
                    return Ok(dst);
                }
                let eq = self.emit_value_eq(&l, &r, operand_ty, out)?;
                if matches!(op, BinaryOp::Neq) {
                    let dst = self.fresh("%ne");
                    writeln!(out, "  {} = xor i1 {}, 1", dst, eq).unwrap();
                    Ok(dst)
                } else {
                    Ok(eq)
                }
            }
            BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte => {
                let dst = self.fresh("%b");
                match operand_ty {
                    t if t.is_integer() => {
                        let (_, signed) = t.integer_info().unwrap();
                        let pred = match (op, signed) {
                            (BinaryOp::Lt, true) => "slt",
                            (BinaryOp::Lte, true) => "sle",
                            (BinaryOp::Gt, true) => "sgt",
                            (_, true) => "sge",
                            (BinaryOp::Lt, false) => "ult",
                            (BinaryOp::Lte, false) => "ule",
                            (BinaryOp::Gt, false) => "ugt",
                            (_, false) => "uge",
                        };
                        writeln!(
                            out,
                            "  {} = icmp {} {} {}, {}",
                            dst,
                            pred,
                            llvm_type(t),
                            l,
                            r
                        )
                        .unwrap();
                    }
                    Type::Double | Type::Float => {
                        let pred = match op {
                            BinaryOp::Lt => "olt",
                            BinaryOp::Lte => "ole",
                            BinaryOp::Gt => "ogt",
                            _ => "oge",
                        };
                        writeln!(
                            out,
                            "  {} = fcmp {} {} {}, {}",
                            dst,
                            pred,
                            llvm_type(operand_ty),
                            l,
                            r
                        )
                        .unwrap();
                    }
                    other => {
                        return Err(CodegenError::Message(format!(
                            "unsupported comparison type '{}'",
                            other
                        )));
                    }
                }
                Ok(dst)
            }
            BinaryOp::And | BinaryOp::Or => unreachable!("logical operators are emitted earlier"),
        }
    }

    fn emit_convert(
        &mut self,
        from: &Type,
        to: &Type,
        val: &str,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        if from == to {
            return Ok(val.to_string());
        }
        let from_ty = llvm_type(from);
        let to_ty = llvm_type(to);
        let dst = self.fresh("%conv");
        match (from, to) {
            (f, t) if f.is_integer() && t.is_integer() => {
                let (fb, fs) = f.integer_info().unwrap();
                let (tb, _) = t.integer_info().unwrap();
                let inst = if tb > fb {
                    if fs { "sext" } else { "zext" }
                } else if tb < fb {
                    "trunc"
                } else {
                    return Ok(val.to_string());
                };
                writeln!(out, "  {} = {} {} {} to {}", dst, inst, from_ty, val, to_ty).unwrap();
            }
            (Type::Character, t) if t.is_integer() => {
                let (tb, _) = t.integer_info().unwrap();
                if tb >= 32 {
                    writeln!(out, "  {} = zext i32 {} to {}", dst, val, to_ty).unwrap();
                } else {
                    writeln!(out, "  {} = trunc i32 {} to {}", dst, val, to_ty).unwrap();
                }
            }
            (f, Type::Character) if f.is_integer() => {
                writeln!(out, "  {} = trunc {} {} to i32", dst, from_ty, val).unwrap();
            }
            (f, t) if f.is_integer() && t.is_float() => {
                let (_, signed) = f.integer_info().unwrap();
                let inst = if signed { "sitofp" } else { "uitofp" };
                writeln!(out, "  {} = {} {} {} to {}", dst, inst, from_ty, val, to_ty).unwrap();
            }
            (f, t) if f.is_float() && t.is_integer() => {
                let (_, signed) = t.integer_info().unwrap();
                let inst = if signed { "fptosi" } else { "fptoui" };
                writeln!(out, "  {} = {} {} {} to {}", dst, inst, from_ty, val, to_ty).unwrap();
            }
            (Type::Float, Type::Double) => {
                writeln!(out, "  {} = fpext float {} to double", dst, val).unwrap();
            }
            (Type::Double, Type::Float) => {
                writeln!(out, "  {} = fptrunc double {} to float", dst, val).unwrap();
            }
            (Type::Character, Type::String) => {
                writeln!(
                    out,
                    "  {} = call %velo_string @velo_to_string_char(i32 {})",
                    dst, val
                )
                .unwrap();
            }
            (f, t) => {
                return Err(CodegenError::Message(format!(
                    "cannot convert '{}' to '{}'",
                    f, t
                )));
            }
        }
        Ok(dst)
    }

    fn type_symbol(ty: &Type) -> String {
        format!("{ty}")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    }

    /// Emits (once) a `bool(i8*, i8*)` helper that structurally compares two
    /// values of `ty`, and returns its symbol name.
    fn ensure_eq_helper(&mut self, ty: &Type) -> Result<String, CodegenError> {
        let name = format!("velo_eq_{}", Self::type_symbol(ty));
        if self.helpers.contains_key(&name) {
            return Ok(name);
        }
        self.helpers.insert(name.clone(), String::new());
        let lty = llvm_type(ty);
        let mut body = String::new();
        writeln!(body, "define internal i1 @{}(i8* %a, i8* %b) {{", name).unwrap();
        writeln!(body, "entry:").unwrap();
        let pa = self.fresh("%eqa");
        writeln!(body, "  {} = bitcast i8* %a to {}*", pa, lty).unwrap();
        let pb = self.fresh("%eqb");
        writeln!(body, "  {} = bitcast i8* %b to {}*", pb, lty).unwrap();
        let va = self.fresh("%eqva");
        writeln!(body, "  {} = load {}, {}* {}", va, lty, lty, pa).unwrap();
        let vb = self.fresh("%eqvb");
        writeln!(body, "  {} = load {}, {}* {}", vb, lty, lty, pb).unwrap();
        let eq = self.emit_value_eq(&va, &vb, ty, &mut body)?;
        writeln!(body, "  ret i1 {}", eq).unwrap();
        writeln!(body, "}}").unwrap();
        self.helpers.insert(name.clone(), body);
        Ok(name)
    }

    /// Emits (once) an `i32(i8*, i8*)` ordering helper for `ty`.
    fn ensure_cmp_helper(&mut self, ty: &Type) -> Result<String, CodegenError> {
        let name = format!("velo_cmp_{}", Self::type_symbol(ty));
        if self.helpers.contains_key(&name) {
            return Ok(name);
        }
        self.helpers.insert(name.clone(), String::new());
        let lty = llvm_type(ty);
        let mut body = String::new();
        writeln!(body, "define internal i32 @{}(i8* %a, i8* %b) {{", name).unwrap();
        writeln!(body, "entry:").unwrap();
        let pa = self.fresh("%cmpa");
        writeln!(body, "  {} = bitcast i8* %a to {}*", pa, lty).unwrap();
        let pb = self.fresh("%cmpb");
        writeln!(body, "  {} = bitcast i8* %b to {}*", pb, lty).unwrap();
        let va = self.fresh("%cmpva");
        writeln!(body, "  {} = load {}, {}* {}", va, lty, lty, pa).unwrap();
        let vb = self.fresh("%cmpvb");
        writeln!(body, "  {} = load {}, {}* {}", vb, lty, lty, pb).unwrap();
        let cmp = self.emit_value_cmp(&va, &vb, ty, &mut body)?;
        writeln!(body, "  ret i32 {}", cmp).unwrap();
        writeln!(body, "}}").unwrap();
        self.helpers.insert(name.clone(), body);
        Ok(name)
    }

    /// Emits the runtime hook that installs the structural equality helper,
    /// then returns the callback kind understood by the C runtime.
    fn key_kind_for(&mut self, ty: &Type, out: &mut String) -> Result<i32, CodegenError> {
        if let Some(kind) = key_kind(ty) {
            return Ok(kind);
        }
        match ty {
            Type::Named(_, _) | Type::Enum(_) | Type::Tuple(_) | Type::Optional(_) => {
                let name = self.ensure_eq_helper(ty)?;
                writeln!(
                    out,
                    "  call void @velo_key_eq_use(i8* bitcast (i1 (i8*, i8*)* @{} to i8*))",
                    name
                )
                .unwrap();
                Ok(100)
            }
            _ => Err(CodegenError::Message(format!(
                "type '{}' is not a valid map key",
                ty
            ))),
        }
    }

    /// Installs the structural ordering helper and returns the runtime sort
    /// kind.
    fn sort_kind_for(&mut self, ty: &Type, out: &mut String) -> Result<i32, CodegenError> {
        if let Some(kind) = key_kind(ty) {
            return Ok(kind);
        }
        match ty {
            Type::Named(_, _) | Type::Enum(_) | Type::Tuple(_) | Type::Optional(_) => {
                let name = self.ensure_cmp_helper(ty)?;
                writeln!(
                    out,
                    "  call void @velo_list_sort_use(i8* bitcast (i32 (i8*, i8*)* @{} to i8*))",
                    name
                )
                .unwrap();
                Ok(100)
            }
            _ => Err(CodegenError::Message(format!(
                "'sort' does not support element type '{}'",
                ty
            ))),
        }
    }

    fn emit_value_cmp(
        &mut self,
        l: &str,
        r: &str,
        ty: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        match ty {
            t if t.is_integer() => {
                let signed = t.integer_info().map(|(_, s)| s).unwrap_or(true);
                let lty = llvm_type(t);
                let lt = self.fresh("%cmplt");
                writeln!(
                    out,
                    "  {} = icmp {} {} {}, {}",
                    lt,
                    if signed { "slt" } else { "ult" },
                    lty,
                    l,
                    r
                )
                .unwrap();
                let gt = self.fresh("%cmpgt");
                writeln!(
                    out,
                    "  {} = icmp {} {} {}, {}",
                    gt,
                    if signed { "sgt" } else { "ugt" },
                    lty,
                    l,
                    r
                )
                .unwrap();
                let pos = self.fresh("%cmppos");
                writeln!(out, "  {} = select i1 {}, i32 1, i32 0", pos, gt).unwrap();
                let dst = self.fresh("%cmp");
                writeln!(out, "  {} = select i1 {}, i32 -1, i32 {}", dst, lt, pos).unwrap();
                Ok(dst)
            }
            Type::Character => {
                let lt = self.fresh("%cmplt");
                writeln!(out, "  {} = icmp ult i32 {}, {}", lt, l, r).unwrap();
                let gt = self.fresh("%cmpgt");
                writeln!(out, "  {} = icmp ugt i32 {}, {}", gt, l, r).unwrap();
                let pos = self.fresh("%cmppos");
                writeln!(out, "  {} = select i1 {}, i32 1, i32 0", pos, gt).unwrap();
                let dst = self.fresh("%cmp");
                writeln!(out, "  {} = select i1 {}, i32 -1, i32 {}", dst, lt, pos).unwrap();
                Ok(dst)
            }
            Type::Bool => {
                let li = self.fresh("%cmpi");
                writeln!(out, "  {} = zext i1 {} to i32", li, l).unwrap();
                let ri = self.fresh("%cmpi");
                writeln!(out, "  {} = zext i1 {} to i32", ri, r).unwrap();
                let lt = self.fresh("%cmplt");
                writeln!(out, "  {} = icmp slt i32 {}, {}", lt, li, ri).unwrap();
                let gt = self.fresh("%cmpgt");
                writeln!(out, "  {} = icmp sgt i32 {}, {}", gt, li, ri).unwrap();
                let pos = self.fresh("%cmppos");
                writeln!(out, "  {} = select i1 {}, i32 1, i32 0", pos, gt).unwrap();
                let dst = self.fresh("%cmp");
                writeln!(out, "  {} = select i1 {}, i32 -1, i32 {}", dst, lt, pos).unwrap();
                Ok(dst)
            }
            Type::Double | Type::Float => {
                let lty = llvm_type(ty);
                let lt = self.fresh("%cmplt");
                writeln!(out, "  {} = fcmp olt {} {}, {}", lt, lty, l, r).unwrap();
                let gt = self.fresh("%cmpgt");
                writeln!(out, "  {} = fcmp ogt {} {}, {}", gt, lty, l, r).unwrap();
                let pos = self.fresh("%cmppos");
                writeln!(out, "  {} = select i1 {}, i32 1, i32 0", pos, gt).unwrap();
                let dst = self.fresh("%cmp");
                writeln!(out, "  {} = select i1 {}, i32 -1, i32 {}", dst, lt, pos).unwrap();
                Ok(dst)
            }
            Type::String => {
                let dst = self.fresh("%cmpstr");
                writeln!(
                    out,
                    "  {} = call i32 @velo_string_compare(%velo_string {}, %velo_string {})",
                    dst, l, r
                )
                .unwrap();
                Ok(dst)
            }
            Type::Tuple(items) => {
                let agg = llvm_type(ty);
                let mut acc = "0".to_string();
                for (i, item) in items.iter().enumerate() {
                    let lv = self.fresh("%cmpel");
                    writeln!(out, "  {} = extractvalue {} {}, {}", lv, agg, l, i).unwrap();
                    let rv = self.fresh("%cmpel");
                    writeln!(out, "  {} = extractvalue {} {}, {}", rv, agg, r, i).unwrap();
                    let c = self.emit_value_cmp(&lv, &rv, item, out)?;
                    let nonzero = self.fresh("%cmpnz");
                    writeln!(out, "  {} = icmp ne i32 {}, 0", nonzero, acc).unwrap();
                    let next = self.fresh("%cmpnext");
                    writeln!(out, "  {} = select i1 {}, i32 {}, i32 {}", next, nonzero, acc, c)
                        .unwrap();
                    acc = next;
                }
                Ok(acc)
            }
            Type::Named(name, _) => {
                let s = self.structs.get(name).cloned().ok_or_else(|| {
                    CodegenError::Message(format!("unknown struct {name}"))
                })?;
                let agg = llvm_type(ty);
                let mut acc = "0".to_string();
                for (i, field) in s.fields.iter().enumerate() {
                    let lv = self.fresh("%cmpfield");
                    writeln!(out, "  {} = extractvalue {} {}, {}", lv, agg, l, i).unwrap();
                    let rv = self.fresh("%cmpfield");
                    writeln!(out, "  {} = extractvalue {} {}, {}", rv, agg, r, i).unwrap();
                    let c = self.emit_value_cmp(&lv, &rv, &field.ty, out)?;
                    let nonzero = self.fresh("%cmpnz");
                    writeln!(out, "  {} = icmp ne i32 {}, 0", nonzero, acc).unwrap();
                    let next = self.fresh("%cmpnext");
                    writeln!(out, "  {} = select i1 {}, i32 {}, i32 {}", next, nonzero, acc, c)
                        .unwrap();
                    acc = next;
                }
                Ok(acc)
            }
            Type::Enum(name) => {
                let e = self.enums.get(name).cloned().ok_or_else(|| {
                    CodegenError::Message(format!("unknown enum {name}"))
                })?;
                let agg = llvm_type(ty);
                let l_tag = self.fresh("%cmptag");
                writeln!(out, "  {} = extractvalue {} {}, 0", l_tag, agg, l).unwrap();
                let r_tag = self.fresh("%cmptag");
                writeln!(out, "  {} = extractvalue {} {}, 0", r_tag, agg, r).unwrap();
                let lt = self.fresh("%cmptaglt");
                writeln!(out, "  {} = icmp slt i32 {}, {}", lt, l_tag, r_tag).unwrap();
                let gt = self.fresh("%cmptaggt");
                writeln!(out, "  {} = icmp sgt i32 {}, {}", gt, l_tag, r_tag).unwrap();
                let pos = self.fresh("%cmppos");
                writeln!(out, "  {} = select i1 {}, i32 1, i32 0", pos, gt).unwrap();
                let mut acc = self.fresh("%cmptag");
                writeln!(out, "  {} = select i1 {}, i32 -1, i32 {}", acc, lt, pos).unwrap();
                if e.cases.iter().any(|c| !c.associated.is_empty()) {
                    let payload_size = e
                        .cases
                        .iter()
                        .map(|c| {
                            c.associated
                                .iter()
                                .map(|t| {
                                    static_size(t, &self.structs, &self.enums, &self.classes)
                                })
                                .sum::<usize>()
                        })
                        .max()
                        .unwrap_or(0);
                    let payload_size = if payload_size == 0 {
                        1
                    } else {
                        (payload_size + 7) / 8 * 8
                    };
                    let l_payload = self.fresh("%cmppayl");
                    writeln!(out, "  {} = extractvalue {} {}, 1", l_payload, agg, l).unwrap();
                    let r_payload = self.fresh("%cmppayr");
                    writeln!(out, "  {} = extractvalue {} {}, 1", r_payload, agg, r).unwrap();
                    let l_slot = self.fresh("%cmppayls");
                    writeln!(out, "  {} = alloca [{} x i8]", l_slot, payload_size).unwrap();
                    writeln!(
                        out,
                        "  store [{} x i8] {}, [{} x i8]* {}",
                        payload_size, l_payload, payload_size, l_slot
                    )
                    .unwrap();
                    let r_slot = self.fresh("%cmppayrs");
                    writeln!(out, "  {} = alloca [{} x i8]", r_slot, payload_size).unwrap();
                    writeln!(
                        out,
                        "  store [{} x i8] {}, [{} x i8]* {}",
                        payload_size, r_payload, payload_size, r_slot
                    )
                    .unwrap();
                    for case in &e.cases {
                        if case.associated.is_empty() {
                            continue;
                        }
                        let case_ty = format!(
                            "{{ {} }}",
                            case.associated
                                .iter()
                                .map(llvm_type)
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                        let l_ptr = self.fresh("%cmppaylp");
                        writeln!(
                            out,
                            "  {} = bitcast [{} x i8]* {} to {}*",
                            l_ptr, payload_size, l_slot, case_ty
                        )
                        .unwrap();
                        let r_ptr = self.fresh("%cmppayrp");
                        writeln!(
                            out,
                            "  {} = bitcast [{} x i8]* {} to {}*",
                            r_ptr, payload_size, r_slot, case_ty
                        )
                        .unwrap();
                        let l_agg = self.fresh("%cmppaylv");
                        writeln!(
                            out,
                            "  {} = load {}, {}* {}",
                            l_agg, case_ty, case_ty, l_ptr
                        )
                        .unwrap();
                        let r_agg = self.fresh("%cmppayrv");
                        writeln!(
                            out,
                            "  {} = load {}, {}* {}",
                            r_agg, case_ty, case_ty, r_ptr
                        )
                        .unwrap();
                        let mut case_cmp = "0".to_string();
                        for (i, fty) in case.associated.iter().enumerate() {
                            let lv = self.fresh("%cmppayf");
                            writeln!(
                                out,
                                "  {} = extractvalue {} {}, {}",
                                lv, case_ty, l_agg, i
                            )
                            .unwrap();
                            let rv = self.fresh("%cmppayf");
                            writeln!(
                                out,
                                "  {} = extractvalue {} {}, {}",
                                rv, case_ty, r_agg, i
                            )
                            .unwrap();
                            let c = self.emit_value_cmp(&lv, &rv, fty, out)?;
                            let nonzero = self.fresh("%cmpnz");
                            writeln!(out, "  {} = icmp ne i32 {}, 0", nonzero, case_cmp)
                                .unwrap();
                            let next = self.fresh("%cmpnext");
                            writeln!(
                                out,
                                "  {} = select i1 {}, i32 {}, i32 {}",
                                next, nonzero, case_cmp, c
                            )
                            .unwrap();
                            case_cmp = next;
                        }
                        let same_case = self.fresh("%cmptageq");
                        writeln!(
                            out,
                            "  {} = icmp eq i32 {}, {}",
                            same_case, l_tag, case.tag
                        )
                        .unwrap();
                        let pair_eq = self.fresh("%cmptageq");
                        writeln!(
                            out,
                            "  {} = icmp eq i32 {}, {}",
                            pair_eq, l_tag, r_tag
                        )
                        .unwrap();
                        let tag_eq = self.fresh("%cmptageq");
                        writeln!(out, "  {} = and i1 {}, {}", tag_eq, pair_eq, same_case)
                            .unwrap();
                        let next = self.fresh("%cmpcase");
                        writeln!(
                            out,
                            "  {} = select i1 {}, i32 {}, i32 {}",
                            next, tag_eq, case_cmp, acc
                        )
                        .unwrap();
                        acc = next;
                    }
                }
                Ok(acc)
            }
            Type::Optional(inner) => {
                let agg = llvm_type(ty);
                let l_has = self.fresh("%cmphasl");
                writeln!(out, "  {} = extractvalue {} {}, 0", l_has, agg, l).unwrap();
                let r_has = self.fresh("%cmphasr");
                writeln!(out, "  {} = extractvalue {} {}, 0", r_has, agg, r).unwrap();
                let li = self.fresh("%cmphasi");
                writeln!(out, "  {} = zext i1 {} to i32", li, l_has).unwrap();
                let ri = self.fresh("%cmphasi");
                writeln!(out, "  {} = zext i1 {} to i32", ri, r_has).unwrap();
                let lt = self.fresh("%cmplt");
                writeln!(out, "  {} = icmp slt i32 {}, {}", lt, li, ri).unwrap();
                let gt = self.fresh("%cmpgt");
                writeln!(out, "  {} = icmp sgt i32 {}, {}", gt, li, ri).unwrap();
                let pos = self.fresh("%cmppos");
                writeln!(out, "  {} = select i1 {}, i32 1, i32 0", pos, gt).unwrap();
                let has_cmp = self.fresh("%cmphas");
                writeln!(out, "  {} = select i1 {}, i32 -1, i32 {}", has_cmp, lt, pos).unwrap();
                let l_payload = self.fresh("%cmppl");
                writeln!(out, "  {} = extractvalue {} {}, 1", l_payload, agg, l).unwrap();
                let r_payload = self.fresh("%cmppr");
                writeln!(out, "  {} = extractvalue {} {}, 1", r_payload, agg, r).unwrap();
                let payload_cmp = self.emit_value_cmp(&l_payload, &r_payload, inner, out)?;
                let eq_has = self.fresh("%cmpeqh");
                writeln!(out, "  {} = icmp eq i1 {}, {}", eq_has, l_has, r_has).unwrap();
                let dst = self.fresh("%cmpopt");
                writeln!(
                    out,
                    "  {} = select i1 {}, i32 {}, i32 {}",
                    dst, eq_has, payload_cmp, has_cmp
                )
                .unwrap();
                Ok(dst)
            }
            _ => Ok("0".to_string()),
        }
    }

    fn emit_value_eq(
        &mut self,
        l: &str,
        r: &str,
        ty: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        match ty {
            Type::Ptr | Type::Pointer(_) => {
                let result = self.fresh("%ptr_eq");
                writeln!(out, "  {result} = icmp eq i8* {l}, {r}").unwrap();
                Ok(result)
            }
            t if t.is_integer() => {
                let dst = self.fresh("%eq");
                writeln!(out, "  {} = icmp eq {} {}, {}", dst, llvm_type(t), l, r).unwrap();
                Ok(dst)
            }
            Type::Character => {
                let dst = self.fresh("%eq");
                writeln!(out, "  {} = icmp eq i32 {}, {}", dst, l, r).unwrap();
                Ok(dst)
            }
            Type::Tuple(items) => {
                let agg = llvm_type(ty);
                let mut acc: Option<String> = None;
                for (i, item) in items.iter().enumerate() {
                    let lv = self.fresh("%teq");
                    writeln!(out, "  {} = extractvalue {} {}, {}", lv, agg, l, i).unwrap();
                    let rv = self.fresh("%teq");
                    writeln!(out, "  {} = extractvalue {} {}, {}", rv, agg, r, i).unwrap();
                    let eq = self.emit_value_eq(&lv, &rv, item, out)?;
                    acc = Some(match acc {
                        None => eq,
                        Some(prev) => {
                            let dst = self.fresh("%teq");
                            writeln!(out, "  {} = and i1 {}, {}", dst, prev, eq).unwrap();
                            dst
                        }
                    });
                }
                Ok(acc.unwrap_or_else(|| "1".to_string()))
            }
            Type::Double | Type::Float => {
                let dst = self.fresh("%eq");
                writeln!(out, "  {} = fcmp oeq {} {}, {}", dst, llvm_type(ty), l, r).unwrap();
                Ok(dst)
            }
            Type::Bool => {
                let dst = self.fresh("%eq");
                writeln!(out, "  {} = icmp eq i1 {}, {}", dst, l, r).unwrap();
                Ok(dst)
            }
            Type::String => {
                let dst = self.fresh("%seq");
                writeln!(
                    out,
                    "  {} = call i1 @velo_string_eq(%velo_string {}, %velo_string {})",
                    dst, l, r
                )
                .unwrap();
                Ok(dst)
            }
            Type::Named(name, _) => {
                let s = self.structs.get(name).cloned().ok_or_else(|| {
                    CodegenError::Message(format!("unknown struct {name}"))
                })?;
                let agg = llvm_type(ty);
                let mut acc: Option<String> = None;
                for (i, field) in s.fields.iter().enumerate() {
                    let lv = self.fresh("%feq");
                    writeln!(out, "  {} = extractvalue {} {}, {}", lv, agg, l, i).unwrap();
                    let rv = self.fresh("%feq");
                    writeln!(out, "  {} = extractvalue {} {}, {}", rv, agg, r, i).unwrap();
                    let eq = self.emit_value_eq(&lv, &rv, &field.ty, out)?;
                    acc = Some(match acc {
                        None => eq,
                        Some(prev) => {
                            let dst = self.fresh("%feq");
                            writeln!(out, "  {} = and i1 {}, {}", dst, prev, eq).unwrap();
                            dst
                        }
                    });
                }
                Ok(acc.unwrap_or_else(|| "1".to_string()))
            }
            Type::Enum(name) => {
                let e = self.enums.get(name).cloned().ok_or_else(|| {
                    CodegenError::Message(format!("unknown enum {name}"))
                })?;
                let agg = llvm_type(ty);
                let l_tag = self.fresh("%etag");
                writeln!(out, "  {} = extractvalue {} {}, 0", l_tag, agg, l).unwrap();
                let r_tag = self.fresh("%etag");
                writeln!(out, "  {} = extractvalue {} {}, 0", r_tag, agg, r).unwrap();
                let payload_size = e
                    .cases
                    .iter()
                    .map(|c| {
                        c.associated
                            .iter()
                            .map(|t| static_size(t, &self.structs, &self.enums, &self.classes))
                            .sum::<usize>()
                    })
                    .max()
                    .unwrap_or(0);
                let payload_size = if payload_size == 0 {
                    1
                } else {
                    (payload_size + 7) / 8 * 8
                };
                let l_payload = self.fresh("%epayl");
                writeln!(out, "  {} = extractvalue {} {}, 1", l_payload, agg, l).unwrap();
                let r_payload = self.fresh("%epayr");
                writeln!(out, "  {} = extractvalue {} {}, 1", r_payload, agg, r).unwrap();
                let l_slot = self.fresh("%epayls");
                writeln!(out, "  {} = alloca [{} x i8]", l_slot, payload_size).unwrap();
                writeln!(
                    out,
                    "  store [{} x i8] {}, [{} x i8]* {}",
                    payload_size, l_payload, payload_size, l_slot
                )
                .unwrap();
                let r_slot = self.fresh("%epayrs");
                writeln!(out, "  {} = alloca [{} x i8]", r_slot, payload_size).unwrap();
                writeln!(
                    out,
                    "  store [{} x i8] {}, [{} x i8]* {}",
                    payload_size, r_payload, payload_size, r_slot
                )
                .unwrap();

                let pair_eq = self.fresh("%etagpair");
                writeln!(out, "  {} = icmp eq i32 {}, {}", pair_eq, l_tag, r_tag).unwrap();

                let mut result: Option<String> = None;
                for case in &e.cases {
                    let same_case = self.fresh("%ecasetag");
                    writeln!(
                        out,
                        "  {} = icmp eq i32 {}, {}",
                        same_case, l_tag, case.tag
                    )
                    .unwrap();
                    let tag_eq = self.fresh("%ecasetag");
                    writeln!(out, "  {} = and i1 {}, {}", tag_eq, pair_eq, same_case).unwrap();
                    let mut case_eq = tag_eq.clone();
                    if !case.associated.is_empty() {
                        let case_ty = format!(
                            "{{ {} }}",
                            case.associated
                                .iter()
                                .map(llvm_type)
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                        let l_ptr = self.fresh("%epaylp");
                        writeln!(
                            out,
                            "  {} = bitcast [{} x i8]* {} to {}*",
                            l_ptr, payload_size, l_slot, case_ty
                        )
                        .unwrap();
                        let r_ptr = self.fresh("%epayrp");
                        writeln!(
                            out,
                            "  {} = bitcast [{} x i8]* {} to {}*",
                            r_ptr, payload_size, r_slot, case_ty
                        )
                        .unwrap();
                        let l_agg = self.fresh("%epaylv");
                        writeln!(out, "  {} = load {}, {}* {}", l_agg, case_ty, case_ty, l_ptr)
                            .unwrap();
                        let r_agg = self.fresh("%epayrv");
                        writeln!(out, "  {} = load {}, {}* {}", r_agg, case_ty, case_ty, r_ptr)
                            .unwrap();
                        let mut fields_eq = "1".to_string();
                        for (i, fty) in case.associated.iter().enumerate() {
                            let lv = self.fresh("%epayfeq");
                            writeln!(
                                out,
                                "  {} = extractvalue {} {}, {}",
                                lv, case_ty, l_agg, i
                            )
                            .unwrap();
                            let rv = self.fresh("%epayfeq");
                            writeln!(
                                out,
                                "  {} = extractvalue {} {}, {}",
                                rv, case_ty, r_agg, i
                            )
                            .unwrap();
                            let eq = self.emit_value_eq(&lv, &rv, fty, out)?;
                            let both = self.fresh("%epayand");
                            writeln!(out, "  {} = and i1 {}, {}", both, fields_eq, eq).unwrap();
                            fields_eq = both;
                        }
                        let combined = self.fresh("%ecaseeq");
                        writeln!(
                            out,
                            "  {} = and i1 {}, {}",
                            combined, tag_eq, fields_eq
                        )
                        .unwrap();
                        case_eq = combined;
                    }
                    result = Some(match result {
                        None => case_eq,
                        Some(prev) => {
                            let next = self.fresh("%eenum");
                            writeln!(out, "  {} = or i1 {}, {}", next, prev, case_eq).unwrap();
                            next
                        }
                    });
                }
                Ok(result.unwrap_or_else(|| "0".to_string()))
            }
            Type::Optional(inner) => {
                let agg = llvm_type(ty);
                let l_has = self.fresh("%lh");
                writeln!(out, "  {} = extractvalue {} {}, 0", l_has, agg, l).unwrap();
                let r_has = self.fresh("%rh");
                writeln!(out, "  {} = extractvalue {} {}, 0", r_has, agg, r).unwrap();

                let l_payload = self.fresh("%lp");
                writeln!(out, "  {} = extractvalue {} {}, 1", l_payload, agg, l).unwrap();
                let r_payload = self.fresh("%rp");
                writeln!(out, "  {} = extractvalue {} {}, 1", r_payload, agg, r).unwrap();
                let payload_eq = self.emit_value_eq(&l_payload, &r_payload, inner, out)?;

                let both_has = self.fresh("%bh");
                writeln!(out, "  {} = and i1 {}, {}", both_has, l_has, r_has).unwrap();
                let payload_ok = self.fresh("%pok");
                writeln!(
                    out,
                    "  {} = and i1 {}, {}",
                    payload_ok, both_has, payload_eq
                )
                .unwrap();

                let either = self.fresh("%eh");
                writeln!(out, "  {} = or i1 {}, {}", either, l_has, r_has).unwrap();
                let both_nil = self.fresh("%bn");
                writeln!(out, "  {} = xor i1 {}, 1", both_nil, either).unwrap();

                let dst = self.fresh("%opt_eq");
                writeln!(out, "  {} = or i1 {}, {}", dst, both_nil, payload_ok).unwrap();
                Ok(dst)
            }
            _ => Err(CodegenError::Message(format!(
                "cannot compare values of type '{}'",
                ty
            ))),
        }
    }

    /// Byte size of a type as an i64 SSA value.
    fn emit_type_size(&mut self, ty: &Type, out: &mut String) -> String {
        let llty = llvm_type(ty);
        let gep = self.fresh("%typesize_gep");
        writeln!(
            out,
            "  {} = getelementptr {}, {}* null, i64 1",
            gep, llty, llty
        )
        .unwrap();
        let size = self.fresh("%typesize");
        writeln!(out, "  {} = ptrtoint {}* {} to i64", size, llty, gep).unwrap();
        size
    }

    fn emit_map_for_in(
        &mut self,
        label: &Option<String>,
        bindings: &[String],
        binding_tys: &[Type],
        iterable: &TypedExpr,
        body: &TypedBlock,
        ret_ty: &Type,
        is_main: bool,
        out: &mut String,
    ) -> Result<bool, CodegenError> {
        let (key_ty, val_ty) = match &iterable.ty {
            Type::Dictionary(key, value) => (key.as_ref().clone(), value.as_ref().clone()),
            other => {
                return Err(CodegenError::Message(format!(
                    "map iteration requires a Map, found '{}'",
                    other
                )));
            }
        };

        let id = self.loop_count;
        self.loop_count += 1;
        let cond_l = format!("mapcond{id}");
        let body_l = format!("mapbody{id}");
        let inc_l = format!("mapinc{id}");
        let end_l = format!("mapend{id}");

        let map_val = self.emit_expr(iterable, out)?;
        let map_ptr = self.fresh("%formap");
        writeln!(out, "  {} = alloca %velo_map", map_ptr).unwrap();
        writeln!(out, "  store %velo_map {}, %velo_map* {}", map_val, map_ptr).unwrap();

        let current_ptr = self.fresh("%mapcur_ptr");
        writeln!(out, "  {} = alloca i64", current_ptr).unwrap();
        writeln!(out, "  store i64 0, i64* {}", current_ptr).unwrap();

        let key_size = self.emit_type_size(&key_ty, out);

        self.scopes.push(HashMap::new());
        let mut slots = Vec::new();
        for (name, ty) in bindings.iter().zip(binding_tys.iter()) {
            let ptr = self.emit_box(ty, &default_value(ty), out);
            self.declare(
                name.clone(),
                VarInfo {
                    ptr: ptr.clone(),
                    ty: ty.clone(),
                },
            );
            slots.push(ptr);
        }

        writeln!(out, "  br label %{}", cond_l).unwrap();
        writeln!(out, "{}:", cond_l).unwrap();
        let current = self.fresh("%mapcur");
        writeln!(out, "  {} = load i64, i64* {}", current, current_ptr).unwrap();
        let len = self.fresh("%maplen");
        writeln!(
            out,
            "  {} = call i64 @velo_map_len(%velo_map* {})",
            len, map_ptr
        )
        .unwrap();
        let in_range = self.fresh("%mapin");
        writeln!(out, "  {} = icmp slt i64 {}, {}", in_range, current, len).unwrap();
        writeln!(
            out,
            "  br i1 {}, label %{}, label %{}",
            in_range, body_l, end_l
        )
        .unwrap();

        writeln!(out, "{}:", body_l).unwrap();
        let key_ptr = self.fresh("%mapkeyptr");
        writeln!(
            out,
            "  {} = call i8* @velo_map_entry_key(%velo_map* {}, i64 {})",
            key_ptr, map_ptr, current
        )
        .unwrap();
        let val_ptr = self.fresh("%mapvalptr");
        writeln!(
            out,
            "  {} = call i8* @velo_map_entry_val(%velo_map* {}, i64 {}, i64 {})",
            val_ptr, map_ptr, current, key_size
        )
        .unwrap();

        let key_ll = llvm_type(&key_ty);
        let key_typed = self.fresh("%mapkeytyped");
        writeln!(
            out,
            "  {} = bitcast i8* {} to {}*",
            key_typed, key_ptr, key_ll
        )
        .unwrap();
        let key_val = self.fresh("%mapkey");
        writeln!(
            out,
            "  {} = load {}, {}* {}",
            key_val, key_ll, key_ll, key_typed
        )
        .unwrap();

        let val_ll = llvm_type(&val_ty);
        let val_typed = self.fresh("%mapvaltyped");
        writeln!(
            out,
            "  {} = bitcast i8* {} to {}*",
            val_typed, val_ptr, val_ll
        )
        .unwrap();
        let val_val = self.fresh("%mapval");
        writeln!(
            out,
            "  {} = load {}, {}* {}",
            val_val, val_ll, val_ll, val_typed
        )
        .unwrap();

        if bindings.len() == 2 {
            writeln!(
                out,
                "  store {} {}, {}* {}",
                key_ll, key_val, key_ll, slots[0]
            )
            .unwrap();
            writeln!(
                out,
                "  store {} {}, {}* {}",
                val_ll, val_val, val_ll, slots[1]
            )
            .unwrap();
        } else {
            let pair_ty = Type::Tuple(vec![key_ty.clone(), val_ty.clone()]);
            let pair_ll = llvm_type(&pair_ty);
            let pair0 = self.fresh("%forpair");
            writeln!(
                out,
                "  {} = insertvalue {} undef, {} {}, 0",
                pair0, pair_ll, key_ll, key_val
            )
            .unwrap();
            let pair1 = self.fresh("%forpair");
            writeln!(
                out,
                "  {} = insertvalue {} {}, {} {}, 1",
                pair1, pair_ll, pair0, val_ll, val_val
            )
            .unwrap();
            writeln!(
                out,
                "  store {} {}, {}* {}",
                pair_ll, pair1, pair_ll, slots[0]
            )
            .unwrap();
        }

        self.control_stack.push(ControlFrame {
            label: label.clone(),
            break_target: end_l.clone(),
            continue_target: Some(inc_l.clone()),
        });
        self.loop_bases.push(self.owned.len());
        let body_term = self.emit_block(body, out, ret_ty, is_main);
        self.loop_bases.pop();
        self.control_stack.pop();
        let body_term = body_term?;
        if !body_term {
            writeln!(out, "  br label %{}", inc_l).unwrap();
        }

        writeln!(out, "{}:", inc_l).unwrap();
        let next = self.fresh("%mapnext");
        writeln!(out, "  {} = add i64 {}, 1", next, current).unwrap();
        writeln!(out, "  store i64 {}, i64* {}", next, current_ptr).unwrap();
        writeln!(out, "  br label %{}", cond_l).unwrap();

        writeln!(out, "{}:", end_l).unwrap();
        self.scopes.pop();
        Ok(false)
    }

    fn emit_string_for_in(
        &mut self,
        label: &Option<String>,
        bindings: &[String],
        binding_tys: &[Type],
        iterable: &TypedExpr,
        body: &TypedBlock,
        ret_ty: &Type,
        is_main: bool,
        out: &mut String,
    ) -> Result<bool, CodegenError> {
        let name = bindings.first().ok_or_else(|| {
            CodegenError::Message("a String loop requires a loop variable".into())
        })?;
        let ty = binding_tys.first().ok_or_else(|| {
            CodegenError::Message("a String loop is missing a binding type".into())
        })?;

        let id = self.loop_count;
        self.loop_count += 1;
        let cond_l = format!("strcond{id}");
        let body_l = format!("strbody{id}");
        let inc_l = format!("strinc{id}");
        let end_l = format!("strend{id}");

        let string_val = self.emit_expr(iterable, out)?;
        let string_ptr = self.fresh("%forstr");
        writeln!(out, "  {} = alloca %velo_string", string_ptr).unwrap();
        writeln!(
            out,
            "  store %velo_string {}, %velo_string* {}",
            string_val, string_ptr
        )
        .unwrap();

        let cursor_ptr = self.fresh("%strcursor_ptr");
        writeln!(out, "  {} = alloca i64", cursor_ptr).unwrap();
        writeln!(out, "  store i64 0, i64* {}", cursor_ptr).unwrap();

        self.scopes.push(HashMap::new());
        let slot = self.emit_box(ty, &default_value(ty), out);
        self.declare(
            name.clone(),
            VarInfo {
                ptr: slot.clone(),
                ty: ty.clone(),
            },
        );

        writeln!(out, "  br label %{}", cond_l).unwrap();
        writeln!(out, "{}:", cond_l).unwrap();
        let cursor = self.fresh("%strcursor");
        writeln!(out, "  {} = load i64, i64* {}", cursor, cursor_ptr).unwrap();
        let string = self.fresh("%strval");
        writeln!(
            out,
            "  {} = load %velo_string, %velo_string* {}",
            string, string_ptr
        )
        .unwrap();
        let len = self.fresh("%strlen");
        writeln!(out, "  {} = extractvalue %velo_string {}, 1", len, string).unwrap();
        let in_range = self.fresh("%strin");
        writeln!(out, "  {} = icmp slt i64 {}, {}", in_range, cursor, len).unwrap();
        writeln!(
            out,
            "  br i1 {}, label %{}, label %{}",
            in_range, body_l, end_l
        )
        .unwrap();

        writeln!(out, "{}:", body_l).unwrap();
        let ch = self.fresh("%strchar");
        writeln!(
            out,
            "  {} = call i32 @velo_string_next_char(%velo_string {}, i64* {})",
            ch, string, cursor_ptr
        )
        .unwrap();
        writeln!(out, "  store i32 {}, i32* {}", ch, slot).unwrap();

        self.control_stack.push(ControlFrame {
            label: label.clone(),
            break_target: end_l.clone(),
            continue_target: Some(inc_l.clone()),
        });
        self.loop_bases.push(self.owned.len());
        let body_term = self.emit_block(body, out, ret_ty, is_main);
        self.loop_bases.pop();
        self.control_stack.pop();
        let body_term = body_term?;
        if !body_term {
            writeln!(out, "  br label %{}", inc_l).unwrap();
        }

        writeln!(out, "{}:", inc_l).unwrap();
        writeln!(out, "  br label %{}", cond_l).unwrap();

        writeln!(out, "{}:", end_l).unwrap();
        self.scopes.pop();
        Ok(false)
    }

    fn resolve_break(&self, label: &Option<String>) -> Result<String, CodegenError> {
        if let Some(name) = label {
            for frame in self.control_stack.iter().rev() {
                if frame.label.as_deref() == Some(name.as_str()) {
                    return Ok(frame.break_target.clone());
                }
            }
            Err(CodegenError::Message(format!(
                "no enclosing loop or match labeled '{}'",
                name
            )))
        } else {
            self.control_stack
                .last()
                .map(|frame| frame.break_target.clone())
                .ok_or_else(|| CodegenError::Message("'break' outside of a loop or match".into()))
        }
    }

    fn resolve_continue(&self, label: &Option<String>) -> Result<String, CodegenError> {
        if let Some(name) = label {
            for frame in self.control_stack.iter().rev() {
                if frame.label.as_deref() == Some(name.as_str()) {
                    return frame.continue_target.clone().ok_or_else(|| {
                        CodegenError::Message(format!("'continue' target '{}' is not a loop", name))
                    });
                }
            }
            Err(CodegenError::Message(format!(
                "no enclosing loop labeled '{}'",
                name
            )))
        } else {
            for frame in self.control_stack.iter().rev() {
                if let Some(target) = &frame.continue_target {
                    return Ok(target.clone());
                }
            }
            Err(CodegenError::Message("'continue' outside of a loop".into()))
        }
    }

    /// Emits the test for one `when` pattern against `subject`. Returns
    /// `None` when the pattern always matches (wildcard).
    fn emit_enum_bindings(
        &mut self,
        pattern: &TypedPattern,
        subject: &str,
        out: &mut String,
    ) -> Result<(), CodegenError> {
        let (enum_name, payload_types, bindings) = match pattern {
            TypedPattern::Enum {
                enum_name,
                payload_types,
                bindings,
                ..
            } => (enum_name, payload_types, bindings),
            _ => return Ok(()),
        };
        if bindings.iter().all(|binding| binding.is_none()) {
            return Ok(());
        }
        let enum_ty = Type::Enum(enum_name.clone());
        let lty = llvm_type(&enum_ty);
        let slot = self.store_temp_value(&enum_ty, subject, out);
        let payload_ty = format!(
            "{{ {} }}",
            payload_types
                .iter()
                .map(llvm_type)
                .collect::<Vec<_>>()
                .join(", ")
        );
        let payload_ptr = self.fresh("%payloadptr");
        writeln!(
            out,
            "  {} = getelementptr {}, {}* {}, i32 0, i32 1",
            payload_ptr, lty, lty, slot
        )
        .unwrap();
        let array_len =
            static_size(&enum_ty, &self.structs, &self.enums, &self.classes).saturating_sub(4);
        let casted = self.fresh("%payloadcast");
        writeln!(
            out,
            "  {} = bitcast [{} x i8]* {} to {}*",
            casted, array_len, payload_ptr, payload_ty
        )
        .unwrap();
        let aggregate = self.fresh("%payload");
        writeln!(
            out,
            "  {} = load {}, {}* {}",
            aggregate, payload_ty, payload_ty, casted
        )
        .unwrap();
        for (index, binding) in bindings.iter().enumerate() {
            if let Some((name, ty)) = binding {
                let value = self.fresh("%binding");
                writeln!(
                    out,
                    "  {} = extractvalue {} {}, {}",
                    value, payload_ty, aggregate, index
                )
                .unwrap();
                let cell = self.emit_box(ty, &value, out);
                self.declare(
                    name.clone(),
                    VarInfo {
                        ptr: cell,
                        ty: ty.clone(),
                    },
                );
            }
        }
        Ok(())
    }

    fn emit_pattern_test(
        &mut self,
        pattern: &TypedPattern,
        subject: &str,
        subject_ty: &Type,
        out: &mut String,
    ) -> Result<Option<String>, CodegenError> {
        match pattern {
            TypedPattern::Wildcard => Ok(None),
            TypedPattern::Nil => {
                let agg = llvm_type(subject_ty);
                let has = self.fresh("%nilhas");
                writeln!(out, "  {} = extractvalue {} {}, 0", has, agg, subject).unwrap();
                let is_nil = self.fresh("%isnil");
                writeln!(out, "  {} = xor i1 {}, 1", is_nil, has).unwrap();
                Ok(Some(is_nil))
            }
            TypedPattern::Enum { tag, enum_name, .. } => {
                let agg = llvm_type(&Type::Enum(enum_name.clone()));
                let subject_tag = self.fresh("%enumtag");
                writeln!(
                    out,
                    "  {} = extractvalue {} {}, 0",
                    subject_tag, agg, subject
                )
                .unwrap();
                let cond = self.fresh("%enumcase");
                writeln!(out, "  {} = icmp eq i32 {}, {}", cond, subject_tag, tag).unwrap();
                Ok(Some(cond))
            }
            TypedPattern::Tuple(patterns) => {
                let elements = match subject_ty {
                    Type::Tuple(items) => items.clone(),
                    other => {
                        return Err(CodegenError::Message(format!(
                            "tuple pattern applied to '{}'",
                            other
                        )));
                    }
                };
                let agg = llvm_type(subject_ty);
                let mut acc: Option<String> = None;
                for (index, pattern) in patterns.iter().enumerate() {
                    let elem_ty = elements.get(index).cloned().unwrap_or(Type::Void);
                    let elem = self.fresh("%patelem");
                    writeln!(
                        out,
                        "  {} = extractvalue {} {}, {}",
                        elem, agg, subject, index
                    )
                    .unwrap();
                    if let Some(cond) = self.emit_pattern_test(pattern, &elem, &elem_ty, out)? {
                        acc = Some(match acc {
                            None => cond,
                            Some(prev) => {
                                let dst = self.fresh("%patand");
                                writeln!(out, "  {} = and i1 {}, {}", dst, prev, cond).unwrap();
                                dst
                            }
                        });
                    }
                }
                Ok(acc)
            }
            TypedPattern::Value(expr) => {
                if let TypedExprKind::Range {
                    start,
                    end,
                    inclusive,
                } = &expr.kind
                {
                    let start_val = self.emit_expr(start, out)?;
                    let end_val = self.emit_expr(end, out)?;
                    let lower = self.fresh("%patlo");
                    writeln!(out, "  {} = icmp sge i64 {}, {}", lower, subject, start_val).unwrap();
                    let upper = self.fresh("%pathi");
                    let pred = if *inclusive { "sle" } else { "slt" };
                    writeln!(
                        out,
                        "  {} = icmp {} i64 {}, {}",
                        upper, pred, subject, end_val
                    )
                    .unwrap();
                    let dst = self.fresh("%patrange");
                    writeln!(out, "  {} = and i1 {}, {}", dst, lower, upper).unwrap();
                    return Ok(Some(dst));
                }
                let value = self.emit_expr(expr, out)?;
                let eq = self.emit_value_eq(subject, &value, subject_ty, out)?;
                Ok(Some(eq))
            }
        }
    }

    fn emit_nil_coalesce(
        &mut self,
        left: &TypedExpr,
        right: &TypedExpr,
        result_ty: &Type,
        out: &mut String,
    ) -> Result<String, CodegenError> {
        let opt = self.emit_expr(left, out)?;
        let opt_ty = llvm_type(&left.ty);
        let has = self.fresh("%has");
        writeln!(out, "  {} = extractvalue {} {}, 0", has, opt_ty, opt).unwrap();

        let id = self.if_count;
        self.if_count += 1;
        let some_l = format!("coalesce_some{id}");
        let none_l = format!("coalesce_none{id}");
        let end_l = format!("coalesce_end{id}");
        let rty = llvm_type(result_ty);
        let slot = self.fresh("%coalesce_slot");
        writeln!(out, "  {} = alloca {}", slot, rty).unwrap();
        writeln!(out, "  br i1 {}, label %{}, label %{}", has, some_l, none_l).unwrap();

        writeln!(out, "{}:", some_l).unwrap();
        let some_val = if result_ty.is_optional() {
            opt.clone()
        } else {
            let v = self.fresh("%some");
            writeln!(out, "  {} = extractvalue {} {}, 1", v, opt_ty, opt).unwrap();
            v
        };
        writeln!(out, "  store {} {}, {}* {}", rty, some_val, rty, slot).unwrap();
        writeln!(out, "  br label %{}", end_l).unwrap();

        writeln!(out, "{}:", none_l).unwrap();
        let none_val = self.emit_expr(right, out)?;
        writeln!(out, "  store {} {}, {}* {}", rty, none_val, rty, slot).unwrap();
        writeln!(out, "  br label %{}", end_l).unwrap();

        writeln!(out, "{}:", end_l).unwrap();
        let dst = self.fresh("%coalesced");
        writeln!(out, "  {} = load {}, {}* {}", dst, rty, rty, slot).unwrap();
        Ok(dst)
    }

    fn emit_string_const(&mut self, s: &str, out: &mut String) -> Result<String, CodegenError> {
        let name = format!(".str{}", self.str_count);
        self.str_count += 1;
        self.str_consts.push((name.clone(), s.to_string()));
        let len = s.as_bytes().len() + 1;
        let ptr = self.fresh("%s");
        writeln!(
            out,
            "  {} = getelementptr inbounds [{} x i8], [{} x i8]* @{}, i64 0, i64 0",
            ptr, len, len, name
        )
        .unwrap();
        let s1 = self.fresh("%sv");
        writeln!(
            out,
            "  {} = insertvalue %velo_string undef, i8* {}, 0",
            s1, ptr
        )
        .unwrap();
        let s2 = self.fresh("%sv");
        writeln!(
            out,
            "  {} = insertvalue %velo_string {}, i64 {}, 1",
            s2,
            s1,
            s.as_bytes().len()
        )
        .unwrap();
        Ok(s2)
    }

    fn fresh(&mut self, prefix: &str) -> String {
        let n = self.tmp;
        self.tmp += 1;
        format!("{}{}", prefix, n)
    }

    fn declare(&mut self, name: String, var: VarInfo) {
        self.scopes.last_mut().unwrap().insert(name, var);
    }

    fn lookup(&self, name: &str) -> Option<VarInfo> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
}

impl Default for Codegen {
    fn default() -> Self {
        Self::new()
    }
}

fn is_class_type(t: &Type) -> bool {
    matches!(t, Type::ClassRef(_))
}

/// Aggregates larger than two eightbytes are passed by pointer (`byval`) under
/// the SysV ABI, so extern declarations must match C even though Velo passes
/// them by value internally.
fn extern_byval(t: &Type) -> bool {
    matches!(t, Type::Array(_) | Type::Dictionary(_, _))
}

/// A type whose values are managed by ARC: a class reference or an optional
/// class reference.
fn is_managed(t: &Type) -> bool {
    match t {
        Type::ClassRef(_) => true,
        Type::Optional(inner) => is_class_type(inner),
        _ => false,
    }
}

fn llvm_type(t: &Type) -> String {
    match t {
        Type::Int | Type::Int64 | Type::UInt | Type::UInt64 => "i64".into(),
        Type::Int32 | Type::UInt32 => "i32".into(),
        Type::Int16 | Type::UInt16 => "i16".into(),
        Type::Int8 | Type::UInt8 => "i8".into(),
        Type::Character => "i32".into(),
        Type::Double => "double".into(),
        Type::Float => "float".into(),
        Type::Bool => "i1".into(),
        Type::String => "%velo_string".into(),
        Type::Void => "void".into(),
        Type::Optional(inner) => format!("{{ i1, {} }}", llvm_type(inner)),
        Type::Range(inner) => format!("{{ {}, {} }}", llvm_type(inner), llvm_type(inner)),
        Type::Tuple(items) => {
            let parts: Vec<String> = items.iter().map(llvm_type).collect();
            format!("{{ {} }}", parts.join(", "))
        }
        Type::Array(_) => "%velo_list".into(),
        Type::Dictionary(_, _) => "%velo_map".into(),
        Type::Function(_, _) => "%velo_closure".into(),
        Type::Named(name, _) => format!("%struct.{name}"),
        Type::Enum(name) => format!("%enum.{name}"),
        Type::ClassRef(name) => format!("%class.{name}*"),
        Type::Protocol(_) => "%velo_proto".into(),
        Type::Ptr | Type::Pointer(_) | Type::CFunction(..) => "i8*".into(),
        Type::Never => "void".into(),
        other => format!("; unsupported type: {other}"),
    }
}

fn align8(value: usize) -> usize {
    (value + 7) / 8 * 8
}

fn substitute_type(ty: &Type, map: &HashMap<String, Type>) -> Type {
    match ty {
        Type::TypeParam(name) => map.get(name).cloned().unwrap_or_else(|| ty.clone()),
        Type::Named(name, args) if args.is_empty() => {
            map.get(name).cloned().unwrap_or_else(|| ty.clone())
        }
        Type::Optional(inner) => Type::Optional(Box::new(substitute_type(inner, map))),
        Type::Array(inner) => Type::Array(Box::new(substitute_type(inner, map))),
        Type::Dictionary(k, v) => Type::Dictionary(
            Box::new(substitute_type(k, map)),
            Box::new(substitute_type(v, map)),
        ),
        Type::Tuple(items) => Type::Tuple(items.iter().map(|i| substitute_type(i, map)).collect()),
        Type::Function(params, ret) => Type::Function(
            params.iter().map(|p| substitute_type(p, map)).collect(),
            Box::new(substitute_type(ret, map)),
        ),
        _ => ty.clone(),
    }
}

/// Replaces `Self` in protocol requirement types with the conforming type.
fn substitute_self_type(ty: &Type, concrete: &Type) -> Type {
    match ty {
        Type::Named(name, args) if name == "Self" && args.is_empty() => concrete.clone(),
        Type::Optional(inner) => Type::Optional(Box::new(substitute_self_type(inner, concrete))),
        Type::Array(inner) => Type::Array(Box::new(substitute_self_type(inner, concrete))),
        Type::Dictionary(k, v) => Type::Dictionary(
            Box::new(substitute_self_type(k, concrete)),
            Box::new(substitute_self_type(v, concrete)),
        ),
        Type::Tuple(items) => Type::Tuple(
            items
                .iter()
                .map(|i| substitute_self_type(i, concrete))
                .collect(),
        ),
        Type::Function(params, ret) => Type::Function(
            params
                .iter()
                .map(|p| substitute_self_type(p, concrete))
                .collect(),
            Box::new(substitute_self_type(ret, concrete)),
        ),
        _ => ty.clone(),
    }
}

fn static_size(
    ty: &Type,
    structs: &HashMap<String, TypedStruct>,
    enums: &HashMap<String, TypedEnum>,
    classes: &HashMap<String, TypedClass>,
) -> usize {
    match ty {
        Type::Bool | Type::Int8 | Type::UInt8 => 1,
        Type::Int16 | Type::UInt16 => 2,
        Type::Int32 | Type::UInt32 | Type::Float | Type::Character => 4,
        Type::Int
        | Type::Int64
        | Type::UInt
        | Type::UInt64
        | Type::Double
        | Type::ClassRef(_)
        | Type::Ptr
        | Type::Pointer(_)
        | Type::CFunction(..) => 8,
        Type::String => 16,
        Type::Protocol(_) => 16,
        Type::Range(_) => 16,
        Type::Array(_) | Type::Dictionary(_, _) => 32,
        Type::Function(_, _) => 16,
        Type::Optional(inner) => 1 + static_size(inner, structs, enums, classes),
        Type::Tuple(items) => align8(
            items
                .iter()
                .map(|item| static_size(item, structs, enums, classes))
                .sum(),
        ),
        Type::Named(name, _) => structs
            .get(name)
            .map(|s| {
                align8(
                    s.fields
                        .iter()
                        .map(|f| static_size(&f.ty, structs, enums, classes))
                        .sum(),
                )
            })
            .unwrap_or(8),
        Type::Enum(name) => enums
            .get(name)
            .map(|e| {
                let payload = e
                    .cases
                    .iter()
                    .map(|c| {
                        c.associated
                            .iter()
                            .map(|ty| static_size(ty, structs, enums, classes))
                            .sum::<usize>()
                    })
                    .max()
                    .unwrap_or(0);
                4 + align8(payload)
            })
            .unwrap_or(8),
        Type::Void | Type::Never => 0,
        Type::TypeParam(_) => 8,
    }
}

/// LLVM signature used by every closure value. The environment pointer is
/// always passed first, even when the closure captures nothing.
fn c_function_type(params: &[Type], ret: &Type) -> String {
    let params = params.iter().map(llvm_type).collect::<Vec<_>>().join(", ");
    format!("{} ({params})", llvm_type(ret))
}

fn closure_fn_type(params: &[Type], ret: &Type) -> String {
    let mut parts = vec!["i8*".to_string()];
    parts.extend(params.iter().map(llvm_type));
    format!("{} ({})", llvm_type(ret), parts.join(", "))
}

fn default_value(t: &Type) -> String {
    match t {
        t if t.is_integer() => "0".into(),
        Type::Character => "0".into(),
        Type::Double | Type::Float => "0.0".into(),
        Type::Bool => "0".into(),
        Type::Void => String::new(),
        _ => "zeroinitializer".into(),
    }
}

fn key_kind(t: &Type) -> Option<i32> {
    if let Some((_, signed)) = t.integer_info() {
        return Some(if signed { 1 } else { 2 });
    }
    match t {
        Type::Float => Some(3),
        Type::Double => Some(4),
        Type::String => Some(5),
        Type::Character => Some(6),
        Type::Bool => Some(7),
        _ => None,
    }
}

fn format_float_const(v: f64) -> String {
    if v.is_nan() {
        return "0x7FF8000000000000".into();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() {
            "0xFFF0000000000000".into()
        } else {
            "0x7FF0000000000000".into()
        };
    }
    let mut text = format!("{v:?}");
    if !text.contains('.') && !text.contains('e') && !text.contains('E') {
        text.push_str(".0");
    }
    text
}
