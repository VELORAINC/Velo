#pragma once
#include "Compiler/diagnostic.hpp"
#include <memory>
#include <optional>
#include <string>
#include <variant>
#include <vector>

namespace velo {

struct TypeNode {
    std::string name;
    std::vector<TypeNode> args;
    SourceLocation loc;
    bool isVoid() const { return name == "Void" && args.empty(); }
};

struct Expr;
struct Stmt;
struct Block;

using ExprPtr = std::unique_ptr<Expr>;
using StmtPtr = std::unique_ptr<Stmt>;
using BlockPtr = std::unique_ptr<Block>;

struct ExprIntLit { std::string text; };
struct ExprFloatLit { std::string text; };
struct ExprStringLit { std::string raw; std::string value; /* has interpolations */ std::vector<std::string> parts; std::vector<std::string> interpNames; std::vector<size_t> interpPositions; bool hasInterp = false; };
struct ExprCharLit { std::string value; };
struct ExprBoolLit { bool value = false; };
struct ExprNoneLit {};

struct ExprName { std::string name; };
struct ExprUnary { std::string op; ExprPtr operand; }; // "not" or "-"
struct ExprBinary { std::string op; ExprPtr left; ExprPtr right; };
struct ExprCall { ExprPtr callee; std::vector<ExprPtr> args; };
struct ExprIndex { ExprPtr object; ExprPtr index; };
struct ExprMember { ExprPtr object; std::string member; };
struct FieldInit { std::string name; ExprPtr value; SourceLocation loc; };
struct ExprStructInit { std::string name; std::vector<FieldInit> fields; };
struct ExprListLit { std::vector<ExprPtr> elements; };
struct MapEntry { ExprPtr key; ExprPtr value; };
struct ExprMapLit { std::vector<MapEntry> entries; };
struct ExprVariant { std::string variant; // Some/Ok/Err
                     ExprPtr value; };
struct ExprGroup { ExprPtr inner; };

struct Expr {
    SourceLocation loc;
    std::variant<ExprIntLit, ExprFloatLit, ExprStringLit, ExprCharLit, ExprBoolLit, ExprNoneLit,
                 ExprName, ExprUnary, ExprBinary, ExprCall, ExprIndex, ExprMember,
                 ExprStructInit, ExprListLit, ExprMapLit, ExprVariant, ExprGroup>
        node;
};

struct BindingStmt {
    bool isExport = false;
    bool isConst = false;
    std::string name;
    std::optional<TypeNode> type;
    ExprPtr init;
    SourceLocation loc;
};

struct ReturnStmt { std::optional<ExprPtr> value; };
struct BreakStmt {};
struct ContinueStmt {};
struct ExprStmt { ExprPtr expr; std::optional<std::string> assignOp; std::optional<ExprPtr> rhs; };

struct Pattern {
    std::string kind; // Some, Ok, Err, None
    std::string bindingName; // empty for None
    SourceLocation loc;
};

struct IfBranch {
    // condition is either pattern+expr (let) or just expr
    bool isLet = false;
    Pattern pattern;
    ExprPtr condition;
    BlockPtr block;
};

struct IfStmt {
    IfBranch ifBranch;
    std::vector<IfBranch> elifs;
    std::optional<BlockPtr> elseBlock;
};

struct WhileStmt { ExprPtr condition; BlockPtr body; };
struct ForStmt { std::string varName; ExprPtr iterable; BlockPtr body; SourceLocation varLoc; };

struct Block { std::vector<StmtPtr> statements; SourceLocation loc; };

struct Stmt {
    SourceLocation loc;
    std::variant<BindingStmt, ReturnStmt, BreakStmt, ContinueStmt, ExprStmt, IfStmt, WhileStmt, ForStmt> node;
};

struct Param { std::string name; TypeNode type; SourceLocation loc; };

struct FunctionDecl {
    bool isExport = false;
    std::string name;
    std::vector<Param> params;
    std::optional<TypeNode> returnType; // absent = Void
    BlockPtr body;
    SourceLocation loc;
};

struct FieldDecl {
    bool isConst = false;
    std::string name;
    TypeNode type;
    SourceLocation loc;
};

struct StructDecl {
    bool isExport = false;
    std::string name;
    std::vector<FieldDecl> fields;
    SourceLocation loc;
};

struct TestDecl {
    std::string name;
    BlockPtr body;
    SourceLocation loc;
};

struct ImportDecl { std::string name; SourceLocation loc; };

struct SourceFile {
    std::string moduleName;
    SourceLocation moduleLoc;
    std::vector<ImportDecl> imports;
    std::vector<FunctionDecl> functions;
    std::vector<StructDecl> structs;
    std::vector<BindingStmt> bindings; // top-level var/const
    std::vector<TestDecl> tests;
    std::string path;
};

} // namespace velo
