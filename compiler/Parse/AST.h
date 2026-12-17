#pragma once

#include <memory>
#include <string>
#include <vector>

#include "Basic/SourceManager.h"
#include "Lex/Token.h"

namespace velo {

enum class Visibility { Internal, Public, Private };

struct TypeExpr;
using TypeExprPtr = std::unique_ptr<TypeExpr>;

struct TypeExpr {
  enum class Kind { Named, Optional, Array, Dictionary, Tuple, Function, Invalid };
  Kind kind = Kind::Invalid;
  Span span;
  std::string name;
  std::vector<TypeExprPtr> arguments;
  TypeExprPtr returnType;
};

struct Param {
  std::string label;
  std::string name;
  TypeExprPtr type;
};

struct TypeParam {
  std::string name;
  TypeExprPtr constraint;
};

struct Expr;
struct Stmt;
struct Decl;

using ExprPtr = std::unique_ptr<Expr>;
using StmtPtr = std::unique_ptr<Stmt>;
using DeclPtr = std::unique_ptr<Decl>;

struct Expr {
  enum class Kind {
    Integer,
    Float,
    String,
    Char,
    Bool,
    Nil,
    Identifier,
    Self,
    Array,
    Dictionary,
    Tuple,
    Unary,
    Binary,
    Assign,
    Call,
    Member,
    Index,
    Closure,
    Invalid
  };

  explicit Expr(Kind nodeKind) : kind(nodeKind) {}
  virtual ~Expr();

  Kind kind;
  Span span;
};

struct IntegerExpr : Expr {
  IntegerExpr() : Expr(Kind::Integer) {}
  std::string value;
};

struct FloatExpr : Expr {
  FloatExpr() : Expr(Kind::Float) {}
  std::string value;
};

struct StringExpr : Expr {
  StringExpr() : Expr(Kind::String) {}
  std::string value;
};

struct CharExpr : Expr {
  CharExpr() : Expr(Kind::Char) {}
  std::string value;
};

struct BoolExpr : Expr {
  BoolExpr() : Expr(Kind::Bool) {}
  bool value = false;
};

struct NilExpr : Expr {
  NilExpr() : Expr(Kind::Nil) {}
};

struct IdentifierExpr : Expr {
  IdentifierExpr() : Expr(Kind::Identifier) {}
  std::string name;
};

struct SelfExpr : Expr {
  SelfExpr() : Expr(Kind::Self) {}
};

struct ArrayExpr : Expr {
  ArrayExpr() : Expr(Kind::Array) {}
  std::vector<ExprPtr> elements;
};

struct DictExpr : Expr {
  DictExpr() : Expr(Kind::Dictionary) {}
  std::vector<std::pair<ExprPtr, ExprPtr>> entries;
};

struct TupleExpr : Expr {
  TupleExpr() : Expr(Kind::Tuple) {}
  std::vector<ExprPtr> elements;
};

struct UnaryExpr : Expr {
  UnaryExpr() : Expr(Kind::Unary) {}
  TokenKind op = TokenKind::Bang;
  ExprPtr operand;
};

struct BinaryExpr : Expr {
  BinaryExpr() : Expr(Kind::Binary) {}
  TokenKind op = TokenKind::Plus;
  ExprPtr lhs;
  ExprPtr rhs;
};

struct AssignExpr : Expr {
  AssignExpr() : Expr(Kind::Assign) {}
  ExprPtr target;
  ExprPtr value;
};

struct CallArgument {
  std::string label;
  ExprPtr value;
};

struct CallExpr : Expr {
  CallExpr() : Expr(Kind::Call) {}
  ExprPtr callee;
  std::vector<CallArgument> arguments;
};

struct MemberExpr : Expr {
  MemberExpr() : Expr(Kind::Member) {}
  ExprPtr base;
  std::string member;
};

struct IndexExpr : Expr {
  IndexExpr() : Expr(Kind::Index) {}
  ExprPtr base;
  ExprPtr index;
};

struct ClosureExpr : Expr {
  ClosureExpr() : Expr(Kind::Closure) {}
  std::vector<Param> parameters;
  TypeExprPtr returnType;
  StmtPtr body;
};

struct Stmt {
  enum class Kind {
    Block,
    Variable,
    Expression,
    Return,
    If,
    While,
    For,
    Match,
    Break,
    Continue
  };

  explicit Stmt(Kind nodeKind) : kind(nodeKind) {}
  virtual ~Stmt();

  Kind kind;
  Span span;
};

struct BlockStmt : Stmt {
  BlockStmt() : Stmt(Kind::Block) {}
  std::vector<StmtPtr> statements;
};

struct VarStmt : Stmt {
  VarStmt() : Stmt(Kind::Variable) {}
  bool isConst = false;
  std::string name;
  TypeExprPtr type;
  ExprPtr initializer;
};

struct ExprStmt : Stmt {
  ExprStmt() : Stmt(Kind::Expression) {}
  ExprPtr expression;
};

struct ReturnStmt : Stmt {
  ReturnStmt() : Stmt(Kind::Return) {}
  ExprPtr value;
};

struct IfStmt : Stmt {
  IfStmt() : Stmt(Kind::If) {}
  ExprPtr condition;
  StmtPtr thenBranch;
  StmtPtr elseBranch;
};

struct WhileStmt : Stmt {
  WhileStmt() : Stmt(Kind::While) {}
  ExprPtr condition;
  StmtPtr body;
};

struct ForStmt : Stmt {
  ForStmt() : Stmt(Kind::For) {}
  std::string name;
  ExprPtr iterable;
  StmtPtr body;
};

struct MatchArm {
  std::string caseName;
  std::vector<std::string> bindings;
  StmtPtr body;
};

struct MatchStmt : Stmt {
  MatchStmt() : Stmt(Kind::Match) {}
  ExprPtr subject;
  std::vector<MatchArm> arms;
};

struct BreakStmt : Stmt {
  BreakStmt() : Stmt(Kind::Break) {}
};

struct ContinueStmt : Stmt {
  ContinueStmt() : Stmt(Kind::Continue) {}
};

struct Decl {
  enum class Kind {
    Module,
    Import,
    Function,
    Init,
    Deinit,
    Struct,
    Class,
    Enum,
    Trait,
    Extend,
    Variable
  };

  explicit Decl(Kind nodeKind) : kind(nodeKind) {}
  virtual ~Decl();

  Kind kind;
  Span span;
  Visibility visibility = Visibility::Internal;
};

struct ModuleDecl : Decl {
  ModuleDecl() : Decl(Kind::Module) {}
  std::string name;
};

struct ImportDecl : Decl {
  ImportDecl() : Decl(Kind::Import) {}
  std::vector<std::string> path;
};

struct FunctionDecl : Decl {
  FunctionDecl() : Decl(Kind::Function) {}
  std::string name;
  std::vector<TypeParam> typeParameters;
  std::vector<Param> parameters;
  TypeExprPtr returnType;
  StmtPtr body;
  bool isOverride = false;
  bool isMutating = false;
};

struct InitDecl : Decl {
  InitDecl() : Decl(Kind::Init) {}
  std::vector<Param> parameters;
  StmtPtr body;
};

struct DeinitDecl : Decl {
  DeinitDecl() : Decl(Kind::Deinit) {}
  StmtPtr body;
};

struct VarDecl : Decl {
  VarDecl() : Decl(Kind::Variable) {}
  bool isConst = false;
  std::string name;
  TypeExprPtr type;
  ExprPtr initializer;
};

struct EnumCase {
  std::string name;
  std::vector<Param> parameters;
};

struct StructDecl : Decl {
  StructDecl() : Decl(Kind::Struct) {}
  std::string name;
  std::vector<TypeParam> typeParameters;
  std::vector<DeclPtr> members;
};

struct ClassDecl : Decl {
  ClassDecl() : Decl(Kind::Class) {}
  std::string name;
  std::vector<TypeParam> typeParameters;
  std::vector<TypeExprPtr> baseTypes;
  std::vector<DeclPtr> members;
};

struct EnumDecl : Decl {
  EnumDecl() : Decl(Kind::Enum) {}
  std::string name;
  std::vector<TypeParam> typeParameters;
  std::vector<EnumCase> cases;
};

struct TraitDecl : Decl {
  TraitDecl() : Decl(Kind::Trait) {}
  std::string name;
  std::vector<TypeParam> typeParameters;
  std::vector<DeclPtr> members;
};

struct ExtendDecl : Decl {
  ExtendDecl() : Decl(Kind::Extend) {}
  TypeExprPtr target;
  std::vector<DeclPtr> members;
};

struct TranslationUnit {
  std::unique_ptr<ModuleDecl> module;
  std::vector<std::unique_ptr<ImportDecl>> imports;
  std::vector<DeclPtr> declarations;
};

}  // namespace velo
