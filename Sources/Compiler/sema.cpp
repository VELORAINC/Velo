#include "Compiler/sema.hpp"
#include <sstream>
#include <cassert>
#include <cmath>
#include <limits>
#include <functional>

namespace velo {

std::string TypeRef::str() const {
    if (args.empty()) return name;
    std::string s = name + "[";
    for (size_t i = 0; i < args.size(); i++) { if (i) s += ", "; s += args[i].str(); }
    s += "]";
    return s;
}

bool typeEq(const TypeRef &a, const TypeRef &b) {
    if (a.name != b.name) return false;
    if (a.args.size() != b.args.size()) return false;
    for (size_t i = 0; i < a.args.size(); i++) if (!typeEq(a.args[i], b.args[i])) return false;
    return true;
}

Sema::Sema(DiagnosticEngine &diags) : diags_(diags) {}

void Sema::pushScope() { scopes_.push_back({}); }
void Sema::popScope() { if (!scopes_.empty()) scopes_.pop_back(); }

void Sema::declare(const Symbol &s, const SourceLocation &loc) {
    if (scopes_.empty()) pushScope();
    auto &cur = scopes_.back().symbols;
    if (cur.count(s.name)) {
        diags_.error("E0300", "Redeclaration of '" + s.name + "'", loc);
        return;
    }
    cur[s.name] = s;
}

Symbol *Sema::lookup(const std::string &name) {
    for (auto it = scopes_.rbegin(); it != scopes_.rend(); ++it) {
        auto f = it->symbols.find(name);
        if (f != it->symbols.end()) return &f->second;
    }
    return nullptr;
}
Symbol *Sema::lookupLocal(const std::string &name) {
    if (scopes_.empty()) return nullptr;
    auto &cur = scopes_.back().symbols;
    auto f = cur.find(name);
    if (f != cur.end()) return &f->second;
    return nullptr;
}

TypeRef Sema::builtin(const std::string &n) { return TypeRef{n, {}}; }

bool Sema::isNumeric(const TypeRef &t) const { return t.name == "Int" || t.name == "Float"; }
bool Sema::isBool(const TypeRef &t) const { return t.name == "Bool"; }
bool Sema::isString(const TypeRef &t) const { return t.name == "String"; }
bool Sema::isInt(const TypeRef &t) const { return t.name == "Int"; }
bool Sema::isFloat(const TypeRef &t) const { return t.name == "Float"; }

static bool isBuiltinTypeName(const std::string &n) {
    return n == "Int" || n == "Float" || n == "Bool" || n == "String" || n == "Char" || n == "Void"
        || n == "List" || n == "Map" || n == "Option" || n == "Result";
}

TypeRef Sema::resolveType(const TypeNode &tn) {
    TypeRef t;
    t.name = tn.name;
    for (auto &a : tn.args) t.args.push_back(resolveType(a));
    // basic validation
    if (t.name == "List") {
        if (t.args.size() != 1) diags_.error("E0301", "List expects 1 type argument", tn.loc);
    } else if (t.name == "Map") {
        if (t.args.size() != 2) diags_.error("E0301", "Map expects 2 type arguments", tn.loc);
    } else if (t.name == "Option") {
        if (t.args.size() != 1) diags_.error("E0301", "Option expects 1 type argument", tn.loc);
    } else if (t.name == "Result") {
        if (t.args.size() != 2) diags_.error("E0301", "Result expects 2 type arguments", tn.loc);
    } else if (isBuiltinTypeName(t.name)) {
        if (!t.args.empty()) diags_.error("E0301", t.name + " does not take type arguments", tn.loc);
    } else {
        // user struct or unknown
        if (!structs_.count(t.name)) {
            // may be declared later? but we do two passes
            // allow unknown for now; checked in second pass
        }
    }
    return t;
}

void Sema::registerModule(const SourceFile &sf) {
    ModuleInfo mi;
    mi.name = sf.moduleName;
    mi.file = sf.path;
    // register functions/structs/bindings as exports
    for (auto &fn : sf.functions) {
        if (fn.isExport) {
            Symbol s; s.name = fn.name; s.isFunc = true; s.isExport = true; s.module = sf.moduleName;
            for (auto &p : fn.params) s.paramTypes.push_back(resolveType(p.type));
            if (fn.returnType) s.returnType = resolveType(*fn.returnType); else s.returnType = builtin("Void");
            mi.exports[fn.name] = s;
        }
    }
    for (auto &sd : sf.structs) {
        if (sd.isExport) {
            Symbol s; s.name = sd.name; s.isType = true; s.isExport = true; s.module = sf.moduleName; s.type = builtin(sd.name);
            mi.exports[sd.name] = s;
        }
    }
    for (auto &b : sf.bindings) {
        if (b.isExport) {
            Symbol s; s.name = b.name; s.isConst = b.isConst; s.isExport = true; s.module = sf.moduleName;
            // type resolved later
            mi.exports[b.name] = s;
        }
    }
    // also register non-exported for same-module visibility
    // but exports map is for cross-module; we keep module-level in separate place
    modules[sf.moduleName] = mi;
}

void Sema::resolveImports(SourceFile &sf) {
    // handled during check by preloading imported module exports into scope
}

void Sema::check(const SourceFile &sf) {
    currentFile_ = &sf;
    currentModule_ = sf.moduleName;
    importedModules_.clear();
    scopes_.clear();
    structs_.clear();
    pushScope(); // module scope

    // collect struct defs in this file
    for (auto &sd : sf.structs) {
        if (structs_.count(sd.name)) {
            diags_.error("E0302", "Duplicate struct '" + sd.name + "'", sd.loc);
        }
        structs_[sd.name] = sd;
        Symbol s; s.name = sd.name; s.isType = true; s.type = builtin(sd.name); s.module = currentModule_; s.isExport = sd.isExport;
        declare(s, sd.loc);
    }

    // preload builtin namespaces (Console, Process, Core, CoreText etc) as module symbols
    // We model module namespaces as symbols with isModule=true
    auto addModuleSym = [&](const std::string &name){
        Symbol s; s.name = name; s.isModule = true; s.type = builtin("<module>");
        declare(s, {});
    };
    // built-in modules are always available as names if imported - but "import" makes them accessible.
    // Also Core is a module name.

    // Handle imports
    std::set<std::string> seenImports;
    for (auto &imp : sf.imports) {
        if (seenImports.count(imp.name)) {
            diags_.error("E0303", "Duplicate import '" + imp.name + "'", imp.loc);
            continue;
        }
        seenImports.insert(imp.name);
        importedModules_.insert(imp.name);

        // built-in std modules
        if (imp.name == "Core" || imp.name == "CoreText" || imp.name == "CoreCollections" ||
            imp.name == "CoreFileSystem" || imp.name == "CoreMath" || imp.name == "CoreErrors" ||
            imp.name == "CoreTesting") {
            addModuleSym(imp.name);
            continue;
        }
        // PackageTool is only in Package.vl - treat as special
        if (imp.name == "PackageTool") {
            addModuleSym(imp.name);
            continue;
        }
        // user modules from same package or dependencies
        auto it = modules.find(imp.name);
        if (it == modules.end()) {
            // maybe a module in same compilation (registered later) - allow, will be resolved
            addModuleSym(imp.name);
            continue;
        }
        // import exports into scope
        for (auto &kv : it->second.exports) {
            Symbol s = kv.second;
            // make it accessible as Module.name via module symbol, and also we need name resolution
            // spec: import CoreText; then CoreText.Trim(...) so module symbol is enough
        }
        addModuleSym(imp.name);
    }

    // register top-level functions (forward declarations)
    for (auto &fn : sf.functions) {
        Symbol s; s.name = fn.name; s.isFunc = true; s.isExport = fn.isExport; s.module = currentModule_;
        for (auto &p : fn.params) s.paramTypes.push_back(resolveType(p.type));
        if (fn.returnType) s.returnType = resolveType(*fn.returnType); else s.returnType = builtin("Void");
        s.type = s.returnType;
        declare(s, fn.loc);
    }

    // check struct fields
    for (auto &sd : sf.structs) checkStruct(sd);

    // top-level bindings
    for (auto &b : sf.bindings) checkBinding(b, true);

    // check functions
    for (auto &fn : sf.functions) checkFunction(fn);

    // tests: only in test context, but we still typecheck them
    for (auto &t : sf.tests) {
        pushScope();
        // tests have no params
        std::optional<TypeRef> prevRet = currentReturn_;
        currentReturn_ = builtin("Void");
        checkBlock(*t.body);
        currentReturn_ = prevRet;
        popScope();
    }

    popScope();
}

void Sema::checkStruct(const StructDecl &sd) {
    std::set<std::string> seen;
    for (auto &f : sd.fields) {
        if (seen.count(f.name)) diags_.error("E0304", "Duplicate field '" + f.name + "' in struct '" + sd.name + "'", f.loc);
        seen.insert(f.name);
        resolveType(f.type);
    }
}

void Sema::checkBinding(const BindingStmt &b, bool topLevel) {
    TypeRef initT = inferExpr(*b.init);
    TypeRef declT = initT;
    if (b.type) {
        declT = resolveType(*b.type);
        if (!initT.isUnknown() && !declT.isUnknown() && !typeEq(initT, declT)) {
            // allow empty list/map literal typed by context: initT may be List[<unknown>] / Map[<unknown>,<unknown>]
            bool ok = false;
            if (initT.name == "List" && declT.name == "List" && initT.args.size() == 1 && initT.args[0].isUnknown()) ok = true;
            if (initT.name == "Map" && declT.name == "Map" && initT.args.size() == 2 && initT.args[0].isUnknown() && initT.args[1].isUnknown()) ok = true;
            if (!ok) {
                diags_.error("E0305", "Type mismatch: expected '" + declT.str() + "' but got '" + initT.str() + "'", b.init->loc);
            }
        }
    } else {
        if (initT.name == "List" && initT.args.size() == 1 && initT.args[0].isUnknown()) {
            diags_.error("E0306", "Empty list literal requires an explicit type", b.init->loc);
        }
        if (initT.name == "Map" && initT.args.size() == 2 && initT.args[0].isUnknown()) {
            diags_.error("E0306", "Empty map literal requires an explicit type", b.init->loc);
        }
        declT = initT;
    }
    Symbol s; s.name = b.name; s.type = declT; s.isConst = b.isConst; s.module = currentModule_; s.isExport = b.isExport;
    if (topLevel) {
        // already in module scope; declare if not exists
        if (lookupLocal(b.name) && lookupLocal(b.name)->isFunc) {
            // function with same name exists - redecl
            diags_.error("E0300", "Redeclaration of '" + b.name + "'", b.init->loc);
        } else {
            // replace placeholder? just declare
            // but we didn't predeclare bindings; declare now
            // avoid dup
            if (lookupLocal(b.name)) diags_.error("E0300", "Redeclaration of '" + b.name + "'", b.init->loc);
            else scopes_.back().symbols[b.name] = s;
        }
    } else {
        declare(s, b.init->loc);
    }
}

void Sema::checkFunction(const FunctionDecl &fn) {
    pushScope();
    std::set<std::string> seen;
    for (auto &p : fn.params) {
        if (seen.count(p.name)) diags_.error("E0304", "Duplicate parameter '" + p.name + "'", p.loc);
        seen.insert(p.name);
        Symbol s; s.name = p.name; s.type = resolveType(p.type); s.isConst = false; s.isParam = true;
        declare(s, p.loc);
    }
    TypeRef ret = fn.returnType ? resolveType(*fn.returnType) : builtin("Void");
    auto prevRet = currentReturn_;
    currentReturn_ = ret;
    checkBlock(*fn.body);
    // simple check: non-void function must have return on all paths? We do a basic check
    if (ret.name != "Void") {
        // conservative: require at least one return
        bool hasReturn = false;
        std::function<void(const Block&)> scan = [&](const Block &bl){
            for (auto &st : bl.statements) {
                if (std::holds_alternative<ReturnStmt>(st->node)) hasReturn = true;
                if (auto *ifs = std::get_if<IfStmt>(&st->node)) {
                    scan(*ifs->ifBranch.block);
                    for (auto &e : ifs->elifs) scan(*e.block);
                    if (ifs->elseBlock) scan(*(*ifs->elseBlock));
                }
                if (auto *ws = std::get_if<WhileStmt>(&st->node)) scan(*ws->body);
                if (auto *fs = std::get_if<ForStmt>(&st->node)) scan(*fs->body);
            }
        };
        scan(*fn.body);
        if (!hasReturn) {
            diags_.error("E0307", "Function '" + fn.name + "' may not return a value on all paths", fn.loc);
        }
    }
    currentReturn_ = prevRet;
    popScope();
}

void Sema::checkBlock(Block &b) {
    pushScope();
    for (auto &s : b.statements) checkStmt(*s);
    popScope();
}

static bool isAssignableExpr(const Expr &e) {
    if (std::holds_alternative<ExprName>(e.node)) return true;
    if (std::holds_alternative<ExprIndex>(e.node)) return true;
    if (auto *m = std::get_if<ExprMember>(&e.node)) {
        // member access assignable if object is assignable (field)
        return true;
    }
    return false;
}

static std::string rootName(const Expr &e) {
    if (auto *n = std::get_if<ExprName>(&e.node)) return n->name;
    if (auto *m = std::get_if<ExprMember>(&e.node)) return rootName(*m->object);
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) return rootName(*ix->object);
    return "";
}

void Sema::checkStmt(Stmt &s) {
    if (auto *b = std::get_if<BindingStmt>(&s.node)) {
        // local binding
        TypeRef initT = inferExpr(*b->init);
        TypeRef declT = initT;
        if (b->type) {
            declT = resolveType(*b->type);
            bool ok = false;
            if (initT.name == "List" && declT.name == "List" && initT.args.size()==1 && initT.args[0].isUnknown()) ok = true;
            if (initT.name == "Map" && declT.name == "Map" && initT.args.size()==2 && initT.args[0].isUnknown() && initT.args[1].isUnknown()) ok = true;
            if (!ok && !initT.isUnknown() && !declT.isUnknown() && !typeEq(initT, declT)) {
                diags_.error("E0305", "Type mismatch: expected '" + declT.str() + "' but got '" + initT.str() + "'", b->init->loc);
            }
        } else {
            if (initT.name == "List" && initT.args.size()==1 && initT.args[0].isUnknown()) {
                diags_.error("E0306", "Empty list literal requires an explicit type", b->init->loc);
            }
            if (initT.name == "Map" && initT.args.size()==2 && initT.args[0].isUnknown()) {
                diags_.error("E0306", "Empty map literal requires an explicit type", b->init->loc);
            }
            declT = initT;
        }
        Symbol sym; sym.name=b->name; sym.type=declT; sym.isConst=b->isConst; sym.module=currentModule_;
        declare(sym, s.loc);
        return;
    }
    if (auto *r = std::get_if<ReturnStmt>(&s.node)) {
        if (!currentReturn_) return;
        if (r->value) {
            TypeRef vt = inferExpr(*(*r->value));
            if (currentReturn_->name == "Void") {
                diags_.error("E0308", "Void function cannot return a value", s.loc);
            } else if (!vt.isUnknown() && !typeEq(vt, *currentReturn_)) {
                // allow None for Option
                diags_.error("E0308", "Return type mismatch: expected '" + currentReturn_->str() + "' but got '" + vt.str() + "'", s.loc);
            }
        } else {
            if (currentReturn_->name != "Void") {
                diags_.error("E0308", "Missing return value for function returning '" + currentReturn_->str() + "'", s.loc);
            }
        }
        return;
    }
    if (std::holds_alternative<BreakStmt>(s.node) || std::holds_alternative<ContinueStmt>(s.node)) {
        if (loopDepth_ <= 0) diags_.error("E0309", "Break/continue outside of loop", s.loc);
        return;
    }
    if (auto *es = std::get_if<ExprStmt>(&s.node)) {
        TypeRef lt = inferExpr(*es->expr);
        if (es->assignOp) {
            // assignment
            if (!isAssignableExpr(*es->expr)) {
                diags_.error("E0310", "Left side of assignment is not assignable", es->expr->loc);
            }
            // check constness
            if (auto *nm = std::get_if<ExprName>(&es->expr->node)) {
                Symbol *sym = lookup(nm->name);
                if (sym && (sym->isConst || (sym->isParam))) {
                    // params are immutable bindings in Velo? spec doesn't say mutable params; treat as immutable
                    if (sym->isConst) diags_.error("E0311", "Cannot assign to const '" + nm->name + "'", es->expr->loc);
                    else diags_.error("E0311", "Cannot assign to parameter '" + nm->name + "'", es->expr->loc);
                }
            }
            if (auto *mem = std::get_if<ExprMember>(&es->expr->node)) {
                // check field mutability
                TypeRef ot = inferExpr(*mem->object);
                if (auto *sd = structs_.count(ot.name) ? &structs_[ot.name] : nullptr) {
                    for (auto &f : sd->fields) {
                        if (f.name == mem->member && f.isConst) {
                            diags_.error("E0311", "Cannot assign to const field '" + mem->member + "'", es->expr->loc);
                        }
                    }
                }
                // also root must not be const binding
                std::string rn = rootName(*mem->object);
                if (!rn.empty()) {
                    Symbol *sym = lookup(rn);
                    if (sym && sym->isConst) diags_.error("E0311", "Cannot modify field of const '" + rn + "'", es->expr->loc);
                    if (sym && sym->isParam) diags_.error("E0311", "Cannot modify field of parameter '" + rn + "'", es->expr->loc);
                }
            }
            if (auto *ix = std::get_if<ExprIndex>(&es->expr->node)) {
                std::string rn = rootName(*ix->object);
                if (!rn.empty()) {
                    Symbol *sym = lookup(rn);
                    if (sym && sym->isConst) diags_.error("E0311", "Cannot modify const '" + rn + "'", es->expr->loc);
                    if (sym && sym->isParam) diags_.error("E0311", "Cannot modify parameter '" + rn + "'", es->expr->loc);
                }
            }
            TypeRef rt = inferExpr(*(*es->rhs));
            if (*es->assignOp == "=") {
                if (!lt.isUnknown() && !rt.isUnknown() && !typeEq(lt, rt)) {
                    bool ok = false;
                    if (lt.name=="List" && rt.name=="List" && rt.args.size()==1 && rt.args[0].isUnknown()) ok=true;
                    if (lt.name=="Map" && rt.name=="Map" && rt.args.size()==2 && rt.args[0].isUnknown()) ok=true;
                    if (!ok) diags_.error("E0305", "Type mismatch in assignment: '" + lt.str() + "' vs '" + rt.str() + "'", s.loc);
                }
            } else {
                // compound assignment
                if (lt.name != "Int" && lt.name != "Float") {
                    // allow string +=? spec only lists numeric compound ops
                    diags_.error("E0312", "Compound assignment requires numeric type", s.loc);
                } else if (!typeEq(lt, rt) && !rt.isUnknown()) {
                    diags_.error("E0305", "Type mismatch in compound assignment: '" + lt.str() + "' vs '" + rt.str() + "'", s.loc);
                }
                if (*es->assignOp == "%=" && lt.name != "Int") {
                    diags_.error("E0312", "Operator '%=' requires Int operands", s.loc);
                }
            }
        } else {
            // plain expression statement - allowed (calls etc)
        }
        return;
    }
    if (auto *ifs = std::get_if<IfStmt>(&s.node)) {
        auto checkBranch = [&](IfBranch &br){
            if (br.isLet) {
                TypeRef ct = inferExpr(*br.condition);
                // determine binding type
                TypeRef bindType = builtin("<unknown>");
                if (br.pattern.kind == "Some") {
                    if (ct.name == "Option" && ct.args.size()==1) bindType = ct.args[0];
                    else if (!ct.isUnknown()) diags_.error("E0313", "Pattern 'Some' requires an Option value", br.condition->loc);
                } else if (br.pattern.kind == "Ok") {
                    if (ct.name == "Result" && ct.args.size()==2) bindType = ct.args[0];
                    else if (!ct.isUnknown()) diags_.error("E0313", "Pattern 'Ok' requires a Result value", br.condition->loc);
                } else if (br.pattern.kind == "Err") {
                    if (ct.name == "Result" && ct.args.size()==2) bindType = ct.args[1];
                    else if (!ct.isUnknown()) diags_.error("E0313", "Pattern 'Err' requires a Result value", br.condition->loc);
                } else if (br.pattern.kind == "None") {
                    if (ct.name != "Option" && !ct.isUnknown()) diags_.error("E0313", "Pattern 'None' requires an Option value", br.condition->loc);
                }
                pushScope();
                if (br.pattern.kind != "None") {
                    Symbol s; s.name = br.pattern.bindingName; s.type = bindType; s.isConst = true; // let binding immutable
                    declare(s, br.pattern.loc);
                }
                for (auto &st : br.block->statements) checkStmt(*st);
                popScope();
            } else {
                TypeRef ct = inferExpr(*br.condition);
                if (!ct.isUnknown() && ct.name != "Bool") diags_.error("E0314", "If condition must be Bool", br.condition->loc);
                checkBlock(*br.block);
            }
        };
        checkBranch(ifs->ifBranch);
        for (auto &e : ifs->elifs) checkBranch(e);
        if (ifs->elseBlock) checkBlock(*(*ifs->elseBlock));
        return;
    }
    if (auto *ws = std::get_if<WhileStmt>(&s.node)) {
        TypeRef ct = inferExpr(*ws->condition);
        if (!ct.isUnknown() && ct.name != "Bool") diags_.error("E0314", "While condition must be Bool", ws->condition->loc);
        loopDepth_++;
        checkBlock(*ws->body);
        loopDepth_--;
        return;
    }
    if (auto *fs = std::get_if<ForStmt>(&s.node)) {
        TypeRef it = inferExpr(*fs->iterable);
        TypeRef elem = builtin("<unknown>");
        if (it.name == "List" && it.args.size()==1) elem = it.args[0];
        else if (!it.isUnknown()) diags_.error("E0315", "For loop requires a List iterable", fs->iterable->loc);
        loopDepth_++;
        pushScope();
        Symbol s2; s2.name = fs->varName; s2.type = elem; s2.isConst = true;
        declare(s2, fs->varLoc);
        for (auto &st : fs->body->statements) checkStmt(*st);
        popScope();
        loopDepth_--;
        return;
    }
}

static bool isIntLiteralExpr(const Expr &e, std::string &out) {
    if (auto *il = std::get_if<ExprIntLit>(&e.node)) { out = il->text; return true; }
    if (auto *g = std::get_if<ExprGroup>(&e.node)) return isIntLiteralExpr(*g->inner, out);
    return false;
}

static bool parseI64(const std::string &s, int64_t &out) {
    // decimal only
    if (s.empty()) return false;
    // manual parse to detect overflow
    __int128 val = 0;
    for (char c : s) {
        if (c < '0' || c > '9') return false;
        val = val * 10 + (c - '0');
        if (val > (__int128)9223372036854775807ULL + 1) return false; // allow magnitude for min
    }
    if (val > (__int128)9223372036854775807ULL) {
        // could be min magnitude when negated
        out = (int64_t)val; // will be used in neg context
        return true;
    }
    out = (int64_t)val;
    return true;
}

TypeRef Sema::inferExpr(Expr &e) {
    if (auto *il = std::get_if<ExprIntLit>(&e.node)) {
        int64_t v = 0;
        // validate range
        __int128 val = 0;
        bool ok = true;
        for (char c : il->text) { if (c<'0'||c>'9'){ok=false;break;} val = val*10 + (c-'0'); if (val > (__int128)9223372036854775807ULL) { ok=false; break; } }
        (void)v;
        if (!ok) diags_.error("E0316", "Integer literal out of range for Int", e.loc);
        return builtin("Int");
    }
    if (std::holds_alternative<ExprFloatLit>(e.node)) return builtin("Float");
    if (auto *sl = std::get_if<ExprStringLit>(&e.node)) {
        // check interpolations exist
        if (sl->hasInterp) {
            for (auto &name : sl->interpNames) {
                Symbol *sym = lookup(name);
                if (!sym) diags_.error("E0317", "Unknown identifier in string interpolation: '" + name + "'", e.loc);
            }
        }
        return builtin("String");
    }
    if (std::holds_alternative<ExprCharLit>(e.node)) return builtin("Char");
    if (std::holds_alternative<ExprBoolLit>(e.node)) return builtin("Bool");
    if (std::holds_alternative<ExprNoneLit>(e.node)) {
        // None type is Option[<unknown>] context-dependent; represent as Option[<unknown>]
        return TypeRef{"Option", {builtin("<unknown>")}};
    }
    if (auto *nm = std::get_if<ExprName>(&e.node)) {
        Symbol *sym = lookup(nm->name);
        if (!sym) {
            // could be a module name used as value? no
            diags_.error("E0318", "Unknown identifier '" + nm->name + "'", e.loc);
            return builtin("<unknown>");
        }
        if (sym->isModule) return TypeRef{"<module>", {}};
        if (sym->isFunc) return sym->returnType.name.empty() ? builtin("Void") : sym->returnType;
        return sym->type;
    }
    if (auto *un = std::get_if<ExprUnary>(&e.node)) {
        TypeRef ot = inferExpr(*un->operand);
        if (un->op == "not") {
            if (!ot.isUnknown() && ot.name != "Bool") diags_.error("E0319", "'not' requires Bool", e.loc);
            return builtin("Bool");
        }
        if (un->op == "-") {
            // special case: -9223372036854775808
            if (auto *il = std::get_if<ExprIntLit>(&un->operand->node)) {
                // check min int
                std::string txt = il->text;
                if (txt == "9223372036854775808") {
                    return builtin("Int");
                }
                __int128 val = 0;
                for (char c : txt) val = val*10 + (c-'0');
                if (val > (__int128)9223372036854775807ULL) diags_.error("E0316", "Integer literal out of range for Int", e.loc);
                return builtin("Int");
            }
            if (!ot.isUnknown() && ot.name != "Int" && ot.name != "Float") diags_.error("E0319", "Unary '-' requires numeric type", e.loc);
            return ot;
        }
        return builtin("<unknown>");
    }
    if (auto *bin = std::get_if<ExprBinary>(&e.node)) {
        // short-circuit logical
        TypeRef lt = inferExpr(*bin->left);
        TypeRef rt = inferExpr(*bin->right);
        const std::string &op = bin->op;
        if (op == "and" || op == "or") {
            if (!lt.isUnknown() && lt.name != "Bool") diags_.error("E0320", "Logical operator requires Bool operands", bin->left->loc);
            if (!rt.isUnknown() && rt.name != "Bool") diags_.error("E0320", "Logical operator requires Bool operands", bin->right->loc);
            return builtin("Bool");
        }
        if (op == "==" || op == "!=") {
            if (!lt.isUnknown() && !rt.isUnknown() && !typeEq(lt, rt)) {
                // allow comparing None with Option
                bool ok = false;
                if (lt.name=="Option" && rt.name=="Option") {
                    if (lt.args.size()==1 && rt.args.size()==1 && (lt.args[0].isUnknown() || rt.args[0].isUnknown() || typeEq(lt.args[0], rt.args[0]))) ok = true;
                }
                if (!ok) diags_.error("E0321", "Cannot compare '" + lt.str() + "' with '" + rt.str() + "'", e.loc);
            }
            return builtin("Bool");
        }
        if (op == "<" || op == "<=" || op == ">" || op == ">=") {
            if (!lt.isUnknown() && !rt.isUnknown()) {
                if (!isNumeric(lt) || !isNumeric(rt) || !typeEq(lt, rt)) {
                    diags_.error("E0322", "Comparison requires operands of the same numeric type", e.loc);
                }
            }
            return builtin("Bool");
        }
        if (op == "+" || op == "-" || op == "*" || op == "/" || op == "%") {
            if (!lt.isUnknown() && !rt.isUnknown()) {
                if (op == "%") {
                    if (lt.name != "Int" || rt.name != "Int") diags_.error("E0323", "Operator '%' requires Int operands", e.loc);
                } else {
                    if (!isNumeric(lt) || !isNumeric(rt) || !typeEq(lt, rt)) {
                        diags_.error("E0323", "Arithmetic requires operands of the same numeric type", e.loc);
                    }
                }
            }
            return lt.isUnknown() ? rt : lt;
        }
        return builtin("<unknown>");
    }
    if (auto *call = std::get_if<ExprCall>(&e.node)) {
        // resolve callee
        // cases: name(), module.func(), expr()
        if (auto *nm = std::get_if<ExprName>(&call->callee->node)) {
            Symbol *sym = lookup(nm->name);
            if (!sym) { diags_.error("E0318", "Unknown function '" + nm->name + "'", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
            if (!sym->isFunc) { diags_.error("E0324", "'" + nm->name + "' is not a function", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
            if (call->args.size() != sym->paramTypes.size()) {
                diags_.error("E0325", "Function '" + nm->name + "' expects " + std::to_string(sym->paramTypes.size()) + " arguments, got " + std::to_string(call->args.size()), e.loc);
            }
            for (size_t i=0;i<call->args.size() && i<sym->paramTypes.size();i++) {
                TypeRef at = inferExpr(*call->args[i]);
                if (!at.isUnknown() && !sym->paramTypes[i].isUnknown() && !typeEq(at, sym->paramTypes[i])) {
                    // allow empty collection literal
                    bool ok=false;
                    if (sym->paramTypes[i].name=="List" && at.name=="List" && at.args.size()==1 && at.args[0].isUnknown()) ok=true;
                    if (sym->paramTypes[i].name=="Map" && at.name=="Map" && at.args.size()==2 && at.args[0].isUnknown()) ok=true;
                    if (sym->paramTypes[i].name=="Option" && at.name=="Option" && at.args.size()==1 && at.args[0].isUnknown()) ok=true;
                    if (!ok) diags_.error("E0305", "Argument " + std::to_string(i+1) + " of '" + nm->name + "' expects '" + sym->paramTypes[i].str() + "' but got '" + at.str() + "'", call->args[i]->loc);
                }
            }
            for (size_t i=sym->paramTypes.size(); i<call->args.size(); i++) inferExpr(*call->args[i]);
            return sym->returnType.name.empty() ? builtin("Void") : sym->returnType;
        }
        if (auto *mem = std::get_if<ExprMember>(&call->callee->node)) {
            // module function call like Core.ToInt(...) or Console.WriteLine(...) or CoreText.Trim(...)
            if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
                std::string mod = mn->name;
                std::string fnm = mem->member;
                // handle built-ins
                auto checkArgs = [&](const std::vector<TypeRef>& params, const TypeRef& ret)->TypeRef{
                    if (call->args.size() != params.size()) {
                        diags_.error("E0325", mod + "." + fnm + " expects " + std::to_string(params.size()) + " arguments, got " + std::to_string(call->args.size()), e.loc);
                    }
                    for (size_t i=0;i<call->args.size() && i<params.size();i++) {
                        TypeRef at = inferExpr(*call->args[i]);
                        // special: Core.ToString accepts several types
                        if (mod=="Core" && fnm=="ToString" && i==0) {
                            if (!(at.name=="Int"||at.name=="Float"||at.name=="Bool"||at.name=="Char"||at.name=="String"||at.isUnknown()))
                                diags_.error("E0305", "Core.ToString expects Int, Float, Bool, Char, or String", call->args[i]->loc);
                            continue;
                        }
                        if (mod=="CoreMath" && fnm=="Abs" && i==0) {
                            if (!(at.name=="Int"||at.name=="Float"||at.isUnknown()))
                                diags_.error("E0305", "CoreMath.Abs expects Int or Float", call->args[i]->loc);
                            continue;
                        }
                        if (!at.isUnknown() && !params[i].isUnknown() && !typeEq(at, params[i])) {
                            bool ok=false;
                            if (params[i].name=="List" && at.name=="List" && at.args.size()==1 && at.args[0].isUnknown()) ok=true;
                            if (params[i].name=="Map" && at.name=="Map" && at.args.size()==2 && at.args[0].isUnknown()) ok=true;
                            if (!ok) diags_.error("E0305", "Argument " + std::to_string(i+1) + " of '" + mod + "." + fnm + "' expects '" + params[i].str() + "' but got '" + at.str() + "'", call->args[i]->loc);
                        }
                    }
                    for (size_t i=params.size(); i<call->args.size(); i++) inferExpr(*call->args[i]);
                    return ret;
                };

                // Core
                if (mod == "Core" && fnm == "ToFloat") return checkArgs({builtin("Int")}, builtin("Float"));
                if (mod == "Core" && fnm == "ToInt") return checkArgs({builtin("Float")}, TypeRef{"Result",{builtin("Int"), builtin("ConversionError")}});
                if (mod == "Core" && fnm == "ToString") {
                    // one arg, multiple accepted types
                    if (call->args.size()!=1) diags_.error("E0325", "Core.ToString expects 1 argument", e.loc);
                    if (call->args.size()>=1) {
                        TypeRef at = inferExpr(*call->args[0]);
                        if (!(at.name=="Int"||at.name=="Float"||at.name=="Bool"||at.name=="Char"||at.name=="String"||at.isUnknown()))
                            diags_.error("E0305", "Core.ToString expects Int, Float, Bool, Char, or String", call->args[0]->loc);
                    }
                    return builtin("String");
                }
                // Console/Process are namespaces exported by Core - but accessed as Console.X
                if (mod == "Console" && fnm == "WriteLine") return checkArgs({builtin("String")}, TypeRef{"Result",{builtin("Void"), builtin("IOError")}});
                if (mod == "Console" && fnm == "Write") return checkArgs({builtin("String")}, TypeRef{"Result",{builtin("Void"), builtin("IOError")}});
                if (mod == "Console" && fnm == "ReadLine") return checkArgs({}, TypeRef{"Result",{TypeRef{"Option",{builtin("String")}}, builtin("IOError")}});
                if (mod == "Process" && fnm == "Arguments") return checkArgs({}, TypeRef{"List",{builtin("String")}});

                // CoreText
                if (mod == "CoreText" && fnm == "Length") return checkArgs({builtin("String")}, builtin("Int"));
                if (mod == "CoreText" && fnm == "Contains") return checkArgs({builtin("String"), builtin("String")}, builtin("Bool"));
                if (mod == "CoreText" && fnm == "StartsWith") return checkArgs({builtin("String"), builtin("String")}, builtin("Bool"));
                if (mod == "CoreText" && fnm == "EndsWith") return checkArgs({builtin("String"), builtin("String")}, builtin("Bool"));
                if (mod == "CoreText" && fnm == "Trim") return checkArgs({builtin("String")}, builtin("String"));
                if (mod == "CoreText" && fnm == "Split") return checkArgs({builtin("String"), builtin("String")}, TypeRef{"Result",{TypeRef{"List",{builtin("String")}}, builtin("TextError")}});
                if (mod == "CoreText" && fnm == "ParseInt") return checkArgs({builtin("String")}, TypeRef{"Result",{builtin("Int"), builtin("TextError")}});
                if (mod == "CoreText" && fnm == "ParseFloat") return checkArgs({builtin("String")}, TypeRef{"Result",{builtin("Float"), builtin("TextError")}});

                // CoreCollections
                if (mod == "CoreCollections" && (fnm == "Length")) {
                    if (call->args.size()!=1) { diags_.error("E0325", "CoreCollections.Length expects 1 argument", e.loc); return builtin("Int"); }
                    TypeRef at = inferExpr(*call->args[0]);
                    if (!(at.name=="List"||at.name=="Map"||at.isUnknown())) diags_.error("E0305", "CoreCollections.Length expects a List or Map", call->args[0]->loc);
                    return builtin("Int");
                }
                if (mod == "CoreCollections" && fnm == "Append") {
                    if (call->args.size()!=2) { diags_.error("E0325", "CoreCollections.Append expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
                    TypeRef lt = inferExpr(*call->args[0]);
                    TypeRef vt = inferExpr(*call->args[1]);
                    if (lt.name=="List" && lt.args.size()==1 && !vt.isUnknown() && !lt.args[0].isUnknown() && !typeEq(lt.args[0], vt))
                        diags_.error("E0305", "Append value type mismatch", call->args[1]->loc);
                    if (!lt.isUnknown() && lt.name!="List") diags_.error("E0305", "CoreCollections.Append expects a List", call->args[0]->loc);
                    return lt.isUnknown()?TypeRef{"List",{vt}}:lt;
                }
                if (mod == "CoreCollections" && fnm == "RemoveAt") {
                    if (call->args.size()!=2) { diags_.error("E0325", "CoreCollections.RemoveAt expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
                    TypeRef lt = inferExpr(*call->args[0]);
                    TypeRef it = inferExpr(*call->args[1]);
                    if (!lt.isUnknown() && lt.name!="List") diags_.error("E0305", "CoreCollections.RemoveAt expects a List", call->args[0]->loc);
                    if (!it.isUnknown() && it.name!="Int") diags_.error("E0305", "CoreCollections.RemoveAt index must be Int", call->args[1]->loc);
                    return lt;
                }
                if (mod == "CoreCollections" && fnm == "Insert") {
                    if (call->args.size()!=3) { diags_.error("E0325", "CoreCollections.Insert expects 3 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
                    TypeRef mt = inferExpr(*call->args[0]);
                    TypeRef kt = inferExpr(*call->args[1]);
                    TypeRef vt = inferExpr(*call->args[2]);
                    if (mt.name=="Map" && mt.args.size()==2) {
                        if (!kt.isUnknown() && !mt.args[0].isUnknown() && !typeEq(mt.args[0], kt)) diags_.error("E0305", "Map key type mismatch", call->args[1]->loc);
                        if (!vt.isUnknown() && !mt.args[1].isUnknown() && !typeEq(mt.args[1], vt)) diags_.error("E0305", "Map value type mismatch", call->args[2]->loc);
                    } else if (!mt.isUnknown()) diags_.error("E0305", "CoreCollections.Insert expects a Map", call->args[0]->loc);
                    return mt;
                }
                if (mod == "CoreCollections" && fnm == "Remove") {
                    if (call->args.size()!=2) { diags_.error("E0325", "CoreCollections.Remove expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
                    TypeRef mt = inferExpr(*call->args[0]);
                    TypeRef kt = inferExpr(*call->args[1]);
                    if (mt.name=="Map" && mt.args.size()==2) {
                        if (!kt.isUnknown() && !mt.args[0].isUnknown() && !typeEq(mt.args[0], kt)) diags_.error("E0305", "Map key type mismatch", call->args[1]->loc);
                    } else if (!mt.isUnknown()) diags_.error("E0305", "CoreCollections.Remove expects a Map", call->args[0]->loc);
                    return mt;
                }
                if (mod == "CoreCollections" && fnm == "ContainsKey") {
                    if (call->args.size()!=2) { diags_.error("E0325", "CoreCollections.ContainsKey expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("Bool"); }
                    TypeRef mt = inferExpr(*call->args[0]);
                    TypeRef kt = inferExpr(*call->args[1]);
                    if (mt.name=="Map" && mt.args.size()==2) {
                        if (!kt.isUnknown() && !mt.args[0].isUnknown() && !typeEq(mt.args[0], kt)) diags_.error("E0305", "Map key type mismatch", call->args[1]->loc);
                    } else if (!mt.isUnknown()) diags_.error("E0305", "CoreCollections.ContainsKey expects a Map", call->args[0]->loc);
                    return builtin("Bool");
                }

                // CoreFileSystem
                if (mod == "CoreFileSystem" && fnm == "ReadText") return checkArgs({builtin("String")}, TypeRef{"Result",{builtin("String"), builtin("IOError")}});
                if (mod == "CoreFileSystem" && fnm == "WriteText") return checkArgs({builtin("String"), builtin("String")}, TypeRef{"Result",{builtin("Void"), builtin("IOError")}});
                if (mod == "CoreFileSystem" && fnm == "ListDirectory") return checkArgs({builtin("String")}, TypeRef{"Result",{TypeRef{"List",{builtin("String")}}, builtin("IOError")}});
                if (mod == "CoreFileSystem" && fnm == "CreateDirectory") return checkArgs({builtin("String")}, TypeRef{"Result",{builtin("Void"), builtin("IOError")}});

                // CoreMath
                if (mod == "CoreMath" && fnm == "Abs") {
                    if (call->args.size()!=1) { diags_.error("E0325","CoreMath.Abs expects 1 argument", e.loc); return builtin("<unknown>"); }
                    TypeRef at = inferExpr(*call->args[0]);
                    if (!(at.name=="Int"||at.name=="Float"||at.isUnknown())) diags_.error("E0305","CoreMath.Abs expects Int or Float", call->args[0]->loc);
                    return at.isUnknown()?builtin("<unknown>"):at;
                }
                if (mod == "CoreMath" && (fnm == "Min" || fnm == "Max")) {
                    if (call->args.size()!=2) { diags_.error("E0325","CoreMath."+fnm+" expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
                    TypeRef a = inferExpr(*call->args[0]);
                    TypeRef b = inferExpr(*call->args[1]);
                    if (!a.isUnknown() && !b.isUnknown()) {
                        if (!((a.name=="Int"&&b.name=="Int")||(a.name=="Float"&&b.name=="Float")))
                            diags_.error("E0305","CoreMath."+fnm+" expects two Int or two Float values", e.loc);
                    }
                    return a.isUnknown()?b:a;
                }
                if (mod == "CoreMath" && (fnm == "Floor" || fnm == "Ceil" || fnm == "Round")) return checkArgs({builtin("Float")}, builtin("Float"));
                if (mod == "CoreMath" && fnm == "Sqrt") return checkArgs({builtin("Float")}, TypeRef{"Result",{builtin("Float"), builtin("MathError")}});

                // CoreTesting
                if (mod == "CoreTesting" && fnm == "AssertTrue") return checkArgs({builtin("Bool")}, builtin("Void"));
                if (mod == "CoreTesting" && fnm == "AssertFalse") return checkArgs({builtin("Bool")}, builtin("Void"));
                if (mod == "CoreTesting" && fnm == "AssertEqual") {
                    if (call->args.size()!=2) { diags_.error("E0325","CoreTesting.AssertEqual expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("Void"); }
                    TypeRef a = inferExpr(*call->args[0]); TypeRef b = inferExpr(*call->args[1]);
                    if (!a.isUnknown() && !b.isUnknown() && !typeEq(a,b)) diags_.error("E0305","AssertEqual expects values of the same type", e.loc);
                    return builtin("Void");
                }

                // user module function call? mod could be imported module
                auto mit = modules.find(mod);
                if (mit != modules.end()) {
                    auto fit = mit->second.exports.find(fnm);
                    if (fit != mit->second.exports.end() && fit->second.isFunc) {
                        auto &fs = fit->second;
                        if (call->args.size() != fs.paramTypes.size())
                            diags_.error("E0325", mod+"."+fnm+" expects "+std::to_string(fs.paramTypes.size())+" arguments", e.loc);
                        for (size_t i=0;i<call->args.size() && i<fs.paramTypes.size();i++) {
                            TypeRef at = inferExpr(*call->args[i]);
                            if (!at.isUnknown() && !fs.paramTypes[i].isUnknown() && !typeEq(at, fs.paramTypes[i]))
                                diags_.error("E0305","Argument type mismatch for "+mod+"."+fnm, call->args[i]->loc);
                        }
                        for (size_t i=fs.paramTypes.size(); i<call->args.size(); i++) inferExpr(*call->args[i]);
                        return fs.returnType;
                    }
                }

                diags_.error("E0326", "Unknown function '" + mod + "." + fnm + "'", e.loc);
                for (auto &a:call->args) inferExpr(*a);
                return builtin("<unknown>");
            }
        }
        // generic callee
        inferExpr(*call->callee);
        for (auto &a:call->args) inferExpr(*a);
        return builtin("<unknown>");
    }
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) {
        TypeRef ot = inferExpr(*ix->object);
        TypeRef it = inferExpr(*ix->index);
        if (ot.name == "List" && ot.args.size()==1) {
            if (!it.isUnknown() && it.name!="Int") diags_.error("E0327", "List index must be Int", ix->index->loc);
            return ot.args[0];
        }
        if (ot.name == "Map" && ot.args.size()==2) {
            if (!it.isUnknown() && !ot.args[0].isUnknown() && !typeEq(it, ot.args[0])) diags_.error("E0327", "Map key type mismatch", ix->index->loc);
            return TypeRef{"Option", {ot.args[1]}};
        }
        if (!ot.isUnknown()) diags_.error("E0327", "Indexing requires a List or Map", e.loc);
        return builtin("<unknown>");
    }
    if (auto *mem = std::get_if<ExprMember>(&e.node)) {
        // could be module.something or struct field
        if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
            // module constant/namespace? e.g. no built-in constants. could be imported module symbol.
            auto mit = modules.find(mn->name);
            if (mit != modules.end()) {
                auto fit = mit->second.exports.find(mem->member);
                if (fit != mit->second.exports.end()) return fit->second.type;
                // not found in exports
            }
            // if it's a known module symbol but no field
            Symbol *ms = lookup(mn->name);
            if (ms && ms->isModule) {
                // built-in namespace members handled at call-time; as value not supported except maybe not needed
                // but allow unknown
                return builtin("<unknown>");
            }
        }
        TypeRef ot = inferExpr(*mem->object);
        if (ot.name == "<module>") return builtin("<unknown>");
        if (structs_.count(ot.name)) {
            auto &sd = structs_[ot.name];
            for (auto &f : sd.fields) {
                if (f.name == mem->member) return resolveType(f.type);
            }
            diags_.error("E0328", "Struct '" + ot.name + "' has no field '" + mem->member + "'", e.loc);
            return builtin("<unknown>");
        }
        if (!ot.isUnknown()) diags_.error("E0328", "Type '" + ot.str() + "' has no member '" + mem->member + "'", e.loc);
        return builtin("<unknown>");
    }
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) {
        if (!structs_.count(si->name)) {
            // maybe imported type?
            diags_.error("E0329", "Unknown struct '" + si->name + "'", e.loc);
            for (auto &f : si->fields) inferExpr(*f.value);
            return builtin("<unknown>");
        }
        auto &sd = structs_[si->name];
        std::set<std::string> seen;
        for (auto &f : si->fields) {
            if (seen.count(f.name)) diags_.error("E0330", "Duplicate field '" + f.name + "' in initializer", f.loc);
            seen.insert(f.name);
            bool found = false;
            for (auto &sf : sd.fields) {
                if (sf.name == f.name) {
                    found = true;
                    TypeRef ft = resolveType(sf.type);
                    TypeRef vt = inferExpr(*f.value);
                    if (!vt.isUnknown() && !typeEq(ft, vt)) {
                        bool ok=false;
                        if (ft.name=="List" && vt.name=="List" && vt.args.size()==1 && vt.args[0].isUnknown()) ok=true;
                        if (ft.name=="Map" && vt.name=="Map" && vt.args.size()==2 && vt.args[0].isUnknown()) ok=true;
                        if (!ok) diags_.error("E0305", "Field '" + f.name + "' expects '" + ft.str() + "' but got '" + vt.str() + "'", f.value->loc);
                    }
                    break;
                }
            }
            if (!found) diags_.error("E0328", "Struct '" + si->name + "' has no field '" + f.name + "'", f.loc);
        }
        for (auto &sf : sd.fields) {
            if (!seen.count(sf.name)) diags_.error("E0331", "Missing field '" + sf.name + "' in initializer of '" + si->name + "'", e.loc);
        }
        return builtin(si->name);
    }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) {
        if (ll->elements.empty()) return TypeRef{"List", {builtin("<unknown>")}};
        TypeRef first = inferExpr(*ll->elements[0]);
        for (size_t i=1;i<ll->elements.size();i++) {
            TypeRef t = inferExpr(*ll->elements[i]);
            if (!t.isUnknown() && !first.isUnknown() && !typeEq(first, t)) {
                diags_.error("E0305", "List elements must have the same type", ll->elements[i]->loc);
            }
        }
        return TypeRef{"List", {first}};
    }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) {
        if (ml->entries.empty()) return TypeRef{"Map", {builtin("<unknown>"), builtin("<unknown>")}};
        TypeRef kt = inferExpr(*ml->entries[0].key);
        TypeRef vt = inferExpr(*ml->entries[0].value);
        for (size_t i=1;i<ml->entries.size();i++) {
            TypeRef k = inferExpr(*ml->entries[i].key);
            TypeRef v = inferExpr(*ml->entries[i].value);
            if (!k.isUnknown() && !kt.isUnknown() && !typeEq(kt,k)) diags_.error("E0305", "Map key type mismatch", ml->entries[i].key->loc);
            if (!v.isUnknown() && !vt.isUnknown() && !typeEq(vt,v)) diags_.error("E0305", "Map value type mismatch", ml->entries[i].value->loc);
        }
        return TypeRef{"Map", {kt, vt}};
    }
    if (auto *vr = std::get_if<ExprVariant>(&e.node)) {
        TypeRef inner = inferExpr(*vr->value);
        if (vr->variant == "Some") return TypeRef{"Option", {inner}};
        if (vr->variant == "Ok") return TypeRef{"Result", {inner, builtin("<unknown>")}};
        if (vr->variant == "Err") return TypeRef{"Result", {builtin("<unknown>"), inner}};
        return builtin("<unknown>");
    }
    if (auto *gr = std::get_if<ExprGroup>(&e.node)) {
        return inferExpr(*gr->inner);
    }
    return builtin("<unknown>");
}

} // namespace velo
