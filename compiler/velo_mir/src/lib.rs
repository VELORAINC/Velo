//! Velo's mid-level IR.
//!
//! `velo_mir` is the phase between typed HIR and LLVM IR. It owns the control
//! flow graph and will own explicit ARC operations (`retain`, `release`,
//! `weak` loads) so the LLVM backend stays replaceable.
//!
//! The current lowering is intentionally conservative: it records one entry
//! block per function and keeps the typed HIR attached. `velo_codegen_llvm`
//! reads the HIR through [`MirProgram::hir`] while statement-by-statement MIR
//! lowering is filled in.

use velo_ast::Type;
use velo_hir::TypedProgram;
use velo_span::Span;

pub type BlockId = usize;
pub type LocalId = usize;

#[derive(Debug, Clone)]
pub struct MirProgram {
    pub functions: Vec<MirFunction>,
    /// Transitional link to the typed tree. Removed once lowering is complete.
    pub hir: TypedProgram,
}

impl MirProgram {
    pub fn lower(hir: &TypedProgram) -> Self {
        let functions = hir
            .functions
            .iter()
            .map(|f| MirFunction::from_hir(f))
            .collect();
        Self {
            functions,
            hir: hir.clone(),
        }
    }

    pub fn hir(&self) -> &TypedProgram {
        &self.hir
    }
}

#[derive(Debug, Clone)]
pub struct MirFunction {
    pub name: String,
    pub params: Vec<Type>,
    pub ret: Type,
    pub blocks: Vec<BasicBlock>,
    pub entry: BlockId,
    pub span: Span,
}

impl MirFunction {
    fn from_hir(f: &velo_hir::TypedFunction) -> Self {
        let entry = BasicBlock {
            id: 0,
            statements: Vec::new(),
            terminator: Terminator::Return(None),
        };
        Self {
            name: f.name.clone(),
            params: f.params.iter().map(|p| p.ty.clone()).collect(),
            ret: f.return_type.clone(),
            blocks: vec![entry],
            entry: 0,
            span: f.span,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BasicBlock {
    pub id: BlockId,
    pub statements: Vec<Statement>,
    pub terminator: Terminator,
}

#[derive(Debug, Clone)]
pub enum Statement {
    Assign {
        place: Place,
        value: Rvalue,
        span: Span,
    },
    /// Explicit ARC bookkeeping. The LLVM backend will translate these into
    /// runtime calls once the ownership pass lands.
    Arc {
        op: ArcOp,
        place: Place,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArcOp {
    Retain,
    Release,
    LoadWeak,
    StoreWeak,
    LoadUnowned,
}

#[derive(Debug, Clone)]
pub enum Terminator {
    Goto(BlockId),
    Branch {
        cond: Operand,
        then_block: BlockId,
        else_block: BlockId,
    },
    Switch {
        value: Operand,
        cases: Vec<(i64, BlockId)>,
        default: BlockId,
    },
    Return(Option<Operand>),
    Unreachable,
}

#[derive(Debug, Clone)]
pub enum Operand {
    Copy(Place),
    Const(Constant),
    Function(String),
    /// A value produced by a nested rvalue.
    Value(Box<Rvalue>),
}

#[derive(Debug, Clone)]
pub enum Constant {
    Int(i64),
    Float(f64),
    Bool(bool),
    Char(char),
    String(String),
    Nil,
}

#[derive(Debug, Clone)]
pub enum Rvalue {
    Use(Operand),
    Binary {
        op: velo_ast::BinaryOp,
        left: Operand,
        right: Operand,
    },
    Unary {
        op: velo_ast::UnaryOp,
        value: Operand,
    },
    Call {
        callee: String,
        args: Vec<Operand>,
    },
    Aggregate(Vec<Operand>),
}

#[derive(Debug, Clone)]
pub enum Place {
    Local(LocalId),
    Field { base: Box<Place>, index: usize },
    Deref(Box<Place>),
    Index { base: Box<Place>, index: Box<Operand> },
}
