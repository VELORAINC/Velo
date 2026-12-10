//! Typed HIR: the only representation accepted by the LLVM backend.
//!
//! The semantic analyzer resolves names, types, and protocol witnesses and
//! produces these nodes. Keeping the typed tree in its own crate makes the
//! boundary between analysis and code generation explicit.

use velo_ast::{BinaryOp, CastMode, Storage, Type, UnaryOp};
use velo_span::Span;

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
    pub c_layout: bool,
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
    pub storage: Storage,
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
    pub c_export: bool,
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
        storage: Storage,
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
    AssignmentIndex,
    NullPointer,
    PointerCast(Box<TypedExpr>),
    PointerLoad(Box<TypedExpr>),
    PointerStore {
        pointer: Box<TypedExpr>,
        value: Box<TypedExpr>,
    },
    PointerOffset {
        pointer: Box<TypedExpr>,
        offset: Box<TypedExpr>,
        subtract: bool,
    },
    Int(i64),
    Float(f64),
    Char(char),
    Bool(bool),
    String(String),
    Interpolation(Vec<TypedInterpPart>),
    Nil,
    Ident(String),
    FunctionRef(String),
    CFunctionRef(String),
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
    StringCall {
        method: String,
        args: Vec<TypedExpr>,
    },
    ListRemoveAt {
        list: Box<TypedExpr>,
        index: Box<TypedExpr>,
    },
    ListInsertAt {
        list: Box<TypedExpr>,
        index: Box<TypedExpr>,
        value: Box<TypedExpr>,
    },
    ListIndexOf {
        list: Box<TypedExpr>,
        value: Box<TypedExpr>,
    },
    ListContains {
        list: Box<TypedExpr>,
        value: Box<TypedExpr>,
    },
    ListSort {
        list: Box<TypedExpr>,
    },
    ListReverse {
        list: Box<TypedExpr>,
    },
    MapRemove {
        map: Box<TypedExpr>,
        key: Box<TypedExpr>,
    },
    MapContains {
        map: Box<TypedExpr>,
        key: Box<TypedExpr>,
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
    TryPropagate(Box<TypedExpr>),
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
