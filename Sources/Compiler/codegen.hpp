#pragma once
#include "Compiler/ast.hpp"
#include "Compiler/sema.hpp"
#include <string>
#include <map>
#include <set>
#include <sstream>

namespace velo {

struct CodegenOptions {
    std::string targetTriple = "x86_64-pc-linux-gnu";
    bool isLibrary = false;
    std::string moduleName;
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
    std::map<std::string, std::string> stringGlobals_; // value -> global name
    std::vector<std::pair<std::string,std::string>> stringPool_; // name, value

    // type mapping helpers
    std::string llvmType(const TypeRef &t);
    std::string llvmTypeName(const TypeRef &t); // for mangling
    bool isValueType(const TypeRef &t) const;
    std::string boxFunc(const TypeRef &t) const;
    std::string unboxFunc(const TypeRef &t) const;

    struct VarInfo { std::string ptr; TypeRef type; bool isConst=false; };
    std::vector<std::map<std::string, VarInfo>> scopes_;
    std::map<std::string, const FunctionDecl*> funcs_;
    std::map<std::string, const StructDecl*> structs_;
    std::map<std::string, TypeRef> funcReturnTypes_;
    std::map<std::string, std::vector<TypeRef>> funcParamTypes_;

    // sema info built locally
    std::map<std::string, Symbol> globalSyms_;

    void pushScope();
    void popScope();
    void declareVar(const std::string &name, const VarInfo &v);
    VarInfo *lookupVar(const std::string &name);

    std::string newTmp();
    std::string newLabel(const std::string &base);

    std::string emitStringConst(const std::string &val);
    void collectStrings(const Expr &e);
    void collectStringsInBlock(const Block &b);

    void emitRuntimeDecls();
    void emitGlobals();
    std::string mangle(const std::string &module, const std::string &name);
    std::string funcSymbol(const std::string &module, const std::string &name, const SourceFile *sf);

    // expression emission: returns llvm value name and sets type
    struct RVal { std::string val; TypeRef type; };
    RVal emitExpr(const Expr &e);
    RVal emitCall(const ExprCall &c, const SourceLocation &loc);
    RVal emitBinary(const ExprBinary &b, const SourceLocation &loc);
    RVal emitUnary(const ExprUnary &u, const SourceLocation &loc);

    void emitStmt(const Stmt &s);
    void emitBlock(const Block &b);

    void emitFunction(const FunctionDecl &fn, const SourceFile &sf);
    void emitTest(const TestDecl &td, const SourceFile &sf, int idx);

    // helpers
    TypeRef inferType(const Expr &e); // lightweight type inference for codegen
    TypeRef resolveTypeNode(const TypeNode &tn);
    TypeRef typeOfName(const std::string &name);
    const StructDecl* findStruct(const std::string &name);

    std::string currentModule_;
    std::map<std::string, const SourceFile*> moduleFiles_;
    // for imported module symbol resolution
    std::map<std::string, std::map<std::string, const FunctionDecl*>> moduleFuncs_;
    std::map<std::string, std::map<std::string, const StructDecl*>> moduleStructs_;
    std::map<std::string, std::map<std::string, TypeRef>> moduleGlobals_;
    std::map<std::string, std::map<std::string, std::string>> moduleGlobalSyms_; // module->name->llvm global

    std::vector<std::string> loopBreakStack_;
    std::vector<std::string> loopContStack_;
};

} // namespace velo
