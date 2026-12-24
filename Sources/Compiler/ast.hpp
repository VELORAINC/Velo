#pragma once
#include "Compiler/diagnostic.hpp"
#include <memory>
#include <map>
#include <optional>
#include <string>
#include <variant>
#include <vector>

namespace velo {

struct TypeRef {
    std::string name;
    std::vector<TypeRef> args;
    std::string identity{};
    bool isUnknown() const { return name == "<unknown>"; }
    std::string str() const;
};

struct TypeNode {
    std::string name;
    std::vector<TypeNode> args;
    SourceLocation loc;
    bool isVoid() const { return name == "Void" && args.empty(); }
};

using TypeBindings = std::map<std::string, TypeRef>;
TypeRef typeFromNode(const TypeNode &node, const TypeBindings &bindings = {});
TypeRef substituteType(const TypeRef &type, const TypeBindings &bindings);
TypeBindings bindTypeArguments(const std::vector<std::string> &parameters, const std::vector<TypeRef> &arguments);
bool containsTypeParameter(const TypeRef &type);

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
struct ResolvedCall {
    std::string module;
    std::string name;
    std::vector<TypeRef> parameters;
    TypeRef result;
    bool hasReceiver = false;
    std::vector<TypeRef> typeArguments;
    bool protocolRequirement = false;
};
struct ExprCall {
    ExprPtr callee;
    std::vector<ExprPtr> args;
    std::optional<ResolvedCall> resolved;
    std::vector<TypeNode> typeArguments;
};
struct ExprIndex { ExprPtr object; ExprPtr index; };
struct ExprMember { ExprPtr object; std::string member; };
struct FieldInit { std::string name; ExprPtr value; SourceLocation loc; };
struct ExprStructInit { std::string name; std::vector<FieldInit> fields; std::vector<TypeNode> typeArguments; };
struct ExprListLit { std::vector<ExprPtr> elements; };
struct MapEntry { ExprPtr key; ExprPtr value; };
struct ExprMapLit { std::vector<MapEntry> entries; };
struct ExprVariant { std::string variant; // Some/Ok/Err
                     ExprPtr value; };
struct ExprGroup { ExprPtr inner; };
struct ExprTuple { std::vector<ExprPtr> elements; };

struct EnumConstruction {
    TypeRef type;
    size_t variant;
    std::vector<TypeRef> parameters;
};

struct Expr {
    SourceLocation loc;
    std::variant<ExprIntLit, ExprFloatLit, ExprStringLit, ExprCharLit, ExprBoolLit, ExprNoneLit,
                 ExprName, ExprUnary, ExprBinary, ExprCall, ExprIndex, ExprMember,
                 ExprStructInit, ExprListLit, ExprMapLit, ExprVariant, ExprGroup, ExprTuple>
        node;
    std::optional<EnumConstruction> enumConstruction;
};

struct BindingStmt {
    bool isExport = false;
    bool isConst = false;
    std::string name;
    std::optional<TypeNode> type;
    ExprPtr init;
    SourceLocation loc;
    mutable std::optional<TypeRef> checkedType{};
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

struct MatchPattern {
    enum class Kind { Binding, Wildcard, Tuple, Variant };
    Kind kind = Kind::Wildcard;
    SourceLocation loc;
    std::string qualifier;
    std::string name;
    std::vector<MatchPattern> children;
    TypeRef type;
    size_t constructor = 0;
};

struct MatchArm { MatchPattern pattern; BlockPtr body; };
struct MatchStmt { ExprPtr value; std::vector<MatchArm> arms; };

struct Block { std::vector<StmtPtr> statements; SourceLocation loc; };

struct Stmt {
    SourceLocation loc;
    std::variant<BindingStmt, ReturnStmt, BreakStmt, ContinueStmt, ExprStmt, IfStmt, WhileStmt, ForStmt, MatchStmt> node;
};

struct Param { std::string name; TypeNode type; SourceLocation loc; };
struct ProtocolRef { std::string name; SourceLocation loc; };
struct ProtocolConstraint { std::string parameter; ProtocolRef protocol; };
struct MethodRequirement {
    std::string name;
    std::vector<Param> params;
    std::optional<TypeNode> returnType;
    SourceLocation loc;
};
struct ProtocolDecl {
    bool isExport = false;
    std::string name;
    std::vector<MethodRequirement> requirements;
    SourceLocation loc;
};

struct FunctionDecl {
    bool isExport = false;
    std::string name;
    std::vector<Param> params;
    std::optional<TypeNode> returnType; // absent = Void
    BlockPtr body;
    SourceLocation loc;
    std::vector<std::string> typeParameters;
    std::vector<ProtocolConstraint> constraints;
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
    std::vector<std::shared_ptr<FunctionDecl>> methods;
    std::vector<std::string> typeParameters;
    std::vector<ProtocolRef> conformances;
};

struct EnumCase { std::string name; std::vector<TypeNode> parameters; SourceLocation loc; };
struct EnumDecl { bool isExport; std::string name; std::vector<EnumCase> cases; SourceLocation loc; };

struct TestDecl {
    std::string name;
    BlockPtr body;
    SourceLocation loc;
};

struct ImportDecl {
    std::string name;
    SourceLocation loc;
    std::string target{};
};

struct SourceFile {
    std::string moduleName;
    SourceLocation moduleLoc;
    std::vector<ImportDecl> imports;
    std::vector<FunctionDecl> functions;
    std::vector<StructDecl> structs;
    std::vector<EnumDecl> enums;
    std::vector<ProtocolDecl> protocols;
    std::vector<BindingStmt> bindings; // top-level var/const
    std::vector<TestDecl> tests;
    std::string path;
    std::string packageName;
    std::string packageVersion;
    std::string nativeArchive;
    bool isDependency = false;
    bool isTest = false;
    bool isPublicLibraryModule = false;
    std::string packageOrigin;
    std::string moduleKey;

    const std::string &moduleId() const { return moduleKey.empty() ? moduleName : moduleKey; }
    const std::string &importId(const std::string &name) const {
        for (const auto &import : imports) {
            if (import.name == name && !import.target.empty()) return import.target;
        }
        return name;
    }
};

} // namespace velo
