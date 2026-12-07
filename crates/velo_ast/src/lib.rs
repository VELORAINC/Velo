use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn new(start: usize, end: usize, line: usize, col: usize) -> Self {
        Self {
            start,
            end,
            line,
            col,
        }
    }

    pub fn dummy() -> Self {
        Self {
            start: 0,
            end: 0,
            line: 1,
            col: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub imports: Vec<Import>,
    pub aliases: Vec<Alias>,
    pub structs: Vec<StructDecl>,
    pub enums: Vec<EnumDecl>,
    pub classes: Vec<ClassDecl>,
    pub protocols: Vec<ProtocolDecl>,
    pub extensions: Vec<ExtensionDecl>,
    pub extern_functions: Vec<ExternFn>,
    pub functions: Vec<Function>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExternFn {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GenericParam {
    pub name: String,
    pub constraints: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssociatedTypeDecl {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssociatedTypeAlias {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProtocolMethodDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyReq {
    pub name: String,
    pub ty: Type,
    pub settable: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProtocolDecl {
    pub name: String,
    pub inherits: Vec<String>,
    pub associated: Vec<AssociatedTypeDecl>,
    pub methods: Vec<ProtocolMethodDecl>,
    pub properties: Vec<PropertyReq>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtensionDecl {
    pub target: String,
    pub conformances: Vec<String>,
    pub methods: Vec<MethodDecl>,
    pub init: Option<InitDecl>,
    pub subscript: Option<SubscriptDecl>,
    pub type_aliases: Vec<AssociatedTypeAlias>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub name: String,
    pub generic_params: Vec<GenericParam>,
    pub conformances: Vec<String>,
    pub type_aliases: Vec<AssociatedTypeAlias>,
    pub cases: Vec<EnumCaseDecl>,
    pub methods: Vec<MethodDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnumCaseDecl {
    pub name: String,
    pub associated: Vec<Type>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClassDecl {
    pub name: String,
    pub generic_params: Vec<GenericParam>,
    pub inherits: Vec<String>,
    pub type_aliases: Vec<AssociatedTypeAlias>,
    pub fields: Vec<FieldDecl>,
    pub methods: Vec<MethodDecl>,
    pub init: Option<InitDecl>,
    pub deinit: Option<DeinitDecl>,
    pub subscript: Option<SubscriptDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeinitDecl {
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub name: String,
    pub generic_params: Vec<GenericParam>,
    pub conformances: Vec<String>,
    pub type_aliases: Vec<AssociatedTypeAlias>,
    pub fields: Vec<FieldDecl>,
    pub methods: Vec<MethodDecl>,
    pub init: Option<InitDecl>,
    pub subscript: Option<SubscriptDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubscriptDecl {
    pub param: Param,
    pub return_type: Type,
    pub get_body: Block,
    pub set_body: Option<Block>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: String,
    pub ty: Type,
    pub mutable: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MethodDecl {
    pub name: String,
    pub generic_params: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub return_type: Type,
    pub body: Block,
    pub mutating: bool,
    pub is_override: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InitDecl {
    pub params: Vec<Param>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub path: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alias {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    pub name: String,
    pub generic_params: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub return_type: Type,
    pub body: Block,
    pub c_export: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    /// External label used at call sites. `None` means unlabeled.
    pub label: Option<String>,
    /// Whether the external label is required at call sites.
    pub label_required: bool,
    pub name: String,
    pub ty: Type,
    pub default: Option<Expr>,
    pub variadic: bool,
    pub inout: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CallArg {
    pub label: Option<String>,
    pub value: Expr,
    pub inout: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClosureParam {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

/// Language type. Deliberately not `Copy`: later phases add arrays, tuples,
/// user-defined types, and generics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Void,
    Never,
    Int,
    Int8,
    Int16,
    Int32,
    Int64,
    UInt,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    Double,
    Float,
    Bool,
    Character,
    String,
    Optional(Box<Type>),
    Range(Box<Type>),
    Tuple(Vec<Type>),
    Array(Box<Type>),
    Dictionary(Box<Type>, Box<Type>),
    Function(Vec<Type>, Box<Type>),
    Named(String, Vec<Type>),
    Enum(String),
    ClassRef(String),
    Protocol(String),
    Ptr,
    TypeParam(String),
}

impl Type {
    pub fn optional(inner: Type) -> Self {
        Type::Optional(Box::new(inner))
    }

    pub fn is_optional(&self) -> bool {
        matches!(self, Type::Optional(_))
    }

    pub fn unwrapped(&self) -> Option<&Type> {
        match self {
            Type::Optional(inner) => Some(inner),
            _ => None,
        }
    }

    /// Bit width and signedness of integer types.
    pub fn integer_info(&self) -> Option<(u32, bool)> {
        match self {
            Type::Int | Type::Int64 => Some((64, true)),
            Type::Int8 => Some((8, true)),
            Type::Int16 => Some((16, true)),
            Type::Int32 => Some((32, true)),
            Type::UInt | Type::UInt64 => Some((64, false)),
            Type::UInt8 => Some((8, false)),
            Type::UInt16 => Some((16, false)),
            Type::UInt32 => Some((32, false)),
            _ => None,
        }
    }

    pub fn is_integer(&self) -> bool {
        self.integer_info().is_some()
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Type::Double | Type::Float)
    }

    pub fn is_numeric(&self) -> bool {
        self.is_integer() || self.is_float()
    }

    pub fn is_list(&self) -> bool {
        matches!(self, Type::Array(_))
    }

    pub fn is_map(&self) -> bool {
        matches!(self, Type::Dictionary(_, _))
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Void => write!(f, "Void"),
            Type::Never => write!(f, "Never"),
            Type::Int => write!(f, "Int"),
            Type::Int8 => write!(f, "Int8"),
            Type::Int16 => write!(f, "Int16"),
            Type::Int32 => write!(f, "Int32"),
            Type::Int64 => write!(f, "Int64"),
            Type::UInt => write!(f, "UInt"),
            Type::UInt8 => write!(f, "UInt8"),
            Type::UInt16 => write!(f, "UInt16"),
            Type::UInt32 => write!(f, "UInt32"),
            Type::UInt64 => write!(f, "UInt64"),
            Type::Double => write!(f, "Double"),
            Type::Float => write!(f, "Float"),
            Type::Bool => write!(f, "Bool"),
            Type::Character => write!(f, "Char"),
            Type::String => write!(f, "String"),
            Type::Optional(inner) => write!(f, "{}?", inner),
            Type::Range(inner) => write!(f, "Range<{}>", inner),
            Type::Tuple(items) => {
                write!(f, "(")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", item)?;
                }
                write!(f, ")")
            }
            Type::Array(inner) => write!(f, "List[{}]", inner),
            Type::Dictionary(key, value) => write!(f, "Map[{}, {}]", key, value),
            Type::Function(params, ret) => {
                write!(f, "(")?;
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", p)?;
                }
                write!(f, ") => {}", ret)
            }
            Type::Enum(name) | Type::ClassRef(name) | Type::Protocol(name) => {
                write!(f, "{}", name)
            }
            Type::Ptr => write!(f, "Ptr"),
            Type::Named(name, args) => {
                write!(f, "{}", name)?;
                if !args.is_empty() {
                    write!(f, "<")?;
                    for (i, arg) in args.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", arg)?;
                    }
                    write!(f, ">")?;
                }
                Ok(())
            }
            Type::TypeParam(name) => write!(f, "{}", name),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub statements: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    VarDecl {
        name: String,
        ty: Option<Type>,
        init: Expr,
        span: Span,
    },
    ConstDecl {
        name: String,
        ty: Option<Type>,
        init: Expr,
        span: Span,
    },
    TupleDecl {
        names: Vec<String>,
        ty: Option<Type>,
        init: Expr,
        mutable: bool,
        span: Span,
    },
    Assign {
        name: String,
        value: Expr,
        span: Span,
    },
    FieldAssign {
        base: String,
        field: String,
        value: Expr,
        span: Span,
    },
    IndexAssign {
        base: String,
        index: Expr,
        value: Expr,
        span: Span,
    },
    If {
        cond: Expr,
        then_block: Block,
        else_block: Option<Block>,
        span: Span,
    },
    IfLet {
        name: String,
        mutable: bool,
        value: Expr,
        then_block: Block,
        else_block: Option<Block>,
        span: Span,
    },
    While {
        label: Option<String>,
        cond: Expr,
        body: Block,
        span: Span,
    },
    RepeatWhile {
        label: Option<String>,
        body: Block,
        cond: Expr,
        span: Span,
    },
    ForIn {
        label: Option<String>,
        bindings: Vec<String>,
        iterable: Expr,
        body: Block,
        span: Span,
    },
    Match {
        label: Option<String>,
        subject: Expr,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Break {
        label: Option<String>,
        span: Span,
    },
    Continue {
        label: Option<String>,
        span: Span,
    },
    Fallthrough(Span),
    Show {
        value: Expr,
        span: Span,
    },
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Expr(Expr),
}

/// One arm of a `match` statement. An empty `patterns` list with
/// `is_default` set represents `default:`.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub patterns: Vec<Pattern>,
    pub is_default: bool,
    pub body: Block,
    pub span: Span,
}

/// A `when` pattern. Ranges are carried as `Expr::Range` inside `Expr`.
#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    Wildcard(Span),
    Nil(Span),
    Tuple(Vec<Pattern>, Span),
    Enum {
        enum_name: String,
        case_name: String,
        args: Vec<Pattern>,
        span: Span,
    },
    Expr(Expr),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Wildcard(s)
            | Pattern::Nil(s)
            | Pattern::Tuple(_, s)
            | Pattern::Enum { span: s, .. } => *s,
            Pattern::Expr(e) => e.span(),
        }
    }
}

/// A piece of an interpolated string literal.
#[derive(Debug, Clone, PartialEq)]
pub enum InterpPart {
    Literal(String),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int(i64, Span),
    Float(f64, Span),
    Char(char, Span),
    Bool(bool, Span),
    String(String, Span),
    Interpolation(Vec<InterpPart>, Span),
    Nil(Span),
    Ident(String, Span),
    Tuple(Vec<Expr>, Span),
    ArrayLiteral(Vec<Expr>, Span),
    MapLiteral(Vec<(Expr, Expr)>, Span),
    TupleIndex {
        base: Box<Expr>,
        index: usize,
        span: Span,
    },
    Subscript {
        base: Box<Expr>,
        index: Box<Expr>,
        span: Span,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        span: Span,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
        span: Span,
    },
    Call {
        callee: String,
        type_args: Vec<Type>,
        args: Vec<CallArg>,
        span: Span,
    },
    FieldAccess {
        base: Box<Expr>,
        field: String,
        span: Span,
    },
    MethodCall {
        base: Box<Expr>,
        method: String,
        args: Vec<CallArg>,
        span: Span,
    },
    OptionalFieldAccess {
        base: Box<Expr>,
        field: String,
        span: Span,
    },
    OptionalMethodCall {
        base: Box<Expr>,
        method: String,
        args: Vec<CallArg>,
        span: Span,
    },
    Is {
        value: Box<Expr>,
        ty: Type,
        span: Span,
    },
    Cast {
        value: Box<Expr>,
        ty: Type,
        mode: CastMode,
        span: Span,
    },
    /// A closure literal: `{ [captures] (params) => body }`.
    Closure {
        captures: Option<Vec<String>>,
        params: Vec<ClosureParam>,
        body: Block,
        span: Span,
    },
    Group(Box<Expr>, Span),
    ForceUnwrap(Box<Expr>, Span),
    NilCoalesce {
        left: Box<Expr>,
        right: Box<Expr>,
        span: Span,
    },
    Range {
        start: Box<Expr>,
        end: Box<Expr>,
        inclusive: bool,
        span: Span,
    },
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::Int(_, s)
            | Expr::Float(_, s)
            | Expr::Char(_, s)
            | Expr::Bool(_, s)
            | Expr::String(_, s)
            | Expr::Interpolation(_, s)
            | Expr::Nil(s)
            | Expr::Ident(_, s)
            | Expr::Tuple(_, s)
            | Expr::ArrayLiteral(_, s)
            | Expr::MapLiteral(_, s)
            | Expr::TupleIndex { span: s, .. }
            | Expr::Subscript { span: s, .. }
            | Expr::Unary { span: s, .. }
            | Expr::Binary { span: s, .. }
            | Expr::Call { span: s, .. }
            | Expr::FieldAccess { span: s, .. }
            | Expr::MethodCall { span: s, .. }
            | Expr::OptionalFieldAccess { span: s, .. }
            | Expr::OptionalMethodCall { span: s, .. }
            | Expr::Is { span: s, .. }
            | Expr::Cast { span: s, .. }
            | Expr::Closure { span: s, .. }
            | Expr::Group(_, s)
            | Expr::ForceUnwrap(_, s)
            | Expr::NilCoalesce { span: s, .. }
            | Expr::Range { span: s, .. } => *s,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastMode {
    Static,
    Optional,
    Forced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    AddWrap,
    SubWrap,
    MulWrap,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    And,
    Or,
}

// ---------------------------------------------------------------------------
// Typed HIR
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct TypedProgram {
    pub functions: Vec<TypedFunction>,
    pub closures: Vec<TypedClosure>,
    pub structs: Vec<TypedStruct>,
    pub enums: Vec<TypedEnum>,
    pub classes: Vec<TypedClass>,
    pub protocols: Vec<TypedProtocol>,
    pub conformances: Vec<Conformance>,
    pub extern_functions: Vec<TypedExternFn>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedExternFn {
    pub name: String,
    pub params: Vec<TypedParam>,
    pub return_type: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedProtocol {
    pub name: String,
    pub slots: Vec<ProtocolSlot>,
    pub associated: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProtocolSlot {
    Method {
        name: String,
        params: Vec<Type>,
        ret: Type,
    },
    PropertyGet {
        name: String,
        ty: Type,
    },
    PropertySet {
        name: String,
        ty: Type,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Conformance {
    pub type_name: String,
    pub protocol_name: String,
    pub is_class: bool,
    pub associated: Vec<(String, Type)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedEnum {
    pub name: String,
    pub cases: Vec<TypedEnumCase>,
    pub methods: Vec<TypedMethod>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedEnumCase {
    pub name: String,
    pub associated: Vec<Type>,
    pub tag: usize,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedClass {
    pub name: String,
    pub superclass: Option<String>,
    pub fields: Vec<TypedField>,
    pub methods: Vec<TypedMethod>,
    pub init: Option<TypedInit>,
    pub deinit: Option<TypedDeinit>,
    pub subscript: Option<TypedSubscript>,
    pub class_id: usize,
    /// Includes inherited fields first.
    pub all_fields: Vec<TypedField>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedDeinit {
    pub body: TypedBlock,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedStruct {
    pub name: String,
    pub fields: Vec<TypedField>,
    pub methods: Vec<TypedMethod>,
    pub init: Option<TypedInit>,
    pub subscript: Option<TypedSubscript>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedSubscript {
    pub param: TypedParam,
    pub return_type: Type,
    pub get_body: TypedBlock,
    pub set_body: Option<TypedBlock>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedField {
    pub name: String,
    pub ty: Type,
    pub mutable: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedMethod {
    pub name: String,
    pub params: Vec<TypedParam>,
    pub return_type: Type,
    pub body: TypedBlock,
    pub mutating: bool,
    pub is_override: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedInit {
    pub params: Vec<TypedParam>,
    pub body: TypedBlock,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedFunction {
    pub name: String,
    pub params: Vec<TypedParam>,
    pub return_type: Type,
    pub body: TypedBlock,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedParam {
    pub label: Option<String>,
    pub label_required: bool,
    pub name: String,
    pub ty: Type,
    pub default: Option<TypedExpr>,
    pub variadic: bool,
    pub inout: bool,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedCallArg {
    pub value: TypedExpr,
    pub inout: bool,
}

/// A closure body lowered along with the function that creates it. Captures
/// are copied into a heap environment when the closure value is built.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedClosure {
    pub id: usize,
    pub params: Vec<TypedParam>,
    pub return_type: Type,
    pub body: TypedBlock,
    pub captures: Vec<(String, Type)>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedBlock {
    pub statements: Vec<TypedStmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypedStmt {
    VarDecl {
        name: String,
        ty: Type,
        init: TypedExpr,
        mutable: bool,
        span: Span,
    },
    TupleDecl {
        names: Vec<String>,
        types: Vec<Type>,
        init: TypedExpr,
        mutable: bool,
        span: Span,
    },
    Assign {
        name: String,
        value: TypedExpr,
        span: Span,
    },
    FieldAssign {
        base: String,
        struct_name: String,
        field: String,
        index: usize,
        is_class: bool,
        value: TypedExpr,
        span: Span,
    },
    IndexAssign {
        base: String,
        base_ty: Type,
        index: TypedExpr,
        value: TypedExpr,
        span: Span,
    },
    ObjectIndexAssign {
        base: String,
        container: String,
        is_class: bool,
        index: TypedExpr,
        value: TypedExpr,
        span: Span,
    },
    ProtocolPropertySet {
        base: String,
        protocol: String,
        slot: usize,
        value: TypedExpr,
        span: Span,
    },
    If {
        cond: TypedExpr,
        then_block: TypedBlock,
        else_block: Option<TypedBlock>,
        span: Span,
    },
    IfLet {
        name: String,
        mutable: bool,
        ty: Type,
        value: TypedExpr,
        then_block: TypedBlock,
        else_block: Option<TypedBlock>,
        span: Span,
    },
    While {
        label: Option<String>,
        cond: TypedExpr,
        body: TypedBlock,
        span: Span,
    },
    RepeatWhile {
        label: Option<String>,
        body: TypedBlock,
        cond: TypedExpr,
        span: Span,
    },
    ForIn {
        label: Option<String>,
        bindings: Vec<String>,
        binding_tys: Vec<Type>,
        iterable: TypedExpr,
        body: TypedBlock,
        span: Span,
    },
    Match {
        label: Option<String>,
        subject: TypedExpr,
        arms: Vec<TypedMatchArm>,
        span: Span,
    },
    Break {
        label: Option<String>,
        span: Span,
    },
    Continue {
        label: Option<String>,
        span: Span,
    },
    Fallthrough(Span),
    Show {
        value: TypedExpr,
        span: Span,
    },
    Return {
        value: Option<TypedExpr>,
        span: Span,
    },
    Expr(TypedExpr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedMatchArm {
    pub patterns: Vec<TypedPattern>,
    pub is_default: bool,
    pub body: TypedBlock,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypedPattern {
    Wildcard,
    Nil,
    Tuple(Vec<TypedPattern>),
    Enum {
        enum_name: String,
        case_name: String,
        tag: usize,
        payload_types: Vec<Type>,
        bindings: Vec<Option<(String, Type)>>,
    },
    Value(TypedExpr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypedExpr {
    pub kind: TypedExprKind,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypedInterpPart {
    Literal(String),
    Expr(TypedExpr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypedExprKind {
    Int(i64),
    Float(f64),
    Char(char),
    Bool(bool),
    String(String),
    Interpolation(Vec<TypedInterpPart>),
    Nil,
    Ident(String),
    FunctionRef(String),
    Closure {
        id: usize,
        captures: Vec<TypedExpr>,
    },
    Tuple(Vec<TypedExpr>),
    ArrayLiteral(Vec<TypedExpr>),
    MapLiteral(Vec<(TypedExpr, TypedExpr)>),
    TupleIndex {
        base: Box<TypedExpr>,
        index: usize,
    },
    Subscript {
        base: Box<TypedExpr>,
        index: Box<TypedExpr>,
    },
    ObjectSubscript {
        base: Box<TypedExpr>,
        container: String,
        index: Box<TypedExpr>,
        is_class: bool,
    },
    Convert(Box<TypedExpr>),
    Count(Box<TypedExpr>),
    Append {
        list: Box<TypedExpr>,
        value: Box<TypedExpr>,
    },
    Unary {
        op: UnaryOp,
        expr: Box<TypedExpr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<TypedExpr>,
        right: Box<TypedExpr>,
    },
    Call {
        callee: String,
        args: Vec<TypedCallArg>,
    },
    CallValue {
        callee: Box<TypedExpr>,
        args: Vec<TypedCallArg>,
    },
    Field {
        base: Box<TypedExpr>,
        struct_name: String,
        field: String,
        index: usize,
        is_class: bool,
    },
    MethodCall {
        base: Box<TypedExpr>,
        struct_name: String,
        method: String,
        args: Vec<TypedCallArg>,
        is_class: bool,
    },
    Construct {
        struct_name: String,
        args: Vec<TypedCallArg>,
    },
    EnumValue {
        enum_name: String,
        case_name: String,
        tag: usize,
        args: Vec<TypedExpr>,
    },
    ConstructClass {
        class_name: String,
        args: Vec<TypedCallArg>,
        class_id: usize,
    },
    OptionalField {
        base: Box<TypedExpr>,
        struct_name: String,
        field: String,
        index: usize,
        is_class: bool,
    },
    OptionalMethodCall {
        base: Box<TypedExpr>,
        struct_name: String,
        method: String,
        args: Vec<TypedCallArg>,
        is_class: bool,
    },
    SuperMethodCall {
        parent: String,
        method: String,
        args: Vec<TypedCallArg>,
    },
    SuperInit {
        parent: String,
        args: Vec<TypedCallArg>,
    },
    IsClass {
        value: Box<TypedExpr>,
        target_name: String,
        target_id: usize,
    },
    CastClass {
        value: Box<TypedExpr>,
        target_name: String,
        target_id: usize,
        mode: CastMode,
    },
    ProtocolBox {
        value: Box<TypedExpr>,
        protocol: String,
        type_name: String,
        is_class: bool,
    },
    ProtocolMethodCall {
        base: Box<TypedExpr>,
        protocol: String,
        slot: usize,
        args: Vec<TypedCallArg>,
    },
    ProtocolPropertyGet {
        base: Box<TypedExpr>,
        protocol: String,
        slot: usize,
        ty: Type,
    },
    Group(Box<TypedExpr>),
    ForceUnwrap(Box<TypedExpr>),
    InjectOptional(Box<TypedExpr>),
    NilCoalesce {
        left: Box<TypedExpr>,
        right: Box<TypedExpr>,
    },
    Range {
        start: Box<TypedExpr>,
        end: Box<TypedExpr>,
        inclusive: bool,
    },
}
