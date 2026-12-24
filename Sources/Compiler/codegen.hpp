#pragma once
#include "Compiler/ast.hpp"
#include "Compiler/sema.hpp"
#include <string>
#include <deque>
#include <map>
#include <set>
#include <sstream>
#include <vector>

namespace velo {

struct CodegenOptions {
    std::string targetTriple = "x86_64-pc-linux-gnu";
    bool isLibrary = false;
    bool isTestRunner = false;
    std::string moduleName;
    std::string entryPoint;
};

class Codegen {
public:
    Codegen(const std::vector<const SourceFile*> &files, DiagnosticEngine &diags, const CodegenOptions &opts);
    std::string emitLLVM();

private:
    const std::vector<const SourceFile*> &files_;
    DiagnosticEngine &diags_;
    CodegenOptions opts_;
    std::ostringstream out_;
    int tmp_ = 0;
    int label_ = 0;
    int strId_ = 0;
    std::map<std::string, std::string> stringGlobals_;
    std::vector<std::pair<std::string,std::string>> stringPool_;

    std::string llvmType(const TypeRef &t);
    std::string llvmTypeName(const TypeRef &t);
    bool isValueType(const TypeRef &t) const;

    struct VarInfo { std::string ptr; TypeRef type; bool isConst=false; };
    std::vector<std::map<std::string, VarInfo>> scopes_;
    std::map<std::string, const StructDecl*> structs_;      // module$name
    std::map<const StructDecl*, std::string> structModule_;  // decl -> module
    std::map<std::string, std::map<std::string, const FunctionDecl*>> moduleFuncs_;
    std::map<std::string, std::map<std::string, const StructDecl*>> moduleStructs_;
    struct GlobalInfo { std::string symbol; std::string initializer; TypeRef type; };
    std::map<std::string, std::map<std::string, GlobalInfo>> moduleGlobals_;
    std::map<std::string, std::vector<const SourceFile*>> moduleFiles_;
    std::vector<std::string> moduleOrder_;
    TypeBindings typeBindings_;
    struct Callable {
        const FunctionDecl *declaration;
        const SourceFile *file;
        const std::vector<std::string> *typeParameters;
    };
    struct Specialization { Callable callable; TypeBindings types; std::string symbol; size_t depth; };
    std::map<std::pair<std::string, std::string>, Callable> callables_;
    std::deque<Specialization> specializations_;
    std::set<std::string> specializationSymbols_;
    size_t specializationDepth_ = 0;

    TypeRef expectedType_;
    bool hasExpected_ = false;
    TypeRef currentReturn_;
    std::string currentModule_;
    const SourceFile *currentFile_ = nullptr;

    void pushScope();
    void popScope();
    void declareVar(const std::string &name, const VarInfo &v);
    VarInfo *lookupVar(const std::string &name);

    std::string newTmp();
    std::string newLabel(const std::string &base);
    std::string emitStringConst(const std::string &val);
    std::string emitCStr(const std::string &val);
    void emitLocationArgs(const SourceLocation &loc, std::string &fileVal, std::string &lineVal, std::string &colVal);
    std::string emitPanicCall(const std::string &kind, const std::string &msg, const SourceLocation &loc, const std::string &extraI64 = "");

    void collectStrings(const Expr &e);
    void collectStringsInBlock(const Block &b);

    void emitRuntimeDecls();
    void emitStringConstants();
    void emitStructTypes();
    void emitStructHelpers(const std::string &module, const StructDecl &sd);
    void emitFunction(const FunctionDecl &fn, const SourceFile &sf, const std::string &symbol = {},
                      bool specialized = false);
    bool externalFile(const SourceFile &file) const;
    void declareFunction(const FunctionDecl &fn, const std::string &symbol);
    std::string callSymbol(const ResolvedCall &call);
    void emitSpecializations();
    void emitTestFunction(const TestDecl &td, const SourceFile &sf, int idx, const std::string &sym);
    void emitGlobalInitializers();
    void emitGlobalInitializer(const SourceFile &file, const BindingStmt &binding, const GlobalInfo &global);
    void emitMain();

    struct RVal { std::string val; TypeRef type; };
    RVal emitGlobalLoad(const GlobalInfo &global);
    RVal emitExpr(const Expr &e);
    RVal emitCall(const ExprCall &c, const SourceLocation &loc);
    RVal emitBinary(const ExprBinary &b, const SourceLocation &loc);
    RVal emitUnary(const ExprUnary &u, const SourceLocation &loc);
    RVal emitArith(const std::string &op, RVal l, RVal r, const SourceLocation &loc);
    RVal emitCompare(const std::string &op, RVal l, RVal r, const SourceLocation &loc);
    RVal emitClone(RVal v, const TypeRef &t);
    RVal emitBox(RVal v, const TypeRef &t);
    RVal emitUnbox(const std::string &raw, const TypeRef &t);
    RVal emitAggregate(const TypeRef &type, size_t variant, const std::vector<ExprPtr> &elements,
                       const std::vector<TypeRef> &elementTypes);
    void emitMatchPattern(const MatchPattern &pattern, const RVal &value, const std::string &failure);
    std::string emitBoxed(const std::string &raw, const TypeRef &t);

    void emitStmt(const Stmt &s);
    void emitBlock(const Block &b);
    void emitAssignment(const Expr &lhs, const std::string &op, const Expr &rhs, const SourceLocation &loc);

    TypeRef inferType(const Expr &e);
    TypeRef resolveTypeNode(const TypeNode &tn);
    const StructDecl* findStruct(const std::string &name);
    std::string structKeyFor(const StructDecl *sd) const;
    std::string cloneSymbol(const StructDecl *sd) const;
    std::string equalSymbol(const StructDecl *sd) const;
    const FunctionDecl* findFunction(const std::string &module, const std::string &name);
    std::string funcSymbol(const std::string &module, const std::string &name) const;
    std::string globalSymbol(const std::string &module, const std::string &name) const;

    std::vector<std::string> loopBreakStack_;
    std::vector<std::string> loopContStack_;
};

} // namespace velo
