#pragma once
#include "Compiler/ast.hpp"
#include "Compiler/diagnostic.hpp"
#include <map>
#include <optional>
#include <set>
#include <string>
#include <vector>

namespace velo {

struct TypeRef {
    std::string name;
    std::vector<TypeRef> args;
    bool isUnknown() const { return name == "<unknown>"; }
    std::string str() const;
};

bool typeEq(const TypeRef &a, const TypeRef &b);

struct Symbol {
    std::string name;
    TypeRef type;
    bool isConst = false;
    bool isFunc = false;
    bool isParam = false;
    bool isType = false;
    bool isModule = false;
    // for functions
    std::vector<TypeRef> paramTypes;
    TypeRef returnType;
    bool isExport = false;
    std::string module;
    std::string file;
};

struct Scope {
    std::map<std::string, Symbol> symbols;
};

struct ModuleInfo {
    std::string name;
    std::map<std::string, Symbol> exports;
    std::map<std::string, Symbol> members; // all declarations (public and private)
    std::string file;
};

class Sema {
public:
    Sema(DiagnosticEngine &diags);
    void check(const SourceFile &sf);
    void registerModule(const SourceFile &sf);
    // resolve imports across modules
    void resolveImports(SourceFile &sf);

    // for codegen queries
    std::map<std::string, ModuleInfo> modules;
    std::map<std::string, std::map<std::string, StructDecl>> moduleStructs;
    std::map<std::string, std::map<std::string, StructDecl>> moduleAllStructs;

private:
    DiagnosticEngine &diags_;
    std::vector<Scope> scopes_;
    std::map<std::string, Symbol> functions_; // top-level funcs by name (mangled with module)
    std::map<std::string, StructDecl> structs_;
    std::optional<TypeRef> currentReturn_;
    int loopDepth_ = 0;
    std::string currentModule_;
    std::set<std::string> importedModules_;
    const SourceFile *currentFile_ = nullptr;

    void pushScope();
    void popScope();
    void declare(const Symbol &s, const SourceLocation &loc);
    Symbol *lookup(const std::string &name);
    Symbol *lookupLocal(const std::string &name);

    TypeRef resolveType(const TypeNode &tn);
    TypeRef inferExpr(Expr &e);
    void checkStmt(Stmt &s);
    void checkBlock(Block &b);
    void checkFunction(const FunctionDecl &fn);
    void checkStruct(const StructDecl &sd);
    void checkBinding(const BindingStmt &b, bool topLevel);

    bool isNumeric(const TypeRef &t) const;
    bool isBool(const TypeRef &t) const;
    bool isString(const TypeRef &t) const;
    bool isInt(const TypeRef &t) const;
    bool isFloat(const TypeRef &t) const;
    TypeRef builtin(const std::string &n);
    void validateType(const TypeNode &tn);
    bool checkMutablePath(const Expr &e, const SourceLocation &loc);
    bool isTypeKnown(const std::string &n) const;
};

} // namespace velo
