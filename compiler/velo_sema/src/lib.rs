use std::collections::{HashMap, HashSet};
use thiserror::Error;
use velo_ast::*;
use velo_hir::*;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("[{code}] [line {line}, col {col}] {message}")]
pub struct SemaError {
    pub code: &'static str,
    pub message: String,
    pub line: usize,
    pub col: usize,
}

#[derive(Clone)]
struct Symbol {
    ty: Type,
    mutable: bool,
}

#[derive(Clone)]
struct CaptureFrame {
    /// Scope depth that delimits the closure. Variables declared in scopes
    /// below this depth belong to an enclosing function.
    base: usize,
    names: HashMap<String, (usize, Type)>,
}

#[derive(Clone)]
struct ParamSig {
    label: Option<String>,
    label_required: bool,
    name: String,
    ty: Type,
    default: Option<TypedExpr>,
    variadic: bool,
    inout: bool,
}

#[derive(Clone)]
struct FuncSig {
    params: Vec<ParamSig>,
    ret: Type,
}

#[derive(Clone)]
struct FieldSig {
    name: String,
    ty: Type,
    mutable: bool,
    storage: Storage,
    span: Span,
}

#[derive(Clone)]
struct MethodSig {
    func: FuncSig,
    mutating: bool,
    is_override: bool,
}

#[derive(Clone)]
struct EnumCaseSig {
    name: String,
    associated: Vec<Type>,
    tag: usize,
    span: Span,
}

#[derive(Clone)]
struct EnumSig {
    name: String,
    cases: Vec<EnumCaseSig>,
    methods: HashMap<String, MethodSig>,
    span: Span,
}

#[derive(Clone)]
struct ClassSig {
    name: String,
    superclass: Option<String>,
    fields: Vec<FieldSig>,
    all_fields: Vec<FieldSig>,
    methods: HashMap<String, MethodSig>,
    init: Option<FuncSig>,
    subscript: Option<SubscriptSig>,
    has_deinit: bool,
    class_id: usize,
    span: Span,
}

#[derive(Clone)]
struct ProtocolMethodSig {
    name: String,
    params: Vec<ParamSig>,
    ret: Type,
}

#[derive(Clone)]
struct PropertyReqSig {
    name: String,
    ty: Type,
    settable: bool,
}

#[derive(Clone)]
struct ProtocolSig {
    name: String,
    inherits: Vec<String>,
    associated: Vec<String>,
    methods: Vec<ProtocolMethodSig>,
    properties: Vec<PropertyReqSig>,
    slots: Vec<ProtocolSlot>,
    span: Span,
}

#[derive(Clone)]
struct SubscriptSig {
    param: ParamSig,
    ret: Type,
    has_setter: bool,
    span: Span,
}

#[derive(Clone)]
struct StructSig {
    name: String,
    c_layout: bool,
    fields: Vec<FieldSig>,
    methods: HashMap<String, MethodSig>,
    init: Option<FuncSig>,
    subscript: Option<SubscriptSig>,
    span: Span,
}

#[derive(Clone)]
struct LabelFrame {
    name: String,
    is_loop: bool,
}

pub struct Analyzer {
    scopes: Vec<HashMap<String, Symbol>>,
    functions: HashMap<String, FuncSig>,
    structs: HashMap<String, StructSig>,
    enums: HashMap<String, EnumSig>,
    classes: HashMap<String, ClassSig>,
    generic_structs: HashMap<String, StructDecl>,
    generic_enums: HashMap<String, EnumDecl>,
    generic_classes: HashMap<String, ClassDecl>,
    generic_functions: HashMap<String, Function>,
    extern_names: Vec<String>,
    c_conventions: HashSet<String>,
    protocols: HashMap<String, ProtocolSig>,
    extensions: Vec<ExtensionDecl>,
    type_subst: Vec<HashMap<String, Type>>,
    pending_structs: Vec<(String, StructDecl, HashMap<String, Type>)>,
    pending_enums: Vec<(String, EnumDecl, HashMap<String, Type>)>,
    pending_classes: Vec<(String, ClassDecl, HashMap<String, Type>)>,
    pending_functions: Vec<(String, Function, HashMap<String, Type>)>,
    instantiated_functions: HashMap<String, TypedFunction>,
    pending_conformances: Vec<(String, String)>,
    protocols_ready: bool,
    conformances: Vec<Conformance>,
    conformance_map: HashMap<String, Vec<String>>,
    generic_conformances: HashMap<String, Vec<String>>,
    generic_class_inherits: HashMap<String, Vec<String>>,
    decl_aliases: HashMap<String, Vec<AssociatedTypeAlias>>,
    current_struct: Option<String>,
    current_class: Option<String>,
    current_enum: Option<String>,
    current_module: Option<String>,
    modules: Vec<String>,
    private_items: Vec<String>,
    /// Unqualified names brought in by top-level `import Modulo;` or
    /// `import Modulo.Symbol;`, mapped to their fully qualified names.
    top_imports: HashMap<String, String>,
    /// Same mapping, but scoped to imports written inside a module body.
    module_imports: HashMap<String, HashMap<String, String>>,
    type_scopes: Vec<String>,
    in_init: bool,
    next_class_id: usize,
    require_main: bool,
    aliases: HashMap<String, Type>,
    closures: Vec<TypedClosure>,
    next_closure: usize,
    capture_frames: Vec<CaptureFrame>,
    current_ret: Type,
    infer_ret: bool,
    inferred_ret: Option<Type>,
    loop_depth: usize,
    match_depth: usize,
    labels: Vec<LabelFrame>,
}

impl Analyzer {
    pub fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            functions: HashMap::new(),
            structs: HashMap::new(),
            enums: HashMap::new(),
            classes: HashMap::new(),
            generic_structs: HashMap::new(),
            generic_enums: HashMap::new(),
            generic_classes: HashMap::new(),
            generic_functions: HashMap::new(),
            extern_names: Vec::new(),
            c_conventions: HashSet::new(),
            protocols: HashMap::new(),
            extensions: Vec::new(),
            type_subst: Vec::new(),
            pending_structs: Vec::new(),
            pending_enums: Vec::new(),
            pending_classes: Vec::new(),
            pending_functions: Vec::new(),
            instantiated_functions: HashMap::new(),
            pending_conformances: Vec::new(),
            protocols_ready: false,
            conformances: Vec::new(),
            conformance_map: HashMap::new(),
            generic_conformances: HashMap::new(),
            generic_class_inherits: HashMap::new(),
            decl_aliases: HashMap::new(),
            current_struct: None,
            current_class: None,
            current_enum: None,
            current_module: None,
            modules: Vec::new(),
            private_items: Vec::new(),
            top_imports: HashMap::new(),
            module_imports: HashMap::new(),
            type_scopes: Vec::new(),
            in_init: false,
            next_class_id: 0,
            require_main: true,
            aliases: HashMap::new(),
            closures: Vec::new(),
            next_closure: 0,
            capture_frames: Vec::new(),
            current_ret: Type::Void,
            infer_ret: false,
            inferred_ret: None,
            loop_depth: 0,
            match_depth: 0,
            labels: Vec::new(),
        }
    }

    pub fn analyze_library(&mut self, program: &Program) -> Result<TypedProgram, SemaError> {
        self.require_main = false;
        self.analyze(program)
    }

    pub fn analyze(&mut self, program: &Program) -> Result<TypedProgram, SemaError> {
        self.modules = program.modules.clone();
        self.private_items = program.private_items.clone();
        self.register_imports(program)?;
        for p in &program.protocols {
            if builtin_type(&p.name).is_some() {
                return Err(err_code(
                    p.span,
                    format!("cannot redefine built-in type '{}'", p.name),
                    "E3019",
                ));
            }
            if self.protocols.contains_key(&p.name) {
                return Err(err_code(
                    p.span,
                    format!("duplicate protocol '{}'", p.name),
                    "E3019",
                ));
            }
            self.protocols.insert(
                p.name.clone(),
                ProtocolSig {
                    name: p.name.clone(),
                    inherits: Vec::new(),
                    associated: Vec::new(),
                    methods: Vec::new(),
                    properties: Vec::new(),
                    slots: Vec::new(),
                    span: p.span,
                },
            );
        }
        self.extensions = program.extensions.clone();

        // Register struct names first so fields and aliases can refer to each
        // other regardless of declaration order.
        for s in &program.structs {
            if builtin_type(&s.name).is_some() {
                return Err(err_code(
                    s.span,
                    format!("cannot redefine built-in type '{}'", s.name),
                    "E3019",
                ));
            }
            if self.structs.contains_key(&s.name)
                || self.enums.contains_key(&s.name)
                || self.classes.contains_key(&s.name)
                || self.generic_structs.contains_key(&s.name)
                || self.generic_enums.contains_key(&s.name)
                || self.generic_classes.contains_key(&s.name)
                || self.protocols.contains_key(&s.name)
            {
                return Err(err_code(
                    s.span,
                    format!("duplicate type '{}'", s.name),
                    "E3019",
                ));
            }
            self.decl_aliases
                .insert(s.name.clone(), s.type_aliases.clone());
            if !s.generic_params.is_empty() {
                self.generic_conformances
                    .insert(s.name.clone(), s.conformances.clone());
                self.generic_structs.insert(s.name.clone(), s.clone());
                continue;
            }
            self.structs.insert(
                s.name.clone(),
                StructSig {
                    name: s.name.clone(),
                    c_layout: s.c_layout,
                    fields: Vec::new(),
                    methods: HashMap::new(),
                    init: None,
                    subscript: None,
                    span: s.span,
                },
            );
        }

        for e in &program.enums {
            if builtin_type(&e.name).is_some() {
                return Err(err_code(
                    e.span,
                    format!("cannot redefine built-in type '{}'", e.name),
                    "E3019",
                ));
            }
            if self.structs.contains_key(&e.name)
                || self.enums.contains_key(&e.name)
                || self.classes.contains_key(&e.name)
                || self.generic_structs.contains_key(&e.name)
                || self.generic_enums.contains_key(&e.name)
                || self.generic_classes.contains_key(&e.name)
                || self.protocols.contains_key(&e.name)
            {
                return Err(err_code(
                    e.span,
                    format!("duplicate type '{}'", e.name),
                    "E3019",
                ));
            }
            self.decl_aliases
                .insert(e.name.clone(), e.type_aliases.clone());
            if !e.generic_params.is_empty() {
                self.generic_conformances
                    .insert(e.name.clone(), e.conformances.clone());
                self.generic_enums.insert(e.name.clone(), e.clone());
                continue;
            }
            self.enums.insert(
                e.name.clone(),
                EnumSig {
                    name: e.name.clone(),
                    cases: Vec::new(),
                    methods: HashMap::new(),
                    span: e.span,
                },
            );
        }

        for c in &program.classes {
            if builtin_type(&c.name).is_some() {
                return Err(err_code(
                    c.span,
                    format!("cannot redefine built-in type '{}'", c.name),
                    "E3019",
                ));
            }
            if self.structs.contains_key(&c.name)
                || self.enums.contains_key(&c.name)
                || self.classes.contains_key(&c.name)
                || self.generic_structs.contains_key(&c.name)
                || self.generic_enums.contains_key(&c.name)
                || self.generic_classes.contains_key(&c.name)
                || self.protocols.contains_key(&c.name)
            {
                return Err(err_code(
                    c.span,
                    format!("duplicate type '{}'", c.name),
                    "E3019",
                ));
            }
            self.decl_aliases
                .insert(c.name.clone(), c.type_aliases.clone());
            if !c.generic_params.is_empty() {
                self.generic_class_inherits
                    .insert(c.name.clone(), c.inherits.clone());
                self.generic_classes.insert(c.name.clone(), c.clone());
                continue;
            }
            let class_id = self.next_class_id;
            self.next_class_id += 1;
            self.classes.insert(
                c.name.clone(),
                ClassSig {
                    name: c.name.clone(),
                    superclass: None,
                    fields: Vec::new(),
                    all_fields: Vec::new(),
                    methods: HashMap::new(),
                    init: None,
                    subscript: None,
                    has_deinit: c.deinit.is_some(),
                    class_id,
                    span: c.span,
                },
            );
        }

        for a in &program.aliases {
            if builtin_type(&a.name).is_some() {
                return Err(err_code(
                    a.span,
                    format!("cannot redefine built-in type '{}'", a.name),
                    "E3019",
                ));
            }
            if self.structs.contains_key(&a.name)
                || self.enums.contains_key(&a.name)
                || self.classes.contains_key(&a.name)
                || self.generic_structs.contains_key(&a.name)
                || self.generic_enums.contains_key(&a.name)
                || self.generic_classes.contains_key(&a.name)
                || self.protocols.contains_key(&a.name)
            {
                return Err(err_code(
                    a.span,
                    format!("duplicate type '{}'", a.name),
                    "E3019",
                ));
            }
            self.aliases.insert(a.name.clone(), a.ty.clone());
        }
        for a in &program.aliases {
            if self.aliases.contains_key(&a.name) {
                self.resolve_type(&a.ty, a.span)?;
            }
        }

        for f in &program.functions {
            if self.functions.contains_key(&f.name)
                || self.structs.contains_key(&f.name)
                || self.enums.contains_key(&f.name)
                || self.classes.contains_key(&f.name)
                || self.generic_structs.contains_key(&f.name)
                || self.generic_enums.contains_key(&f.name)
                || self.generic_classes.contains_key(&f.name)
                || self.generic_functions.contains_key(&f.name)
                || self.protocols.contains_key(&f.name)
            {
                return Err(err(f.span, format!("duplicate declaration '{}'", f.name)));
            }
            if !f.generic_params.is_empty() {
                self.generic_functions.insert(f.name.clone(), f.clone());
                continue;
            }
            let saved_module = self.current_module.clone();
            self.current_module = self.module_of(&f.name).or(saved_module.clone());
            let params = f
                .params
                .iter()
                .map(|p| self.param_sig(p))
                .collect::<Result<Vec<_>, SemaError>>()?;
            let ret = self.resolve_type(&f.return_type, f.span)?;
            self.current_module = saved_module;
            if f.c_convention {
                validate_c_function_type(params.iter().map(|param| &param.ty), &ret, f.span)?;
                self.c_conventions.insert(f.name.clone());
            }
            self.functions
                .insert(f.name.clone(), FuncSig { params, ret });
        }

        for e in &program.extern_functions {
            if self.functions.contains_key(&e.name) {
                return Err(err(e.span, format!("duplicate function '{}'", e.name)));
            }
            let params = e
                .params
                .iter()
                .map(|p| self.param_sig(p))
                .collect::<Result<Vec<_>, SemaError>>()?;
            let ret = self.resolve_type(&e.return_type, e.span)?;
            self.functions
                .insert(e.name.clone(), FuncSig { params, ret });
            self.extern_names.push(e.name.clone());
        }

        for s in &program.structs {
            if !s.generic_params.is_empty() {
                continue;
            }
            self.type_scopes.push(s.name.clone());
            let mut fields: Vec<FieldSig> = Vec::new();
            for f in &s.fields {
                if s.c_layout {
                    let ty = self.resolve_type(&f.ty, f.span)?;
                    let compatible = ty.is_numeric() || ty.is_pointer()
                        || matches!(ty, Type::Bool | Type::Character | Type::CFunction(..))
                        || matches!(&ty, Type::Named(name, _) if self.structs.get(name)
                            .is_some_and(|record| record.c_layout));
                    if !compatible {
                        return Err(err_code(f.span, format!("field '{}' has non-C type '{ty}'", f.name), "E3045"));
                    }
                }
                if fields.iter().any(|existing| existing.name == f.name) {
                    return Err(err_code(
                        f.span,
                        format!("duplicate field '{}'", f.name),
                        "E3019",
                    ));
                }
                let ty = self.resolve_type(&f.ty, f.span)?;
                if ty == Type::Named(s.name.clone(), Vec::new()) {
                    return Err(err_code(
                        f.span,
                        format!("struct '{}' cannot contain itself by value", s.name),
                        "E3019",
                    ));
                }
                fields.push(FieldSig {
                    name: f.name.clone(),
                    ty,
                    mutable: f.mutable,
                    storage: f.storage,
                    span: f.span,
                });
            }

            let mut methods: HashMap<String, MethodSig> = HashMap::new();
            for m in &s.methods {
                if methods.contains_key(&m.name) || m.name == "init" {
                    return Err(err_code(
                        m.span,
                        format!("duplicate or reserved method '{}'", m.name),
                        "E3019",
                    ));
                }
                let params = m
                    .params
                    .iter()
                    .map(|p| self.param_sig(p))
                    .collect::<Result<Vec<_>, SemaError>>()?;
                let ret = self.resolve_type(&m.return_type, m.span)?;
                methods.insert(
                    m.name.clone(),
                    MethodSig {
                        func: FuncSig { params, ret },
                        mutating: m.mutating,
                        is_override: false,
                    },
                );
            }

            let init = match &s.init {
                Some(i) => {
                    let params = i
                        .params
                        .iter()
                        .map(|p| self.param_sig(p))
                        .collect::<Result<Vec<_>, SemaError>>()?;
                    Some(FuncSig {
                        params,
                        ret: Type::Void,
                    })
                }
                None => None,
            };
            let subscript = match &s.subscript {
                Some(sub) => Some(SubscriptSig {
                    param: self.param_sig(&sub.param)?,
                    ret: self.resolve_type(&sub.return_type, sub.span)?,
                    has_setter: sub.set_body.is_some(),
                    span: sub.span,
                }),
                None => None,
            };

            let sig = self.structs.get_mut(&s.name).expect("struct signature");
            sig.fields = fields;
            sig.methods = methods;
            sig.init = init;
            sig.subscript = subscript;
            self.type_scopes.pop();
        }

        for e in &program.enums {
            if !e.generic_params.is_empty() {
                continue;
            }
            self.type_scopes.push(e.name.clone());
            let mut cases: Vec<EnumCaseSig> = Vec::new();
            for (tag, c) in e.cases.iter().enumerate() {
                if cases.iter().any(|existing| existing.name == c.name) {
                    return Err(err_code(
                        c.span,
                        format!("duplicate enum case '{}'", c.name),
                        "E3019",
                    ));
                }
                let associated = c
                    .associated
                    .iter()
                    .map(|t| self.resolve_type(t, c.span))
                    .collect::<Result<Vec<_>, _>>()?;
                cases.push(EnumCaseSig {
                    name: c.name.clone(),
                    associated,
                    tag,
                    span: c.span,
                });
            }

            let mut methods: HashMap<String, MethodSig> = HashMap::new();
            for m in &e.methods {
                if methods.contains_key(&m.name) || m.name == "init" {
                    return Err(err_code(
                        m.span,
                        format!("duplicate or reserved method '{}'", m.name),
                        "E3019",
                    ));
                }
                let params = m
                    .params
                    .iter()
                    .map(|p| self.param_sig(p))
                    .collect::<Result<Vec<_>, SemaError>>()?;
                let ret = self.resolve_type(&m.return_type, m.span)?;
                methods.insert(
                    m.name.clone(),
                    MethodSig {
                        func: FuncSig { params, ret },
                        mutating: m.mutating,
                        is_override: false,
                    },
                );
            }

            let sig = self.enums.get_mut(&e.name).expect("enum signature");
            sig.cases = cases;
            sig.methods = methods;
            self.type_scopes.pop();
        }

        let mut own_class_fields: HashMap<String, Vec<FieldSig>> = HashMap::new();
        for c in &program.classes {
            if !c.generic_params.is_empty() {
                continue;
            }
            let class_parents: Vec<String> = c
                .inherits
                .iter()
                .filter(|name| self.classes.contains_key(*name))
                .cloned()
                .collect();
            if class_parents.len() > 1 {
                return Err(err_code(
                    c.span,
                    "a class can inherit from at most one superclass",
                    "E3019",
                ));
            }
            let superclass = class_parents.first().cloned();
            self.classes.get_mut(&c.name).expect("class").superclass = superclass.clone();
            self.type_scopes.push(c.name.clone());
            let mut fields = Vec::new();
            for f in &c.fields {
                if fields
                    .iter()
                    .any(|existing: &FieldSig| existing.name == f.name)
                {
                    return Err(err_code(
                        f.span,
                        format!("duplicate field '{}'", f.name),
                        "E3019",
                    ));
                }
                fields.push(FieldSig {
                    name: f.name.clone(),
                    ty: self.resolve_type(&f.ty, f.span)?,
                    mutable: f.mutable,
                    storage: f.storage,
                    span: f.span,
                });
            }
            own_class_fields.insert(c.name.clone(), fields);
            self.type_scopes.pop();
        }

        let mut all_fields: HashMap<String, Vec<FieldSig>> = HashMap::new();
        for _ in 0..program.classes.len() + 1 {
            for c in &program.classes {
                if !c.generic_params.is_empty() || all_fields.contains_key(&c.name) {
                    continue;
                }
                match self.classes[&c.name].superclass.clone() {
                    Some(parent) => {
                        if let Some(parent_fields) = all_fields.get(&parent) {
                            let mut combined = parent_fields.clone();
                            combined.extend(
                                own_class_fields
                                    .get(&c.name)
                                    .expect("own class fields")
                                    .clone(),
                            );
                            all_fields.insert(c.name.clone(), combined);
                        }
                    }
                    None => {
                        all_fields.insert(
                            c.name.clone(),
                            own_class_fields
                                .get(&c.name)
                                .expect("own class fields")
                                .clone(),
                        );
                    }
                }
            }
        }
        let concrete_classes = program
            .classes
            .iter()
            .filter(|c| c.generic_params.is_empty())
            .count();
        if all_fields.len() != concrete_classes {
            return Err(err_code(
                program
                    .classes
                    .first()
                    .map(|c| c.span)
                    .unwrap_or(Span::dummy()),
                "class inheritance cycle detected",
                "E3019",
            ));
        }

        for c in &program.classes {
            if !c.generic_params.is_empty() {
                continue;
            }
            self.type_scopes.push(c.name.clone());
            let mut methods: HashMap<String, MethodSig> = HashMap::new();
            for m in &c.methods {
                if methods.contains_key(&m.name) || m.name == "init" {
                    return Err(err_code(
                        m.span,
                        format!("duplicate or reserved method '{}'", m.name),
                        "E3019",
                    ));
                }
                let params = m
                    .params
                    .iter()
                    .map(|p| self.param_sig(p))
                    .collect::<Result<Vec<_>, SemaError>>()?;
                let ret = self.resolve_type(&m.return_type, m.span)?;
                methods.insert(
                    m.name.clone(),
                    MethodSig {
                        func: FuncSig { params, ret },
                        mutating: false,
                        is_override: m.is_override,
                    },
                );
            }
            let init = match &c.init {
                Some(i) => {
                    let params = i
                        .params
                        .iter()
                        .map(|p| self.param_sig(p))
                        .collect::<Result<Vec<_>, _>>()?;
                    Some(FuncSig {
                        params,
                        ret: Type::Void,
                    })
                }
                None => None,
            };
            let subscript = match &c.subscript {
                Some(sub) => Some(SubscriptSig {
                    param: self.param_sig(&sub.param)?,
                    ret: self.resolve_type(&sub.return_type, sub.span)?,
                    has_setter: sub.set_body.is_some(),
                    span: sub.span,
                }),
                None => None,
            };
            let sig = self.classes.get_mut(&c.name).expect("class signature");
            sig.fields = own_class_fields
                .get(&c.name)
                .expect("own class fields")
                .clone();
            sig.all_fields = all_fields.get(&c.name).expect("all fields").clone();
            sig.methods = methods;
            sig.init = init;
            sig.subscript = subscript;
            self.type_scopes.pop();
        }

        // Validate overrides now that every class method table is known.
        for c in &program.classes {
            if !c.generic_params.is_empty() {
                continue;
            }
            let mut ancestors = Vec::new();
            let mut cursor = self.classes[&c.name].superclass.clone();
            while let Some(name) = cursor {
                ancestors.push(name.clone());
                cursor = self
                    .classes
                    .get(&name)
                    .and_then(|sig| sig.superclass.clone());
            }
            for m in &c.methods {
                let own = self.classes[&c.name].methods[&m.name].clone();
                let inherited = ancestors
                    .iter()
                    .find_map(|a| self.classes[a].methods.get(&m.name).cloned());
                match (m.is_override, inherited) {
                    (true, None) => {
                        return Err(err_code(
                            m.span,
                            format!("method '{}' does not override anything", m.name),
                            "E3031",
                        ));
                    }
                    (false, Some(_)) => {
                        return Err(err_code(
                            m.span,
                            format!(
                                "method '{}' overrides a superclass method; add 'override'",
                                m.name
                            ),
                            "E3031",
                        ));
                    }
                    (true, Some(parent_method)) => {
                        if own.func.params.len() != parent_method.func.params.len()
                            || own.func.ret != parent_method.func.ret
                            || own
                                .func
                                .params
                                .iter()
                                .zip(parent_method.func.params.iter())
                                .any(|(a, b)| a.ty != b.ty)
                        {
                            return Err(err_code(
                                m.span,
                                format!("override of '{}' has a different signature", m.name),
                                "E3031",
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }

        self.resolve_protocols(program)?;
        self.apply_extensions()?;
        self.protocols_ready = true;
        self.check_conformances(program)?;

        // Defaults are checked after every signature is known, so a default
        // may call other functions regardless of declaration order.
        for f in &program.functions {
            if !f.generic_params.is_empty() {
                continue;
            }
            let params = self.functions[&f.name].params.clone();
            let defaults = self.check_defaults(&f.params, &params)?;
            let sig = self.functions.get_mut(&f.name).expect("function signature");
            for (param, default) in sig.params.iter_mut().zip(defaults) {
                param.default = default;
            }
        }
        for s in &program.structs {
            if !s.generic_params.is_empty() {
                continue;
            }
            for m in &s.methods {
                let params = self.structs[&s.name].methods[&m.name].func.params.clone();
                let defaults = self.check_defaults(&m.params, &params)?;
                let sig = self
                    .structs
                    .get_mut(&s.name)
                    .expect("struct")
                    .methods
                    .get_mut(&m.name)
                    .expect("method");
                for (param, default) in sig.func.params.iter_mut().zip(defaults) {
                    param.default = default;
                }
            }
            if let Some(i) = &s.init {
                let params = self.structs[&s.name]
                    .init
                    .as_ref()
                    .expect("init signature")
                    .params
                    .clone();
                let defaults = self.check_defaults(&i.params, &params)?;
                let sig = self.structs.get_mut(&s.name).expect("struct");
                for (param, default) in sig
                    .init
                    .as_mut()
                    .expect("init signature")
                    .params
                    .iter_mut()
                    .zip(defaults)
                {
                    param.default = default;
                }
            }
        }

        for e in &program.enums {
            if !e.generic_params.is_empty() {
                continue;
            }
            for m in &e.methods {
                let params = self.enums[&e.name].methods[&m.name].func.params.clone();
                let defaults = self.check_defaults(&m.params, &params)?;
                let sig = self
                    .enums
                    .get_mut(&e.name)
                    .expect("enum")
                    .methods
                    .get_mut(&m.name)
                    .expect("method");
                for (param, default) in sig.func.params.iter_mut().zip(defaults) {
                    param.default = default;
                }
            }
        }

        for c in &program.classes {
            if !c.generic_params.is_empty() {
                continue;
            }
            for m in &c.methods {
                let params = self.classes[&c.name].methods[&m.name].func.params.clone();
                let defaults = self.check_defaults(&m.params, &params)?;
                let sig = self
                    .classes
                    .get_mut(&c.name)
                    .expect("class")
                    .methods
                    .get_mut(&m.name)
                    .expect("method");
                for (param, default) in sig.func.params.iter_mut().zip(defaults) {
                    param.default = default;
                }
            }
            if let Some(i) = &c.init {
                let params = self.classes[&c.name]
                    .init
                    .as_ref()
                    .expect("init signature")
                    .params
                    .clone();
                let defaults = self.check_defaults(&i.params, &params)?;
                let sig = self.classes.get_mut(&c.name).expect("class");
                for (param, default) in sig
                    .init
                    .as_mut()
                    .expect("init signature")
                    .params
                    .iter_mut()
                    .zip(defaults)
                {
                    param.default = default;
                }
            }
        }

        let has_main = self
            .functions
            .get("main")
            .map(|m| m.params.is_empty() && matches!(m.ret, Type::Void | Type::Int))
            .unwrap_or(false);
        if self.require_main && !has_main {
            if let Some(f) = program.functions.iter().find(|f| f.name == "main") {
                return Err(err_code(
                    f.span,
                    "main must be declared as 'fn main()' or 'fn main() => Int'",
                    "E3005",
                ));
            }
            return Err(SemaError {
                code: "E3005",
                message: "missing 'fn main()' entry point".into(),
                line: 1,
                col: 1,
            });
        }

        let mut functions = Vec::new();
        for f in &program.functions {
            if !f.generic_params.is_empty() {
                continue;
            }
            functions.push(self.check_function(f)?);
        }

        while let Some((mangled, decl, subst)) = self.pending_functions.pop() {
            let typed = self.check_generic_function_instantiation(&mangled, &decl, &subst)?;
            functions.push(typed);
        }

        let mut typed_structs = Vec::new();
        for s in &program.structs {
            if !s.generic_params.is_empty() {
                continue;
            }
            let mut methods = Vec::new();
            for m in &s.methods {
                methods.push(self.check_method(&s.name, m)?);
            }
            let init = match &s.init {
                Some(i) => Some(self.check_init(&s.name, i)?),
                None => None,
            };
            let subscript = match &s.subscript {
                Some(sub) => Some(self.check_subscript(&s.name, false, sub)?),
                None => None,
            };
            let sig = self.structs.get(&s.name).expect("struct signature").clone();
            typed_structs.push(TypedStruct {
                name: s.name.clone(),
                c_layout: s.c_layout,
                fields: sig
                    .fields
                    .iter()
                    .map(|f| TypedField {
                        name: f.name.clone(),
                        ty: f.ty.clone(),
                        mutable: f.mutable,
                        storage: f.storage,
                        span: f.span,
                    })
                    .collect(),
                methods,
                init,
                subscript,
                span: s.span,
            });
        }

        let mut typed_enums = Vec::new();
        for e in &program.enums {
            if !e.generic_params.is_empty() {
                continue;
            }
            let mut methods = Vec::new();
            for m in &e.methods {
                methods.push(self.check_enum_method(&e.name, m)?);
            }
            let sig = self.enums.get(&e.name).expect("enum signature").clone();
            typed_enums.push(TypedEnum {
                name: e.name.clone(),
                cases: sig
                    .cases
                    .iter()
                    .map(|c| TypedEnumCase {
                        name: c.name.clone(),
                        associated: c.associated.clone(),
                        tag: c.tag,
                        span: c.span,
                    })
                    .collect(),
                methods,
                span: e.span,
            });
        }

        let mut typed_classes = Vec::new();
        for c in &program.classes {
            if !c.generic_params.is_empty() {
                continue;
            }
            let mut methods = Vec::new();
            for m in &c.methods {
                methods.push(self.check_class_method(&c.name, m)?);
            }
            let init = match &c.init {
                Some(i) => Some(self.check_class_init(&c.name, i)?),
                None => None,
            };
            let deinit = match &c.deinit {
                Some(d) => Some(self.check_class_deinit(&c.name, d)?),
                None => None,
            };
            let subscript = match &c.subscript {
                Some(sub) => Some(self.check_subscript(&c.name, true, sub)?),
                None => None,
            };
            let sig = self.classes.get(&c.name).expect("class signature").clone();
            typed_classes.push(TypedClass {
                name: c.name.clone(),
                superclass: self.classes[&c.name].superclass.clone(),
                fields: sig
                    .fields
                    .iter()
                    .map(|f| TypedField {
                        name: f.name.clone(),
                        ty: f.ty.clone(),
                        mutable: f.mutable,
                        storage: f.storage,
                        span: f.span,
                    })
                    .collect(),
                methods,
                init,
                deinit,
                subscript,
                class_id: sig.class_id,
                all_fields: sig
                    .all_fields
                    .iter()
                    .map(|f| TypedField {
                        name: f.name.clone(),
                        ty: f.ty.clone(),
                        mutable: f.mutable,
                        storage: f.storage,
                        span: f.span,
                    })
                    .collect(),
                span: c.span,
            });
        }

        for ext in self.extensions.clone() {
            for m in &ext.methods {
                let typed = self.check_extension_method(&ext.target, m)?;
                if let Some(s) = typed_structs.iter_mut().find(|s| s.name == ext.target) {
                    s.methods.push(typed);
                } else if let Some(e) = typed_enums.iter_mut().find(|e| e.name == ext.target) {
                    e.methods.push(typed);
                } else if let Some(c) = typed_classes.iter_mut().find(|c| c.name == ext.target) {
                    c.methods.push(typed);
                }
            }
        }

        loop {
            let mut progressed = false;
            if let Some((mangled, decl, subst)) = self.pending_structs.pop() {
                self.type_subst.push(subst);
                let mut methods = Vec::new();
                for m in &decl.methods {
                    methods.push(self.check_method(&mangled, m)?);
                }
                let init = match &decl.init {
                    Some(i) => Some(self.check_init(&mangled, i)?),
                    None => None,
                };
                let subscript = match &decl.subscript {
                    Some(sub) => Some(self.check_subscript(&mangled, false, sub)?),
                    None => None,
                };
                self.type_subst.pop();
                let sig = self.structs[&mangled].clone();
                typed_structs.push(TypedStruct {
                    name: mangled,
                    c_layout: false,
                    fields: sig
                        .fields
                        .iter()
                        .map(|f| TypedField {
                            name: f.name.clone(),
                            ty: f.ty.clone(),
                            mutable: f.mutable,
                            storage: f.storage,
                            span: f.span,
                        })
                        .collect(),
                    methods,
                    init,
                    subscript,
                    span: sig.span,
                });
                progressed = true;
            }
            if let Some((mangled, decl, subst)) = self.pending_enums.pop() {
                self.type_subst.push(subst);
                let mut methods = Vec::new();
                for m in &decl.methods {
                    methods.push(self.check_enum_method(&mangled, m)?);
                }
                self.type_subst.pop();
                let sig = self.enums[&mangled].clone();
                typed_enums.push(TypedEnum {
                    name: mangled,
                    cases: sig
                        .cases
                        .iter()
                        .map(|c| TypedEnumCase {
                            name: c.name.clone(),
                            associated: c.associated.clone(),
                            tag: c.tag,
                            span: c.span,
                        })
                        .collect(),
                    methods,
                    span: sig.span,
                });
                progressed = true;
            }
            if let Some((mangled, decl, subst)) = self.pending_classes.pop() {
                self.type_subst.push(subst);
                let mut methods = Vec::new();
                for m in &decl.methods {
                    methods.push(self.check_class_method(&mangled, m)?);
                }
                let init = match &decl.init {
                    Some(i) => Some(self.check_class_init(&mangled, i)?),
                    None => None,
                };
                let deinit = match &decl.deinit {
                    Some(d) => Some(self.check_class_deinit(&mangled, d)?),
                    None => None,
                };
                let subscript = match &decl.subscript {
                    Some(sub) => Some(self.check_subscript(&mangled, true, sub)?),
                    None => None,
                };
                self.type_subst.pop();
                let sig = self.classes[&mangled].clone();
                typed_classes.push(TypedClass {
                    name: mangled,
                    superclass: sig.superclass.clone(),
                    fields: sig
                        .fields
                        .iter()
                        .map(|f| TypedField {
                            name: f.name.clone(),
                            ty: f.ty.clone(),
                            mutable: f.mutable,
                            storage: f.storage,
                            span: f.span,
                        })
                        .collect(),
                    methods,
                    init,
                    deinit,
                    subscript,
                    class_id: sig.class_id,
                    all_fields: sig
                        .all_fields
                        .iter()
                        .map(|f| TypedField {
                            name: f.name.clone(),
                            ty: f.ty.clone(),
                            mutable: f.mutable,
                            storage: f.storage,
                            span: f.span,
                        })
                        .collect(),
                    span: sig.span,
                });
                progressed = true;
            }
            while let Some((mangled, decl, subst)) = self.pending_functions.pop() {
                let typed = self.check_generic_function_instantiation(&mangled, &decl, &subst)?;
                functions.push(typed);
                progressed = true;
            }
            if !progressed
                && self.pending_structs.is_empty()
                && self.pending_enums.is_empty()
                && self.pending_classes.is_empty()
                && self.pending_functions.is_empty()
            {
                break;
            }
        }

        while let Some((ty, proto)) = self.pending_conformances.pop() {
            self.check_conformance(&ty, &proto)?;
        }

        let typed_protocols = self
            .protocols
            .values()
            .map(|p| TypedProtocol {
                name: p.name.clone(),
                slots: p.slots.clone(),
                associated: p.associated.clone(),
                span: p.span,
            })
            .collect();

        let mut extern_functions = Vec::new();
        for e in &program.extern_functions {
            let sig = self.functions[&e.name].clone();
            let mut params = Vec::new();
            for (p, ps) in e.params.iter().zip(sig.params.iter()) {
                params.push(TypedParam {
                    label: p.label.clone(),
                    label_required: p.label_required,
                    name: p.name.clone(),
                    ty: ps.ty.clone(),
                    default: None,
                    variadic: false,
                    inout: p.inout,
                    span: p.span,
                });
            }
            extern_functions.push(TypedExternFn {
                name: e.name.clone(),
                params,
                return_type: sig.ret,
                span: e.span,
            });
        }

        Ok(TypedProgram {
            functions,
            closures: std::mem::take(&mut self.closures),
            structs: typed_structs,
            enums: typed_enums,
            classes: typed_classes,
            protocols: typed_protocols,
            conformances: self.conformances.clone(),
            extern_functions,
        })
    }

    fn apply_extensions(&mut self) -> Result<(), SemaError> {
        for ext in self.extensions.clone() {
            let target = ext.target.clone();
            let mut aliases = self.decl_aliases.get(&target).cloned().unwrap_or_default();
            aliases.extend(ext.type_aliases.clone());
            self.decl_aliases.insert(target.clone(), aliases);

            for m in &ext.methods {
                let params = m
                    .params
                    .iter()
                    .map(|p| self.param_sig(p))
                    .collect::<Result<Vec<_>, SemaError>>()?;
                let ret = self.resolve_type(&m.return_type, m.span)?;
                let sig = MethodSig {
                    func: FuncSig { params, ret },
                    mutating: m.mutating,
                    is_override: false,
                };
                if let Some(s) = self.structs.get_mut(&target) {
                    if s.methods.contains_key(&m.name) {
                        return Err(err_code(
                            m.span,
                            format!("duplicate method '{}' in extension of '{}'", m.name, target),
                            "E3019",
                        ));
                    }
                    s.methods.insert(m.name.clone(), sig);
                } else if let Some(e) = self.enums.get_mut(&target) {
                    if e.methods.contains_key(&m.name) {
                        return Err(err_code(
                            m.span,
                            format!("duplicate method '{}' in extension of '{}'", m.name, target),
                            "E3019",
                        ));
                    }
                    e.methods.insert(m.name.clone(), sig);
                } else if let Some(c) = self.classes.get_mut(&target) {
                    if c.methods.contains_key(&m.name) {
                        return Err(err_code(
                            m.span,
                            format!("duplicate method '{}' in extension of '{}'", m.name, target),
                            "E3019",
                        ));
                    }
                    c.methods.insert(m.name.clone(), sig);
                } else if self.generic_structs.contains_key(&target)
                    || self.generic_enums.contains_key(&target)
                    || self.generic_classes.contains_key(&target)
                {
                    return Err(err_code(
                        m.span,
                        "extensions of generic types are not supported yet",
                        "E3019",
                    ));
                } else {
                    return Err(err_code(
                        ext.span,
                        format!("cannot extend unknown type '{}'", target),
                        "E3019",
                    ));
                }
            }
        }
        Ok(())
    }

    fn unify_assoc(
        &self,
        req: &Type,
        concrete: &Type,
        associated: &[String],
        map: &mut HashMap<String, Type>,
    ) -> Result<(), SemaError> {
        let bind =
            |name: &str, ty: &Type, map: &mut HashMap<String, Type>| -> Result<(), SemaError> {
                if let Some(existing) = map.get(name) {
                    if existing != ty {
                        return Err(err_code(
                            Span::dummy(),
                            format!(
                                "associated type '{}' inferred as both '{}' and '{}'",
                                name, existing, ty
                            ),
                            "E3036",
                        ));
                    }
                } else {
                    map.insert(name.to_string(), ty.clone());
                }
                Ok(())
            };
        match (req, concrete) {
            (Type::TypeParam(name), ty) if associated.contains(name) => bind(name, ty, map),
            (Type::Named(name, args), ty) if args.is_empty() && associated.contains(name) => {
                bind(name, ty, map)
            }
            (Type::Optional(a), Type::Optional(b)) => self.unify_assoc(a, b, associated, map),
            (Type::Array(a), Type::Array(b)) => self.unify_assoc(a, b, associated, map),
            (Type::Dictionary(ak, av), Type::Dictionary(bk, bv)) => {
                self.unify_assoc(ak, bk, associated, map)?;
                self.unify_assoc(av, bv, associated, map)
            }
            (Type::Tuple(a), Type::Tuple(b)) if a.len() == b.len() => {
                for (x, y) in a.iter().zip(b.iter()) {
                    self.unify_assoc(x, y, associated, map)?;
                }
                Ok(())
            }
            (Type::Function(ap, ar), Type::Function(bp, br)) if ap.len() == bp.len() => {
                for (x, y) in ap.iter().zip(bp.iter()) {
                    self.unify_assoc(x, y, associated, map)?;
                }
                self.unify_assoc(ar, br, associated, map)
            }
            (Type::Named(_, a), Type::Named(_, b)) if a.len() == b.len() => {
                for (x, y) in a.iter().zip(b.iter()) {
                    self.unify_assoc(x, y, associated, map)?;
                }
                Ok(())
            }
            (Type::Enum(_), Type::Enum(_))
            | (Type::ClassRef(_), Type::ClassRef(_))
            | (Type::Named(_, _), Type::Named(_, _)) => Ok(()),
            _ => Ok(()),
        }
    }

    fn substitute_assoc(ty: &Type, map: &HashMap<String, Type>) -> Type {
        match ty {
            Type::TypeParam(name) => map.get(name).cloned().unwrap_or_else(|| ty.clone()),
            Type::Named(name, args) if args.is_empty() => {
                map.get(name).cloned().unwrap_or_else(|| ty.clone())
            }
            Type::Pointer(inner) => Type::Pointer(Box::new(Self::substitute_assoc(inner, map))),
            Type::Optional(inner) => Type::Optional(Box::new(Self::substitute_assoc(inner, map))),
            Type::Array(inner) => Type::Array(Box::new(Self::substitute_assoc(inner, map))),
            Type::Dictionary(k, v) => Type::Dictionary(
                Box::new(Self::substitute_assoc(k, map)),
                Box::new(Self::substitute_assoc(v, map)),
            ),
            Type::Tuple(items) => Type::Tuple(
                items
                    .iter()
                    .map(|item| Self::substitute_assoc(item, map))
                    .collect(),
            ),
            Type::Function(params, ret) => Type::Function(
                params
                    .iter()
                    .map(|p| Self::substitute_assoc(p, map))
                    .collect(),
                Box::new(Self::substitute_assoc(ret, map)),
            ),
            _ => ty.clone(),
        }
    }

    fn substitute_self(ty: &Type, concrete: &Type) -> Type {
        match ty {
            Type::Named(name, args) if name == "Self" && args.is_empty() => concrete.clone(),
            Type::Pointer(inner) => Type::Pointer(Box::new(Self::substitute_self(inner, concrete))),
            Type::Optional(inner) => Type::Optional(Box::new(Self::substitute_self(inner, concrete))),
            Type::Array(inner) => Type::Array(Box::new(Self::substitute_self(inner, concrete))),
            Type::Dictionary(k, v) => Type::Dictionary(
                Box::new(Self::substitute_self(k, concrete)),
                Box::new(Self::substitute_self(v, concrete)),
            ),
            Type::Tuple(items) => Type::Tuple(
                items
                    .iter()
                    .map(|item| Self::substitute_self(item, concrete))
                    .collect(),
            ),
            Type::Function(params, ret) => Type::Function(
                params
                    .iter()
                    .map(|p| Self::substitute_self(p, concrete))
                    .collect(),
                Box::new(Self::substitute_self(ret, concrete)),
            ),
            _ => ty.clone(),
        }
    }

    fn check_conformance(&mut self, type_name: &str, protocol_name: &str) -> Result<(), SemaError> {
        let protocol = self.protocols.get(protocol_name).cloned().ok_or_else(|| {
            err_code(
                Span::dummy(),
                format!("unknown protocol '{}'", protocol_name),
                "E3036",
            )
        })?;
        let is_class = self.classes.contains_key(type_name);
        let self_ty = Type::Named(type_name.to_string(), Vec::new());
        let mut assoc_map: HashMap<String, Type> = HashMap::new();
        if let Some(aliases) = self.decl_aliases.get(type_name).cloned() {
            for alias in &aliases {
                if protocol.associated.contains(&alias.name) {
                    assoc_map.insert(
                        alias.name.clone(),
                        self.resolve_type(&alias.ty, alias.span)?,
                    );
                }
            }
        }

        for req in &protocol.methods {
            let concrete = if let Some(s) = self.structs.get(type_name) {
                s.methods.get(&req.name).cloned()
            } else if let Some(e) = self.enums.get(type_name) {
                e.methods.get(&req.name).cloned()
            } else if is_class {
                self.lookup_class_method(type_name, &req.name)
                    .map(|(_, m)| m)
            } else {
                None
            };
            let concrete = concrete.ok_or_else(|| {
                err_code(
                    Span::dummy(),
                    format!(
                        "type '{}' does not satisfy protocol '{}': missing method '{}'",
                        type_name, protocol_name, req.name
                    ),
                    "E3036",
                )
            })?;
            if concrete.func.params.len() != req.params.len() {
                return Err(err_code(
                    Span::dummy(),
                    format!(
                        "method '{}' has a different parameter count than protocol '{}' requires",
                        req.name, protocol_name
                    ),
                    "E3036",
                ));
            }
            for (req_param, conc_param) in req.params.iter().zip(concrete.func.params.iter()) {
                let req_ty = Self::substitute_self(&req_param.ty, &self_ty);
                self.unify_assoc(
                    &req_ty,
                    &conc_param.ty,
                    &protocol.associated,
                    &mut assoc_map,
                )?;
            }
            let req_ret = Self::substitute_self(&req.ret, &self_ty);
            self.unify_assoc(
                &req_ret,
                &concrete.func.ret,
                &protocol.associated,
                &mut assoc_map,
            )?;
            for (req_param, conc_param) in req.params.iter().zip(concrete.func.params.iter()) {
                let req_ty = Self::substitute_self(&req_param.ty, &self_ty);
                let req_ty = Self::substitute_assoc(&req_ty, &assoc_map);
                if req_ty != conc_param.ty {
                    return Err(err_code(
                        Span::dummy(),
                        format!(
                            "method '{}' parameter type '{}' does not match '{}'",
                            req.name, conc_param.ty, req_ty
                        ),
                        "E3036",
                    ));
                }
            }
            let req_ret = Self::substitute_self(&req.ret, &self_ty);
            let req_ret = Self::substitute_assoc(&req_ret, &assoc_map);
            if req_ret != concrete.func.ret {
                return Err(err_code(
                    Span::dummy(),
                    format!(
                        "method '{}' return type '{}' does not match '{}'",
                        req.name, concrete.func.ret, req_ret
                    ),
                    "E3036",
                ));
            }
        }

        for prop in &protocol.properties {
            let (found_ty, mutable) = if let Some(s) = self.structs.get(type_name) {
                s.fields
                    .iter()
                    .find(|f| f.name == prop.name)
                    .map(|f| (f.ty.clone(), f.mutable))
                    .ok_or_else(|| {
                        err_code(
                            Span::dummy(),
                            format!(
                                "type '{}' does not satisfy protocol '{}': missing property '{}'",
                                type_name, protocol_name, prop.name
                            ),
                            "E3036",
                        )
                    })?
            } else if let Some(c) = self.classes.get(type_name) {
                c.all_fields
                    .iter()
                    .find(|f| f.name == prop.name)
                    .map(|f| (f.ty.clone(), true))
                    .ok_or_else(|| {
                        err_code(
                            Span::dummy(),
                            format!(
                                "class '{}' does not satisfy protocol '{}': missing property '{}'",
                                type_name, protocol_name, prop.name
                            ),
                            "E3036",
                        )
                    })?
            } else {
                return Err(err_code(
                    Span::dummy(),
                    format!(
                        "type '{}' does not satisfy protocol '{}': missing property '{}'",
                        type_name, protocol_name, prop.name
                    ),
                    "E3036",
                ));
            };
            let req_prop_ty = Self::substitute_self(&prop.ty, &self_ty);
            self.unify_assoc(&req_prop_ty, &found_ty, &protocol.associated, &mut assoc_map)?;
            let req_ty = Self::substitute_assoc(&req_prop_ty, &assoc_map);
            if req_ty != found_ty {
                return Err(err_code(
                    Span::dummy(),
                    format!(
                        "property '{}' type '{}' does not match '{}'",
                        prop.name, found_ty, req_ty
                    ),
                    "E3036",
                ));
            }
            if prop.settable && !mutable {
                return Err(err_code(
                    Span::dummy(),
                    format!(
                        "property '{}' must be mutable to satisfy protocol '{}'",
                        prop.name, protocol_name
                    ),
                    "E3036",
                ));
            }
        }

        for a in &protocol.associated {
            if !assoc_map.contains_key(a) {
                return Err(err_code(
                    Span::dummy(),
                    format!(
                        "type '{}' does not bind associated type '{}' of protocol '{}'",
                        type_name, a, protocol_name
                    ),
                    "E3036",
                ));
            }
        }

        let associated: Vec<(String, Type)> = assoc_map
            .iter()
            .map(|(name, ty)| (name.clone(), ty.clone()))
            .collect();
        self.conformance_map
            .entry(type_name.to_string())
            .or_default()
            .push(protocol_name.to_string());
        self.conformances.push(Conformance {
            type_name: type_name.to_string(),
            protocol_name: protocol_name.to_string(),
            is_class,
            associated: associated.clone(),
        });
        let mut parents = protocol.inherits.clone();
        let mut i = 0;
        while i < parents.len() {
            if let Some(parent) = self.protocols.get(&parents[i]).cloned() {
                for grand in parent.inherits {
                    if !parents.contains(&grand) {
                        parents.push(grand);
                    }
                }
            }
            i += 1;
        }
        for parent in parents {
            if !self
                .conformance_map
                .get(type_name)
                .map(|list| list.contains(&parent))
                .unwrap_or(false)
            {
                self.conformance_map
                    .entry(type_name.to_string())
                    .or_default()
                    .push(parent.clone());
                self.conformances.push(Conformance {
                    type_name: type_name.to_string(),
                    protocol_name: parent,
                    is_class,
                    associated: associated.clone(),
                });
            }
        }
        Ok(())
    }

    fn check_conformances(&mut self, program: &Program) -> Result<(), SemaError> {
        let mut requests: Vec<(String, String)> = Vec::new();
        for s in &program.structs {
            if s.generic_params.is_empty() {
                for p in &s.conformances {
                    requests.push((s.name.clone(), p.clone()));
                }
            }
        }
        for e in &program.enums {
            if e.generic_params.is_empty() {
                for p in &e.conformances {
                    requests.push((e.name.clone(), p.clone()));
                }
            }
        }
        for c in &program.classes {
            if c.generic_params.is_empty() {
                for p in &c.inherits {
                    if self.protocols.contains_key(p) {
                        requests.push((c.name.clone(), p.clone()));
                    } else if !self.classes.contains_key(p) {
                        return Err(err_code(
                            c.span,
                            format!("unknown superclass or protocol '{}'", p),
                            "E3019",
                        ));
                    }
                }
            }
        }
        for ext in &self.extensions {
            for p in &ext.conformances {
                requests.push((ext.target.clone(), p.clone()));
            }
        }
        for (ty, proto) in requests {
            self.check_conformance(&ty, &proto)?;
        }
        let mut additions = Vec::new();
        for c in &program.classes {
            if !c.generic_params.is_empty() {
                continue;
            }
            if let Some(parent) = self.classes[&c.name].superclass.clone() {
                for conf in self
                    .conformances
                    .iter()
                    .filter(|conf| conf.type_name == parent)
                    .cloned()
                    .collect::<Vec<_>>()
                {
                    if !self
                        .conformance_map
                        .get(&c.name)
                        .map(|list| list.contains(&conf.protocol_name))
                        .unwrap_or(false)
                    {
                        additions.push(Conformance {
                            type_name: c.name.clone(),
                            protocol_name: conf.protocol_name.clone(),
                            is_class: true,
                            associated: conf.associated.clone(),
                        });
                    }
                }
            }
        }
        for conf in additions {
            self.conformance_map
                .entry(conf.type_name.clone())
                .or_default()
                .push(conf.protocol_name.clone());
            self.conformances.push(conf);
        }
        Ok(())
    }

    fn resolve_protocols(&mut self, program: &Program) -> Result<(), SemaError> {
        let mut resolved: Vec<String> = Vec::new();
        loop {
            let mut progressed = false;
            for p in &program.protocols {
                if resolved.contains(&p.name) {
                    continue;
                }
                if !p
                    .inherits
                    .iter()
                    .all(|parent| self.protocols.contains_key(parent) && resolved.contains(parent))
                {
                    continue;
                }

                let mut methods = Vec::new();
                let mut properties = Vec::new();
                let mut slots = Vec::new();
                let mut associated: Vec<String> = Vec::new();
                for parent in &p.inherits {
                    let sig = &self.protocols[parent];
                    for m in &sig.methods {
                        if !methods
                            .iter()
                            .any(|existing: &ProtocolMethodSig| existing.name == m.name)
                        {
                            methods.push(m.clone());
                        }
                    }
                    for prop in &sig.properties {
                        if !properties
                            .iter()
                            .any(|existing: &PropertyReqSig| existing.name == prop.name)
                        {
                            properties.push(prop.clone());
                        }
                    }
                    for slot in &sig.slots {
                        slots.push(slot.clone());
                    }
                    for a in &sig.associated {
                        if !associated.contains(a) {
                            associated.push(a.clone());
                        }
                    }
                }
                for a in &p.associated {
                    if !associated.contains(&a.name) {
                        associated.push(a.name.clone());
                    }
                }

                let mut subst = HashMap::new();
                for name in &associated {
                    subst.insert(name.clone(), Type::TypeParam(name.clone()));
                }
                self.type_subst.push(subst);

                for m in &p.methods {
                    let params = m
                        .params
                        .iter()
                        .map(|param| self.param_sig(param))
                        .collect::<Result<Vec<_>, SemaError>>()?;
                    let ret = self.resolve_type(&m.return_type, m.span)?;
                    if !methods.iter().any(|existing| existing.name == m.name) {
                        methods.push(ProtocolMethodSig {
                            name: m.name.clone(),
                            params: params.clone(),
                            ret: ret.clone(),
                        });
                        slots.push(ProtocolSlot::Method {
                            name: m.name.clone(),
                            params: params.iter().map(|p| p.ty.clone()).collect(),
                            ret,
                        });
                    }
                }
                for prop in &p.properties {
                    let ty = self.resolve_type(&prop.ty, prop.span)?;
                    if !properties.iter().any(|existing| existing.name == prop.name) {
                        properties.push(PropertyReqSig {
                            name: prop.name.clone(),
                            ty: ty.clone(),
                            settable: prop.settable,
                        });
                        slots.push(ProtocolSlot::PropertyGet {
                            name: prop.name.clone(),
                            ty: ty.clone(),
                        });
                        if prop.settable {
                            slots.push(ProtocolSlot::PropertySet {
                                name: prop.name.clone(),
                                ty,
                            });
                        }
                    }
                }
                self.type_subst.pop();

                let sig = self.protocols.get_mut(&p.name).expect("protocol");
                sig.inherits = p.inherits.clone();
                sig.associated = associated;
                sig.methods = methods;
                sig.properties = properties;
                sig.slots = slots;
                resolved.push(p.name.clone());
                progressed = true;
            }
            if resolved.len() == program.protocols.len() {
                break;
            }
            if !progressed {
                return Err(err_code(
                    program
                        .protocols
                        .first()
                        .map(|p| p.span)
                        .unwrap_or(Span::dummy()),
                    "protocol inheritance cycle detected",
                    "E3019",
                ));
            }
        }
        Ok(())
    }

    fn user_type_name(&self, ty: &Type) -> Option<String> {
        match ty {
            Type::Named(name, _) | Type::Enum(name) | Type::ClassRef(name) => Some(name.clone()),
            _ => None,
        }
    }

    fn mangle_type_name(&self, ty: &Type) -> String {
        match ty {
            Type::Void => "Void".into(),
            Type::Never => "Never".into(),
            Type::Int => "Int".into(),
            Type::Int8 => "Int8".into(),
            Type::Int16 => "Int16".into(),
            Type::Int32 => "Int32".into(),
            Type::Int64 => "Int64".into(),
            Type::UInt => "UInt".into(),
            Type::UInt8 => "UInt8".into(),
            Type::UInt16 => "UInt16".into(),
            Type::UInt32 => "UInt32".into(),
            Type::UInt64 => "UInt64".into(),
            Type::Double => "Double".into(),
            Type::Float => "Float".into(),
            Type::Bool => "Bool".into(),
            Type::Character => "Char".into(),
            Type::String => "String".into(),
            Type::Ptr => "Ptr".into(),
            Type::Pointer(inner) => format!("Ptr_{}", self.mangle_type_name(inner)),
            Type::Optional(inner) => format!("Opt_{}", self.mangle_type_name(inner)),
            Type::Range(inner) => format!("Range_{}", self.mangle_type_name(inner)),
            Type::Tuple(items) => format!(
                "Tup_{}",
                items
                    .iter()
                    .map(|t| self.mangle_type_name(t))
                    .collect::<Vec<_>>()
                    .join("_")
            ),
            Type::Array(inner) => format!("List_{}", self.mangle_type_name(inner)),
            Type::Dictionary(k, v) => format!(
                "Map_{}_{}",
                self.mangle_type_name(k),
                self.mangle_type_name(v)
            ),
            Type::Function(params, ret) | Type::CFunction(params, ret) => format!(
                "{}_{}_{}",
                if matches!(ty, Type::CFunction(..)) { "CFn" } else { "Fn" },
                params
                    .iter()
                    .map(|t| self.mangle_type_name(t))
                    .collect::<Vec<_>>()
                    .join("_"),
                self.mangle_type_name(ret)
            ),
            Type::Named(name, args) => {
                let base = name.replace('.', "_");
                if args.is_empty() {
                    base
                } else {
                    format!(
                        "{}__{}",
                        base,
                        args.iter()
                            .map(|t| self.mangle_type_name(t))
                            .collect::<Vec<_>>()
                            .join("_")
                    )
                }
            }
            Type::Enum(name) | Type::ClassRef(name) | Type::Protocol(name) => {
                name.replace('.', "_")
            }
            Type::TypeParam(name) => name.clone(),
        }
    }

    fn mangle_instantiation(&self, base: &str, args: &[Type]) -> String {
        format!(
            "{}__{}",
            base.replace('.', "_"),
            args.iter()
                .map(|t| self.mangle_type_name(t))
                .collect::<Vec<_>>()
                .join("_")
        )
    }

    fn type_conforms(&self, ty: &Type, protocol: &str) -> bool {
        let name = match ty {
            Type::Named(name, _) | Type::Enum(name) | Type::ClassRef(name) => name.clone(),
            _ => return false,
        };
        if self
            .conformance_map
            .get(&name)
            .map(|list| list.iter().any(|p| p == protocol))
            .unwrap_or(false)
        {
            return true;
        }
        if let Some(c) = self.classes.get(&name) {
            let mut cursor = c.superclass.clone();
            while let Some(parent) = cursor {
                if self
                    .conformance_map
                    .get(&parent)
                    .map(|list| list.iter().any(|p| p == protocol))
                    .unwrap_or(false)
                {
                    return true;
                }
                cursor = self.classes.get(&parent).and_then(|p| p.superclass.clone());
            }
        }
        false
    }

    fn unify_generic(
        &self,
        param: &Type,
        arg: &Type,
        names: &[String],
        map: &mut HashMap<String, Type>,
    ) -> Result<(), SemaError> {
        match (param, arg) {
            (Type::Named(name, args), ty) if args.is_empty() && names.contains(name) => {
                if let Some(existing) = map.get(name) {
                    if existing != ty {
                        return Err(err_code(
                            Span::dummy(),
                            format!(
                                "generic parameter '{}' inferred as both '{}' and '{}'",
                                name, existing, ty
                            ),
                            "E3037",
                        ));
                    }
                } else {
                    map.insert(name.clone(), ty.clone());
                }
                Ok(())
            }
            (Type::Optional(a), Type::Optional(b)) => self.unify_generic(a, b, names, map),
            (Type::Array(a), Type::Array(b)) | (Type::Pointer(a), Type::Pointer(b)) => {
                self.unify_generic(a, b, names, map)
            }
            (Type::Dictionary(ak, av), Type::Dictionary(bk, bv)) => {
                self.unify_generic(ak, bk, names, map)?;
                self.unify_generic(av, bv, names, map)
            }
            (Type::Tuple(a), Type::Tuple(b)) if a.len() == b.len() => {
                for (x, y) in a.iter().zip(b.iter()) {
                    self.unify_generic(x, y, names, map)?;
                }
                Ok(())
            }
            (Type::Function(ap, ar), Type::Function(bp, br)) if ap.len() == bp.len() => {
                for (x, y) in ap.iter().zip(bp.iter()) {
                    self.unify_generic(x, y, names, map)?;
                }
                self.unify_generic(ar, br, names, map)
            }
            (Type::Named(_, a), Type::Named(_, b)) if a.len() == b.len() => {
                for (x, y) in a.iter().zip(b.iter()) {
                    self.unify_generic(x, y, names, map)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn infer_type_args(
        &self,
        params: &[GenericParam],
        pairs: &[(Type, Type)],
        span: Span,
    ) -> Result<Vec<Type>, SemaError> {
        let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut map = HashMap::new();
        for (param_ty, arg_ty) in pairs {
            self.unify_generic(param_ty, arg_ty, &names, &mut map)?;
        }
        let mut ordered = Vec::new();
        for name in &names {
            ordered.push(map.get(name).cloned().ok_or_else(|| {
                err_code(
                    span,
                    format!("cannot infer generic parameter '{}'", name),
                    "E3037",
                )
            })?);
        }
        Ok(ordered)
    }

    fn instantiate_generic_type(
        &mut self,
        name: &str,
        args: &[Type],
        span: Span,
    ) -> Result<Type, SemaError> {
        let imported;
        let name = if self.generic_structs.contains_key(name)
            || self.generic_enums.contains_key(name)
            || self.generic_classes.contains_key(name)
            || self.imported_name(name).is_none()
        {
            name
        } else {
            imported = self.imported_name(name).unwrap();
            imported.as_str()
        };
        let args: Vec<Type> = args
            .iter()
            .map(|t| self.resolve_type(t, span))
            .collect::<Result<Vec<_>, _>>()?;
        let mangled = self.mangle_instantiation(name, &args);

        if let Some(template) = self.generic_structs.get(name).cloned() {
            if self.structs.contains_key(&mangled) {
                return Ok(Type::Named(mangled, Vec::new()));
            }
            let names: Vec<String> = template
                .generic_params
                .iter()
                .map(|p| p.name.clone())
                .collect();
            if names.len() != args.len() {
                return Err(err_code(
                    span,
                    format!(
                        "generic type '{}' expects {} type argument(s), got {}",
                        name,
                        names.len(),
                        args.len()
                    ),
                    "E3037",
                ));
            }
            for (param, ty) in template.generic_params.iter().zip(args.iter()) {
                for constraint in &param.constraints {
                    if !self.type_conforms(ty, constraint) {
                        return Err(err_code(
                            span,
                            format!("type '{}' does not conform to '{}'", ty, constraint),
                            "E3037",
                        ));
                    }
                }
            }
            self.structs.insert(
                mangled.clone(),
                StructSig {
                    name: mangled.clone(),
                    c_layout: false,
                    fields: Vec::new(),
                    methods: HashMap::new(),
                    init: None,
                    subscript: None,
                    span: template.span,
                },
            );
            let subst: HashMap<String, Type> =
                names.iter().cloned().zip(args.iter().cloned()).collect();
            self.type_subst.push(subst.clone());

            let mut fields = Vec::new();
            for f in &template.fields {
                fields.push(FieldSig {
                    name: f.name.clone(),
                    ty: self.resolve_type(&f.ty, f.span)?,
                    mutable: f.mutable,
                    storage: f.storage,
                    span: f.span,
                });
            }
            let mut methods = HashMap::new();
            for m in &template.methods {
                let params = m
                    .params
                    .iter()
                    .map(|p| self.param_sig(p))
                    .collect::<Result<Vec<_>, SemaError>>()?;
                let ret = self.resolve_type(&m.return_type, m.span)?;
                methods.insert(
                    m.name.clone(),
                    MethodSig {
                        func: FuncSig { params, ret },
                        mutating: m.mutating,
                        is_override: false,
                    },
                );
            }
            let init = match &template.init {
                Some(i) => Some(FuncSig {
                    params: i
                        .params
                        .iter()
                        .map(|p| self.param_sig(p))
                        .collect::<Result<Vec<_>, SemaError>>()?,
                    ret: Type::Void,
                }),
                None => None,
            };
            let subscript = match &template.subscript {
                Some(sub) => Some(SubscriptSig {
                    param: self.param_sig(&sub.param)?,
                    ret: self.resolve_type(&sub.return_type, sub.span)?,
                    has_setter: sub.set_body.is_some(),
                    span: sub.span,
                }),
                None => None,
            };
            let aliases = template
                .type_aliases
                .iter()
                .map(|a| {
                    Ok(AssociatedTypeAlias {
                        name: a.name.clone(),
                        ty: self.resolve_type(&a.ty, a.span)?,
                        span: a.span,
                    })
                })
                .collect::<Result<Vec<_>, SemaError>>()?;
            self.type_subst.pop();

            let sig = self.structs.get_mut(&mangled).expect("generic struct");
            sig.fields = fields;
            sig.methods = methods;
            sig.init = init;
            sig.subscript = subscript;
            self.decl_aliases.insert(mangled.clone(), aliases);
            if let Some(confs) = self.generic_conformances.get(name).cloned() {
                for p in confs {
                    if self.protocols_ready {
                        self.check_conformance(&mangled, &p)?;
                    } else {
                        self.pending_conformances.push((mangled.clone(), p.clone()));
                    }
                }
            }
            self.pending_structs
                .push((mangled.clone(), template, subst));
            return Ok(Type::Named(mangled, Vec::new()));
        }

        if let Some(template) = self.generic_enums.get(name).cloned() {
            if self.enums.contains_key(&mangled) {
                return Ok(Type::Enum(mangled));
            }
            let names: Vec<String> = template
                .generic_params
                .iter()
                .map(|p| p.name.clone())
                .collect();
            if names.len() != args.len() {
                return Err(err_code(
                    span,
                    format!(
                        "generic enum '{}' expects {} type argument(s), got {}",
                        name,
                        names.len(),
                        args.len()
                    ),
                    "E3037",
                ));
            }
            for (param, ty) in template.generic_params.iter().zip(args.iter()) {
                for constraint in &param.constraints {
                    if !self.type_conforms(ty, constraint) {
                        return Err(err_code(
                            span,
                            format!("type '{}' does not conform to '{}'", ty, constraint),
                            "E3037",
                        ));
                    }
                }
            }
            self.enums.insert(
                mangled.clone(),
                EnumSig {
                    name: mangled.clone(),
                    cases: Vec::new(),
                    methods: HashMap::new(),
                    span: template.span,
                },
            );
            let subst: HashMap<String, Type> =
                names.iter().cloned().zip(args.iter().cloned()).collect();
            self.type_subst.push(subst.clone());
            let mut cases = Vec::new();
            for (tag, c) in template.cases.iter().enumerate() {
                let associated = c
                    .associated
                    .iter()
                    .map(|t| self.resolve_type(t, c.span))
                    .collect::<Result<Vec<_>, _>>()?;
                cases.push(EnumCaseSig {
                    name: c.name.clone(),
                    associated,
                    tag,
                    span: c.span,
                });
            }
            let mut methods = HashMap::new();
            for m in &template.methods {
                let params = m
                    .params
                    .iter()
                    .map(|p| self.param_sig(p))
                    .collect::<Result<Vec<_>, SemaError>>()?;
                let ret = self.resolve_type(&m.return_type, m.span)?;
                methods.insert(
                    m.name.clone(),
                    MethodSig {
                        func: FuncSig { params, ret },
                        mutating: m.mutating,
                        is_override: false,
                    },
                );
            }
            let aliases = template
                .type_aliases
                .iter()
                .map(|a| {
                    Ok(AssociatedTypeAlias {
                        name: a.name.clone(),
                        ty: self.resolve_type(&a.ty, a.span)?,
                        span: a.span,
                    })
                })
                .collect::<Result<Vec<_>, SemaError>>()?;
            self.type_subst.pop();
            let sig = self.enums.get_mut(&mangled).expect("generic enum");
            sig.cases = cases;
            sig.methods = methods;
            self.decl_aliases.insert(mangled.clone(), aliases);
            if let Some(confs) = self.generic_conformances.get(name).cloned() {
                for p in confs {
                    if self.protocols_ready {
                        self.check_conformance(&mangled, &p)?;
                    } else {
                        self.pending_conformances.push((mangled.clone(), p.clone()));
                    }
                }
            }
            self.pending_enums.push((mangled.clone(), template, subst));
            return Ok(Type::Enum(mangled));
        }

        if let Some(template) = self.generic_classes.get(name).cloned() {
            if self.classes.contains_key(&mangled) {
                return Ok(Type::ClassRef(mangled));
            }
            let names: Vec<String> = template
                .generic_params
                .iter()
                .map(|p| p.name.clone())
                .collect();
            if names.len() != args.len() {
                return Err(err_code(
                    span,
                    format!(
                        "generic class '{}' expects {} type argument(s), got {}",
                        name,
                        names.len(),
                        args.len()
                    ),
                    "E3037",
                ));
            }
            for (param, ty) in template.generic_params.iter().zip(args.iter()) {
                for constraint in &param.constraints {
                    if !self.type_conforms(ty, constraint) {
                        return Err(err_code(
                            span,
                            format!("type '{}' does not conform to '{}'", ty, constraint),
                            "E3037",
                        ));
                    }
                }
            }
            let class_id = self.next_class_id;
            self.next_class_id += 1;
            self.classes.insert(
                mangled.clone(),
                ClassSig {
                    name: mangled.clone(),
                    superclass: None,
                    fields: Vec::new(),
                    all_fields: Vec::new(),
                    methods: HashMap::new(),
                    init: None,
                    subscript: None,
                    has_deinit: template.deinit.is_some(),
                    class_id,
                    span: template.span,
                },
            );
            let subst: HashMap<String, Type> =
                names.iter().cloned().zip(args.iter().cloned()).collect();
            self.type_subst.push(subst.clone());
            let superclass = template
                .inherits
                .iter()
                .find(|n| self.classes.contains_key(*n))
                .cloned();
            let mut fields = Vec::new();
            for f in &template.fields {
                fields.push(FieldSig {
                    name: f.name.clone(),
                    ty: self.resolve_type(&f.ty, f.span)?,
                    mutable: f.mutable,
                    storage: f.storage,
                    span: f.span,
                });
            }
            let mut all_fields = superclass
                .as_ref()
                .and_then(|p| self.classes.get(p))
                .map(|p| p.all_fields.clone())
                .unwrap_or_default();
            all_fields.extend(fields.clone());
            let mut methods = HashMap::new();
            for m in &template.methods {
                let params = m
                    .params
                    .iter()
                    .map(|p| self.param_sig(p))
                    .collect::<Result<Vec<_>, SemaError>>()?;
                let ret = self.resolve_type(&m.return_type, m.span)?;
                methods.insert(
                    m.name.clone(),
                    MethodSig {
                        func: FuncSig { params, ret },
                        mutating: false,
                        is_override: m.is_override,
                    },
                );
            }
            let init = match &template.init {
                Some(i) => Some(FuncSig {
                    params: i
                        .params
                        .iter()
                        .map(|p| self.param_sig(p))
                        .collect::<Result<Vec<_>, SemaError>>()?,
                    ret: Type::Void,
                }),
                None => None,
            };
            let subscript = match &template.subscript {
                Some(sub) => Some(SubscriptSig {
                    param: self.param_sig(&sub.param)?,
                    ret: self.resolve_type(&sub.return_type, sub.span)?,
                    has_setter: sub.set_body.is_some(),
                    span: sub.span,
                }),
                None => None,
            };
            let aliases = template
                .type_aliases
                .iter()
                .map(|a| {
                    Ok(AssociatedTypeAlias {
                        name: a.name.clone(),
                        ty: self.resolve_type(&a.ty, a.span)?,
                        span: a.span,
                    })
                })
                .collect::<Result<Vec<_>, SemaError>>()?;
            self.type_subst.pop();
            let sig = self.classes.get_mut(&mangled).expect("generic class");
            sig.superclass = superclass;
            sig.fields = fields;
            sig.all_fields = all_fields;
            sig.methods = methods;
            sig.init = init;
            sig.subscript = subscript;
            self.decl_aliases.insert(mangled.clone(), aliases);
            for p in &template.inherits {
                if self.protocols.contains_key(p) {
                    if self.protocols_ready {
                        self.check_conformance(&mangled, p)?;
                    } else {
                        self.pending_conformances.push((mangled.clone(), p.clone()));
                    }
                }
            }
            self.pending_classes
                .push((mangled.clone(), template, subst));
            return Ok(Type::ClassRef(mangled));
        }

        Err(err_code(
            span,
            format!("unknown generic type '{}'", name),
            "E3019",
        ))
    }

    fn instantiate_generic_function(
        &mut self,
        name: &str,
        args: &[CallArg],
        explicit: &[Type],
        span: Span,
    ) -> Result<String, SemaError> {
        let decl = self.generic_functions[name].clone();
        let names: Vec<String> = decl.generic_params.iter().map(|p| p.name.clone()).collect();
        let type_args = if explicit.is_empty() {
            let mut map = HashMap::new();
            for (param, arg) in decl.params.iter().zip(args.iter()) {
                let arg_ty = self.check_expr(&arg.value)?.ty;
                self.unify_generic(&param.ty, &arg_ty, &names, &mut map)?;
            }
            let mut ordered = Vec::new();
            for name in &names {
                ordered.push(map.get(name).cloned().ok_or_else(|| {
                    err_code(
                        span,
                        format!("cannot infer generic parameter '{}'", name),
                        "E3037",
                    )
                })?);
            }
            ordered
        } else {
            explicit
                .iter()
                .map(|t| self.resolve_type(t, span))
                .collect::<Result<Vec<_>, _>>()?
        };
        if type_args.len() != names.len() {
            return Err(err_code(
                span,
                format!(
                    "generic function '{}' expects {} type argument(s), got {}",
                    name,
                    names.len(),
                    type_args.len()
                ),
                "E3037",
            ));
        }
        for (param, ty) in decl.generic_params.iter().zip(type_args.iter()) {
            for constraint in &param.constraints {
                if !self.type_conforms(ty, constraint) {
                    return Err(err_code(
                        span,
                        format!("type '{}' does not conform to '{}'", ty, constraint),
                        "E3037",
                    ));
                }
            }
        }
        let mangled = self.mangle_instantiation(name, &type_args);
        if self.functions.contains_key(&mangled) {
            return Ok(mangled);
        }
        let subst: HashMap<String, Type> = names
            .iter()
            .cloned()
            .zip(type_args.iter().cloned())
            .collect();
        self.type_subst.push(subst.clone());
        let params = decl
            .params
            .iter()
            .map(|p| self.param_sig(p))
            .collect::<Result<Vec<_>, SemaError>>();
        let ret = self.resolve_type(&decl.return_type, decl.span);
        self.type_subst.pop();
        let params = params?;
        let ret = ret?;
        self.functions
            .insert(mangled.clone(), FuncSig { params, ret });
        self.pending_functions.push((mangled.clone(), decl, subst));
        Ok(mangled)
    }

    fn param_sig(&mut self, p: &Param) -> Result<ParamSig, SemaError> {
        Ok(ParamSig {
            label: p.label.clone(),
            label_required: p.label_required,
            name: p.name.clone(),
            ty: self.resolve_type(&p.ty, p.span)?,
            default: None,
            variadic: p.variadic,
            inout: p.inout,
        })
    }

    fn check_defaults(
        &mut self,
        decls: &[Param],
        sigs: &[ParamSig],
    ) -> Result<Vec<Option<TypedExpr>>, SemaError> {
        let mut typed_defaults = Vec::with_capacity(sigs.len());
        for (p, ps) in decls.iter().zip(sigs.iter()) {
            match &p.default {
                Some(expr) => {
                    let value = self.check_expr_expected(expr, Some(&ps.ty))?;
                    let value = self.coerce_expr(value, &ps.ty)?;
                    typed_defaults.push(Some(value));
                }
                None => typed_defaults.push(None),
            }
        }
        Ok(typed_defaults)
    }

    fn constructor_sig(&self, name: &str) -> Option<FuncSig> {
        let s = self.structs.get(name)?;
        if let Some(init) = &s.init {
            return Some(init.clone());
        }
        let params = s
            .fields
            .iter()
            .map(|f| ParamSig {
                label: Some(f.name.clone()),
                label_required: true,
                name: f.name.clone(),
                ty: f.ty.clone(),
                default: None,
                variadic: false,
                inout: false,
            })
            .collect();
        Some(FuncSig {
            params,
            ret: Type::Named(name.to_string(), Vec::new()),
        })
    }

    fn class_constructor_sig(&self, name: &str) -> Option<FuncSig> {
        let c = self.classes.get(name)?;
        if let Some(init) = &c.init {
            return Some(init.clone());
        }
        let mut cursor = c.superclass.clone();
        while let Some(parent) = cursor {
            let sig = self.classes.get(&parent)?;
            if let Some(init) = &sig.init {
                return Some(FuncSig {
                    params: init.params.clone(),
                    ret: Type::ClassRef(name.to_string()),
                });
            }
            cursor = sig.superclass.clone();
        }
        Some(FuncSig {
            params: Vec::new(),
            ret: Type::ClassRef(name.to_string()),
        })
    }

    fn make_enum_value(
        &mut self,
        enum_name: &str,
        case_name: &str,
        args: &[CallArg],
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        let e = self
            .enums
            .get(enum_name)
            .cloned()
            .ok_or_else(|| err_code(span, format!("unknown enum '{}'", enum_name), "E3032"))?;
        let case = e
            .cases
            .iter()
            .find(|c| c.name == case_name)
            .ok_or_else(|| {
                err_code(
                    span,
                    format!("enum '{}' has no case '{}'", enum_name, case_name),
                    "E3032",
                )
            })?;
        if args.len() != case.associated.len() {
            return Err(err_code(
                span,
                format!(
                    "case '{}.{}' expects {} associated value(s), got {}",
                    enum_name,
                    case_name,
                    case.associated.len(),
                    args.len()
                ),
                "E3032",
            ));
        }
        let mut typed_args = Vec::new();
        for (arg, ty) in args.iter().zip(case.associated.iter()) {
            if arg.label.is_some() || arg.inout {
                return Err(err_code(
                    span,
                    "enum associated values are passed without labels or '&'",
                    "E3032",
                ));
            }
            let value = self.check_expr_expected(&arg.value, Some(ty))?;
            typed_args.push(self.coerce_expr(value, ty)?);
        }
        Ok(typed(
            TypedExprKind::EnumValue {
                enum_name: enum_name.to_string(),
                case_name: case_name.to_string(),
                tag: case.tag,
                args: typed_args,
            },
            Type::Enum(enum_name.to_string()),
            span,
        ))
    }

    fn is_subclass(&self, child: &str, parent: &str) -> bool {
        let mut cursor = Some(child.to_string());
        while let Some(name) = cursor {
            if name == parent {
                return true;
            }
            cursor = self.classes.get(&name).and_then(|c| c.superclass.clone());
        }
        false
    }

    fn lookup_class_method(&self, class_name: &str, method: &str) -> Option<(String, MethodSig)> {
        let mut cursor = Some(class_name.to_string());
        while let Some(name) = cursor {
            let sig = self.classes.get(&name)?;
            if let Some(m) = sig.methods.get(method) {
                return Some((name, m.clone()));
            }
            cursor = sig.superclass.clone();
        }
        None
    }

    fn check_extension_method(
        &mut self,
        target: &str,
        m: &MethodDecl,
    ) -> Result<TypedMethod, SemaError> {
        if self.structs.contains_key(target) {
            self.check_method(target, m)
        } else if self.enums.contains_key(target) {
            self.check_enum_method(target, m)
        } else if self.classes.contains_key(target) {
            self.check_class_method(target, m)
        } else {
            Err(err_code(
                m.span,
                format!("cannot extend unknown type '{}'", target),
                "E3019",
            ))
        }
    }

    fn check_generic_function_instantiation(
        &mut self,
        mangled: &str,
        decl: &Function,
        subst: &HashMap<String, Type>,
    ) -> Result<TypedFunction, SemaError> {
        let sig = self.functions[mangled].clone();
        let mut params = Vec::new();
        for (p, ps) in decl.params.iter().zip(sig.params.iter()) {
            params.push(TypedParam {
                label: p.label.clone(),
                label_required: p.label_required,
                name: p.name.clone(),
                ty: ps.ty.clone(),
                default: ps.default.clone(),
                variadic: p.variadic,
                inout: p.inout,
                span: p.span,
            });
        }

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        let saved_struct = self.current_struct.clone();
        let saved_class = self.current_class.clone();
        let saved_enum = self.current_enum.clone();

        self.type_subst.push(subst.clone());
        self.push_scope();
        self.current_ret = sig.ret.clone();
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = None;
        self.current_class = None;
        self.current_enum = None;
        for p in &params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: p.inout,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&decl.body)?;
        if sig.ret != Type::Void && !block_always_returns(&decl.body) {
            return Err(err_code(
                decl.span,
                format!(
                    "function '{}' must return a value of type '{}' on every path",
                    decl.name, sig.ret
                ),
                "E3009",
            ));
        }
        self.pop_scope();
        self.type_subst.pop();
        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        self.inferred_ret = saved_inferred;
        self.current_struct = saved_struct;
        self.current_class = saved_class;
        self.current_enum = saved_enum;

        Ok(TypedFunction {
            name: mangled.to_string(),
            params,
            return_type: sig.ret,
            body,
            c_export: false,
            span: decl.span,
        })
    }

    fn check_method(
        &mut self,
        struct_name: &str,
        m: &MethodDecl,
    ) -> Result<TypedMethod, SemaError> {
        let sig = self.structs[struct_name].methods[&m.name].func.clone();
        let mut params = Vec::new();
        for (p, ps) in m.params.iter().zip(sig.params.iter()) {
            params.push(TypedParam {
                label: p.label.clone(),
                label_required: p.label_required,
                name: p.name.clone(),
                ty: ps.ty.clone(),
                default: ps.default.clone(),
                variadic: p.variadic,
                inout: p.inout,
                span: p.span,
            });
        }

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        let saved_struct = self.current_struct.clone();

        self.push_scope();
        self.current_ret = sig.ret.clone();
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = Some(struct_name.to_string());
        self.declare(
            "self",
            Symbol {
                ty: Type::Named(struct_name.to_string(), Vec::new()),
                mutable: m.mutating,
            },
            m.span,
        )?;
        for p in &params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: p.inout,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&m.body)?;
        if sig.ret != Type::Void && !block_always_returns(&m.body) {
            return Err(err_code(
                m.span,
                format!(
                    "method '{}.{}' must return a value of type '{}' on every path",
                    struct_name, m.name, sig.ret
                ),
                "E3009",
            ));
        }
        self.pop_scope();
        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        self.inferred_ret = saved_inferred;
        self.current_struct = saved_struct;

        Ok(TypedMethod {
            name: m.name.clone(),
            params,
            return_type: sig.ret,
            body,
            mutating: m.mutating,
            is_override: false,
            span: m.span,
        })
    }

    fn check_init(&mut self, struct_name: &str, i: &InitDecl) -> Result<TypedInit, SemaError> {
        let sig = self.structs[struct_name]
            .init
            .as_ref()
            .expect("init signature")
            .clone();
        let mut params = Vec::new();
        for (p, ps) in i.params.iter().zip(sig.params.iter()) {
            params.push(TypedParam {
                label: p.label.clone(),
                label_required: p.label_required,
                name: p.name.clone(),
                ty: ps.ty.clone(),
                default: ps.default.clone(),
                variadic: p.variadic,
                inout: p.inout,
                span: p.span,
            });
        }

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        let saved_struct = self.current_struct.clone();

        self.push_scope();
        self.current_ret = Type::Void;
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = Some(struct_name.to_string());
        self.declare(
            "self",
            Symbol {
                ty: Type::Named(struct_name.to_string(), Vec::new()),
                mutable: true,
            },
            i.span,
        )?;
        for p in &params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: p.inout,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&i.body)?;
        self.pop_scope();
        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        self.inferred_ret = saved_inferred;
        self.current_struct = saved_struct;

        Ok(TypedInit {
            params,
            body,
            span: i.span,
        })
    }

    fn check_enum_method(
        &mut self,
        enum_name: &str,
        m: &MethodDecl,
    ) -> Result<TypedMethod, SemaError> {
        let sig = self.enums[enum_name].methods[&m.name].func.clone();
        let mut params = Vec::new();
        for (p, ps) in m.params.iter().zip(sig.params.iter()) {
            params.push(TypedParam {
                label: p.label.clone(),
                label_required: p.label_required,
                name: p.name.clone(),
                ty: ps.ty.clone(),
                default: ps.default.clone(),
                variadic: p.variadic,
                inout: p.inout,
                span: p.span,
            });
        }

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        let saved_struct = self.current_struct.clone();
        let saved_class = self.current_class.clone();
        let saved_enum = self.current_enum.clone();
        let saved_in_init = self.in_init;

        self.push_scope();
        self.current_ret = sig.ret.clone();
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = None;
        self.current_class = None;
        self.current_enum = Some(enum_name.to_string());
        self.in_init = false;
        self.declare(
            "self",
            Symbol {
                ty: Type::Enum(enum_name.to_string()),
                mutable: m.mutating,
            },
            m.span,
        )?;
        for p in &params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: p.inout,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&m.body)?;
        if sig.ret != Type::Void && !block_always_returns(&m.body) {
            return Err(err_code(
                m.span,
                format!(
                    "method '{}.{}' must return a value of type '{}' on every path",
                    enum_name, m.name, sig.ret
                ),
                "E3009",
            ));
        }
        self.pop_scope();
        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        self.inferred_ret = saved_inferred;
        self.current_struct = saved_struct;
        self.current_class = saved_class;
        self.current_enum = saved_enum;
        self.in_init = saved_in_init;

        Ok(TypedMethod {
            name: m.name.clone(),
            params,
            return_type: sig.ret,
            body,
            mutating: m.mutating,
            is_override: false,
            span: m.span,
        })
    }

    fn check_class_method(
        &mut self,
        class_name: &str,
        m: &MethodDecl,
    ) -> Result<TypedMethod, SemaError> {
        let sig = self.classes[class_name].methods[&m.name].func.clone();
        let mut params = Vec::new();
        for (p, ps) in m.params.iter().zip(sig.params.iter()) {
            params.push(TypedParam {
                label: p.label.clone(),
                label_required: p.label_required,
                name: p.name.clone(),
                ty: ps.ty.clone(),
                default: ps.default.clone(),
                variadic: p.variadic,
                inout: p.inout,
                span: p.span,
            });
        }

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        let saved_struct = self.current_struct.clone();
        let saved_class = self.current_class.clone();
        let saved_in_init = self.in_init;

        self.push_scope();
        self.current_ret = sig.ret.clone();
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = None;
        self.current_class = Some(class_name.to_string());
        self.in_init = false;
        self.declare(
            "self",
            Symbol {
                ty: Type::ClassRef(class_name.to_string()),
                mutable: true,
            },
            m.span,
        )?;
        for p in &params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: p.inout,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&m.body)?;
        if sig.ret != Type::Void && !block_always_returns(&m.body) {
            return Err(err_code(
                m.span,
                format!(
                    "method '{}.{}' must return a value of type '{}' on every path",
                    class_name, m.name, sig.ret
                ),
                "E3009",
            ));
        }
        self.pop_scope();
        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        self.inferred_ret = saved_inferred;
        self.current_struct = saved_struct;
        self.current_class = saved_class;
        self.in_init = saved_in_init;

        Ok(TypedMethod {
            name: m.name.clone(),
            params,
            return_type: sig.ret,
            body,
            mutating: false,
            is_override: m.is_override,
            span: m.span,
        })
    }

    fn check_class_init(&mut self, class_name: &str, i: &InitDecl) -> Result<TypedInit, SemaError> {
        let sig = self.classes[class_name]
            .init
            .as_ref()
            .expect("class init signature")
            .clone();
        let mut params = Vec::new();
        for (p, ps) in i.params.iter().zip(sig.params.iter()) {
            params.push(TypedParam {
                label: p.label.clone(),
                label_required: p.label_required,
                name: p.name.clone(),
                ty: ps.ty.clone(),
                default: ps.default.clone(),
                variadic: p.variadic,
                inout: p.inout,
                span: p.span,
            });
        }

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        let saved_struct = self.current_struct.clone();
        let saved_class = self.current_class.clone();
        let saved_in_init = self.in_init;

        self.push_scope();
        self.current_ret = Type::Void;
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = None;
        self.current_class = Some(class_name.to_string());
        self.in_init = true;
        self.declare(
            "self",
            Symbol {
                ty: Type::ClassRef(class_name.to_string()),
                mutable: true,
            },
            i.span,
        )?;
        for p in &params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: p.inout,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&i.body)?;
        self.pop_scope();
        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        self.inferred_ret = saved_inferred;
        self.current_struct = saved_struct;
        self.current_class = saved_class;
        self.in_init = saved_in_init;

        Ok(TypedInit {
            params,
            body,
            span: i.span,
        })
    }

    fn check_class_deinit(
        &mut self,
        class_name: &str,
        d: &DeinitDecl,
    ) -> Result<TypedDeinit, SemaError> {
        let saved_ret = self.current_ret.clone();
        let saved_struct = self.current_struct.clone();
        let saved_class = self.current_class.clone();
        let saved_in_init = self.in_init;

        self.push_scope();
        self.current_ret = Type::Void;
        self.current_struct = None;
        self.current_class = Some(class_name.to_string());
        self.in_init = false;
        self.declare(
            "self",
            Symbol {
                ty: Type::ClassRef(class_name.to_string()),
                mutable: true,
            },
            d.span,
        )?;
        let body = self.check_block(&d.body)?;
        self.pop_scope();
        self.current_ret = saved_ret;
        self.current_struct = saved_struct;
        self.current_class = saved_class;
        self.in_init = saved_in_init;

        Ok(TypedDeinit { body, span: d.span })
    }

    fn check_subscript(
        &mut self,
        owner_name: &str,
        is_class: bool,
        sub: &SubscriptDecl,
    ) -> Result<TypedSubscript, SemaError> {
        let sig = if is_class {
            self.classes[owner_name]
                .subscript
                .as_ref()
                .expect("class subscript")
                .clone()
        } else {
            self.structs[owner_name]
                .subscript
                .as_ref()
                .expect("struct subscript")
                .clone()
        };
        let self_ty = if is_class {
            Type::ClassRef(owner_name.to_string())
        } else {
            Type::Named(owner_name.to_string(), Vec::new())
        };
        let param = TypedParam {
            label: sub.param.label.clone(),
            label_required: sub.param.label_required,
            name: sub.param.name.clone(),
            ty: sig.param.ty.clone(),
            default: None,
            variadic: false,
            inout: false,
            span: sub.param.span,
        };

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        let saved_struct = self.current_struct.clone();
        let saved_class = self.current_class.clone();

        self.push_scope();
        self.current_ret = sig.ret.clone();
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = if is_class {
            None
        } else {
            Some(owner_name.to_string())
        };
        self.current_class = if is_class {
            Some(owner_name.to_string())
        } else {
            None
        };
        self.declare(
            "self",
            Symbol {
                ty: self_ty,
                mutable: true,
            },
            sub.span,
        )?;
        self.declare(
            &param.name,
            Symbol {
                ty: param.ty.clone(),
                mutable: false,
            },
            param.span,
        )?;
        let get_body = self.check_block(&sub.get_body)?;
        if sig.ret != Type::Void && !block_always_returns(&sub.get_body) {
            return Err(err_code(
                sub.span,
                format!(
                    "subscript getter for '{}' must return a value on every path",
                    owner_name
                ),
                "E3009",
            ));
        }
        self.pop_scope();

        let set_body = match &sub.set_body {
            Some(body) => {
                self.push_scope();
                self.current_ret = Type::Void;
                self.current_struct = if is_class {
                    None
                } else {
                    Some(owner_name.to_string())
                };
                self.current_class = if is_class {
                    Some(owner_name.to_string())
                } else {
                    None
                };
                self.declare(
                    "self",
                    Symbol {
                        ty: if is_class {
                            Type::ClassRef(owner_name.to_string())
                        } else {
                            Type::Named(owner_name.to_string(), Vec::new())
                        },
                        mutable: true,
                    },
                    sub.span,
                )?;
                self.declare(
                    &param.name,
                    Symbol {
                        ty: param.ty.clone(),
                        mutable: false,
                    },
                    param.span,
                )?;
                let typed = self.check_block_with_binding(
                    body,
                    "newValue",
                    Symbol {
                        ty: sig.ret.clone(),
                        mutable: false,
                    },
                    sub.span,
                )?;
                self.pop_scope();
                Some(typed)
            }
            None => None,
        };

        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        self.inferred_ret = saved_inferred;
        self.current_struct = saved_struct;
        self.current_class = saved_class;

        Ok(TypedSubscript {
            param,
            return_type: sig.ret,
            get_body,
            set_body,
            span: sub.span,
        })
    }

    fn check_function(&mut self, f: &Function) -> Result<TypedFunction, SemaError> {
        let saved_module = self.current_module.clone();
        self.current_module = self.module_of(&f.name).or(saved_module.clone());
        let return_type = self.resolve_type(&f.return_type, f.span)?;
        let sig = self.functions[&f.name].clone();
        let mut params = Vec::new();
        for (p, ps) in f.params.iter().zip(sig.params.iter()) {
            params.push(TypedParam {
                label: p.label.clone(),
                label_required: p.label_required,
                name: p.name.clone(),
                ty: ps.ty.clone(),
                default: ps.default.clone(),
                variadic: p.variadic,
                inout: p.inout,
                span: p.span,
            });
        }

        let saved_struct = self.current_struct.clone();
        self.push_scope();
        self.current_ret = return_type.clone();
        self.infer_ret = false;
        self.inferred_ret = None;
        self.current_struct = None;
        for p in &params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: p.inout,
                },
                p.span,
            )?;
        }
        let body = self.check_block(&f.body)?;
        if return_type != Type::Void && !block_always_returns(&f.body) {
            return Err(err_code(
                f.span,
                format!(
                    "function '{}' must return a value of type '{}' on every path",
                    f.name, return_type
                ),
                "E3009",
            ));
        }
        self.pop_scope();
        self.current_struct = saved_struct;
        self.current_module = saved_module;
        Ok(TypedFunction {
            name: f.name.clone(),
            params,
            return_type,
            body,
            c_export: f.c_export,
            span: f.span,
        })
    }

    fn check_block(&mut self, block: &Block) -> Result<TypedBlock, SemaError> {
        self.push_scope();
        let mut statements = Vec::new();
        for s in &block.statements {
            statements.push(self.check_stmt(s)?);
        }
        self.pop_scope();
        Ok(TypedBlock {
            statements,
            span: block.span,
        })
    }

    fn check_block_with_binding(
        &mut self,
        block: &Block,
        name: &str,
        sym: Symbol,
        span: Span,
    ) -> Result<TypedBlock, SemaError> {
        self.check_block_with_bindings(block, &[(name.to_string(), sym)], span)
    }

    fn check_block_with_bindings(
        &mut self,
        block: &Block,
        bindings: &[(String, Symbol)],
        span: Span,
    ) -> Result<TypedBlock, SemaError> {
        self.push_scope();
        for (name, sym) in bindings {
            if let Err(e) = self.declare(name, sym.clone(), span) {
                self.pop_scope();
                return Err(e);
            }
        }
        let mut statements = Vec::new();
        for s in &block.statements {
            match self.check_stmt(s) {
                Ok(stmt) => statements.push(stmt),
                Err(e) => {
                    self.pop_scope();
                    return Err(e);
                }
            }
        }
        self.pop_scope();
        Ok(TypedBlock {
            statements,
            span: block.span,
        })
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<TypedStmt, SemaError> {
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                init,
                storage,
                span,
            } => {
                let annotation = match ty {
                    Some(t) => Some(self.resolve_type(t, *span)?),
                    None => None,
                };
                let (init, ty) = self.check_decl_init(init, annotation.as_ref(), *span)?;
                self.declare(
                    name,
                    Symbol {
                        ty: ty.clone(),
                        mutable: true,
                    },
                    *span,
                )?;
                Ok(TypedStmt::VarDecl {
                    name: name.clone(),
                    ty,
                    init,
                    mutable: true,
                    storage: *storage,
                    span: *span,
                })
            }
            Stmt::ConstDecl {
                name,
                ty,
                init,
                span,
            } => {
                let annotation = match ty {
                    Some(t) => Some(self.resolve_type(t, *span)?),
                    None => None,
                };
                let (init, ty) = self.check_decl_init(init, annotation.as_ref(), *span)?;
                self.declare(
                    name,
                    Symbol {
                        ty: ty.clone(),
                        mutable: false,
                    },
                    *span,
                )?;
                Ok(TypedStmt::VarDecl {
                    name: name.clone(),
                    ty,
                    init,
                    mutable: false,
                    storage: Storage::Strong,
                    span: *span,
                })
            }
            Stmt::TupleDecl {
                names,
                ty,
                init,
                mutable,
                span,
            } => {
                let annotation = match ty {
                    Some(t) => Some(self.resolve_type(t, *span)?),
                    None => None,
                };
                let init = match &annotation {
                    Some(expected) => {
                        let value = self.check_expr_expected(init, Some(expected))?;
                        self.coerce_expr(value, expected)?
                    }
                    None => self.check_expr(init)?,
                };
                let elem_types = match &init.ty {
                    Type::Tuple(items) => items.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!("tuple declaration requires a tuple, found '{}'", other),
                            "E3020",
                        ));
                    }
                };
                if elem_types.len() != names.len() {
                    return Err(err_code(
                        *span,
                        format!(
                            "tuple declaration expects {} names, found {}",
                            elem_types.len(),
                            names.len()
                        ),
                        "E3020",
                    ));
                }
                for (name, elem) in names.iter().zip(elem_types.iter()) {
                    self.declare(
                        name,
                        Symbol {
                            ty: elem.clone(),
                            mutable: *mutable,
                        },
                        *span,
                    )?;
                }
                Ok(TypedStmt::TupleDecl {
                    names: names.clone(),
                    types: elem_types,
                    init,
                    mutable: *mutable,
                    span: *span,
                })
            }
            Stmt::Assign { name, value, span } => {
                if let Some(sym) = self.lookup(name).cloned() {
                    if !sym.mutable {
                        return Err(err_code(
                            *span,
                            format!("cannot assign to const '{}'", name),
                            "E3004",
                        ));
                    }
                    let value = self.check_expr_expected(value, Some(&sym.ty))?;
                    let value = self.coerce_expr(value, &sym.ty)?;
                    return Ok(TypedStmt::Assign {
                        name: name.clone(),
                        value,
                        span: *span,
                    });
                }

                // Inside a method, an unqualified name may refer to a field.
                if let Some(struct_name) = self.current_struct.clone() {
                    let found = self.structs.get(&struct_name).and_then(|s| {
                        s.fields
                            .iter()
                            .enumerate()
                            .find(|(_, f)| &f.name == name)
                            .map(|(i, f)| (i, f.ty.clone(), f.mutable))
                    });
                    if let Some((index, field_ty, field_mutable)) = found {
                        let self_sym = self.lookup("self").cloned().ok_or_else(|| {
                            err_code(*span, "'self' is not available in this context", "E3002")
                        })?;
                        if !self_sym.mutable {
                            return Err(err_code(
                                *span,
                                format!(
                                    "cannot mutate field '{}' from a non-mutating method",
                                    name
                                ),
                                "E3029",
                            ));
                        }
                        if !field_mutable {
                            return Err(err_code(
                                *span,
                                format!("cannot assign to const field '{}.{}'", struct_name, name),
                                "E3004",
                            ));
                        }
                        let value = self.check_expr_expected(value, Some(&field_ty))?;
                        let value = self.coerce_expr(value, &field_ty)?;
                        return Ok(TypedStmt::FieldAssign {
                            base: "self".into(),
                            struct_name,
                            field: name.clone(),
                            index,
                            is_class: false,
                            value,
                            span: *span,
                        });
                    }
                }

                if let Some(class_name) = self.current_class.clone() {
                    let found = self.classes.get(&class_name).and_then(|c| {
                        c.all_fields
                            .iter()
                            .enumerate()
                            .find(|(_, f)| &f.name == name)
                            .map(|(i, f)| (i, f.ty.clone()))
                    });
                    if let Some((index, field_ty)) = found {
                        let value = self.check_expr_expected(value, Some(&field_ty))?;
                        let value = self.coerce_expr(value, &field_ty)?;
                        return Ok(TypedStmt::FieldAssign {
                            base: "self".into(),
                            struct_name: class_name,
                            field: name.clone(),
                            index,
                            is_class: true,
                            value,
                            span: *span,
                        });
                    }
                }

                Err(err_code(
                    *span,
                    format!("undefined variable '{}'", name),
                    "E3002",
                ))
            }
            Stmt::FieldAssign {
                base,
                field,
                value,
                span,
            } => {
                let sym = self
                    .lookup(base)
                    .ok_or_else(|| {
                        err_code(*span, format!("undefined variable '{}'", base), "E3002")
                    })?
                    .clone();
                let is_class = matches!(sym.ty, Type::ClassRef(_));
                if !sym.mutable && !is_class {
                    return Err(err_code(
                        *span,
                        format!("cannot assign to const '{}'", base),
                        "E3004",
                    ));
                }
                match sym.ty.clone() {
                    Type::Protocol(protocol_name) => {
                        let protocol = self.protocols[&protocol_name].clone();
                        let slot = protocol
                            .slots
                            .iter()
                            .position(|s| {
                                matches!(s, ProtocolSlot::PropertySet { name, .. } if name == field)
                            })
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!(
                                        "property '{}' of protocol '{}' is read-only or unknown",
                                        field, protocol_name
                                    ),
                                    "E3036",
                                )
                            })?;
                        let prop = protocol
                            .properties
                            .iter()
                            .find(|p| &p.name == field)
                            .cloned()
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!(
                                        "protocol '{}' has no property '{}'",
                                        protocol_name, field
                                    ),
                                    "E3036",
                                )
                            })?;
                        let value = self.check_expr_expected(value, Some(&prop.ty))?;
                        let value = self.coerce_expr(value, &prop.ty)?;
                        Ok(TypedStmt::ProtocolPropertySet {
                            base: base.clone(),
                            protocol: protocol_name,
                            slot,
                            value,
                            span: *span,
                        })
                    }
                    Type::Named(struct_name, type_args) if type_args.is_empty() => {
                        let found = self.structs.get(&struct_name).and_then(|s| {
                            s.fields
                                .iter()
                                .enumerate()
                                .find(|(_, f)| &f.name == field)
                                .map(|(i, f)| (i, f.ty.clone(), f.mutable))
                        });
                        let (index, field_ty, field_mutable) = found.ok_or_else(|| {
                            err_code(
                                *span,
                                format!("struct '{}' has no field '{}'", struct_name, field),
                                "E3028",
                            )
                        })?;
                        if !field_mutable {
                            return Err(err_code(
                                *span,
                                format!("cannot assign to const field '{}.{}'", struct_name, field),
                                "E3004",
                            ));
                        }
                        let value = self.check_expr_expected(value, Some(&field_ty))?;
                        let value = self.coerce_expr(value, &field_ty)?;
                        Ok(TypedStmt::FieldAssign {
                            base: base.clone(),
                            struct_name,
                            field: field.clone(),
                            index,
                            is_class: false,
                            value,
                            span: *span,
                        })
                    }
                    Type::ClassRef(class_name) => {
                        let found = self.classes.get(&class_name).and_then(|c| {
                            c.all_fields
                                .iter()
                                .enumerate()
                                .find(|(_, f)| &f.name == field)
                                .map(|(i, f)| (i, f.ty.clone()))
                        });
                        let (index, field_ty) = found.ok_or_else(|| {
                            err_code(
                                *span,
                                format!("class '{}' has no field '{}'", class_name, field),
                                "E3028",
                            )
                        })?;
                        let value = self.check_expr_expected(value, Some(&field_ty))?;
                        let value = self.coerce_expr(value, &field_ty)?;
                        Ok(TypedStmt::FieldAssign {
                            base: base.clone(),
                            struct_name: class_name,
                            field: field.clone(),
                            index,
                            is_class: true,
                            value,
                            span: *span,
                        })
                    }
                    other => Err(err_code(
                        *span,
                        format!("cannot assign field '{}' on type '{}'", field, other),
                        "E3028",
                    )),
                }
            }
            Stmt::IndexAssign {
                base,
                index,
                value,
                span,
            } => {
                let sym = self
                    .lookup(base)
                    .ok_or_else(|| {
                        err_code(*span, format!("undefined variable '{}'", base), "E3002")
                    })?
                    .clone();
                if !sym.mutable && !matches!(sym.ty, Type::ClassRef(_)) {
                    return Err(err_code(
                        *span,
                        format!("cannot assign to const '{}'", base),
                        "E3004",
                    ));
                }
                let base_ty = sym.ty.clone();
                let raw_index = self.check_expr(index)?;
                if let Type::Named(name, type_args) = &base_ty {
                    if type_args.is_empty() {
                        if let Some(sub) = self.structs.get(name).and_then(|s| s.subscript.clone())
                        {
                            if !sub.has_setter {
                                return Err(err_code(
                                    *span,
                                    format!("subscript of '{}' is read-only", name),
                                    "E3021",
                                ));
                            }
                            let idx = self.coerce_expr(raw_index, &sub.param.ty)?;
                            let value = self.check_expr_expected(value, Some(&sub.ret))?;
                            let value = self.coerce_expr(value, &sub.ret)?;
                            return Ok(TypedStmt::ObjectIndexAssign {
                                base: base.clone(),
                                container: name.clone(),
                                is_class: false,
                                index: idx,
                                value,
                                span: *span,
                            });
                        }
                    }
                }
                if let Type::ClassRef(name) = &base_ty {
                    if let Some(sub) = self.classes.get(name).and_then(|c| c.subscript.clone()) {
                        if !sub.has_setter {
                            return Err(err_code(
                                *span,
                                format!("subscript of '{}' is read-only", name),
                                "E3021",
                            ));
                        }
                        let idx = self.coerce_expr(raw_index, &sub.param.ty)?;
                        let value = self.check_expr_expected(value, Some(&sub.ret))?;
                        let value = self.coerce_expr(value, &sub.ret)?;
                        return Ok(TypedStmt::ObjectIndexAssign {
                            base: base.clone(),
                            container: name.clone(),
                            is_class: true,
                            index: idx,
                            value,
                            span: *span,
                        });
                    }
                }
                let (index, value) = match &base_ty {
                    Type::Array(elem) => {
                        let idx = self.coerce_expr(raw_index, &Type::Int)?;
                        let value = self.check_expr_expected(value, Some(elem))?;
                        (idx, self.coerce_expr(value, elem)?)
                    }
                    Type::Dictionary(key, val) => {
                        let idx = self.coerce_expr(raw_index, key)?;
                        let value = self.check_expr_expected(value, Some(val))?;
                        (idx, self.coerce_expr(value, val)?)
                    }
                    other => {
                        return Err(err_code(
                            *span,
                            format!("type '{}' does not support subscript assignment", other),
                            "E3021",
                        ));
                    }
                };
                Ok(TypedStmt::IndexAssign {
                    base: base.clone(),
                    base_ty,
                    index,
                    value,
                    span: *span,
                })
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
                span,
            } => {
                let cond = self.check_expr(cond)?;
                expect_type(
                    Type::Bool,
                    cond.ty.clone(),
                    *span,
                    "if condition must be Bool",
                )?;
                let then_block = self.check_block(then_block)?;
                let else_block = match else_block {
                    Some(eb) => Some(self.check_block(eb)?),
                    None => None,
                };
                Ok(TypedStmt::If {
                    cond,
                    then_block,
                    else_block,
                    span: *span,
                })
            }
            Stmt::IfLet {
                name,
                mutable,
                value,
                then_block,
                else_block,
                span,
            } => {
                let value = self.check_expr(value)?;
                let binding_ty = match value.ty.unwrapped() {
                    Some(inner) => inner.clone(),
                    None => {
                        return Err(err_code(
                            *span,
                            format!(
                                "optional binding requires an optional value, found '{}'",
                                value.ty
                            ),
                            "E3012",
                        ));
                    }
                };
                let then_block = self.check_block_with_binding(
                    then_block,
                    name,
                    Symbol {
                        ty: binding_ty.clone(),
                        mutable: *mutable,
                    },
                    *span,
                )?;
                let else_block = match else_block {
                    Some(eb) => Some(self.check_block(eb)?),
                    None => None,
                };
                Ok(TypedStmt::IfLet {
                    name: name.clone(),
                    mutable: *mutable,
                    ty: binding_ty,
                    value,
                    then_block,
                    else_block,
                    span: *span,
                })
            }
            Stmt::While {
                label,
                cond,
                body,
                span,
            } => {
                let cond = self.check_expr(cond)?;
                expect_type(
                    Type::Bool,
                    cond.ty.clone(),
                    *span,
                    "while condition must be Bool",
                )?;
                self.loop_depth += 1;
                self.push_label(label, true);
                let body = self.check_block(body);
                self.pop_label(label);
                self.loop_depth -= 1;
                Ok(TypedStmt::While {
                    label: label.clone(),
                    cond,
                    body: body?,
                    span: *span,
                })
            }
            Stmt::RepeatWhile {
                label,
                body,
                cond,
                span,
            } => {
                self.loop_depth += 1;
                self.push_label(label, true);
                let body = self.check_block(body);
                self.pop_label(label);
                self.loop_depth -= 1;
                let body = body?;
                let cond = self.check_expr(cond)?;
                expect_type(
                    Type::Bool,
                    cond.ty.clone(),
                    *span,
                    "repeat-while condition must be Bool",
                )?;
                Ok(TypedStmt::RepeatWhile {
                    label: label.clone(),
                    body,
                    cond,
                    span: *span,
                })
            }
            Stmt::ForIn {
                label,
                bindings,
                iterable,
                body,
                span,
            } => {
                let iterable = self.check_expr(iterable)?;
                let binding_tys = match &iterable.ty {
                    Type::Range(inner) if inner.as_ref() == &Type::Int => {
                        if bindings.len() != 1 {
                            return Err(err_code(
                                *span,
                                "a range loop binds exactly one variable",
                                "E3015",
                            ));
                        }
                        vec![Type::Int]
                    }
                    Type::Array(elem) => {
                        if bindings.len() != 1 {
                            return Err(err_code(
                                *span,
                                "a List loop binds exactly one variable",
                                "E3015",
                            ));
                        }
                        vec![elem.as_ref().clone()]
                    }
                    Type::String => {
                        if bindings.len() != 1 {
                            return Err(err_code(
                                *span,
                                "a String loop binds exactly one Character",
                                "E3015",
                            ));
                        }
                        vec![Type::Character]
                    }
                    Type::Dictionary(key, value) => match bindings.len() {
                        2 => vec![key.as_ref().clone(), value.as_ref().clone()],
                        1 => vec![Type::Tuple(vec![
                            key.as_ref().clone(),
                            value.as_ref().clone(),
                        ])],
                        _ => {
                            return Err(err_code(
                                *span,
                                "a Map loop binds either one tuple or two variables, e.g. for (key, value) in map",
                                "E3015",
                            ));
                        }
                    },
                    other => {
                        return Err(err_code(
                            *span,
                            format!(
                                "'for-in' requires a range of Int, a List, a Map, or a String, found '{}'",
                                other
                            ),
                            "E3015",
                        ));
                    }
                };
                let symbols: Vec<(String, Symbol)> = bindings
                    .iter()
                    .cloned()
                    .zip(binding_tys.iter().cloned())
                    .map(|(name, ty)| (name, Symbol { ty, mutable: false }))
                    .collect();
                self.loop_depth += 1;
                self.push_label(label, true);
                let body = self.check_block_with_bindings(body, &symbols, *span);
                self.pop_label(label);
                self.loop_depth -= 1;
                Ok(TypedStmt::ForIn {
                    label: label.clone(),
                    bindings: bindings.clone(),
                    binding_tys,
                    iterable,
                    body: body?,
                    span: *span,
                })
            }
            Stmt::Match {
                label,
                subject,
                arms,
                span,
            } => {
                let subject = self.check_expr(subject)?;
                let subject_ty = subject.ty.clone();
                let arm_count = arms.len();

                self.match_depth += 1;
                self.push_label(label, false);
                let mut typed_arms = Vec::new();
                for (index, arm) in arms.iter().enumerate() {
                    let mut patterns = Vec::new();
                    for pattern in &arm.patterns {
                        match self.check_pattern(pattern, &subject_ty) {
                            Ok(typed) => patterns.push(typed),
                            Err(e) => {
                                self.pop_label(label);
                                self.match_depth -= 1;
                                return Err(e);
                            }
                        }
                    }
                    let mut bindings: Vec<(String, Symbol)> = Vec::new();
                    for pattern in &patterns {
                        if let TypedPattern::Enum {
                            bindings: names, ..
                        } = pattern
                        {
                            for binding in names.iter().flatten() {
                                bindings.push((
                                    binding.0.clone(),
                                    Symbol {
                                        ty: binding.1.clone(),
                                        mutable: false,
                                    },
                                ));
                            }
                        }
                    }
                    let body = match self.check_block_with_bindings(&arm.body, &bindings, arm.span)
                    {
                        Ok(body) => body,
                        Err(e) => {
                            self.pop_label(label);
                            self.match_depth -= 1;
                            return Err(e);
                        }
                    };
                    if index + 1 == arm_count && block_contains_fallthrough(&body) {
                        self.pop_label(label);
                        self.match_depth -= 1;
                        return Err(err_code(
                            arm.span,
                            "'fallthrough' cannot appear in the last match arm",
                            "E3025",
                        ));
                    }
                    typed_arms.push(TypedMatchArm {
                        patterns,
                        is_default: arm.is_default,
                        body,
                        span: arm.span,
                    });
                }
                self.pop_label(label);
                self.match_depth -= 1;

                if !self.match_is_exhaustive(&subject_ty, &typed_arms) {
                    return Err(err_code(
                        *span,
                        format!(
                            "match on '{}' is not exhaustive; add a 'default' arm or a 'when _' catch-all",
                            subject_ty
                        ),
                        "E3027",
                    ));
                }

                Ok(TypedStmt::Match {
                    label: label.clone(),
                    subject,
                    arms: typed_arms,
                    span: *span,
                })
            }
            Stmt::Break { label, span } => {
                if let Some(name) = label {
                    if !self.labels.iter().any(|frame| &frame.name == name) {
                        return Err(err_code(
                            *span,
                            format!("no enclosing loop or match labeled '{}'", name),
                            "E3016",
                        ));
                    }
                } else if self.loop_depth == 0 && self.match_depth == 0 {
                    return Err(err_code(
                        *span,
                        "'break' outside of a loop or match",
                        "E3016",
                    ));
                }
                Ok(TypedStmt::Break {
                    label: label.clone(),
                    span: *span,
                })
            }
            Stmt::Continue { label, span } => {
                if let Some(name) = label {
                    let frame = self.labels.iter().rev().find(|frame| &frame.name == name);
                    match frame {
                        Some(frame) if frame.is_loop => {}
                        Some(_) => {
                            return Err(err_code(
                                *span,
                                format!("'continue' target '{}' is not a loop", name),
                                "E3016",
                            ));
                        }
                        None => {
                            return Err(err_code(
                                *span,
                                format!("no enclosing loop labeled '{}'", name),
                                "E3016",
                            ));
                        }
                    }
                } else if self.loop_depth == 0 {
                    return Err(err_code(*span, "'continue' outside of a loop", "E3016"));
                }
                Ok(TypedStmt::Continue {
                    label: label.clone(),
                    span: *span,
                })
            }
            Stmt::Fallthrough(span) => {
                if self.match_depth == 0 {
                    return Err(err_code(*span, "'fallthrough' outside of a match", "E3025"));
                }
                Ok(TypedStmt::Fallthrough(*span))
            }
            Stmt::Show { value, span } => {
                let value = self.check_expr(value)?;
                ensure_printable(&value.ty, *span)?;
                Ok(TypedStmt::Show { value, span: *span })
            }
            Stmt::Return { value, span } => {
                if self.infer_ret {
                    return match value {
                        Some(v) => {
                            let value = self.check_expr(v)?;
                            match &self.inferred_ret {
                                Some(previous) if previous != &value.ty => Err(err_code(
                                    *span,
                                    format!(
                                        "closure returns both '{}' and '{}'",
                                        previous, value.ty
                                    ),
                                    "E3009",
                                )),
                                _ => {
                                    self.inferred_ret = Some(value.ty.clone());
                                    Ok(TypedStmt::Return {
                                        value: Some(value),
                                        span: *span,
                                    })
                                }
                            }
                        }
                        None => match &self.inferred_ret {
                            Some(ty) if ty != &Type::Void => Err(err_code(
                                *span,
                                format!("expected return value of type '{}'", ty),
                                "E3009",
                            )),
                            _ => {
                                self.inferred_ret = Some(Type::Void);
                                Ok(TypedStmt::Return {
                                    value: None,
                                    span: *span,
                                })
                            }
                        },
                    };
                }
                match (self.current_ret.clone(), value) {
                    (Type::Void, None) => Ok(TypedStmt::Return {
                        value: None,
                        span: *span,
                    }),
                    (Type::Void, Some(_)) => {
                        Err(err(*span, "void function should not return a value".into()))
                    }
                    (ret, Some(v)) => {
                        let value = self.check_expr_expected(v, Some(&ret))?;
                        let value = self.coerce_expr(value, &ret)?;
                        Ok(TypedStmt::Return {
                            value: Some(value),
                            span: *span,
                        })
                    }
                    (ret, None) => Err(err(
                        *span,
                        format!("expected return value of type '{}'", ret),
                    )),
                }
            }
            Stmt::Expr(e) => Ok(TypedStmt::Expr(self.check_expr(e)?)),
        }
    }

    fn push_label(&mut self, label: &Option<String>, is_loop: bool) {
        if let Some(name) = label {
            self.labels.push(LabelFrame {
                name: name.clone(),
                is_loop,
            });
        }
    }

    fn pop_label(&mut self, label: &Option<String>) {
        if label.is_some() {
            self.labels.pop();
        }
    }

    fn check_pattern(
        &mut self,
        pattern: &Pattern,
        subject_ty: &Type,
    ) -> Result<TypedPattern, SemaError> {
        match pattern {
            Pattern::Wildcard(_) => Ok(TypedPattern::Wildcard),
            Pattern::Nil(span) => {
                if !subject_ty.is_optional() {
                    return Err(err_code(
                        *span,
                        format!(
                            "the 'nil' pattern requires an optional subject, found '{}'",
                            subject_ty
                        ),
                        "E3026",
                    ));
                }
                Ok(TypedPattern::Nil)
            }
            Pattern::Enum {
                enum_name,
                case_name,
                args,
                span,
            } => {
                let subject_enum = match subject_ty {
                    Type::Enum(name) => name.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!("enum pattern requires an enum subject, found '{}'", other),
                            "E3032",
                        ));
                    }
                };
                let generic_prefix = format!("{}__", enum_name);
                if enum_name != &subject_enum && !subject_enum.starts_with(&generic_prefix) {
                    return Err(err_code(
                        *span,
                        format!(
                            "pattern for enum '{}' cannot match subject '{}'",
                            enum_name, subject_enum
                        ),
                        "E3032",
                    ));
                }
                let case = self
                    .enums
                    .get(&subject_enum)
                    .and_then(|e| e.cases.iter().find(|c| &c.name == case_name))
                    .cloned()
                    .ok_or_else(|| {
                        err_code(
                            *span,
                            format!("enum '{}' has no case '{}'", subject_enum, case_name),
                            "E3032",
                        )
                    })?;
                if args.len() != case.associated.len() {
                    return Err(err_code(
                        *span,
                        format!(
                            "case '{}.{}' has {} associated value(s), pattern has {}",
                            subject_enum,
                            case_name,
                            case.associated.len(),
                            args.len()
                        ),
                        "E3032",
                    ));
                }
                let mut bindings = Vec::new();
                for (arg, ty) in args.iter().zip(case.associated.iter()) {
                    match arg {
                        Pattern::Wildcard(_) => bindings.push(None),
                        Pattern::Expr(Expr::Ident(name, _)) => {
                            bindings.push(Some((name.clone(), ty.clone())))
                        }
                        other => {
                            return Err(err_code(
                                other.span(),
                                "enum payload patterns must be a name or '_'",
                                "E3032",
                            ));
                        }
                    }
                }
                Ok(TypedPattern::Enum {
                    enum_name: subject_enum,
                    case_name: case_name.clone(),
                    tag: case.tag,
                    payload_types: case.associated.clone(),
                    bindings,
                })
            }
            Pattern::Tuple(patterns, span) => {
                let elements = match subject_ty {
                    Type::Tuple(elements) => elements.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!("tuple patterns require a tuple subject, found '{}'", other),
                            "E3026",
                        ));
                    }
                };
                if elements.len() != patterns.len() {
                    return Err(err_code(
                        *span,
                        format!(
                            "tuple pattern has {} elements but subject has {}",
                            patterns.len(),
                            elements.len()
                        ),
                        "E3026",
                    ));
                }
                let mut typed = Vec::new();
                for (pattern, ty) in patterns.iter().zip(elements.iter()) {
                    typed.push(self.check_pattern(pattern, ty)?);
                }
                Ok(TypedPattern::Tuple(typed))
            }
            Pattern::Expr(expr) => {
                if let Expr::Range {
                    start,
                    end,
                    inclusive,
                    span,
                } = expr
                {
                    if subject_ty != &Type::Int {
                        return Err(err_code(
                            *span,
                            format!(
                                "range patterns currently require an Int subject, found '{}'",
                                subject_ty
                            ),
                            "E3026",
                        ));
                    }
                    let start = self.check_expr_expected(start, Some(&Type::Int))?;
                    let start = self.coerce_expr(start, &Type::Int)?;
                    let end = self.check_expr_expected(end, Some(&Type::Int))?;
                    let end = self.coerce_expr(end, &Type::Int)?;
                    let typed = TypedExpr {
                        kind: TypedExprKind::Range {
                            start: Box::new(start),
                            end: Box::new(end),
                            inclusive: *inclusive,
                        },
                        ty: Type::Range(Box::new(Type::Int)),
                        span: *span,
                    };
                    return Ok(TypedPattern::Value(typed));
                }

                if !is_comparable(subject_ty) {
                    return Err(err_code(
                        expr.span(),
                        format!("cannot match values of type '{}'", subject_ty),
                        "E3026",
                    ));
                }
                let value = self.check_expr_expected(expr, Some(subject_ty))?;
                let value = self.coerce_expr(value, subject_ty)?;
                Ok(TypedPattern::Value(value))
            }
        }
    }

    fn check_decl_init(
        &mut self,
        init: &Expr,
        annotation: Option<&Type>,
        span: Span,
    ) -> Result<(TypedExpr, Type), SemaError> {
        if let Some(ty) = annotation {
            let expr = self.check_expr_expected(init, Some(ty))?;
            let expr = self.coerce_expr(expr, ty)?;
            return Ok((expr, ty.clone()));
        }

        let expr = self.check_expr(init)?;
        if expr.ty == Type::Void {
            return Err(err_code(
                span,
                "cannot infer the type of this declaration",
                "E3014",
            ));
        }
        let ty = expr.ty.clone();
        Ok((expr, ty))
    }

    fn module_of(&self, name: &str) -> Option<String> {
        for module in &self.modules {
            if name.starts_with(&format!("{}.", module)) {
                return Some(module.clone());
            }
        }
        None
    }

    /// Resolves `import Modulo;` and `import Modulo.Symbol;` declarations.
    ///
    /// Public members of an imported module become visible without a prefix.
    /// Imports written inside a module body are scoped to that module.
    fn register_imports(&mut self, program: &Program) -> Result<(), SemaError> {
        self.check_module_import_cycles(program)?;

        let mut public_members: HashMap<String, Vec<String>> = HashMap::new();
        for module in &program.modules {
            let prefix = format!("{}.", module);
            let mut names = Vec::new();
            let mut add = |name: &str| {
                if let Some(rest) = name.strip_prefix(&prefix) {
                    if !rest.is_empty()
                        && !rest.contains('.')
                        && !program.private_items.iter().any(|item| item == name)
                    {
                        names.push(rest.to_string());
                    }
                }
            };
            for item in &program.structs {
                add(&item.name);
            }
            for item in &program.enums {
                add(&item.name);
            }
            for item in &program.classes {
                add(&item.name);
            }
            for item in &program.protocols {
                add(&item.name);
            }
            for item in &program.aliases {
                add(&item.name);
            }
            for item in &program.functions {
                add(&item.name);
            }
            for item in &program.extern_functions {
                add(&item.name);
            }
            names.sort();
            names.dedup();
            public_members.insert(module.clone(), names);
        }

        let mut known: HashSet<String> = HashSet::new();
        for item in &program.structs {
            known.insert(item.name.clone());
        }
        for item in &program.enums {
            known.insert(item.name.clone());
        }
        for item in &program.classes {
            known.insert(item.name.clone());
        }
        for item in &program.protocols {
            known.insert(item.name.clone());
        }
        for item in &program.aliases {
            known.insert(item.name.clone());
        }
        for item in &program.functions {
            known.insert(item.name.clone());
        }
        for item in &program.extern_functions {
            known.insert(item.name.clone());
        }

        for import in &program.imports {
            let Some(spec) = import.path.strip_prefix("module:") else {
                continue;
            };
            let (target_module, symbol) = match spec.split_once('.') {
                Some((module, symbol)) => (module, Some(symbol)),
                None => (spec, None),
            };
            if !program.modules.iter().any(|module| module == target_module) {
                return Err(err_code(
                    import.span,
                    format!("unknown module '{}'", target_module),
                    "E3043",
                ));
            }

            let mut binding = Vec::new();
            match symbol {
                Some(symbol) => {
                    let qualified = format!("{}.{}", target_module, symbol);
                    if program.private_items.iter().any(|item| item == &qualified) {
                        return Err(err_code(
                            import.span,
                            format!("'{}' is private to module '{}'", qualified, target_module),
                            "E3041",
                        ));
                    }
                    if !known.contains(&qualified) {
                        return Err(err_code(
                            import.span,
                            format!(
                                "module '{}' has no public symbol '{}'",
                                target_module, symbol
                            ),
                            "E3043",
                        ));
                    }
                    binding.push((symbol.to_string(), qualified));
                }
                None => {
                    if let Some(names) = public_members.get(target_module) {
                        for name in names {
                            binding.push((name.clone(), format!("{}.{}", target_module, name)));
                        }
                    }
                }
            }

            let map = match &import.module {
                Some(module) => self.module_imports.entry(module.clone()).or_default(),
                None => &mut self.top_imports,
            };
            for (local, qualified) in binding {
                if let Some(previous) = map.get(&local) {
                    if previous != &qualified {
                        return Err(err_code(
                            import.span,
                            format!(
                                "imported name '{}' is ambiguous: '{}' and '{}'",
                                local, previous, qualified
                            ),
                            "E3044",
                        ));
                    }
                } else {
                    map.insert(local, qualified);
                }
            }
        }
        Ok(())
    }

    /// Rejects `module A { import B; }` / `module B { import A; }` cycles.
    fn check_module_import_cycles(&self, program: &Program) -> Result<(), SemaError> {
        let mut edges: HashMap<&str, Vec<(&str, Span)>> = HashMap::new();
        for import in &program.imports {
            let (Some(owner), Some(spec)) = (import.module.as_deref(), import.path.strip_prefix("module:"))
            else {
                continue;
            };
            let target = spec.split('.').next().unwrap_or(spec);
            edges.entry(owner).or_default().push((target, import.span));
        }

        fn visit<'a>(
            node: &'a str,
            edges: &HashMap<&'a str, Vec<(&'a str, Span)>>,
            visiting: &mut Vec<&'a str>,
            done: &mut HashSet<&'a str>,
        ) -> Result<(), SemaError> {
            if done.contains(node) {
                return Ok(());
            }
            if let Some(pos) = visiting.iter().position(|item| *item == node) {
                let mut cycle = visiting[pos..].join(" -> ");
                cycle.push_str(" -> ");
                cycle.push_str(node);
                return Err(err_code(
                    Span::dummy(),
                    format!("circular module import: {}", cycle),
                    "E3042",
                ));
            }
            visiting.push(node);
            if let Some(targets) = edges.get(node) {
                for (target, span) in targets {
                    if let Err(mut error) = visit(target, edges, visiting, done) {
                        if error.message.starts_with("circular module import") {
                            error.line = span.line;
                            error.col = span.col;
                        }
                        return Err(error);
                    }
                }
            }
            visiting.pop();
            done.insert(node);
            Ok(())
        }

        let mut done = HashSet::new();
        for module in &program.modules {
            let mut visiting = Vec::new();
            visit(module, &edges, &mut visiting, &mut done)?;
        }
        Ok(())
    }

    fn imported_name(&self, name: &str) -> Option<String> {
        if let Some(module) = &self.current_module {
            if let Some(map) = self.module_imports.get(module) {
                if let Some(qualified) = map.get(name) {
                    return Some(qualified.clone());
                }
            }
        }
        self.top_imports.get(name).cloned()
    }

    fn imported_type_name(&self, name: &str) -> Option<String> {
        if self.lookup_subst(name).is_some() {
            return None;
        }
        if self.structs.contains_key(name)
            || self.enums.contains_key(name)
            || self.classes.contains_key(name)
            || self.protocols.contains_key(name)
            || self.aliases.contains_key(name)
            || self.generic_structs.contains_key(name)
            || self.generic_enums.contains_key(name)
            || self.generic_classes.contains_key(name)
        {
            return None;
        }
        self.imported_name(name)
    }

    fn check_access(&self, name: &str, span: Span) -> Result<(), SemaError> {
        if self.private_items.iter().any(|item| item == name) {
            let owner = name.split('.').next().unwrap_or("");
            if self.current_module.as_deref() != Some(owner) {
                return Err(err_code(
                    span,
                    format!("'{}' is private to module '{}'", name, owner),
                    "E3041",
                ));
            }
        }
        Ok(())
    }

    fn qualify_type(&self, name: &str) -> String {
        if let Some(module) = &self.current_module {
            let qualified = format!("{}.{}", module, name);
            if self.structs.contains_key(&qualified)
                || self.enums.contains_key(&qualified)
                || self.classes.contains_key(&qualified)
                || self.generic_structs.contains_key(&qualified)
                || self.generic_enums.contains_key(&qualified)
                || self.generic_classes.contains_key(&qualified)
            {
                return qualified;
            }
        }
        if let Some(qualified) = self.imported_name(name) {
            return qualified;
        }
        name.to_string()
    }

    fn qualify_function(&self, name: &str) -> String {
        if let Some(module) = &self.current_module {
            let qualified = format!("{}.{}", module, name);
            if self.functions.contains_key(&qualified)
                || self.generic_functions.contains_key(&qualified)
            {
                return qualified;
            }
        }
        if let Some(qualified) = self.imported_name(name) {
            return qualified;
        }
        name.to_string()
    }

    fn check_mutation_target(
        &mut self,
        target: &Expr,
        what: &str,
        span: Span,
    ) -> Result<(), SemaError> {
        match target {
            Expr::Ident(name, _) => {
                let sym = self.lookup(name).ok_or_else(|| {
                    err_code(span, format!("undefined variable '{}'", name), "E3002")
                })?;
                if !sym.mutable {
                    return Err(err_code(
                        span,
                        format!("cannot mutate const '{}'", name),
                        "E3004",
                    ));
                }
                Ok(())
            }
            Expr::FieldAccess { base, .. } => {
                let _ = self.check_expr(base)?;
                Ok(())
            }
            _ => Err(err_code(
                span,
                format!("'{}' target must be a mutable variable", what),
                "E3024",
            )),
        }
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<TypedExpr, SemaError> {
        self.check_expr_expected(expr, None)
    }

    fn check_expr_expected(
        &mut self,
        expr: &Expr,
        expected: Option<&Type>,
    ) -> Result<TypedExpr, SemaError> {
        match expr {
            Expr::Ident(name, span) if name == "NULL" && self.lookup(name).is_none() => {
                let ty = expected.filter(|ty| ty.is_pointer()).cloned().unwrap_or(Type::Ptr);
                Ok(typed(TypedExprKind::NullPointer, ty, *span))
            }
            Expr::AssignmentIndex(span) => Ok(typed(
                TypedExprKind::AssignmentIndex,
                expected.cloned().expect("assignment index must have a subscript type"),
                *span,
            )),
            Expr::Int(v, span) => Ok(typed(TypedExprKind::Int(*v), Type::Int, *span)),
            Expr::Float(v, span) => Ok(typed(TypedExprKind::Float(*v), Type::Double, *span)),
            Expr::Char(v, span) => Ok(typed(TypedExprKind::Char(*v), Type::Character, *span)),
            Expr::Bool(v, span) => Ok(typed(TypedExprKind::Bool(*v), Type::Bool, *span)),
            Expr::String(v, span) => {
                Ok(typed(TypedExprKind::String(v.clone()), Type::String, *span))
            }
            Expr::Interpolation(parts, span) => {
                let mut typed_parts = Vec::new();
                for part in parts {
                    match part {
                        InterpPart::Literal(text) => {
                            typed_parts.push(TypedInterpPart::Literal(text.clone()))
                        }
                        InterpPart::Expr(e) => {
                            let value = self.check_expr(e)?;
                            if !is_interpolatable(&value.ty) {
                                return Err(err_code(
                                    *span,
                                    format!("cannot interpolate a value of type '{}'", value.ty),
                                    "E3022",
                                ));
                            }
                            typed_parts.push(TypedInterpPart::Expr(value));
                        }
                    }
                }
                Ok(typed(
                    TypedExprKind::Interpolation(typed_parts),
                    Type::String,
                    *span,
                ))
            }
            Expr::Tuple(items, span) => {
                let expected_items = match expected {
                    Some(Type::Tuple(expected_items)) if expected_items.len() == items.len() => {
                        Some(expected_items)
                    }
                    _ => None,
                };
                let mut typed_items = Vec::new();
                let mut item_types = Vec::new();
                for (i, item) in items.iter().enumerate() {
                    let expected_item = expected_items.map(|t| &t[i]);
                    let mut value = self.check_expr_expected(item, expected_item)?;
                    if let Some(e) = expected_item {
                        value = self.coerce_expr(value, e)?;
                    }
                    item_types.push(value.ty.clone());
                    typed_items.push(value);
                }
                if let Some(Type::Tuple(expected_items)) = expected {
                    if expected_items.len() != items.len() {
                        return Err(err_code(
                            *span,
                            format!(
                                "tuple arity mismatch: expected {}, found {}",
                                expected_items.len(),
                                items.len()
                            ),
                            "E3020",
                        ));
                    }
                }
                Ok(typed(
                    TypedExprKind::Tuple(typed_items),
                    Type::Tuple(item_types),
                    *span,
                ))
            }
            Expr::ArrayLiteral(items, span) => {
                let expected_elem = match expected {
                    Some(Type::Array(elem)) => Some(elem.as_ref()),
                    _ => None,
                };
                let mut typed_items = Vec::new();
                let mut elem_ty = expected_elem.cloned();
                for item in items {
                    let value = if let Some(e) = expected_elem {
                        let value = self.check_expr_expected(item, Some(e))?;
                        self.coerce_expr(value, e)?
                    } else {
                        self.check_expr(item)?
                    };
                    if elem_ty.is_none() {
                        elem_ty = Some(value.ty.clone());
                    }
                    typed_items.push(value);
                }
                let elem_ty = match elem_ty {
                    Some(t) => t,
                    None => {
                        return Err(err_code(
                            *span,
                            "cannot infer the element type of an empty list; add a type annotation",
                            "E3017",
                        ));
                    }
                };
                let mut final_items = Vec::new();
                for value in typed_items {
                    final_items.push(self.coerce_expr(value, &elem_ty)?);
                }
                Ok(typed(
                    TypedExprKind::ArrayLiteral(final_items),
                    Type::Array(Box::new(elem_ty)),
                    *span,
                ))
            }
            Expr::MapLiteral(entries, span) => {
                let (expected_key, expected_val) = match expected {
                    Some(Type::Dictionary(k, v)) => (Some(k.as_ref()), Some(v.as_ref())),
                    _ => (None, None),
                };
                let mut typed_entries = Vec::new();
                let mut key_ty = expected_key.cloned();
                let mut val_ty = expected_val.cloned();
                for (key, value) in entries {
                    let key = if let Some(k) = expected_key {
                        let key = self.check_expr_expected(key, Some(k))?;
                        self.coerce_expr(key, k)?
                    } else {
                        self.check_expr(key)?
                    };
                    let value = if let Some(v) = expected_val {
                        let value = self.check_expr_expected(value, Some(v))?;
                        self.coerce_expr(value, v)?
                    } else {
                        self.check_expr(value)?
                    };
                    if key_ty.is_none() {
                        key_ty = Some(key.ty.clone());
                    }
                    if val_ty.is_none() {
                        val_ty = Some(value.ty.clone());
                    }
                    typed_entries.push((key, value));
                }
                let (key_ty, val_ty) = match (key_ty, val_ty) {
                    (Some(k), Some(v)) => (k, v),
                    _ => {
                        return Err(err_code(
                            *span,
                            "cannot infer the type of an empty map; add a type annotation",
                            "E3017",
                        ));
                    }
                };
                let mut final_entries = Vec::new();
                for (key, value) in typed_entries {
                    let key = self.coerce_expr(key, &key_ty)?;
                    let value = self.coerce_expr(value, &val_ty)?;
                    final_entries.push((key, value));
                }
                Ok(typed(
                    TypedExprKind::MapLiteral(final_entries),
                    Type::Dictionary(Box::new(key_ty), Box::new(val_ty)),
                    *span,
                ))
            }
            Expr::Nil(span) => match expected {
                Some(ty) if ty.is_optional() => Ok(TypedExpr {
                    kind: TypedExprKind::Nil,
                    ty: ty.clone(),
                    span: *span,
                }),
                Some(ty) => Err(err_code(
                    *span,
                    format!("'nil' requires an optional type, found '{}'", ty),
                    "E3010",
                )),
                None => Err(err_code(
                    *span,
                    "cannot infer the type of 'nil'; add an optional type annotation",
                    "E3010",
                )),
            },
            Expr::Ident(name, span) => {
                if let Some((depth, ty)) = self.lookup_var(name) {
                    self.note_capture(name, depth, &ty);
                    return Ok(TypedExpr {
                        kind: TypedExprKind::Ident(name.clone()),
                        ty,
                        span: *span,
                    });
                }
                if let Some(sig) = self.functions.get(name).cloned() {
                    if self.extern_names.contains(name) {
                        return Err(err_code(
                            *span,
                            "extern functions cannot be used as values",
                            "E3007",
                        ));
                    }
                    if name == "main" {
                        return Err(err_code(
                            *span,
                            "'main' is the entry point and cannot be used as a value",
                            "E3007",
                        ));
                    }
                    if sig.params.iter().any(|p| p.inout) {
                        return Err(err_code(
                            *span,
                            format!(
                                "function '{}' takes an 'inout' parameter and cannot be used as a value",
                                name
                            ),
                            "E3007",
                        ));
                    }
                    let params = sig.params.iter().map(|p| p.ty.clone()).collect();
                    if self.c_conventions.contains(name) {
                        return Ok(typed(TypedExprKind::CFunctionRef(name.clone()),
                            Type::CFunction(params, Box::new(sig.ret)), *span));
                    }
                    return Ok(TypedExpr {
                        kind: TypedExprKind::FunctionRef(name.clone()),
                        ty: Type::Function(params, Box::new(sig.ret)),
                        span: *span,
                    });
                }
                if let Some(struct_name) = self.current_struct.clone() {
                    let found = self.structs.get(&struct_name).and_then(|s| {
                        s.fields
                            .iter()
                            .enumerate()
                            .find(|(_, f)| &f.name == name)
                            .map(|(i, f)| (i, f.name.clone(), f.ty.clone()))
                    });
                    if let Some((index, field_name, field_ty)) = found {
                        let self_ty = Type::Named(struct_name.clone(), Vec::new());
                        if let Some((depth, _)) = self.lookup_var("self") {
                            self.note_capture("self", depth, &self_ty);
                        }
                        let base = typed(TypedExprKind::Ident("self".into()), self_ty, *span);
                        return Ok(typed(
                            TypedExprKind::Field {
                                base: Box::new(base),
                                struct_name,
                                field: field_name,
                                index,
                                is_class: false,
                            },
                            field_ty,
                            *span,
                        ));
                    }
                }
                if let Some(class_name) = self.current_class.clone() {
                    let found = self.classes.get(&class_name).and_then(|c| {
                        c.all_fields
                            .iter()
                            .enumerate()
                            .find(|(_, f)| &f.name == name)
                            .map(|(i, f)| (i, f.name.clone(), f.ty.clone()))
                    });
                    if let Some((index, field_name, field_ty)) = found {
                        let self_ty = Type::ClassRef(class_name.clone());
                        if let Some((depth, _)) = self.lookup_var("self") {
                            self.note_capture("self", depth, &self_ty);
                        }
                        let base = typed(TypedExprKind::Ident("self".into()), self_ty, *span);
                        return Ok(typed(
                            TypedExprKind::Field {
                                base: Box::new(base),
                                struct_name: class_name,
                                field: field_name,
                                index,
                                is_class: true,
                            },
                            field_ty,
                            *span,
                        ));
                    }
                }
                Err(err_code(
                    *span,
                    format!("undefined variable '{}'", name),
                    "E3002",
                ))
            }
            Expr::Closure {
                captures,
                params,
                body,
                span,
            } => self.check_closure(captures.as_deref(), params, body, expected, *span),
            Expr::TupleIndex { base, index, span } => {
                let base = self.check_expr(base)?;
                let items = match &base.ty {
                    Type::Tuple(items) => items.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!("cannot access '.{}' on non-tuple type '{}'", index, other),
                            "E3020",
                        ));
                    }
                };
                let ty = items.get(*index).cloned().ok_or_else(|| {
                    err_code(
                        *span,
                        format!(
                            "tuple index {} is out of range for tuple with {} elements",
                            index,
                            items.len()
                        ),
                        "E3020",
                    )
                })?;
                Ok(TypedExpr {
                    kind: TypedExprKind::TupleIndex {
                        base: Box::new(base),
                        index: *index,
                    },
                    ty,
                    span: *span,
                })
            }
            Expr::Subscript { base, index, span } => {
                let base = self.check_expr(base)?;
                match &base.ty {
                    Type::Array(elem) => {
                        let elem = elem.as_ref().clone();
                        let index = self.check_expr_expected(index, Some(&Type::Int))?;
                        let index = self.coerce_expr(index, &Type::Int)?;
                        Ok(TypedExpr {
                            kind: TypedExprKind::Subscript {
                                base: Box::new(base),
                                index: Box::new(index),
                            },
                            ty: elem,
                            span: *span,
                        })
                    }
                    Type::Dictionary(key, value) => {
                        let key_ty = key.as_ref().clone();
                        let val_ty = value.as_ref().clone();
                        let index = self.check_expr_expected(index, Some(&key_ty))?;
                        let index = self.coerce_expr(index, &key_ty)?;
                        Ok(TypedExpr {
                            kind: TypedExprKind::Subscript {
                                base: Box::new(base),
                                index: Box::new(index),
                            },
                            ty: Type::Optional(Box::new(val_ty)),
                            span: *span,
                        })
                    }
                    Type::Named(name, type_args) if type_args.is_empty() => {
                        let sub = self
                            .structs
                            .get(name)
                            .and_then(|s| s.subscript.clone())
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!("type '{}' does not support subscripting", name),
                                    "E3021",
                                )
                            })?;
                        let index = self.check_expr_expected(index, Some(&sub.param.ty))?;
                        let index = self.coerce_expr(index, &sub.param.ty)?;
                        let container = name.clone();
                        Ok(typed(
                            TypedExprKind::ObjectSubscript {
                                base: Box::new(base),
                                container,
                                index: Box::new(index),
                                is_class: false,
                            },
                            sub.ret,
                            *span,
                        ))
                    }
                    Type::ClassRef(name) => {
                        let sub = self
                            .classes
                            .get(name)
                            .and_then(|c| c.subscript.clone())
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!("type '{}' does not support subscripting", name),
                                    "E3021",
                                )
                            })?;
                        let index = self.check_expr_expected(index, Some(&sub.param.ty))?;
                        let index = self.coerce_expr(index, &sub.param.ty)?;
                        let container = name.clone();
                        Ok(typed(
                            TypedExprKind::ObjectSubscript {
                                base: Box::new(base),
                                container,
                                index: Box::new(index),
                                is_class: true,
                            },
                            sub.ret,
                            *span,
                        ))
                    }
                    other => Err(err_code(
                        *span,
                        format!("type '{}' does not support subscripting", other),
                        "E3021",
                    )),
                }
            }
            Expr::Group(inner, span) => {
                let inner = self.check_expr_expected(inner, expected)?;
                let ty = inner.ty.clone();
                Ok(TypedExpr {
                    kind: TypedExprKind::Group(Box::new(inner)),
                    ty,
                    span: *span,
                })
            }
            Expr::Unary { op, expr, span } => {
                let inner = self.check_expr(expr)?;
                let ty = match op {
                    UnaryOp::Not => {
                        expect_type(Type::Bool, inner.ty.clone(), *span, "'!' requires Bool")?;
                        Type::Bool
                    }
                    UnaryOp::Neg => {
                        if inner.ty.is_numeric() {
                            inner.ty.clone()
                        } else {
                            return Err(err_code(
                                *span,
                                format!("unary '-' requires a numeric type, found '{}'", inner.ty),
                                "E3003",
                            ));
                        }
                    }
                };
                Ok(TypedExpr {
                    kind: TypedExprKind::Unary {
                        op: *op,
                        expr: Box::new(inner),
                    },
                    ty,
                    span: *span,
                })
            }
            Expr::Binary {
                op,
                left,
                right,
                span,
            } => self.check_binary(*op, left, right, *span),
            Expr::ForceUnwrap(inner, span) => {
                let inner = self.check_expr(inner)?;
                let ty = match inner.ty.unwrapped() {
                    Some(inner_ty) => inner_ty.clone(),
                    None => {
                        return Err(err_code(
                            *span,
                            format!("cannot force-unwrap non-optional type '{}'", inner.ty),
                            "E3011",
                        ));
                    }
                };
                Ok(TypedExpr {
                    kind: TypedExprKind::ForceUnwrap(Box::new(inner)),
                    ty,
                    span: *span,
                })
            }
            Expr::TryPropagate(inner, span) => {
                let inner = self.check_expr(inner)?;
                let name = match &inner.ty {
                    Type::Enum(name) => name.clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!("'?' requires a Result value, found '{}'", other),
                            "E3040",
                        ));
                    }
                };
                let sig =
                    self.enums.get(&name).cloned().ok_or_else(|| {
                        err_code(*span, format!("unknown enum '{}'", name), "E3040")
                    })?;
                let ok = sig.cases.iter().find(|c| c.name == "ok").ok_or_else(|| {
                    err_code(
                        *span,
                        format!("'?' requires a Result with an 'ok' case, found '{}'", name),
                        "E3040",
                    )
                })?;
                if sig.cases.iter().all(|c| c.name != "err") {
                    return Err(err_code(
                        *span,
                        format!("'?' requires a Result with an 'err' case, found '{}'", name),
                        "E3040",
                    ));
                }
                let ok_ty = ok.associated.first().cloned().unwrap_or(Type::Void);
                Ok(TypedExpr {
                    kind: TypedExprKind::TryPropagate(Box::new(inner)),
                    ty: ok_ty,
                    span: *span,
                })
            }
            Expr::NilCoalesce { left, right, span } => self.check_nil_coalesce(left, right, *span),
            Expr::Range {
                start,
                end,
                inclusive,
                span,
            } => {
                let start = self.check_expr_expected(start, Some(&Type::Int))?;
                let start = self.coerce_expr(start, &Type::Int)?;
                let end = self.check_expr_expected(end, Some(&Type::Int))?;
                let end = self.coerce_expr(end, &Type::Int)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Range {
                        start: Box::new(start),
                        end: Box::new(end),
                        inclusive: *inclusive,
                    },
                    ty: Type::Range(Box::new(Type::Int)),
                    span: *span,
                })
            }
            Expr::Call {
                callee,
                type_args,
                args,
                span,
            } => {
                let qualified_callee = self.qualify_function(callee);
                let callee_name = if self.generic_functions.contains_key(callee) {
                    self.instantiate_generic_function(callee, args, type_args, *span)?
                } else if self.generic_functions.contains_key(&qualified_callee) {
                    self.instantiate_generic_function(&qualified_callee, args, type_args, *span)?
                } else {
                    qualified_callee
                };
                let callee = &callee_name;
                self.check_access(callee, *span)?;
                let construct_name = if !type_args.is_empty() {
                    match self.instantiate_generic_type(callee, type_args, *span)? {
                        Type::Named(name, _) | Type::Enum(name) | Type::ClassRef(name) => name,
                        Type::Protocol(name) => name,
                        _ => callee.clone(),
                    }
                } else {
                    self.qualify_type(callee)
                };
                if let Some((depth, callee_ty)) = self.lookup_var(callee) {
                    self.note_capture(callee, depth, &callee_ty);
                    let (params, ret) = match callee_ty.clone() {
                        Type::Function(params, ret) | Type::CFunction(params, ret) => (params, *ret),
                        other => {
                            return Err(err_code(
                                *span,
                                format!("value '{}' of type '{}' is not callable", callee, other),
                                "E3007",
                            ));
                        }
                    };
                    if args.len() != params.len() {
                        return Err(err_code(
                            *span,
                            format!(
                                "function value '{}' expects {} arguments, got {}",
                                callee,
                                params.len(),
                                args.len()
                            ),
                            "E3007",
                        ));
                    }
                    let mut typed_args = Vec::new();
                    for (i, arg) in args.iter().enumerate() {
                        if arg.label.is_some() {
                            return Err(err_code(
                                *span,
                                "function values are called without argument labels",
                                "E3007",
                            ));
                        }
                        if arg.inout {
                            return Err(err_code(
                                *span,
                                "function values cannot take 'inout' arguments",
                                "E3007",
                            ));
                        }
                        let value = self.check_expr_expected(&arg.value, Some(&params[i]))?;
                        let value = self.coerce_expr(value, &params[i])?;
                        typed_args.push(TypedCallArg {
                            value,
                            inout: false,
                        });
                    }
                    return Ok(TypedExpr {
                        kind: TypedExprKind::CallValue {
                            callee: Box::new(typed(
                                TypedExprKind::Ident(callee.clone()),
                                callee_ty,
                                *span,
                            )),
                            args: typed_args,
                        },
                        ty: ret,
                        span: *span,
                    });
                }
                if let Some(sig) = self.constructor_sig(&construct_name) {
                    let typed_args = self.check_call_args(&construct_name, &sig, args, *span)?;
                    return Ok(typed(
                        TypedExprKind::Construct {
                            struct_name: construct_name.clone(),
                            args: typed_args,
                        },
                        Type::Named(construct_name, Vec::new()),
                        *span,
                    ));
                }
                if let Some(sig) = self.class_constructor_sig(&construct_name) {
                    let typed_args = self.check_call_args(&construct_name, &sig, args, *span)?;
                    let class_id = self.classes[&construct_name].class_id;
                    return Ok(typed(
                        TypedExprKind::ConstructClass {
                            class_name: construct_name.clone(),
                            args: typed_args,
                            class_id,
                        },
                        Type::ClassRef(construct_name),
                        *span,
                    ));
                }
                if let Some(target) = builtin_type(callee) {
                    return self.check_conversion(target, args, *span);
                }
                if callee == "count" {
                    if args.len() != 1 {
                        return Err(err_code(
                            *span,
                            format!("'count' expects 1 argument, got {}", args.len()),
                            "E3007",
                        ));
                    }
                    let value = self.check_expr(&args[0].value)?;
                    let supported = matches!(
                        value.ty,
                        Type::Array(_) | Type::Dictionary(_, _) | Type::String
                    );
                    if !supported {
                        return Err(err_code(
                            *span,
                            format!("'count' does not support type '{}'", value.ty),
                            "E3023",
                        ));
                    }
                    return Ok(typed(
                        TypedExprKind::Count(Box::new(value)),
                        Type::Int,
                        *span,
                    ));
                }
                if callee == "append" {
                    if args.len() != 2 {
                        return Err(err_code(
                            *span,
                            format!("'append' expects 2 arguments, got {}", args.len()),
                            "E3007",
                        ));
                    }
                    self.check_mutation_target(&args[0].value, "append", *span)?;
                    let list = self.check_expr(&args[0].value)?;
                    let elem = match &list.ty {
                        Type::Array(elem) => elem.as_ref().clone(),
                        other => {
                            return Err(err_code(
                                *span,
                                format!("'append' requires a List, found '{}'", other),
                                "E3023",
                            ));
                        }
                    };
                    let value = self.check_expr_expected(&args[1].value, Some(&elem))?;
                    let value = self.coerce_expr(value, &elem)?;
                    return Ok(typed(
                        TypedExprKind::Append {
                            list: Box::new(list),
                            value: Box::new(value),
                        },
                        Type::Void,
                        *span,
                    ));
                }
                if callee == "sort" || callee == "reverse" {
                    if args.len() != 1 {
                        return Err(err_code(
                            *span,
                            format!("'{}' expects 1 argument, got {}", callee, args.len()),
                            "E3007",
                        ));
                    }
                    self.check_mutation_target(&args[0].value, callee, *span)?;
                    let list = self.check_expr(&args[0].value)?;
                    if callee == "sort" {
                        let elem = match &list.ty {
                            Type::Array(elem) => elem.as_ref().clone(),
                            other => {
                                return Err(err_code(
                                    *span,
                                    format!("'sort' requires a List, found '{}'", other),
                                    "E3023",
                                ));
                            }
                        };
                        if !is_comparable(&elem) {
                            return Err(err_code(
                                *span,
                                format!("'sort' does not support elements of type '{}'", elem),
                                "E3023",
                            ));
                        }
                        return Ok(typed(
                            TypedExprKind::ListSort {
                                list: Box::new(list),
                            },
                            Type::Void,
                            *span,
                        ));
                    }
                    match &list.ty {
                        Type::Array(_) => {}
                        other => {
                            return Err(err_code(
                                *span,
                                format!("'reverse' requires a List, found '{}'", other),
                                "E3023",
                            ));
                        }
                    }
                    return Ok(typed(
                        TypedExprKind::ListReverse {
                            list: Box::new(list),
                        },
                        Type::Void,
                        *span,
                    ));
                }
                if callee == "remove_at" || callee == "insert_at" {
                    let want = if callee == "remove_at" { 2 } else { 3 };
                    if args.len() != want {
                        return Err(err_code(
                            *span,
                            format!(
                                "'{}' expects {} arguments, got {}",
                                callee,
                                want,
                                args.len()
                            ),
                            "E3007",
                        ));
                    }
                    self.check_mutation_target(&args[0].value, callee, *span)?;
                    let list = self.check_expr(&args[0].value)?;
                    let elem = match &list.ty {
                        Type::Array(elem) => elem.as_ref().clone(),
                        other => {
                            return Err(err_code(
                                *span,
                                format!("'{}' requires a List, found '{}'", callee, other),
                                "E3023",
                            ));
                        }
                    };
                    let index = self.check_expr_expected(&args[1].value, Some(&Type::Int))?;
                    let index = self.coerce_expr(index, &Type::Int)?;
                    if callee == "remove_at" {
                        return Ok(typed(
                            TypedExprKind::ListRemoveAt {
                                list: Box::new(list),
                                index: Box::new(index),
                            },
                            elem,
                            *span,
                        ));
                    }
                    let value = self.check_expr_expected(&args[2].value, Some(&elem))?;
                    let value = self.coerce_expr(value, &elem)?;
                    return Ok(typed(
                        TypedExprKind::ListInsertAt {
                            list: Box::new(list),
                            index: Box::new(index),
                            value: Box::new(value),
                        },
                        Type::Void,
                        *span,
                    ));
                }
                if callee == "index_of" || callee == "contains" {
                    if args.len() != 2 {
                        return Err(err_code(
                            *span,
                            format!("'{}' expects 2 arguments, got {}", callee, args.len()),
                            "E3007",
                        ));
                    }
                    let subject = self.check_expr(&args[0].value)?;
                    match &subject.ty {
                        Type::String => {
                            let needle =
                                self.check_expr_expected(&args[1].value, Some(&Type::String))?;
                            let needle = self.coerce_expr(needle, &Type::String)?;
                            let method = if callee == "contains" {
                                "contains"
                            } else {
                                "index_of"
                            };
                            return Ok(typed(
                                TypedExprKind::StringCall {
                                    method: method.into(),
                                    args: vec![subject, needle],
                                },
                                if callee == "contains" {
                                    Type::Bool
                                } else {
                                    Type::Int
                                },
                                *span,
                            ));
                        }
                        Type::Array(elem) => {
                            let elem = elem.as_ref().clone();
                            if !is_comparable(&elem) {
                                return Err(err_code(
                                    *span,
                                    format!(
                                        "'{}' does not support elements of type '{}'",
                                        callee, elem
                                    ),
                                    "E3023",
                                ));
                            }
                            let value = self.check_expr_expected(&args[1].value, Some(&elem))?;
                            let value = self.coerce_expr(value, &elem)?;
                            if callee == "contains" {
                                return Ok(typed(
                                    TypedExprKind::ListContains {
                                        list: Box::new(subject),
                                        value: Box::new(value),
                                    },
                                    Type::Bool,
                                    *span,
                                ));
                            }
                            return Ok(typed(
                                TypedExprKind::ListIndexOf {
                                    list: Box::new(subject),
                                    value: Box::new(value),
                                },
                                Type::Int,
                                *span,
                            ));
                        }
                        other => {
                            return Err(err_code(
                                *span,
                                format!("'{}' does not support type '{}'", callee, other),
                                "E3023",
                            ));
                        }
                    }
                }
                if matches!(
                    callee.as_str(),
                    "has_prefix" | "has_suffix" | "uppercase" | "lowercase" | "trim"
                ) {
                    let expected_len = if callee == "has_prefix" || callee == "has_suffix" {
                        2
                    } else {
                        1
                    };
                    if args.len() != expected_len {
                        return Err(err_code(
                            *span,
                            format!(
                                "'{}' expects {} arguments, got {}",
                                callee,
                                expected_len,
                                args.len()
                            ),
                            "E3007",
                        ));
                    }
                    let mut params = Vec::new();
                    for arg in args {
                        let value = self.check_expr_expected(&arg.value, Some(&Type::String))?;
                        params.push(self.coerce_expr(value, &Type::String)?);
                    }
                    let method = if callee == "has_prefix" {
                        "has_prefix"
                    } else if callee == "has_suffix" {
                        "has_suffix"
                    } else {
                        callee.as_str()
                    };
                    return Ok(typed(
                        TypedExprKind::StringCall {
                            method: method.into(),
                            args: params,
                        },
                        if callee == "has_prefix" || callee == "has_suffix" {
                            Type::Bool
                        } else {
                            Type::String
                        },
                        *span,
                    ));
                }
                if callee == "remove_key" || callee == "contains_key" {
                    if args.len() != 2 {
                        return Err(err_code(
                            *span,
                            format!("'{}' expects 2 arguments, got {}", callee, args.len()),
                            "E3007",
                        ));
                    }
                    if callee == "remove_key" {
                        if let Expr::Ident(name, _) = &args[0].value {
                            let sym = self.lookup(name).ok_or_else(|| {
                                err_code(*span, format!("undefined variable '{}'", name), "E3002")
                            })?;
                            if !sym.mutable {
                                return Err(err_code(
                                    *span,
                                    format!("cannot mutate const '{}'", name),
                                    "E3004",
                                ));
                            }
                        } else {
                            return Err(err_code(
                                *span,
                                "'remove_key' target must be a mutable variable",
                                "E3024",
                            ));
                        }
                    }
                    let map = self.check_expr(&args[0].value)?;
                    let key_ty = match &map.ty {
                        Type::Dictionary(key, _) => key.as_ref().clone(),
                        other => {
                            return Err(err_code(
                                *span,
                                format!("'{}' requires a Map, found '{}'", callee, other),
                                "E3023",
                            ));
                        }
                    };
                    let key = self.check_expr_expected(&args[1].value, Some(&key_ty))?;
                    let key = self.coerce_expr(key, &key_ty)?;
                    if callee == "remove_key" {
                        return Ok(typed(
                            TypedExprKind::MapRemove {
                                map: Box::new(map),
                                key: Box::new(key),
                            },
                            Type::Void,
                            *span,
                        ));
                    }
                    return Ok(typed(
                        TypedExprKind::MapContains {
                            map: Box::new(map),
                            key: Box::new(key),
                        },
                        Type::Bool,
                        *span,
                    ));
                }
                if let Some(class_name) = self.current_class.clone() {
                    if let Some(method_sig) = self
                        .lookup_class_method(&class_name, callee)
                        .map(|(_, sig)| sig)
                    {
                        let typed_args =
                            self.check_call_args(callee, &method_sig.func, args, *span)?;
                        let base = typed(
                            TypedExprKind::Ident("self".into()),
                            Type::ClassRef(class_name.clone()),
                            *span,
                        );
                        return Ok(typed(
                            TypedExprKind::MethodCall {
                                base: Box::new(base),
                                struct_name: class_name,
                                method: callee.clone(),
                                args: typed_args,
                                is_class: true,
                            },
                            method_sig.func.ret,
                            *span,
                        ));
                    }
                }
                if let Some(struct_name) = self.current_struct.clone() {
                    if let Some(method_sig) = self
                        .structs
                        .get(&struct_name)
                        .and_then(|s| s.methods.get(callee))
                        .cloned()
                    {
                        let typed_args =
                            self.check_call_args(callee, &method_sig.func, args, *span)?;
                        let base = typed(
                            TypedExprKind::Ident("self".into()),
                            Type::Named(struct_name.clone(), Vec::new()),
                            *span,
                        );
                        return Ok(typed(
                            TypedExprKind::MethodCall {
                                base: Box::new(base),
                                struct_name,
                                method: callee.clone(),
                                args: typed_args,
                                is_class: false,
                            },
                            method_sig.func.ret,
                            *span,
                        ));
                    }
                }
                if let Some(enum_name) = self.current_enum.clone() {
                    if let Some(method_sig) = self
                        .enums
                        .get(&enum_name)
                        .and_then(|e| e.methods.get(callee))
                        .cloned()
                    {
                        let typed_args =
                            self.check_call_args(callee, &method_sig.func, args, *span)?;
                        let base = typed(
                            TypedExprKind::Ident("self".into()),
                            Type::Enum(enum_name.clone()),
                            *span,
                        );
                        return Ok(typed(
                            TypedExprKind::MethodCall {
                                base: Box::new(base),
                                struct_name: enum_name,
                                method: callee.clone(),
                                args: typed_args,
                                is_class: false,
                            },
                            method_sig.func.ret,
                            *span,
                        ));
                    }
                }
                let sig = self
                    .functions
                    .get(callee)
                    .ok_or_else(|| {
                        err_code(*span, format!("undefined function '{}'", callee), "E3006")
                    })?
                    .clone();
                let typed_args = self.check_call_args(callee, &sig, args, *span)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Call {
                        callee: callee.clone(),
                        args: typed_args,
                    },
                    ty: sig.ret,
                    span: *span,
                })
            }
            Expr::OptionalFieldAccess { base, field, span } => {
                let base = self.check_expr(base)?;
                let inner = match &base.ty {
                    Type::Optional(inner) => inner.as_ref().clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!(
                                "optional chaining requires an optional value, found '{}'",
                                other
                            ),
                            "E3034",
                        ));
                    }
                };
                match inner {
                    Type::Named(struct_name, _) => {
                        let found = self.structs.get(&struct_name).and_then(|s| {
                            s.fields
                                .iter()
                                .enumerate()
                                .find(|(_, f)| &f.name == field)
                                .map(|(i, f)| (i, f.ty.clone()))
                        });
                        let (index, field_ty) = found.ok_or_else(|| {
                            err_code(
                                *span,
                                format!("struct '{}' has no field '{}'", struct_name, field),
                                "E3028",
                            )
                        })?;
                        Ok(typed(
                            TypedExprKind::OptionalField {
                                base: Box::new(base),
                                struct_name,
                                field: field.clone(),
                                index,
                                is_class: false,
                            },
                            Type::Optional(Box::new(field_ty)),
                            *span,
                        ))
                    }
                    Type::ClassRef(class_name) => {
                        let found = self.classes.get(&class_name).and_then(|c| {
                            c.all_fields
                                .iter()
                                .enumerate()
                                .find(|(_, f)| &f.name == field)
                                .map(|(i, f)| (i, f.ty.clone()))
                        });
                        let (index, field_ty) = found.ok_or_else(|| {
                            err_code(
                                *span,
                                format!("class '{}' has no field '{}'", class_name, field),
                                "E3028",
                            )
                        })?;
                        Ok(typed(
                            TypedExprKind::OptionalField {
                                base: Box::new(base),
                                struct_name: class_name,
                                field: field.clone(),
                                index,
                                is_class: true,
                            },
                            Type::Optional(Box::new(field_ty)),
                            *span,
                        ))
                    }
                    other => Err(err_code(
                        *span,
                        format!("cannot use '?.' on type '{}'", other),
                        "E3034",
                    )),
                }
            }
            Expr::OptionalMethodCall {
                base,
                method,
                args,
                span,
            } => {
                let base = self.check_expr(base)?;
                let inner = match &base.ty {
                    Type::Optional(inner) => inner.as_ref().clone(),
                    other => {
                        return Err(err_code(
                            *span,
                            format!(
                                "optional chaining requires an optional value, found '{}'",
                                other
                            ),
                            "E3034",
                        ));
                    }
                };
                match inner {
                    Type::Named(struct_name, _) => {
                        let method_sig = self
                            .structs
                            .get(&struct_name)
                            .and_then(|s| s.methods.get(method))
                            .cloned()
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!("struct '{}' has no method '{}'", struct_name, method),
                                    "E3028",
                                )
                            })?;
                        let typed_args =
                            self.check_call_args(method, &method_sig.func, args, *span)?;
                        Ok(typed(
                            TypedExprKind::OptionalMethodCall {
                                base: Box::new(base),
                                struct_name,
                                method: method.clone(),
                                args: typed_args,
                                is_class: false,
                            },
                            if method_sig.func.ret == Type::Void {
                                Type::Void
                            } else {
                                Type::Optional(Box::new(method_sig.func.ret))
                            },
                            *span,
                        ))
                    }
                    Type::ClassRef(class_name) => {
                        let method_sig = self
                            .lookup_class_method(&class_name, method)
                            .map(|(_, sig)| sig)
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!("class '{}' has no method '{}'", class_name, method),
                                    "E3028",
                                )
                            })?;
                        let typed_args =
                            self.check_call_args(method, &method_sig.func, args, *span)?;
                        Ok(typed(
                            TypedExprKind::OptionalMethodCall {
                                base: Box::new(base),
                                struct_name: class_name,
                                method: method.clone(),
                                args: typed_args,
                                is_class: true,
                            },
                            if method_sig.func.ret == Type::Void {
                                Type::Void
                            } else {
                                Type::Optional(Box::new(method_sig.func.ret))
                            },
                            *span,
                        ))
                    }
                    other => Err(err_code(
                        *span,
                        format!("cannot use '?.' on type '{}'", other),
                        "E3034",
                    )),
                }
            }
            Expr::Is { value, ty, span } => {
                let value = self.check_expr(value)?;
                let supported = matches!(value.ty, Type::ClassRef(_))
                    || matches!(&value.ty, Type::Optional(inner) if matches!(inner.as_ref(), Type::ClassRef(_)));
                if !supported {
                    return Err(err_code(
                        *span,
                        format!("'is' requires a class value, found '{}'", value.ty),
                        "E3035",
                    ));
                }
                let target = self.resolve_type(ty, *span)?;
                let target_name = match target {
                    Type::ClassRef(name) => name,
                    other => {
                        return Err(err_code(
                            *span,
                            format!("'is' target must be a class, found '{}'", other),
                            "E3035",
                        ));
                    }
                };
                let target_id = self.classes[&target_name].class_id;
                Ok(typed(
                    TypedExprKind::IsClass {
                        value: Box::new(value),
                        target_name,
                        target_id,
                    },
                    Type::Bool,
                    *span,
                ))
            }
            Expr::Cast {
                value,
                ty,
                mode,
                span,
            } => {
                let value = self.check_expr(value)?;
                if value.ty.is_pointer() && *mode == CastMode::Static {
                    let target = self.resolve_type(ty, *span)?;
                    if target.is_pointer() {
                        return Ok(typed(TypedExprKind::PointerCast(Box::new(value)), target, *span));
                    }
                }
                let source_name = match &value.ty {
                    Type::ClassRef(name) => name.clone(),
                    Type::Optional(inner) => match inner.as_ref() {
                        Type::ClassRef(name) if *mode != CastMode::Static => name.clone(),
                        other => {
                            return Err(err_code(
                                *span,
                                format!("'as' requires a class value, found '{}'", other),
                                "E3035",
                            ));
                        }
                    },
                    other => {
                        return Err(err_code(
                            *span,
                            format!("'as' requires a class value, found '{}'", other),
                            "E3035",
                        ));
                    }
                };
                let target = self.resolve_type(ty, *span)?;
                let target_name = match target {
                    Type::ClassRef(name) => name,
                    other => {
                        return Err(err_code(
                            *span,
                            format!("'as' target must be a class, found '{}'", other),
                            "E3035",
                        ));
                    }
                };
                if *mode == CastMode::Static {
                    let mut cursor = Some(source_name.clone());
                    let mut found = false;
                    while let Some(name) = cursor {
                        if name == target_name {
                            found = true;
                            break;
                        }
                        cursor = self.classes[&name].superclass.clone();
                    }
                    if !found {
                        return Err(err_code(
                            *span,
                            format!(
                                "cannot upcast '{}' to '{}'; use 'as?' or 'as!'",
                                source_name, target_name
                            ),
                            "E3035",
                        ));
                    }
                }
                let target_id = self.classes[&target_name].class_id;
                let result_ty = match mode {
                    CastMode::Optional => {
                        Type::Optional(Box::new(Type::ClassRef(target_name.clone())))
                    }
                    _ => Type::ClassRef(target_name.clone()),
                };
                Ok(typed(
                    TypedExprKind::CastClass {
                        value: Box::new(value),
                        target_name,
                        target_id,
                        mode: *mode,
                    },
                    result_ty,
                    *span,
                ))
            }
            Expr::FieldAccess { base, field, span } => {
                if let Expr::Ident(type_name, _) = base.as_ref() {
                    if self.generic_enums.contains_key(type_name) {
                        if let Some(Type::Enum(expected_name)) = expected {
                            if expected_name.starts_with(&format!("{}__", type_name)) {
                                return self.make_enum_value(expected_name, field, &[], *span);
                            }
                        }
                    }
                    if let Some(e) = self.enums.get(type_name).cloned() {
                        let case = e.cases.iter().find(|c| &c.name == field).ok_or_else(|| {
                            err_code(
                                *span,
                                format!("enum '{}' has no case '{}'", type_name, field),
                                "E3032",
                            )
                        })?;
                        if !case.associated.is_empty() {
                            return Err(err_code(
                                *span,
                                format!(
                                    "case '{}.{}' requires {} associated value(s)",
                                    type_name,
                                    field,
                                    case.associated.len()
                                ),
                                "E3032",
                            ));
                        }
                        return Ok(typed(
                            TypedExprKind::EnumValue {
                                enum_name: type_name.clone(),
                                case_name: field.clone(),
                                tag: case.tag,
                                args: Vec::new(),
                            },
                            Type::Enum(type_name.clone()),
                            *span,
                        ));
                    }
                }
                if let Expr::FieldAccess {
                    base: outer_base,
                    field: inner_name,
                    ..
                } = base.as_ref()
                {
                    if let Expr::Ident(outer_name, _) = outer_base.as_ref() {
                        let qualified = format!("{}.{}", outer_name, inner_name);
                        if let Some(e) = self.enums.get(&qualified).cloned() {
                            let case =
                                e.cases.iter().find(|c| &c.name == field).ok_or_else(|| {
                                    err_code(
                                        *span,
                                        format!("enum '{}' has no case '{}'", qualified, field),
                                        "E3032",
                                    )
                                })?;
                            if !case.associated.is_empty() {
                                return Err(err_code(
                                    *span,
                                    format!(
                                        "case '{}.{}' requires {} associated value(s)",
                                        qualified,
                                        field,
                                        case.associated.len()
                                    ),
                                    "E3032",
                                ));
                            }
                            return Ok(typed(
                                TypedExprKind::EnumValue {
                                    enum_name: qualified.clone(),
                                    case_name: field.clone(),
                                    tag: case.tag,
                                    args: Vec::new(),
                                },
                                Type::Enum(qualified),
                                *span,
                            ));
                        }
                    }
                }

                let base = self.check_expr(base)?;
                match base.ty.clone() {
                    Type::Protocol(protocol_name) => {
                        let protocol = self.protocols[&protocol_name].clone();
                        let slot = protocol
                            .slots
                            .iter()
                            .position(|s| {
                                matches!(s, ProtocolSlot::PropertyGet { name, .. } if name == field)
                            })
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!(
                                        "protocol '{}' has no property '{}'",
                                        protocol_name, field
                                    ),
                                    "E3036",
                                )
                            })?;
                        let prop = protocol
                            .properties
                            .iter()
                            .find(|p| &p.name == field)
                            .cloned()
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!(
                                        "protocol '{}' has no property '{}'",
                                        protocol_name, field
                                    ),
                                    "E3036",
                                )
                            })?;
                        Ok(typed(
                            TypedExprKind::ProtocolPropertyGet {
                                base: Box::new(base),
                                protocol: protocol_name,
                                slot,
                                ty: prop.ty.clone(),
                            },
                            prop.ty,
                            *span,
                        ))
                    }
                    Type::Named(struct_name, type_args) if type_args.is_empty() => {
                        let found = self.structs.get(&struct_name).and_then(|s| {
                            s.fields
                                .iter()
                                .enumerate()
                                .find(|(_, f)| &f.name == field)
                                .map(|(i, f)| (i, f.ty.clone()))
                        });
                        let (index, field_ty) = found.ok_or_else(|| {
                            err_code(
                                *span,
                                format!("struct '{}' has no field '{}'", struct_name, field),
                                "E3028",
                            )
                        })?;
                        Ok(typed(
                            TypedExprKind::Field {
                                base: Box::new(base),
                                struct_name,
                                field: field.clone(),
                                index,
                                is_class: false,
                            },
                            field_ty,
                            *span,
                        ))
                    }
                    Type::ClassRef(class_name) => {
                        let found = self.classes.get(&class_name).and_then(|c| {
                            c.all_fields
                                .iter()
                                .enumerate()
                                .find(|(_, f)| &f.name == field)
                                .map(|(i, f)| (i, f.ty.clone()))
                        });
                        let (index, field_ty) = found.ok_or_else(|| {
                            err_code(
                                *span,
                                format!("class '{}' has no field '{}'", class_name, field),
                                "E3028",
                            )
                        })?;
                        Ok(typed(
                            TypedExprKind::Field {
                                base: Box::new(base),
                                struct_name: class_name,
                                field: field.clone(),
                                index,
                                is_class: true,
                            },
                            field_ty,
                            *span,
                        ))
                    }
                    other => Err(err_code(
                        *span,
                        format!("cannot access field '{}' on type '{}'", field, other),
                        "E3028",
                    )),
                }
            }
            Expr::MethodCall {
                base,
                method,
                args,
                span,
            } => {
                if let Expr::Ident(type_name, _) = base.as_ref() {
                    if self.modules.iter().any(|m| m == type_name) {
                        let qualified = format!("{}.{}", type_name, method);
                        self.check_access(&qualified, *span)?;
                        if let Some(sig) = self.functions.get(&qualified).cloned() {
                            let typed_args = self.check_call_args(method, &sig, args, *span)?;
                            return Ok(typed(
                                TypedExprKind::Call {
                                    callee: qualified,
                                    args: typed_args,
                                },
                                sig.ret,
                                *span,
                            ));
                        }
                    }
                    if self.enums.contains_key(type_name) {
                        return self.make_enum_value(type_name, method, args, *span);
                    }
                    if self.generic_enums.contains_key(type_name) {
                        if let Some(Type::Enum(expected_name)) = expected {
                            if expected_name.starts_with(&format!("{}__", type_name)) {
                                return self.make_enum_value(expected_name, method, args, *span);
                            }
                        }
                    }
                    if let Some(template) = self.generic_enums.get(type_name).cloned() {
                        if let Some(case) =
                            template.cases.iter().find(|c| &c.name == method).cloned()
                        {
                            let pairs = case
                                .associated
                                .iter()
                                .zip(args.iter())
                                .map(|(ty, arg)| Ok((ty.clone(), self.check_expr(&arg.value)?.ty)))
                                .collect::<Result<Vec<_>, SemaError>>()?;
                            let type_args =
                                self.infer_type_args(&template.generic_params, &pairs, *span)?;
                            let instantiated =
                                self.instantiate_generic_type(type_name, &type_args, *span)?;
                            if let Type::Enum(mangled) = instantiated {
                                return self.make_enum_value(&mangled, method, args, *span);
                            }
                        }
                    }
                    let qualified = format!("{}.{}", type_name, method);
                    if let Some(sig) = self.constructor_sig(&qualified) {
                        let typed_args = self.check_call_args(method, &sig, args, *span)?;
                        return Ok(typed(
                            TypedExprKind::Construct {
                                struct_name: qualified.clone(),
                                args: typed_args,
                            },
                            Type::Named(qualified, Vec::new()),
                            *span,
                        ));
                    }
                    if let Some(sig) = self.class_constructor_sig(&qualified) {
                        let typed_args = self.check_call_args(method, &sig, args, *span)?;
                        let class_id = self.classes[&qualified].class_id;
                        return Ok(typed(
                            TypedExprKind::ConstructClass {
                                class_name: qualified.clone(),
                                args: typed_args,
                                class_id,
                            },
                            Type::ClassRef(qualified),
                            *span,
                        ));
                    }
                }
                if let Expr::FieldAccess {
                    base: outer_base,
                    field: inner_name,
                    ..
                } = base.as_ref()
                {
                    if let Expr::Ident(outer_name, _) = outer_base.as_ref() {
                        let qualified = format!("{}.{}", outer_name, inner_name);
                        if self.enums.contains_key(&qualified) {
                            return self.make_enum_value(&qualified, method, args, *span);
                        }
                    }
                }

                if matches!(base.as_ref(), Expr::Ident(name, _) if name == "super") {
                    let class_name = self.current_class.clone().ok_or_else(|| {
                        err_code(*span, "'super' is only available inside a class", "E3033")
                    })?;
                    let parent = self.classes[&class_name]
                        .superclass
                        .clone()
                        .ok_or_else(|| {
                            err_code(
                                *span,
                                format!("class '{}' has no superclass", class_name),
                                "E3033",
                            )
                        })?;
                    if method == "init" {
                        if !self.in_init {
                            return Err(err_code(
                                *span,
                                "'super.init' can only be called from an initializer",
                                "E3033",
                            ));
                        }
                        let sig = self.classes[&parent].init.clone().unwrap_or(FuncSig {
                            params: Vec::new(),
                            ret: Type::Void,
                        });
                        let typed_args = self.check_call_args(method, &sig, args, *span)?;
                        return Ok(typed(
                            TypedExprKind::SuperInit {
                                parent,
                                args: typed_args,
                            },
                            Type::Void,
                            *span,
                        ));
                    }
                    let method_sig = self
                        .lookup_class_method(&parent, method)
                        .map(|(_, sig)| sig)
                        .ok_or_else(|| {
                            err_code(
                                *span,
                                format!("superclass '{}' has no method '{}'", parent, method),
                                "E3028",
                            )
                        })?;
                    let typed_args = self.check_call_args(method, &method_sig.func, args, *span)?;
                    return Ok(typed(
                        TypedExprKind::SuperMethodCall {
                            parent,
                            method: method.clone(),
                            args: typed_args,
                        },
                        method_sig.func.ret,
                        *span,
                    ));
                }

                let base = self.check_expr(base)?;
                if let Type::Pointer(element) = &base.ty {
                    let element = element.as_ref().clone();
                    if element != Type::Void {
                        match (method.as_str(), args.as_slice()) {
                            ("load", []) => return Ok(typed(
                                TypedExprKind::PointerLoad(Box::new(base)), element, *span,
                            )),
                            ("store", [arg]) if arg.label.is_none() => {
                                let value = self.check_expr_expected(&arg.value, Some(&element))?;
                                let value = self.coerce_expr(value, &element)?;
                                return Ok(typed(TypedExprKind::PointerStore {
                                    pointer: Box::new(base),
                                    value: Box::new(value),
                                }, Type::Void, *span));
                            }
                            _ => {}
                        }
                    }
                }
                match base.ty.clone() {
                    Type::Named(struct_name, type_args) if type_args.is_empty() => {
                        let method_sig = self
                            .structs
                            .get(&struct_name)
                            .and_then(|s| s.methods.get(method))
                            .cloned()
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!("struct '{}' has no method '{}'", struct_name, method),
                                    "E3028",
                                )
                            })?;
                        if method_sig.mutating {
                            match &base.kind {
                                TypedExprKind::Ident(name) => {
                                    let symbol = self.lookup(name).ok_or_else(|| {
                                        err_code(
                                            *span,
                                            format!("undefined variable '{}'", name),
                                            "E3002",
                                        )
                                    })?;
                                    if !symbol.mutable {
                                        return Err(err_code(
                                            *span,
                                            format!(
                                                "mutating method '{}' requires a mutable variable",
                                                method
                                            ),
                                            "E3029",
                                        ));
                                    }
                                }
                                _ => {
                                    return Err(err_code(
                                        *span,
                                        format!(
                                            "mutating method '{}' requires a mutable variable",
                                            method
                                        ),
                                        "E3029",
                                    ));
                                }
                            }
                        }
                        let typed_args =
                            self.check_call_args(method, &method_sig.func, args, *span)?;
                        Ok(typed(
                            TypedExprKind::MethodCall {
                                base: Box::new(base),
                                struct_name,
                                method: method.clone(),
                                args: typed_args,
                                is_class: false,
                            },
                            method_sig.func.ret,
                            *span,
                        ))
                    }
                    Type::Protocol(protocol_name) => {
                        let protocol = self.protocols[&protocol_name].clone();
                        let slot = protocol
                            .slots
                            .iter()
                            .position(|s| {
                                matches!(s, ProtocolSlot::Method { name, .. } if name == method)
                            })
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!(
                                        "protocol '{}' has no method '{}'",
                                        protocol_name, method
                                    ),
                                    "E3036",
                                )
                            })?;
                        let req = protocol
                            .methods
                            .iter()
                            .find(|m| &m.name == method)
                            .cloned()
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!(
                                        "protocol '{}' has no method '{}'",
                                        protocol_name, method
                                    ),
                                    "E3036",
                                )
                            })?;
                        let sig = FuncSig {
                            params: req.params.clone(),
                            ret: req.ret.clone(),
                        };
                        let typed_args = self.check_call_args(method, &sig, args, *span)?;
                        Ok(typed(
                            TypedExprKind::ProtocolMethodCall {
                                base: Box::new(base),
                                protocol: protocol_name,
                                slot,
                                args: typed_args,
                            },
                            req.ret,
                            *span,
                        ))
                    }
                    Type::Enum(enum_name) => {
                        let method_sig = self
                            .enums
                            .get(&enum_name)
                            .and_then(|e| e.methods.get(method))
                            .cloned()
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!("enum '{}' has no method '{}'", enum_name, method),
                                    "E3028",
                                )
                            })?;
                        let typed_args =
                            self.check_call_args(method, &method_sig.func, args, *span)?;
                        Ok(typed(
                            TypedExprKind::MethodCall {
                                base: Box::new(base),
                                struct_name: enum_name,
                                method: method.clone(),
                                args: typed_args,
                                is_class: false,
                            },
                            method_sig.func.ret,
                            *span,
                        ))
                    }
                    Type::ClassRef(class_name) => {
                        let method_sig = self
                            .lookup_class_method(&class_name, method)
                            .map(|(_, sig)| sig)
                            .ok_or_else(|| {
                                err_code(
                                    *span,
                                    format!("class '{}' has no method '{}'", class_name, method),
                                    "E3028",
                                )
                            })?;
                        let typed_args =
                            self.check_call_args(method, &method_sig.func, args, *span)?;
                        Ok(typed(
                            TypedExprKind::MethodCall {
                                base: Box::new(base),
                                struct_name: class_name,
                                method: method.clone(),
                                args: typed_args,
                                is_class: true,
                            },
                            method_sig.func.ret,
                            *span,
                        ))
                    }
                    other => Err(err_code(
                        *span,
                        format!("cannot call method '{}' on type '{}'", method, other),
                        "E3028",
                    )),
                }
            }
        }
    }

    fn check_call_args(
        &mut self,
        callee: &str,
        sig: &FuncSig,
        args: &[CallArg],
        span: Span,
    ) -> Result<Vec<TypedCallArg>, SemaError> {
        let variadic_index = sig.params.iter().position(|p| p.variadic);
        let mut assigned: Vec<Option<&CallArg>> = vec![None; sig.params.len()];
        let mut variadic_args: Vec<&CallArg> = Vec::new();
        let mut next_positional = 0usize;

        for arg in args {
            if let Some(label) = &arg.label {
                let index = sig
                    .params
                    .iter()
                    .position(|p| p.label.as_deref() == Some(label.as_str()));
                let index = match index {
                    Some(index) => index,
                    None => {
                        return Err(err_code(
                            span,
                            format!("function '{}' has no parameter labeled '{}'", callee, label),
                            "E3007",
                        ));
                    }
                };
                if sig.params[index].variadic {
                    return Err(err_code(
                        span,
                        format!("the variadic parameter of '{}' cannot be labeled", callee),
                        "E3007",
                    ));
                }
                if assigned[index].is_some() {
                    return Err(err_code(
                        span,
                        format!("duplicate argument labeled '{}'", label),
                        "E3007",
                    ));
                }
                assigned[index] = Some(arg);
                continue;
            }

            while next_positional < sig.params.len() && assigned[next_positional].is_some() {
                next_positional += 1;
            }
            if next_positional >= sig.params.len() {
                if variadic_index.is_some() {
                    variadic_args.push(arg);
                    continue;
                }
                return Err(err_code(
                    span,
                    format!(
                        "function '{}' expects {} arguments, got {}",
                        callee,
                        sig.params.len(),
                        args.len()
                    ),
                    "E3007",
                ));
            }
            let param = &sig.params[next_positional];
            if param.variadic {
                variadic_args.push(arg);
            } else {
                if param.label_required {
                    let label = param.label.clone().unwrap_or_default();
                    return Err(err_code(
                        span,
                        format!(
                            "missing argument label '{}:' for parameter '{}'",
                            label, param.name
                        ),
                        "E3007",
                    ));
                }
                assigned[next_positional] = Some(arg);
                next_positional += 1;
            }
        }

        let mut typed_args = Vec::new();
        for (index, param) in sig.params.iter().enumerate() {
            if param.variadic {
                let elem_ty = match &param.ty {
                    Type::Array(elem) => elem.as_ref().clone(),
                    other => other.clone(),
                };
                let mut items = Vec::new();
                for arg in &variadic_args {
                    if arg.inout {
                        return Err(err_code(
                            span,
                            "a variadic argument cannot be passed with '&'",
                            "E3007",
                        ));
                    }
                    let value = self.check_expr_expected(&arg.value, Some(&elem_ty))?;
                    items.push(self.coerce_expr(value, &elem_ty)?);
                }
                typed_args.push(TypedCallArg {
                    value: TypedExpr {
                        kind: TypedExprKind::ArrayLiteral(items),
                        ty: param.ty.clone(),
                        span,
                    },
                    inout: false,
                });
                continue;
            }

            let value = match assigned[index] {
                Some(arg) => {
                    if param.inout {
                        if !arg.inout {
                            return Err(err_code(
                                span,
                                format!("argument for '{}' must be passed with '&'", param.name),
                                "E3007",
                            ));
                        }
                        let name = match &arg.value {
                            Expr::Ident(name, _) => name,
                            _ => {
                                return Err(err_code(
                                    span,
                                    format!(
                                        "'inout' argument for '{}' must be a mutable variable",
                                        param.name
                                    ),
                                    "E3007",
                                ));
                            }
                        };
                        let symbol = self.lookup(name).ok_or_else(|| {
                            err_code(span, format!("undefined variable '{}'", name), "E3002")
                        })?;
                        if !symbol.mutable {
                            return Err(err_code(
                                span,
                                format!("cannot pass const '{}' as 'inout'", name),
                                "E3004",
                            ));
                        }
                        let value = self.check_expr_expected(&arg.value, Some(&param.ty))?;
                        let value = self.coerce_expr(value, &param.ty)?;
                        TypedCallArg { value, inout: true }
                    } else {
                        if arg.inout {
                            return Err(err_code(
                                span,
                                format!("argument for '{}' is not 'inout'; remove '&'", param.name),
                                "E3007",
                            ));
                        }
                        let value = self.check_expr_expected(&arg.value, Some(&param.ty))?;
                        let value = self.coerce_expr(value, &param.ty)?;
                        TypedCallArg {
                            value,
                            inout: false,
                        }
                    }
                }
                None => match &param.default {
                    Some(default) => TypedCallArg {
                        value: default.clone(),
                        inout: false,
                    },
                    None => {
                        return Err(err_code(
                            span,
                            format!(
                                "missing argument for parameter '{}' of '{}'",
                                param.name, callee
                            ),
                            "E3007",
                        ));
                    }
                },
            };
            typed_args.push(value);
        }
        Ok(typed_args)
    }

    fn match_is_exhaustive(&self, ty: &Type, arms: &[TypedMatchArm]) -> bool {
        if match_is_exhaustive_base(ty, arms) {
            return true;
        }
        if let Type::Enum(name) = ty {
            if let Some(e) = self.enums.get(name) {
                let mut covered = vec![false; e.cases.len()];
                for arm in arms {
                    if arm.is_default {
                        return true;
                    }
                    for pattern in &arm.patterns {
                        match pattern {
                            TypedPattern::Wildcard => return true,
                            TypedPattern::Enum { tag, .. } if *tag < covered.len() => {
                                covered[*tag] = true;
                            }
                            _ => {}
                        }
                    }
                }
                return covered.into_iter().all(|value| value);
            }
        }
        false
    }

    fn lookup_subst(&self, name: &str) -> Option<Type> {
        for frame in self.type_subst.iter().rev() {
            if let Some(ty) = frame.get(name) {
                return Some(ty.clone());
            }
        }
        None
    }

    fn lookup_var(&self, name: &str) -> Option<(usize, Type)> {
        for (depth, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(sym) = scope.get(name) {
                return Some((depth, sym.ty.clone()));
            }
        }
        None
    }

    fn note_capture(&mut self, name: &str, depth: usize, ty: &Type) {
        if let Some(frame) = self.capture_frames.last_mut() {
            if depth < frame.base {
                frame.names.insert(name.to_string(), (depth, ty.clone()));
            }
        }
    }

    fn check_closure(
        &mut self,
        captures: Option<&[String]>,
        params: &[ClosureParam],
        body: &Block,
        expected: Option<&Type>,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        let mut typed_params = Vec::new();
        let mut param_tys = Vec::new();
        for p in params {
            let ty = self.resolve_type(&p.ty, p.span)?;
            param_tys.push(ty.clone());
            typed_params.push(TypedParam {
                label: Some(p.name.clone()),
                label_required: false,
                name: p.name.clone(),
                ty,
                default: None,
                variadic: false,
                inout: false,
                span: p.span,
            });
        }

        let expected_ret = match expected {
            Some(Type::Function(expected_params, ret))
                if expected_params.len() == param_tys.len() =>
            {
                for (expected_ty, got_ty) in expected_params.iter().zip(param_tys.iter()) {
                    if expected_ty != got_ty {
                        return Err(err_code(
                            span,
                            format!(
                                "closure parameter type mismatch: expected '{}', found '{}'",
                                expected_ty, got_ty
                            ),
                            "E3003",
                        ));
                    }
                }
                Some(ret.as_ref().clone())
            }
            _ => None,
        };

        self.push_scope();
        for p in &typed_params {
            self.declare(
                &p.name,
                Symbol {
                    ty: p.ty.clone(),
                    mutable: false,
                },
                p.span,
            )?;
        }
        // The scope just pushed holds the closure parameters; variables in
        // lower-depth scopes belong to the enclosing function.
        let base = self.scopes.len() - 1;
        self.capture_frames.push(CaptureFrame {
            base,
            names: HashMap::new(),
        });

        let saved_ret = self.current_ret.clone();
        let saved_infer = self.infer_ret;
        let saved_inferred = self.inferred_ret.clone();
        match &expected_ret {
            Some(ret) => {
                self.current_ret = ret.clone();
                self.infer_ret = false;
                self.inferred_ret = None;
            }
            None => {
                self.current_ret = Type::Never;
                self.infer_ret = true;
                self.inferred_ret = None;
            }
        }

        let body_result = self.check_block(body);
        let mut frame = self.capture_frames.pop().expect("closure capture frame");
        self.current_ret = saved_ret;
        self.infer_ret = saved_infer;
        let inferred = std::mem::replace(&mut self.inferred_ret, saved_inferred);
        self.pop_scope();
        let typed_body = body_result?;

        if let Some(list) = captures {
            for name in list {
                match self.lookup_var(name) {
                    Some((depth, ty)) => {
                        frame.names.entry(name.clone()).or_insert((depth, ty));
                    }
                    None => {
                        return Err(err_code(
                            span,
                            format!("cannot capture unknown variable '{}'", name),
                            "E3002",
                        ));
                    }
                }
            }
        }

        if let Some(outer) = self.capture_frames.last_mut() {
            for (name, (depth, ty)) in &frame.names {
                if *depth < outer.base {
                    outer
                        .names
                        .entry(name.clone())
                        .or_insert((*depth, ty.clone()));
                }
            }
        }

        let mut captures_sorted: Vec<(String, Type)> = frame
            .names
            .into_iter()
            .map(|(name, (_, ty))| (name, ty))
            .collect();
        captures_sorted.sort_by(|a, b| a.0.cmp(&b.0));

        let ret_ty = match expected_ret {
            Some(ret) => ret,
            None => match inferred {
                Some(Type::Void) | None => Type::Void,
                Some(ty) => ty,
            },
        };
        if ret_ty != Type::Void && !block_always_returns(body) {
            return Err(err_code(
                span,
                format!(
                    "closure must return a value of type '{}' on every path",
                    ret_ty
                ),
                "E3009",
            ));
        }

        let id = self.next_closure;
        self.next_closure += 1;
        self.closures.push(TypedClosure {
            id,
            params: typed_params,
            return_type: ret_ty.clone(),
            body: typed_body,
            captures: captures_sorted.clone(),
            span,
        });

        let capture_exprs = captures_sorted
            .iter()
            .map(|(name, ty)| typed(TypedExprKind::Ident(name.clone()), ty.clone(), span))
            .collect();

        Ok(typed(
            TypedExprKind::Closure {
                id,
                captures: capture_exprs,
            },
            Type::Function(param_tys, Box::new(ret_ty)),
            span,
        ))
    }

    fn check_conversion(
        &mut self,
        target: Type,
        args: &[CallArg],
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        if args.len() != 1 {
            return Err(err_code(
                span,
                format!(
                    "'{}' conversion expects 1 argument, got {}",
                    target,
                    args.len()
                ),
                "E3007",
            ));
        }
        let value = self.check_expr(&args[0].value)?;
        let value = self.convert_expr(value, &target, span)?;
        Ok(typed(TypedExprKind::Convert(Box::new(value)), target, span))
    }

    fn convert_expr(
        &self,
        value: TypedExpr,
        target: &Type,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        if &value.ty == target {
            return Ok(value);
        }
        let allowed = (value.ty.is_numeric() && target.is_numeric())
            || (value.ty == Type::Character && target.is_integer())
            || (value.ty.is_integer() && target == &Type::Character)
            || (value.ty == Type::Character && target == &Type::String);
        if !allowed {
            return Err(err_code(
                span,
                format!("cannot convert '{}' to '{}'", value.ty, target),
                "E3018",
            ));
        }
        Ok(value)
    }

    fn unify_numeric(
        &self,
        left: &TypedExpr,
        right: &TypedExpr,
        span: Span,
    ) -> Result<Type, SemaError> {
        if !left.ty.is_numeric() || !right.ty.is_numeric() {
            return Err(err_code(
                span,
                format!(
                    "numeric operation requires numeric operands, found '{}' and '{}'",
                    left.ty, right.ty
                ),
                "E3003",
            ));
        }
        if left.ty == right.ty {
            return Ok(left.ty.clone());
        }
        if matches!(left.kind, TypedExprKind::Int(_)) {
            return Ok(right.ty.clone());
        }
        if matches!(right.kind, TypedExprKind::Int(_)) {
            return Ok(left.ty.clone());
        }
        if matches!(left.kind, TypedExprKind::Float(_)) && right.ty.is_float() {
            return Ok(right.ty.clone());
        }
        if matches!(right.kind, TypedExprKind::Float(_)) && left.ty.is_float() {
            return Ok(left.ty.clone());
        }
        Err(err_code(
            span,
            format!(
                "type mismatch: cannot mix '{}' and '{}' without an explicit conversion",
                left.ty, right.ty
            ),
            "E3003",
        ))
    }

    fn check_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        match op {
            BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor => {
                let (left, right, ty) = self.check_numeric_operands(left, right, span)?;
                if !ty.is_integer() {
                    return Err(err_code(span, "bitwise operators require integer operands", "E3003"));
                }
                Ok(typed(TypedExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                }, ty, span))
            }
            BinaryOp::Add
            | BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Div
            | BinaryOp::Mod
            | BinaryOp::AddWrap
            | BinaryOp::SubWrap
            | BinaryOp::MulWrap => {
                if matches!(op, BinaryOp::Add | BinaryOp::Sub) {
                    let l = self.check_expr(left)?;
                    if matches!(&l.ty, Type::Pointer(element) if element.as_ref() != &Type::Void) {
                        let ty = l.ty.clone();
                        let offset = self.check_expr_expected(right, Some(&Type::Int))?;
                        let offset = self.coerce_expr(offset, &Type::Int)?;
                        return Ok(typed(TypedExprKind::PointerOffset {
                            pointer: Box::new(l),
                            offset: Box::new(offset),
                            subtract: matches!(op, BinaryOp::Sub),
                        }, ty, span));
                    }
                    if matches!(op, BinaryOp::Add) {
                        let r = self.check_expr(right)?;
                        if l.ty == Type::String && r.ty == Type::String {
                            return Ok(TypedExpr {
                                kind: TypedExprKind::Binary {
                                    op,
                                    left: Box::new(l),
                                    right: Box::new(r),
                                },
                                ty: Type::String,
                                span,
                            });
                        }
                    }
                }
                let (l, r, ty) = self.check_numeric_operands(left, right, span)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty,
                    span,
                })
            }
            BinaryOp::And | BinaryOp::Or => {
                let l = self.check_expr_expected(left, Some(&Type::Bool))?;
                let l = self.coerce_expr(l, &Type::Bool)?;
                let r = self.check_expr_expected(right, Some(&Type::Bool))?;
                let r = self.coerce_expr(r, &Type::Bool)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty: Type::Bool,
                    span,
                })
            }
            BinaryOp::Lt | BinaryOp::Lte | BinaryOp::Gt | BinaryOp::Gte => {
                let (l, r, _) = self.check_numeric_operands(left, right, span)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty: Type::Bool,
                    span,
                })
            }
            BinaryOp::Eq | BinaryOp::Neq => {
                let (l, r) = self.check_equality_operands(left, right, span)?;
                let common = if l.ty.is_numeric() && r.ty.is_numeric() {
                    self.unify_numeric(&l, &r, span)?
                } else {
                    common_type(&l.ty, &r.ty).ok_or_else(|| {
                        err_code(
                            span,
                            format!("cannot compare '{}' and '{}'", l.ty, r.ty),
                            "E3003",
                        )
                    })?
                };
                // Comparing against `nil` only checks whether the optional has
                // a value, so the payload does not need to be comparable.
                let nil_check = matches!(left, Expr::Nil(_)) || matches!(right, Expr::Nil(_));
                let equatable =
                    is_comparable(&common) || matches!(common, Type::Named(_, _) | Type::Enum(_));
                if !nil_check && !equatable {
                    return Err(err_code(
                        span,
                        format!("cannot compare values of type '{}'", common),
                        "E3003",
                    ));
                }
                let l = self.coerce_expr(l, &common)?;
                let r = self.coerce_expr(r, &common)?;
                Ok(TypedExpr {
                    kind: TypedExprKind::Binary {
                        op,
                        left: Box::new(l),
                        right: Box::new(r),
                    },
                    ty: Type::Bool,
                    span,
                })
            }
        }
    }

    fn check_numeric_operands(
        &mut self,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<(TypedExpr, TypedExpr, Type), SemaError> {
        let l = self.check_expr(left)?;
        let r = self.check_expr(right)?;
        let ty = self.unify_numeric(&l, &r, span)?;
        let l = self.coerce_expr(l, &ty)?;
        let r = self.coerce_expr(r, &ty)?;
        Ok((l, r, ty))
    }

    fn check_equality_operands(
        &mut self,
        left: &Expr,
        right: &Expr,
        _span: Span,
    ) -> Result<(TypedExpr, TypedExpr), SemaError> {
        // `nil` has no intrinsic type, so use the other side as context.
        if matches!(left, Expr::Nil(_)) {
            let r = self.check_expr(right)?;
            let expected = r.ty.clone();
            let l = self.check_expr_expected(left, Some(&expected))?;
            return Ok((l, r));
        }
        let mut l = self.check_expr(left)?;
        if matches!(right, Expr::Nil(_)) {
            let expected = l.ty.clone();
            let r = self.check_expr_expected(right, Some(&expected))?;
            return Ok((l, r));
        }
        let mut r = self.check_expr(right)?;
        if matches!(l.kind, TypedExprKind::NullPointer) && r.ty.is_pointer() {
            l.ty = r.ty.clone();
        }
        if matches!(r.kind, TypedExprKind::NullPointer) && l.ty.is_pointer() {
            r.ty = l.ty.clone();
        }
        Ok((l, r))
    }

    fn check_nil_coalesce(
        &mut self,
        left: &Expr,
        right: &Expr,
        span: Span,
    ) -> Result<TypedExpr, SemaError> {
        if matches!(left, Expr::Nil(_)) {
            let r = self.check_expr(right)?;
            let left_ty = Type::optional(r.ty.clone());
            let l = self.check_expr_expected(left, Some(&left_ty))?;
            let result_ty = r.ty.clone();
            let r = self.coerce_expr(r, &result_ty)?;
            return Ok(TypedExpr {
                kind: TypedExprKind::NilCoalesce {
                    left: Box::new(l),
                    right: Box::new(r),
                },
                ty: result_ty,
                span,
            });
        }

        let l = self.check_expr(left)?;
        let inner = match l.ty.unwrapped() {
            Some(inner) => inner.clone(),
            None => {
                return Err(err_code(
                    span,
                    format!("left operand of '??' must be optional, found '{}'", l.ty),
                    "E3013",
                ));
            }
        };
        let r = self.check_expr_expected(right, Some(&inner))?;
        let result_ty = if r.ty.is_optional() {
            r.ty.clone()
        } else {
            inner
        };
        let r = self.coerce_expr(r, &result_ty)?;
        Ok(TypedExpr {
            kind: TypedExprKind::NilCoalesce {
                left: Box::new(l),
                right: Box::new(r),
            },
            ty: result_ty,
            span,
        })
    }

    fn coerce_expr(&self, expr: TypedExpr, expected: &Type) -> Result<TypedExpr, SemaError> {
        if &expr.ty == expected {
            return Ok(expr);
        }
        if let Type::Protocol(protocol_name) = expected {
            if let Some(type_name) = self.user_type_name(&expr.ty).map(|s| s.to_string()) {
                if !self.type_conforms(&expr.ty, protocol_name) {
                    return Err(err_code(
                        expr.span,
                        format!(
                            "type '{}' does not conform to protocol '{}'",
                            type_name, protocol_name
                        ),
                        "E3036",
                    ));
                }
                if !self.protocols[protocol_name].associated.is_empty() {
                    return Err(err_code(
                        expr.span,
                        format!(
                            "protocol '{}' has associated types and cannot be used as a value type",
                            protocol_name
                        ),
                        "E3038",
                    ));
                }
                let is_class = matches!(expr.ty, Type::ClassRef(_));
                let span = expr.span;
                return Ok(typed(
                    TypedExprKind::ProtocolBox {
                        value: Box::new(expr),
                        protocol: protocol_name.clone(),
                        type_name,
                        is_class,
                    },
                    expected.clone(),
                    span,
                ));
            }
        }
        if let (Type::ClassRef(expected_name), Type::ClassRef(got_name)) = (expected, &expr.ty) {
            if self.is_subclass(got_name, expected_name) {
                let target_id = self.classes[expected_name].class_id;
                let span = expr.span;
                return Ok(typed(
                    TypedExprKind::CastClass {
                        value: Box::new(expr),
                        target_name: expected_name.clone(),
                        target_id,
                        mode: CastMode::Static,
                    },
                    expected.clone(),
                    span,
                ));
            }
        }
        let span = expr.span;
        // A negated integer literal is still a literal, so allow it to take
        // the expected numeric type (for example `Int8 = -128`).
        if let TypedExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } = &expr.kind
        {
            if let TypedExprKind::Int(v) = &inner.kind {
                let neg = -v;
                if expected.is_integer() {
                    if !int_literal_fits(neg, expected) {
                        return Err(err_code(
                            span,
                            format!(
                                "integer literal {} does not fit in type '{}'",
                                neg, expected
                            ),
                            "E3003",
                        ));
                    }
                    return Ok(typed(TypedExprKind::Int(neg), expected.clone(), span));
                }
                if expected.is_float() {
                    return Ok(typed(
                        TypedExprKind::Float(neg as f64),
                        expected.clone(),
                        span,
                    ));
                }
            }
        }
        // Numeric literals are polymorphic. Only literals can convert
        // implicitly; variables keep their declared type.
        match (expected, &expr.kind) {
            (target, TypedExprKind::Int(v)) if target.is_integer() => {
                if !int_literal_fits(*v, target) {
                    return Err(err_code(
                        span,
                        format!("integer literal {} does not fit in type '{}'", v, target),
                        "E3003",
                    ));
                }
                return Ok(typed(TypedExprKind::Int(*v), target.clone(), span));
            }
            (target, TypedExprKind::Int(v)) if target.is_float() => {
                return Ok(typed(TypedExprKind::Float(*v as f64), target.clone(), span));
            }
            (target, TypedExprKind::Float(v)) if target.is_float() => {
                return Ok(typed(TypedExprKind::Float(*v), target.clone(), span));
            }
            _ => {}
        }
        if let Type::Optional(inner) = expected {
            let class_upcast = match (inner.as_ref(), &expr.ty) {
                (Type::ClassRef(expected_name), Type::ClassRef(got_name)) => {
                    self.is_subclass(got_name, expected_name)
                }
                _ => false,
            };
            if is_assignable(expected, &expr.ty) || class_upcast {
                let inner_expr = if &expr.ty == inner.as_ref() {
                    expr.clone()
                } else {
                    self.coerce_expr(expr.clone(), inner)?
                };
                return Ok(TypedExpr {
                    kind: TypedExprKind::InjectOptional(Box::new(inner_expr)),
                    ty: expected.clone(),
                    span: expr.span,
                });
            }
        }
        Err(err_code(
            expr.span,
            format!(
                "type mismatch: expected '{}', found '{}'",
                expected, expr.ty
            ),
            "E3003",
        ))
    }

    fn resolve_type(&mut self, ty: &Type, span: Span) -> Result<Type, SemaError> {
        self.resolve_type_depth(ty, span, 0)
    }

    fn resolve_type_depth(
        &mut self,
        ty: &Type,
        span: Span,
        depth: usize,
    ) -> Result<Type, SemaError> {
        if depth > 32 {
            return Err(err_code(span, "type alias cycle detected", "E3019"));
        }
        if let Type::Named(name, args) = ty {
            if name == "Self" && args.is_empty() {
                return Ok(ty.clone());
            }
        }
        if let Type::Named(name, args) = ty {
            if let Some(qualified) = self.imported_type_name(name) {
                return self.resolve_type_depth(
                    &Type::Named(qualified, args.clone()),
                    span,
                    depth + 1,
                );
            }
        }
        match ty {
            Type::Named(name, args) => {
                if args.is_empty() {
                    if let Some(sub) = self.lookup_subst(name) {
                        return Ok(sub);
                    }
                }
                if !args.is_empty() {
                    let resolved = args
                        .iter()
                        .map(|t| self.resolve_type_depth(t, span, depth + 1))
                        .collect::<Result<Vec<_>, _>>()?;
                    if self.generic_structs.contains_key(name)
                        || self.generic_enums.contains_key(name)
                        || self.generic_classes.contains_key(name)
                    {
                        return self.instantiate_generic_type(name, &resolved, span);
                    }
                    return Err(err_code(
                        span,
                        format!("type '{}' does not take type arguments", name),
                        "E3019",
                    ));
                }
                if let Some(alias) = self.aliases.get(name).cloned() {
                    if !args.is_empty() {
                        return Err(err_code(
                            span,
                            format!("type alias '{}' does not take type arguments", name),
                            "E3019",
                        ));
                    }
                    return self.resolve_type_depth(&alias, span, depth + 1);
                }
                if args.is_empty() && self.structs.contains_key(name) {
                    return Ok(Type::Named(name.clone(), Vec::new()));
                }
                if args.is_empty() && self.enums.contains_key(name) {
                    return Ok(Type::Enum(name.clone()));
                }
                if args.is_empty() && self.classes.contains_key(name) {
                    return Ok(Type::ClassRef(name.clone()));
                }
                if args.is_empty() && self.protocols.contains_key(name) {
                    return Ok(Type::Protocol(name.clone()));
                }
                if args.is_empty() {
                    if let Some(scope) = self.type_scopes.last() {
                        let qualified = format!("{}.{}", scope, name);
                        if self.structs.contains_key(&qualified) {
                            return Ok(Type::Named(qualified, Vec::new()));
                        }
                        if self.enums.contains_key(&qualified) {
                            return Ok(Type::Enum(qualified));
                        }
                        if self.classes.contains_key(&qualified) {
                            return Ok(Type::ClassRef(qualified));
                        }
                    }
                    if let Some(module) = self.current_module.clone() {
                        let qualified = format!("{}.{}", module, name);
                        if self.structs.contains_key(&qualified) {
                            return Ok(Type::Named(qualified, Vec::new()));
                        }
                        if self.enums.contains_key(&qualified) {
                            return Ok(Type::Enum(qualified));
                        }
                        if self.classes.contains_key(&qualified) {
                            return Ok(Type::ClassRef(qualified));
                        }
                        if self.protocols.contains_key(&qualified) {
                            return Ok(Type::Protocol(qualified));
                        }
                    }
                }
                Err(err_code(span, format!("unknown type '{}'", name), "E3019"))
            }
            Type::Pointer(inner) => Ok(Type::Pointer(Box::new(
                self.resolve_type_depth(inner, span, depth)?,
            ))),
            Type::Optional(inner) => Ok(Type::Optional(Box::new(
                self.resolve_type_depth(inner, span, depth)?,
            ))),
            Type::Range(inner) => Ok(Type::Range(Box::new(
                self.resolve_type_depth(inner, span, depth)?,
            ))),
            Type::Tuple(items) => Ok(Type::Tuple(
                items
                    .iter()
                    .map(|t| self.resolve_type_depth(t, span, depth))
                    .collect::<Result<_, _>>()?,
            )),
            Type::Array(inner) => Ok(Type::Array(Box::new(
                self.resolve_type_depth(inner, span, depth)?,
            ))),
            Type::Dictionary(key, value) => Ok(Type::Dictionary(
                Box::new(self.resolve_type_depth(key, span, depth)?),
                Box::new(self.resolve_type_depth(value, span, depth)?),
            )),
            Type::CFunction(params, ret) => {
                let params = params.iter().map(|t| self.resolve_type_depth(t, span, depth))
                    .collect::<Result<Vec<_>, _>>()?;
                let ret = self.resolve_type_depth(ret, span, depth)?;
                validate_c_function_type(params.iter(), &ret, span)?;
                Ok(Type::CFunction(params, Box::new(ret)))
            }
            Type::Function(params, ret) => Ok(Type::Function(
                params
                    .iter()
                    .map(|t| self.resolve_type_depth(t, span, depth))
                    .collect::<Result<_, _>>()?,
                Box::new(self.resolve_type_depth(ret, span, depth)?),
            )),
            Type::TypeParam(name) => self.lookup_subst(name).ok_or_else(|| {
                err_code(
                    span,
                    format!("unresolved generic or associated type '{}'", name),
                    "E3019",
                )
            }),
            other => Ok(other.clone()),
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn declare(&mut self, name: &str, sym: Symbol, span: Span) -> Result<(), SemaError> {
        if self.lookup(name).is_some() {
            return Err(err_code(
                span,
                format!("duplicate declaration '{}'", name),
                "E3008",
            ));
        }
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_string(), sym);
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<&Symbol> {
        for s in self.scopes.iter().rev() {
            if let Some(sym) = s.get(name) {
                return Some(sym);
            }
        }
        None
    }
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

fn typed(kind: TypedExprKind, ty: Type, span: Span) -> TypedExpr {
    TypedExpr { kind, ty, span }
}

fn common_type(a: &Type, b: &Type) -> Option<Type> {
    if a == b {
        return Some(a.clone());
    }
    if let Some(ty) = common_numeric_type(a, b) {
        return Some(ty);
    }
    match (a, b) {
        (Type::Optional(inner), other) if inner.as_ref() == other => Some(a.clone()),
        (other, Type::Optional(inner)) if inner.as_ref() == other => Some(b.clone()),
        (Type::Optional(a_inner), Type::Optional(b_inner)) if a_inner == b_inner => Some(a.clone()),
        _ => None,
    }
}

fn common_numeric_type(a: &Type, b: &Type) -> Option<Type> {
    if !a.is_numeric() || !b.is_numeric() {
        return None;
    }
    if a == b {
        return Some(a.clone());
    }
    if matches!(a, Type::Double) || matches!(b, Type::Double) {
        return Some(Type::Double);
    }
    if matches!(a, Type::Float) || matches!(b, Type::Float) {
        return Some(Type::Float);
    }
    None
}

fn is_comparable(ty: &Type) -> bool {
    match ty {
        Type::Bool | Type::String | Type::Character | Type::Ptr | Type::Pointer(_) => true,
        Type::Optional(inner) => is_comparable(inner),
        Type::Named(_, _) | Type::Enum(_) | Type::Tuple(_) => true,
        other => other.is_numeric(),
    }
}

fn is_assignable(expected: &Type, got: &Type) -> bool {
    if expected == got {
        return true;
    }
    if let Type::Optional(inner) = expected {
        if got.is_optional() {
            return false;
        }
        return is_assignable(inner, got);
    }
    false
}

fn is_printable(ty: &Type) -> bool {
    match ty {
        Type::Bool | Type::String | Type::Character => true,
        Type::Array(_) | Type::Dictionary(_, _) => true,
        Type::Enum(_) => true,
        Type::Named(_, _) | Type::ClassRef(_) => true,
        Type::Tuple(items) => items.iter().all(is_printable),
        Type::Optional(inner) => is_printable(inner),
        other => other.is_numeric(),
    }
}

fn ensure_printable(ty: &Type, span: Span) -> Result<(), SemaError> {
    if is_printable(ty) {
        Ok(())
    } else {
        Err(err(span, format!("show() does not support type '{}'", ty)))
    }
}

fn is_interpolatable(ty: &Type) -> bool {
    is_printable(ty)
}

fn builtin_type(name: &str) -> Option<Type> {
    Some(match name {
        "Int" => Type::Int,
        "Int8" => Type::Int8,
        "Int16" => Type::Int16,
        "Int32" => Type::Int32,
        "Int64" => Type::Int64,
        "UInt" => Type::UInt,
        "UInt8" => Type::UInt8,
        "UInt16" => Type::UInt16,
        "UInt32" => Type::UInt32,
        "UInt64" => Type::UInt64,
        "Double" => Type::Double,
        "Float" => Type::Float,
        "Char" => Type::Character,
        "Bool" => Type::Bool,
        "String" => Type::String,
        _ => return None,
    })
}

fn int_literal_fits(value: i64, ty: &Type) -> bool {
    let Some((bits, signed)) = ty.integer_info() else {
        return false;
    };
    if signed {
        if bits >= 64 {
            true
        } else {
            let min = -(1i64 << (bits - 1));
            let max = (1i64 << (bits - 1)) - 1;
            value >= min && value <= max
        }
    } else if bits >= 64 {
        value >= 0
    } else {
        value >= 0 && (value as u64) < (1u64 << bits)
    }
}

fn block_always_returns(block: &Block) -> bool {
    match block.statements.last() {
        Some(Stmt::Return { .. }) => true,
        Some(Stmt::If {
            then_block,
            else_block: Some(else_block),
            ..
        })
        | Some(Stmt::IfLet {
            then_block,
            else_block: Some(else_block),
            ..
        }) => block_always_returns(then_block) && block_always_returns(else_block),
        Some(Stmt::Match { arms, .. }) => arms.iter().all(|arm| block_always_returns(&arm.body)),
        _ => false,
    }
}

fn expect_type(expected: Type, got: Type, span: Span, msg: &str) -> Result<(), SemaError> {
    if is_assignable(&expected, &got) {
        Ok(())
    } else {
        Err(err_code(
            span,
            format!("{msg}: expected '{}', found '{}'", expected, got),
            "E3003",
        ))
    }
}

fn err(span: Span, message: String) -> SemaError {
    err_code(span, message, "E3001")
}

fn err_code(span: Span, message: impl Into<String>, code: &'static str) -> SemaError {
    SemaError {
        code,
        message: message.into(),
        line: span.line,
        col: span.col,
    }
}

fn block_contains_fallthrough(block: &TypedBlock) -> bool {
    block.statements.iter().any(stmt_contains_fallthrough)
}

fn stmt_contains_fallthrough(stmt: &TypedStmt) -> bool {
    match stmt {
        TypedStmt::Fallthrough(_) => true,
        TypedStmt::If {
            then_block,
            else_block,
            ..
        } => {
            block_contains_fallthrough(then_block)
                || else_block
                    .as_ref()
                    .map(block_contains_fallthrough)
                    .unwrap_or(false)
        }
        TypedStmt::IfLet {
            then_block,
            else_block,
            ..
        } => {
            block_contains_fallthrough(then_block)
                || else_block
                    .as_ref()
                    .map(block_contains_fallthrough)
                    .unwrap_or(false)
        }
        TypedStmt::While { body, .. }
        | TypedStmt::RepeatWhile { body, .. }
        | TypedStmt::ForIn { body, .. } => block_contains_fallthrough(body),
        // A nested match binds its own `fallthrough`; it cannot escape to
        // the enclosing match arm.
        TypedStmt::Match { .. } => false,
        _ => false,
    }
}

fn match_is_exhaustive_base(ty: &Type, arms: &[TypedMatchArm]) -> bool {
    if arms.iter().any(|arm| arm.is_default) {
        return true;
    }
    if arms.iter().any(|arm| {
        !arm.is_default
            && arm
                .patterns
                .iter()
                .any(|pattern| matches!(pattern, TypedPattern::Wildcard))
    }) {
        return true;
    }
    if ty == &Type::Bool {
        let mut saw_true = false;
        let mut saw_false = false;
        for arm in arms {
            for pattern in &arm.patterns {
                if let TypedPattern::Value(expr) = pattern {
                    if let TypedExprKind::Bool(value) = expr.kind {
                        if value {
                            saw_true = true;
                        } else {
                            saw_false = true;
                        }
                    }
                }
            }
        }
        return saw_true && saw_false;
    }
    false
}

fn validate_c_function_type<'a>(
    params: impl Iterator<Item = &'a Type>,
    ret: &Type,
    span: Span,
) -> Result<(), SemaError> {
    let c_scalar = |ty: &Type| ty.is_numeric() || ty.is_pointer()
        || matches!(ty, Type::Bool | Type::Character | Type::CFunction(..));
    if params.into_iter().all(c_scalar) && (*ret == Type::Void || c_scalar(ret)) {
        Ok(())
    } else {
        Err(err_code(span, "C function types require scalar or pointer parameters and results", "E3045"))
    }
}
