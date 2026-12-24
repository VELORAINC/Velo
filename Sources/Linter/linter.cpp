#include "Linter/linter.hpp"
#include <cctype>
#include <set>
#include <functional>

namespace velo {

static bool isPascalCase(const std::string &s) {
    if (s.empty()) return false;
    if (!isupper((unsigned char)s[0])) return false;
    // must not contain underscores (except maybe not allowed) and should be alnum
    for (char c: s) { if (!(isalnum((unsigned char)c))) return false; }
    return true;
}

static void collectType(const TypeNode &type, std::set<std::string> &names) {
    names.insert(type.name);
    for (const auto &arg : type.args) collectType(arg, names);
}

static void collectNamesExpr(const Expr &e, std::set<std::string> &names) {
    if (auto *n = std::get_if<ExprName>(&e.node)) names.insert(n->name);
    else if (auto *u = std::get_if<ExprUnary>(&e.node)) collectNamesExpr(*u->operand, names);
    else if (auto *b = std::get_if<ExprBinary>(&e.node)) { collectNamesExpr(*b->left,names); collectNamesExpr(*b->right,names); }
    else if (auto *c = std::get_if<ExprCall>(&e.node)) {
        collectNamesExpr(*c->callee, names);
        if (auto *name = std::get_if<ExprName>(&c->callee->node)) names.insert(name->name + "()");
        for (const auto &argument : c->args) collectNamesExpr(*argument, names);
        for (const auto &type : c->typeArguments) collectType(type, names);
    }
    else if (auto *ix = std::get_if<ExprIndex>(&e.node)) { collectNamesExpr(*ix->object,names); collectNamesExpr(*ix->index,names); }
    else if (auto *m = std::get_if<ExprMember>(&e.node)) {
        if (auto *name = std::get_if<ExprName>(&m->object->node)) names.insert(name->name + ".");
        collectNamesExpr(*m->object,names);
    }
    else if (auto *si = std::get_if<ExprStructInit>(&e.node)) {
        names.insert(si->name);
        for (const auto &field : si->fields) collectNamesExpr(*field.value, names);
        for (const auto &type : si->typeArguments) collectType(type, names);
    }
    else if (auto *tuple = std::get_if<ExprTuple>(&e.node)) {
        for (const auto &element : tuple->elements) collectNamesExpr(*element, names);
    }
    else if (auto *ll = std::get_if<ExprListLit>(&e.node)) { for(auto &el:ll->elements) collectNamesExpr(*el,names); }
    else if (auto *ml = std::get_if<ExprMapLit>(&e.node)) { for(auto &en:ml->entries){ collectNamesExpr(*en.key,names); collectNamesExpr(*en.value,names);} }
    else if (auto *v = std::get_if<ExprVariant>(&e.node)) collectNamesExpr(*v->value, names);
    else if (auto *g = std::get_if<ExprGroup>(&e.node)) collectNamesExpr(*g->inner, names);
    else if (auto *s = std::get_if<ExprStringLit>(&e.node)) { for (auto &n : s->interpNames) names.insert(n); }
}

static void collectPatternTypes(const MatchPattern &pattern, std::set<std::string> &names) {
    if (!pattern.qualifier.empty()) names.insert(pattern.qualifier);
    for (const auto &child : pattern.children) collectPatternTypes(child, names);
}

static void collectNamesBlock(const Block &b, std::set<std::string> &names) {
    std::function<void(const Stmt&)> walk = [&](const Stmt &s){
        if (auto *bs = std::get_if<BindingStmt>(&s.node)) {
            if (bs->type) collectType(*bs->type, names);
            collectNamesExpr(*bs->init, names);
        }
        else if (auto *rs = std::get_if<ReturnStmt>(&s.node)) { if (rs->value) collectNamesExpr(*(*rs->value), names); }
        else if (auto *es = std::get_if<ExprStmt>(&s.node)) { collectNamesExpr(*es->expr,names); if(es->rhs) collectNamesExpr(*(*es->rhs),names); }
        else if (auto *ifs = std::get_if<IfStmt>(&s.node)) {
            auto wb=[&](const IfBranch &br){ if(br.condition) collectNamesExpr(*br.condition,names); collectNamesBlock(*br.block,names); };
            wb(ifs->ifBranch); for(auto&e:ifs->elifs) wb(e); if(ifs->elseBlock) collectNamesBlock(*(*ifs->elseBlock),names);
        } else if (auto *ws = std::get_if<WhileStmt>(&s.node)) { collectNamesExpr(*ws->condition,names); collectNamesBlock(*ws->body,names); }
        else if (auto *fs = std::get_if<ForStmt>(&s.node)) { collectNamesExpr(*fs->iterable,names); collectNamesBlock(*fs->body,names); }
        else if (auto *match = std::get_if<MatchStmt>(&s.node)) {
            collectNamesExpr(*match->value, names);
            for (const auto &arm : match->arms) {
                collectPatternTypes(arm.pattern, names);
                collectNamesBlock(*arm.body, names);
            }
        }
    };
    for (auto &st : b.statements) walk(*st);
}

void lintSourceFile(const SourceFile &sf, const std::vector<SourceFile> &project, DiagnosticEngine &diags) {
    // PascalCase checks
    auto checkName = [&](const std::string &name, const SourceLocation &loc, const std::string &kind){
        if (name.empty()) return;
        if (!isPascalCase(name)) {
            diags.warning("W0001", kind + " '" + name + "' should use PascalCase", loc,
                          "Rename to a PascalCase identifier (e.g. 'MyName').");
        }
    };

    checkName(sf.moduleName, sf.moduleLoc, "Module");
    auto checkFunction = [&](const FunctionDecl &fn) {
        checkName(fn.name, fn.loc, "Function");
        for (auto &p : fn.params) checkName(p.name, p.loc, "Parameter");
        for (const auto &type : fn.typeParameters) checkName(type, fn.loc, "Type parameter");
    };
    for (const auto &fn : sf.functions) checkFunction(fn);
    for (auto &s : sf.structs) {
        checkName(s.name, s.loc, "Struct");
        for (auto &f : s.fields) checkName(f.name, f.loc, "Field");
        for (const auto &type : s.typeParameters) checkName(type, s.loc, "Type parameter");
        for (const auto &method : s.methods) checkFunction(*method);
    }
    for (const auto &enumeration : sf.enums) {
        checkName(enumeration.name, enumeration.loc, "Enumeration");
        for (const auto &variant : enumeration.cases) checkName(variant.name, variant.loc, "Variant");
    }
    for (const auto &protocol : sf.protocols) {
        checkName(protocol.name, protocol.loc, "Protocol");
        for (const auto &requirement : protocol.requirements) {
            checkName(requirement.name, requirement.loc, "Method requirement");
            for (const auto &parameter : requirement.params) checkName(parameter.name, parameter.loc, "Parameter");
        }
    }
    for (auto &b : sf.bindings) {
        // top-level binding: allow PascalCase names (spec shows PascalCase)
        checkName(b.name, b.loc, "Binding");
    }

    // Apply the naming rule to local bindings as well, not only declarations at
    // module scope.  Walk nested blocks so a declaration cannot evade linting
    // merely because it is inside an if/loop.
    std::function<void(const MatchPattern &)> checkPattern = [&](const MatchPattern &pattern) {
        if (pattern.kind == MatchPattern::Kind::Binding) checkName(pattern.name, pattern.loc, "Binding");
        for (const auto &child : pattern.children) checkPattern(child);
    };
    std::function<void(const Block&)> checkLocals = [&](const Block &block) {
        for (auto &st : block.statements) {
            if (auto *bs = std::get_if<BindingStmt>(&st->node)) {
                checkName(bs->name, bs->loc, "Binding");
            } else if (auto *ifs = std::get_if<IfStmt>(&st->node)) {
                auto checkBranch = [&](const IfBranch &br) {
                    if (br.isLet) checkName(br.pattern.bindingName, br.pattern.loc, "Binding");
                    checkLocals(*br.block);
                };
                checkBranch(ifs->ifBranch);
                for (auto &br : ifs->elifs) checkBranch(br);
                if (ifs->elseBlock) checkLocals(*(*ifs->elseBlock));
            } else if (auto *ws = std::get_if<WhileStmt>(&st->node)) {
                checkLocals(*ws->body);
            } else if (auto *fs = std::get_if<ForStmt>(&st->node)) {
                checkName(fs->varName, fs->varLoc, "Binding");
                checkLocals(*fs->body);
            } else if (auto *match = std::get_if<MatchStmt>(&st->node)) {
                for (const auto &arm : match->arms) {
                    checkPattern(arm.pattern);
                    checkLocals(*arm.body);
                }
            }
        }
    };
    for (auto &fn : sf.functions) checkLocals(*fn.body);
    for (const auto &structure : sf.structs) {
        for (const auto &method : structure.methods) checkLocals(*method->body);
    }
    for (auto &t : sf.tests) checkLocals(*t.body);

    // collect used names for unused import detection
    std::set<std::string> used;
    for (auto &b : sf.bindings) {
        if (b.type) collectType(*b.type, used);
        collectNamesExpr(*b.init, used);
    }
    for (auto &t : sf.tests) collectNamesBlock(*t.body, used);
    // also types/struct inits reference names; collect from function signatures and struct fields
    auto collectFunction = [&](const FunctionDecl &fn) {
        collectNamesBlock(*fn.body, used);
        for (auto &p : fn.params) collectType(p.type, used);
        if (fn.returnType) collectType(*fn.returnType, used);
        for (const auto &constraint : fn.constraints) used.insert(constraint.protocol.name);
    };
    for (const auto &fn : sf.functions) collectFunction(fn);
    for (const auto &structure : sf.structs) {
        for (const auto &conformance : structure.conformances) used.insert(conformance.name);
        for (const auto &field : structure.fields) collectType(field.type, used);
        for (const auto &method : structure.methods) collectFunction(*method);
    }
    for (const auto &enumeration : sf.enums) {
        for (const auto &variant : enumeration.cases) {
            for (const auto &type : variant.parameters) collectType(type, used);
        }
    }
    for (const auto &protocol : sf.protocols) {
        for (const auto &requirement : protocol.requirements) {
            for (const auto &parameter : requirement.params) collectType(parameter.type, used);
            if (requirement.returnType) collectType(*requirement.returnType, used);
        }
    }

    for (auto &imp : sf.imports) {
        bool referenced = used.contains(imp.name + ".");
        if (imp.name == "Core") referenced |= used.contains("Console.") || used.contains("Process.");
        if (imp.name == "CoreErrors") {
            referenced |= used.contains("IOError") || used.contains("ConversionError") ||
                          used.contains("TextError") || used.contains("MathError");
        }
        for (const auto &file : project) {
            if (file.moduleName != imp.name) continue;
            for (const auto &decl : file.structs) {
                if (decl.isExport && used.contains(decl.name)) referenced = true;
            }
            for (const auto &decl : file.enums) {
                if (decl.isExport && used.contains(decl.name)) referenced = true;
            }
            for (const auto &protocol : file.protocols) {
                if (protocol.isExport && used.contains(protocol.name)) referenced = true;
            }
            for (const auto &function : file.functions) {
                if (function.isExport && !function.constraints.empty() && used.contains(function.name + "()")) referenced = true;
            }
        }
        if (!referenced) {
            diags.warning("W0002", "Unused import '" + imp.name + "'", imp.loc,
                          "Remove the import if it is not needed.");
        }
    }
}

} // namespace velo
