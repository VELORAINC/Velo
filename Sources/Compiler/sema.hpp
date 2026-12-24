#pragma once
#include "Compiler/ast.hpp"
#include "Compiler/diagnostic.hpp"
#include <map>
#include <optional>
#include <set>
#include <string>
#include <vector>

namespace velo {

bool typeEq(const TypeRef &a, const TypeRef &b);
bool contextualTypeCompatible(const TypeRef &expected, const TypeRef &actual);

struct Symbol {
    std::string name;
    TypeRef type;
    bool isConst = false;
    bool isFunc = false;
    bool isParam = false;
    bool isType = false;
    bool isModule = false;
    bool isProtocol = false;
    // for functions
    std::vector<TypeRef> paramTypes;
    TypeRef returnType;
    bool isExport = false;
    std::string module;
    std::string file;
    const FunctionDecl *function = nullptr;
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
    void registerSignatures(const SourceFile &sf);
    void validateProtocols(const std::vector<SourceFile *> &files);
    void checkGlobal(const SourceFile &file, const BindingStmt &binding);
    // for codegen queries
    std::map<std::string, ModuleInfo> modules;
    std::map<std::string, std::map<std::string, StructDecl>> moduleStructs;
    std::map<std::string, std::map<std::string, StructDecl>> moduleAllStructs;

private:
    DiagnosticEngine &diags_;
    std::vector<Scope> scopes_;
    std::map<std::string, Symbol> functions_; // top-level funcs by name (mangled with module)
    std::map<std::string, StructDecl> structs_;
    std::map<std::string, std::map<std::string, const EnumDecl *>> moduleEnums_;
    std::map<std::string, const EnumDecl *> enums_;
    std::map<std::string, std::string> moduleIdentities_;
    std::set<std::string> moduleNames_;
    std::map<std::string, std::string> internalLibraryTypes_;
    std::map<std::string, const SourceFile *> sourceByPath_;
    std::optional<TypeRef> currentReturn_;
    int loopDepth_ = 0;
    std::string currentModule_;
    std::set<std::string> importedModules_;
    const SourceFile *currentFile_ = nullptr;
    TypeBindings typeBindings_;
    struct MethodSignature { std::vector<TypeRef> parameters; TypeRef result; };
    struct ProtocolInfo {
        const SourceFile *file;
        const ProtocolDecl *declaration;
        std::map<std::string, MethodSignature> requirements{};
        bool valid = true;
    };
    using Constraints = std::map<std::string, const ProtocolInfo *>;
    std::map<std::pair<std::string, std::string>, ProtocolInfo> protocols_;
    std::map<const FunctionDecl *, Constraints> functionConstraints_;
    std::map<std::pair<std::string, std::string>, std::set<const ProtocolInfo *>> conformances_;
    std::map<std::pair<std::string, std::string>, std::set<std::string>> unresolvedConformances_;
    Constraints activeConstraints_;

    void pushScope();
    void popScope();
    void declare(const Symbol &s, const SourceLocation &loc);
    Symbol *lookup(const std::string &name);
    Symbol *lookupLocal(const std::string &name);

    TypeRef resolveType(const TypeNode &tn);
    TypeRef identifyType(TypeRef type, const std::string &module, const SourceFile *scope = nullptr);
    TypeRef inferExpr(Expr &e);
    void checkStmt(Stmt &s);
    void checkBlock(Block &b);
    void checkFunction(const FunctionDecl &fn);
    void checkStruct(const StructDecl &sd);
    void prepareFile(const SourceFile &file, bool reportImports);
    void checkMatch(MatchStmt &statement, const SourceLocation &loc);
    bool checkMatchPattern(MatchPattern &pattern, const TypeRef &type);
    std::vector<std::vector<TypeRef>> patternConstructors(const TypeRef &type);
    std::optional<TypeRef> checkEnumConstruction(Expr &expr, const ExprMember &member,
                                                 std::vector<ExprPtr> *arguments);
    std::optional<TypeRef> checkMethodCall(ExprCall &call, ExprMember &member, const SourceLocation &loc);
    TypeRef checkGenericCall(ExprCall &call, const Symbol &symbol, const SourceLocation &loc);
    const ProtocolInfo *resolveProtocol(const ProtocolRef &reference, const SourceFile &file,
                                        const StructDecl *adopter = nullptr);
    void checkConformances(const SourceFile &file, const StructDecl &structure);
    TypeRef checkProtocolMethod(ExprCall &call, const ExprMember &member, const TypeRef &receiver,
                                const SourceLocation &loc);
    bool satisfiesProtocol(const TypeRef &type, const ProtocolInfo &protocol);
    TypeBindings declareTypeParameters(const std::vector<std::string> &parameters, const SourceLocation &loc,
                                       bool diagnose = true);

    bool isNumeric(const TypeRef &t) const;
    bool isBool(const TypeRef &t) const;
    bool isString(const TypeRef &t) const;
    bool isInt(const TypeRef &t) const;
    bool isFloat(const TypeRef &t) const;
    TypeRef builtin(const std::string &n);
    void validateType(const TypeNode &tn);
    void checkPublicType(const TypeRef &type, const SourceLocation &loc);
    bool checkMutablePath(const Expr &e, const SourceLocation &loc);
    bool isTypeKnown(const std::string &n) const;
};

} // namespace velo
