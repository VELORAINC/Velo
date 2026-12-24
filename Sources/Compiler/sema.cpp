#include "Compiler/sema.hpp"
#include <algorithm>
#include <sstream>
#include <cassert>
#include <cmath>
#include <limits>
#include <functional>

namespace velo {

std::string TypeRef::str() const {
    if (args.empty()) return name.starts_with("$") ? name.substr(1) : name;
    std::string s = name == "<tuple>" ? "(" : name + "[";
    for (size_t i = 0; i < args.size(); i++) { if (i) s += ", "; s += args[i].str(); }
    s += name == "<tuple>" ? ")" : "]";
    return s;
}

bool typeEq(const TypeRef &a, const TypeRef &b) {
    if (a.name != b.name) return false;
    if (!a.identity.empty() && !b.identity.empty() && a.identity != b.identity) return false;
    if (a.args.size() != b.args.size()) return false;
    for (size_t i = 0; i < a.args.size(); i++) if (!typeEq(a.args[i], b.args[i])) return false;
    return true;
}

static bool typesCompatible(const TypeRef &a, const TypeRef &b) {
    if (a.isUnknown() || b.isUnknown()) return true;
    if (a.name != b.name || a.args.size() != b.args.size() ||
        (!a.identity.empty() && !b.identity.empty() && a.identity != b.identity)) return false;
    for (size_t i = 0; i < a.args.size(); i++) {
        if (!typesCompatible(a.args[i], b.args[i])) return false;
    }
    return true;
}

static bool isBlankCollection(const TypeRef &t) {
    if (t.name == "List" && t.args.size() == 1 && t.args[0].isUnknown()) return true;
    if (t.name == "Map" && t.args.size() == 2 && t.args[0].isUnknown() && t.args[1].isUnknown()) return true;
    return false;
}
static bool emptyCollectionFits(const TypeRef &actual, const TypeRef &expected) {
    return isBlankCollection(actual) && (expected.name == "List" || expected.name == "Map");
}
static bool isErrorTypeName(const std::string &n) {
    return n == "IOError" || n == "ConversionError" || n == "TextError" || n == "MathError";
}
static bool isBuiltinModuleName(const std::string &n) {
    return n == "Core" || n == "CoreText" || n == "CoreCollections" ||
           n == "CoreFileSystem" || n == "CoreMath" || n == "CoreErrors" ||
           n == "CoreTesting";
}
static TypeRef simpleInferType(const Expr &e) {
    if (std::holds_alternative<ExprIntLit>(e.node)) return TypeRef{"Int", {}};
    if (std::holds_alternative<ExprFloatLit>(e.node)) return TypeRef{"Float", {}};
    if (std::holds_alternative<ExprStringLit>(e.node)) return TypeRef{"String", {}};
    if (std::holds_alternative<ExprCharLit>(e.node)) return TypeRef{"Char", {}};
    if (std::holds_alternative<ExprBoolLit>(e.node)) return TypeRef{"Bool", {}};
    if (std::holds_alternative<ExprNoneLit>(e.node)) return TypeRef{"Option", {TypeRef{"<unknown>", {}}}};
    if (auto *v = std::get_if<ExprVariant>(&e.node)) {
        TypeRef inner = simpleInferType(*v->value);
        if (v->variant == "Some") return TypeRef{"Option", {inner}};
        if (v->variant == "Ok") return TypeRef{"Result", {inner, TypeRef{"<unknown>", {}}}};
        if (v->variant == "Err") return TypeRef{"Result", {TypeRef{"<unknown>", {}}, inner}};
    }
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) return typeFromNode({si->name, si->typeArguments, e.loc});
    if (auto *tuple = std::get_if<ExprTuple>(&e.node)) {
        TypeRef type{"<tuple>", {}};
        for (const auto &element : tuple->elements) type.args.push_back(simpleInferType(*element));
        return type;
    }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) {
        if (ll->elements.empty()) return TypeRef{"List", {TypeRef{"<unknown>", {}}}};
        return TypeRef{"List", {simpleInferType(*ll->elements[0])}};
    }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) {
        if (ml->entries.empty()) return TypeRef{"Map", {TypeRef{"<unknown>", {}}, TypeRef{"<unknown>", {}}}};
        return TypeRef{"Map", {simpleInferType(*ml->entries[0].key), simpleInferType(*ml->entries[0].value)}};
    }
    return TypeRef{"<unknown>", {}};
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
    return identifyType(typeFromNode(tn, typeBindings_), currentModule_);
}

TypeRef Sema::identifyType(TypeRef type, const std::string &module, const SourceFile *scope) {
    for (auto &argument : type.args) argument = identifyType(std::move(argument), module, scope);
    if (!type.identity.empty()) return type;
    auto structures = moduleAllStructs.find(module);
    auto enumerations = moduleEnums_.find(module);
    if ((structures != moduleAllStructs.end() && structures->second.contains(type.name)) ||
        (enumerations != moduleEnums_.end() && enumerations->second.contains(type.name))) {
        type.identity = moduleIdentities_[module];
        return type;
    }
    if (scope) {
        for (const auto &import : scope->imports) {
            auto owner = modules.find(scope->importId(import.name));
            if (owner == modules.end()) continue;
            auto declaration = owner->second.exports.find(type.name);
            if (declaration != owner->second.exports.end() && declaration->second.isType) {
                type.identity = moduleIdentities_.at(owner->first);
                return type;
            }
        }
        return type;
    }
    const auto structure = structs_.find(type.name);
    const auto enumeration = enums_.find(type.name);
    if (structure != structs_.end()) {
        for (const auto &[owner, definitions] : moduleAllStructs) {
            auto definition = definitions.find(type.name);
            if (definition != definitions.end() && definition->second.loc.file == structure->second.loc.file) {
                type.identity = moduleIdentities_[owner];
                break;
            }
        }
    } else if (enumeration != enums_.end()) {
        for (const auto &[owner, definitions] : moduleEnums_) {
            auto definition = definitions.find(type.name);
            if (definition != definitions.end() && definition->second == enumeration->second) {
                type.identity = moduleIdentities_[owner];
                break;
            }
        }
    }
    return type;
}

bool Sema::isTypeKnown(const std::string &n) const {
    return n == "Int" || n == "Float" || n == "Bool" || n == "String" || n == "Char" || n == "Void" ||
           n == "List" || n == "Map" || n == "Option" || n == "Result" ||
           isErrorTypeName(n) || structs_.count(n) || enums_.count(n) || typeBindings_.contains(n) ||
           n == "<tuple>" || n == "<error>";
}

void Sema::validateType(const TypeNode &tn) {
    if (!isTypeKnown(tn.name)) {
        diags_.error("E0339", "Unknown type '" + tn.name + "'", tn.loc);
        return;
    }
    if (tn.name == "List" && tn.args.size() != 1) diags_.error("E0301", "List expects 1 type argument", tn.loc);
    else if (tn.name == "Map" && tn.args.size() != 2) diags_.error("E0301", "Map expects 2 type arguments", tn.loc);
    else if (tn.name == "Option" && tn.args.size() != 1) diags_.error("E0301", "Option expects 1 type argument", tn.loc);
    else if (tn.name == "Result" && tn.args.size() != 2) diags_.error("E0301", "Result expects 2 type arguments", tn.loc);
    else if (enums_.contains(tn.name) && !tn.args.empty()) {
        diags_.error("E0301", "Enumeration does not take type arguments", tn.loc);
    }
    else if (auto structure = structs_.find(tn.name); structure != structs_.end() &&
             structure->second.typeParameters.size() != tn.args.size()) {
        diags_.error("E0301", "Incorrect number of type arguments for '" + tn.name + "'", tn.loc);
    }
    else if (typeBindings_.contains(tn.name) && !tn.args.empty()) {
        diags_.error("E0301", "Type parameters do not take type arguments", tn.loc);
    }
    else if ((tn.name == "Int" || tn.name == "Float" || tn.name == "Bool" || tn.name == "String" || tn.name == "Char" || tn.name == "Void") && !tn.args.empty()) {
        diags_.error("E0301", tn.name + " does not take type arguments", tn.loc);
    }
    for (auto &a : tn.args) validateType(a);
    if (auto structure = structs_.find(tn.name); structure != structs_.end() && !structure->second.typeParameters.empty()) {
        for (const auto &argument : tn.args) {
            if (argument.isVoid()) diags_.error("E0350", "Type arguments must have a value type", argument.loc);
        }
    }
    if (tn.name == "<tuple>") {
        for (const auto &element : tn.args) {
            if (element.isVoid()) diags_.error("E0341", "Tuple elements must have a value type", element.loc);
        }
    }
    if (tn.name == "Map" && tn.args.size() == 2) {
        const std::string &k = tn.args[0].name;
        if (!(k == "String" || k == "Int" || k == "Float" || k == "Bool" || k == "Char" || k == "<unknown>" || k == "<error>")) {
            diags_.error("E0340", "Map key type must be String, Int, Float, Bool or Char", tn.loc);
        }
    }
}

void Sema::checkPublicType(const TypeRef &type, const SourceLocation &loc) {
    if (auto internal = internalLibraryTypes_.find(type.identity); internal != internalLibraryTypes_.end()) {
        diags_.error("E0632", "Public declaration exposes type '" + type.str() +
                      "' from internal module '" + internal->second + "'", loc,
                      "Use a public-module type in the interface.");
    }
    for (const auto &argument : type.args) checkPublicType(argument, loc);
}

bool Sema::checkMutablePath(const Expr &e, const SourceLocation &loc) {
    if (auto *n = std::get_if<ExprName>(&e.node)) {
        Symbol *sym = lookup(n->name);
        if (sym && sym->isConst) {
            diags_.error("E0311", "Cannot assign to const '" + n->name + "'", loc);
            return false;
        }
        return true;
    }
    if (auto *m = std::get_if<ExprMember>(&e.node)) {
        if (auto *mn = std::get_if<ExprName>(&m->object->node)) {
            const auto *symbol = lookup(mn->name);
            auto mit = symbol && symbol->isModule ? modules.find(currentFile_->importId(mn->name)) : modules.end();
            if (mit != modules.end()) {
                auto f = mit->second.members.find(m->member);
                if (f != mit->second.members.end() && f->second.isConst)
                    diags_.error("E0311", "Cannot assign to const '" + mn->name + "." + m->member + "'", loc);
                return true;
            }
        }
        TypeRef ot = inferExpr(*m->object);
        if (structs_.count(ot.name)) {
            for (auto &f : structs_[ot.name].fields) {
                if (f.name == m->member && f.isConst) {
                    diags_.error("E0311", "Cannot assign to const field '" + m->member + "'", loc);
                    return false;
                }
            }
        }
        return checkMutablePath(*m->object, loc);
    }
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) {
        return checkMutablePath(*ix->object, loc);
    }
    return true;
}

void Sema::registerModule(const SourceFile &sf) {
    sourceByPath_[sf.path] = &sf;
    const auto &key = sf.moduleId();
    moduleNames_.insert(sf.moduleName);
    auto &identity = moduleIdentities_[key];
    identity = sf.packageName + '\0' + sf.packageVersion + '\0' + key;
    if (key.starts_with("$internal$")) internalLibraryTypes_[identity] = sf.moduleName;
    ModuleInfo &mi = modules[key];
    mi.name = sf.moduleName;
    if (mi.file.empty()) mi.file = sf.path;
    auto addMember = [&](const Symbol &symbol, const SourceLocation &loc) {
        if (!mi.members.emplace(symbol.name, symbol).second) {
            diags_.error("E0300", "Redeclaration of '" + symbol.name + "' in module '" + sf.moduleName + "'", loc);
            return false;
        }
        if (symbol.isExport) mi.exports.emplace(symbol.name, symbol);
        return true;
    };
    for (auto &fn : sf.functions) {
        Symbol s; s.name = fn.name; s.isFunc = true; s.isExport = fn.isExport; s.module = key; s.file = sf.path;
        s.function = &fn;
        addMember(s, fn.loc);
    }
    for (auto &sd : sf.structs) {
        Symbol s; s.name = sd.name; s.isType = true; s.isExport = sd.isExport; s.module = key; s.file = sf.path; s.type = builtin(sd.name);
        if (addMember(s, sd.loc)) {
            moduleAllStructs[key].emplace(sd.name, sd);
            if (sd.isExport) moduleStructs[key].emplace(sd.name, sd);
        }
    }
    for (const auto &enumeration : sf.enums) {
        if (isBuiltinTypeName(enumeration.name)) {
            diags_.error("E0300", "Redeclaration of '" + enumeration.name + "'", enumeration.loc);
            continue;
        }
        Symbol symbol;
        symbol.name = enumeration.name;
        symbol.type = builtin(enumeration.name);
        symbol.isType = true;
        symbol.isExport = enumeration.isExport;
        symbol.module = key;
        symbol.file = sf.path;
        if (addMember(symbol, enumeration.loc)) moduleEnums_[key].emplace(enumeration.name, &enumeration);
    }
    for (auto &b : sf.bindings) {
        Symbol s; s.name = b.name; s.isConst = b.isConst; s.isExport = b.isExport; s.module = key; s.file = sf.path;
        addMember(s, b.loc);
    }
    for (const auto &protocol : sf.protocols) {
        Symbol symbol;
        symbol.name = protocol.name;
        symbol.isProtocol = true;
        symbol.isExport = protocol.isExport;
        symbol.module = key;
        symbol.file = sf.path;
        if (addMember(symbol, protocol.loc)) {
            protocols_.emplace(std::pair{key, protocol.name}, ProtocolInfo{&sf, &protocol});
        }
    }
}

void Sema::registerSignatures(const SourceFile &sf) {
    const auto &key = sf.moduleId();
    auto &module = modules.at(key);
    for (const auto &fn : sf.functions) {
        auto &symbol = module.members.at(fn.name);
        if (symbol.function != &fn) continue;
        const auto parameters = declareTypeParameters(fn.typeParameters, fn.loc, false);
        for (const auto &parameter : fn.params) {
            symbol.paramTypes.push_back(identifyType(typeFromNode(parameter.type, parameters), key, &sf));
        }
        symbol.returnType = fn.returnType ? identifyType(typeFromNode(*fn.returnType, parameters), key, &sf)
                                          : builtin("Void");
        symbol.type = symbol.returnType;
        if (fn.isExport) module.exports.at(fn.name) = symbol;
    }
    for (const auto &binding : sf.bindings) {
        auto &symbol = module.members.at(binding.name);
        if (symbol.file != sf.path) continue;
        symbol.type = identifyType(binding.type ? typeFromNode(*binding.type) : simpleInferType(*binding.init), key, &sf);
        if (binding.isExport) module.exports.at(binding.name) = symbol;
    }
}

void Sema::prepareFile(const SourceFile &sf, bool reportImports) {
    currentFile_ = &sf;
    currentModule_ = sf.moduleId();
    importedModules_.clear();
    typeBindings_.clear();
    activeConstraints_.clear();
    scopes_.clear();
    structs_ = moduleAllStructs[currentModule_];
    enums_ = moduleEnums_[currentModule_];
    pushScope(); // module scope

    auto addModuleSym = [&](const std::string &name, const SourceLocation &loc) {
        if (reportImports && modules.at(currentModule_).members.contains(name)) {
            diags_.error("E0300", "Import '" + name + "' conflicts with a module declaration", loc);
        }
        Symbol s; s.name = name; s.isModule = true; s.type = builtin("<module>");
        scopes_.back().symbols.emplace(name, std::move(s));
    };

    // Handle imports
    std::set<std::string> seenImports;
    for (auto &imp : sf.imports) {
        if (seenImports.count(imp.name)) {
            if (reportImports) diags_.error("E0303", "Duplicate import '" + imp.name + "'", imp.loc);
            continue;
        }
        seenImports.insert(imp.name);
        if (imp.name == "PackageTool") {
            if (reportImports) diags_.error("E0334", "'PackageTool' can only be imported in Package.vl", imp.loc);
            continue;
        }
        importedModules_.insert(imp.name);
        if (isBuiltinModuleName(imp.name)) {
            addModuleSym(imp.name, imp.loc);
            continue;
        }
        const auto &target = sf.importId(imp.name);
        auto it = modules.find(target);
        if (it == modules.end()) {
            if (reportImports) diags_.error("E0333", "Module '" + imp.name + "' not found", imp.loc);
            continue;
        }
        addModuleSym(imp.name, imp.loc);
        for (const auto &[name, enumeration] : moduleEnums_[target]) {
            if (enumeration->isExport && (structs_.contains(name) || !enums_.emplace(name, enumeration).second)) {
                if (reportImports) diags_.error("E0338", "Ambiguous enumeration type '" + name + "'", imp.loc);
            }
        }
        // make exported struct types available for annotations and initializers
        auto ms = moduleStructs.find(target);
        if (ms != moduleStructs.end()) {
            for (auto &kv : ms->second) {
                if (structs_.count(kv.first) || enums_.contains(kv.first)) {
                    if (reportImports) diags_.error("E0338", "Ambiguous struct type '" + kv.first + "' from multiple modules", imp.loc);
                } else {
                    structs_[kv.first] = kv.second;
                }
            }
        }
    }

    // All declarations in the same module are visible regardless of file.
    for (const auto &[name, symbol] : modules.at(currentModule_).members) {
        scopes_.back().symbols.insert_or_assign(name, symbol);
    }
}

void Sema::check(const SourceFile &sf) {
    prepareFile(sf, true);
    for (auto &fn : sf.functions) {
        const auto &symbol = modules.at(currentModule_).members.at(fn.name);
        typeBindings_ = declareTypeParameters(fn.typeParameters, fn.loc);
        for (const auto &parameter : fn.params) validateType(parameter.type);
        if (fn.returnType) validateType(*fn.returnType);
        if (sf.isPublicLibraryModule && fn.isExport) {
            for (size_t i = 0; i < symbol.paramTypes.size(); ++i) checkPublicType(symbol.paramTypes[i], fn.params[i].type.loc);
            if (fn.returnType) checkPublicType(symbol.returnType, fn.returnType->loc);
        }
        typeBindings_.clear();
    }

    // check struct fields
    for (auto &sd : sf.structs) checkStruct(sd);
    for (const auto &enumeration : sf.enums) {
        std::set<std::string> names;
        for (const auto &variant : enumeration.cases) {
            if (!names.insert(variant.name).second) {
                diags_.error("E0342", "Duplicate variant '" + variant.name + "'", variant.loc);
            }
            for (const auto &parameter : variant.parameters) {
                validateType(parameter);
                if (sf.isPublicLibraryModule && enumeration.isExport) {
                    checkPublicType(resolveType(parameter), parameter.loc);
                }
                if (parameter.isVoid()) diags_.error("E0341", "Variant payloads must have a value type", parameter.loc);
            }
        }
    }

    // check functions
    for (auto &fn : sf.functions) {
        typeBindings_ = declareTypeParameters(fn.typeParameters, fn.loc, false);
        checkFunction(fn);
    }
    for (const auto &structure : sf.structs) {
        typeBindings_ = declareTypeParameters(structure.typeParameters, structure.loc, false);
        for (const auto &method : structure.methods) checkFunction(*method);
    }
    typeBindings_.clear();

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
    typeBindings_ = declareTypeParameters(sd.typeParameters, sd.loc);
    std::set<std::string> seen;
    for (auto &f : sd.fields) {
        if (seen.count(f.name)) diags_.error("E0304", "Duplicate field '" + f.name + "' in struct '" + sd.name + "'", f.loc);
        seen.insert(f.name);
        validateType(f.type);
        if (currentFile_->isPublicLibraryModule && sd.isExport) checkPublicType(resolveType(f.type), f.type.loc);
    }
    for (const auto &method : sd.methods) {
        if (!seen.insert(method->name).second) {
            diags_.error("E0348", "Name '" + method->name + "' is already used in structure '" + sd.name + "'", method->loc);
        }
        auto receiver = builtin(sd.name);
        for (const auto &parameter : sd.typeParameters) receiver.args.push_back(typeBindings_.at(parameter));
        if (method->params.empty() || method->params.front().name != "Self" ||
            !typeEq(resolveType(method->params.front().type), receiver)) {
            diags_.error("E0349", "Method requires 'Self: " + receiver.str() + "' as its first parameter", method->loc);
        }
        if (!method->typeParameters.empty()) diags_.error("E0350", "Methods cannot declare additional type parameters", method->loc);
        for (const auto &parameter : method->params) validateType(parameter.type);
        if (method->returnType) validateType(*method->returnType);
        if (currentFile_->isPublicLibraryModule && sd.isExport && method->isExport) {
            for (const auto &parameter : method->params) checkPublicType(resolveType(parameter.type), parameter.type.loc);
            if (method->returnType) checkPublicType(resolveType(*method->returnType), method->returnType->loc);
        }
    }
    typeBindings_.clear();
}

std::optional<TypeRef> Sema::checkMethodCall(ExprCall &call, ExprMember &member, const SourceLocation &loc) {
    if (auto *name = std::get_if<ExprName>(&member.object->node)) {
        const auto *symbol = lookup(name->name);
        if ((!symbol || symbol->isModule) &&
            (isBuiltinModuleName(name->name) || name->name == "Console" ||
             name->name == "Process" || moduleNames_.contains(name->name))) return std::nullopt;
    }
    auto receiver = inferExpr(*member.object);
    if (receiver.name.starts_with("$")) return checkProtocolMethod(call, member, receiver, loc);
    auto entry = structs_.find(receiver.name);
    const FunctionDecl *method = nullptr;
    const StructDecl *structure = nullptr;
    std::string owner;
    if (entry != structs_.end()) {
        structure = &entry->second;
        for (const auto &decl : structure->methods) {
            if (decl->name == member.member) { method = decl.get(); break; }
        }
        for (const auto &[module, structs] : moduleAllStructs) {
            auto definition = structs.find(structure->name);
            if (definition != structs.end() && definition->second.loc.file == structure->loc.file) {
                owner = module;
                break;
            }
        }
    }
    if (!method) {
        if (!receiver.isUnknown()) diags_.error("E0326", "Type '" + receiver.str() + "' has no method '" + member.member + "'", loc);
        for (auto &arg : call.args) inferExpr(*arg);
        return builtin("<unknown>");
    }
    if (owner != currentModule_ && (!structure->isExport || !method->isExport)) {
        const auto &decl = method->loc;
        diags_.error("E0408", "Method '" + method->name + "' from module '" +
                      sourceByPath_.at(structure->loc.file)->moduleName + "' is private", loc,
                      "Declared at " + decl.file + ":" + std::to_string(decl.line) + ":" + std::to_string(decl.column) +
                      ". Use a public protocol requirement or export the method.");
    }
    if (!call.typeArguments.empty()) diags_.error("E0350", "Methods do not take explicit type arguments", loc);
    if (call.args.size() + 1 != method->params.size()) {
        diags_.error("E0325", "Incorrect number of arguments for method '" + method->name + "'", loc);
    }
    ResolvedCall resolved;
    resolved.module = owner;
    resolved.name = structure->name + "$" + method->name;
    resolved.hasReceiver = true;
    resolved.typeArguments = receiver.args;
    const auto bindings = bindTypeArguments(structure->typeParameters, receiver.args);
    for (const auto &parameter : method->params) resolved.parameters.push_back(typeFromNode(parameter.type, bindings));
    const auto *declarationFile = sourceByPath_.at(structure->loc.file);
    resolved.result = method->returnType ? identifyType(typeFromNode(*method->returnType, bindings), owner, declarationFile)
                                        : builtin("Void");
    for (size_t i = 0; i < call.args.size(); ++i) {
        auto actual = inferExpr(*call.args[i]);
        if (i + 1 < resolved.parameters.size() && !typesCompatible(resolved.parameters[i + 1], actual) &&
            !emptyCollectionFits(actual, resolved.parameters[i + 1])) {
            diags_.error("E0305", "Method argument expects '" + resolved.parameters[i + 1].str() +
                         "' but got '" + actual.str() + "'", call.args[i]->loc);
        }
    }
    auto result = resolved.result;
    call.resolved = std::move(resolved);
    return result;
}

void Sema::checkGlobal(const SourceFile &file, const BindingStmt &b) {
    prepareFile(file, false);
    TypeRef initT = inferExpr(*b.init);
    TypeRef declT = initT;
    if (b.type) {
        validateType(*b.type);
        declT = resolveType(*b.type);
        if (!initT.isUnknown() && !declT.isUnknown() && !typesCompatible(initT, declT)) {
            // allow empty list/map literal typed by context: initT may be List[<unknown>] / Map[<unknown>,<unknown>]
            bool ok = false;
            if (emptyCollectionFits(initT, declT)) ok = true;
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
    auto &module = modules.at(currentModule_);
    auto &symbol = module.members.at(b.name);
    if (declT.name == "Void") {
        diags_.error("E0341", "Global initializer must produce a value", b.init->loc);
    }
    symbol.type = declT;
    b.checkedType = declT;
    if (b.isExport) module.exports.at(b.name) = symbol;
    if (file.isPublicLibraryModule && b.isExport) {
        checkPublicType(declT, b.type ? b.type->loc : b.loc);
    }
    popScope();
}

static bool blockAlwaysReturns(const Block &bl);

static bool branchAlwaysReturns(const IfBranch &br) {
    return blockAlwaysReturns(*br.block);
}

static bool blockAlwaysReturns(const Block &bl) {
    for (auto it = bl.statements.rbegin(); it != bl.statements.rend(); ++it) {
        const Stmt &st = **it;
        if (std::holds_alternative<ReturnStmt>(st.node)) return true;
        if (auto *ifs = std::get_if<IfStmt>(&st.node)) {
            if (!ifs->elseBlock) return false;
            if (!branchAlwaysReturns(ifs->ifBranch)) return false;
            for (auto &e : ifs->elifs) if (!branchAlwaysReturns(e)) return false;
            return blockAlwaysReturns(*(*ifs->elseBlock));
        }
        if (auto *match = std::get_if<MatchStmt>(&st.node)) {
            for (const auto &arm : match->arms) if (!blockAlwaysReturns(*arm.body)) return false;
            return !match->arms.empty();
        }
        // plain expression/binding/loop does not guarantee return
        return false;
    }
    return false;
}

void Sema::checkFunction(const FunctionDecl &fn) {
    if (auto constraints = functionConstraints_.find(&fn); constraints != functionConstraints_.end()) {
        activeConstraints_ = constraints->second;
    }
    pushScope();
    std::set<std::string> seen;
    for (auto &p : fn.params) {
        if (seen.count(p.name)) diags_.error("E0304", "Duplicate parameter '" + p.name + "'", p.loc);
        seen.insert(p.name);
        Symbol s; s.name = p.name; s.type = resolveType(p.type); s.isConst = false; s.isParam = false; s.file = currentFile_ ? currentFile_->path : "";
        declare(s, p.loc);
    }
    TypeRef ret = builtin("Void");
    if (fn.returnType) { ret = resolveType(*fn.returnType); }
    auto prevRet = currentReturn_;
    currentReturn_ = ret;
    checkBlock(*fn.body);
    if (ret.name != "Void" && !ret.isUnknown()) {
        if (!blockAlwaysReturns(*fn.body)) {
            diags_.error("E0307", "Function '" + fn.name + "' may not return a value on all paths", fn.loc);
        }
    }
    currentReturn_ = prevRet;
    popScope();
    activeConstraints_.clear();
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
    if (auto *match = std::get_if<MatchStmt>(&s.node)) {
        checkMatch(*match, s.loc);
        return;
    }
    if (auto *b = std::get_if<BindingStmt>(&s.node)) {
        // local binding
        TypeRef initT = inferExpr(*b->init);
        TypeRef declT = initT;
        if (b->type) {
            validateType(*b->type);
            declT = resolveType(*b->type);
            bool ok = false;
            if (emptyCollectionFits(initT, declT)) ok = true;
            if (initT.name == "Map" && declT.name == "Map" && initT.args.size()==2 && initT.args[0].isUnknown() && initT.args[1].isUnknown()) ok = true;
            if (!ok && !initT.isUnknown() && !declT.isUnknown() && !typesCompatible(initT, declT)) {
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
            } else if (!contextualTypeCompatible(*currentReturn_, vt)) {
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
            bool invalidMapTarget = false;
            if (auto *ix = std::get_if<ExprIndex>(&es->expr->node)) {
                TypeRef ot = inferExpr(*ix->object);
                if (ot.name == "Map") {
                    diags_.error("E0310", "Map lookup returns Option and cannot be used as an assignment target", es->expr->loc,
                                 "Use CoreCollections.Insert to update a map value.");
                    invalidMapTarget = true;
                }
            }
            checkMutablePath(*es->expr, es->expr->loc);
            TypeRef rt = inferExpr(*(*es->rhs));
            if (invalidMapTarget) {
                return;
            }
            if (*es->assignOp == "=") {
                if (!lt.isUnknown() && !rt.isUnknown() && !typesCompatible(lt, rt)) {
                    bool ok = false;
                    if (emptyCollectionFits(rt, lt)) ok=true;
                    if (lt.name=="Map" && rt.name=="Map" && rt.args.size()==2 && rt.args[0].isUnknown()) ok=true;
                    if (!ok) diags_.error("E0305", "Type mismatch in assignment: '" + lt.str() + "' vs '" + rt.str() + "'", s.loc);
                }
            } else {
                // compound assignment
                if (lt.name != "Int" && lt.name != "Float") {
                    // allow string +=? spec only lists numeric compound ops
                    diags_.error("E0312", "Compound assignment requires numeric type", s.loc);
                } else if (!typesCompatible(lt, rt) && !rt.isUnknown()) {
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
    if (auto *tuple = std::get_if<ExprTuple>(&e.node)) {
        TypeRef type{"<tuple>", {}};
        for (const auto &element : tuple->elements) {
            auto member = inferExpr(*element);
            if (member.name == "Void") diags_.error("E0341", "Tuple elements must have a value type", element->loc);
            type.args.push_back(std::move(member));
        }
        return type;
    }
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
                if (!sym) {
                    diags_.error("E0317", "Unknown identifier in string interpolation: '" + name + "'", e.loc);
                    continue;
                }
                if (sym->isConst == false && sym->isFunc) {
                    diags_.error("E0332", "Cannot interpolate function '" + name + "' in a string", e.loc);
                    continue;
                }
                const std::string &tn = sym->type.name;
                if (!(tn == "Int" || tn == "Float" || tn == "Bool" || tn == "Char" || tn == "String" || sym->type.isUnknown())) {
                    diags_.error("E0332", "Cannot interpolate value of type '" + sym->type.str() + "' in a string", e.loc,
                                 "Convert it explicitly with Core.ToString first.");
                }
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
        if (sym->isProtocol) {
            diags_.error("E0339", "Protocol '" + nm->name + "' is not a value type", e.loc);
            return builtin("<unknown>");
        }
        if (sym->isFunc) return sym->returnType.name.empty() ? builtin("Void") : sym->returnType;
        if (sym->type.name == "Void") {
            diags_.error("E0341", "'" + nm->name + "' does not contain a value", e.loc);
            return builtin("<unknown>");
        }
        return sym->type;
    }
    if (auto *un = std::get_if<ExprUnary>(&e.node)) {
        if (un->op == "not") {
            TypeRef ot = inferExpr(*un->operand);
            if (!ot.isUnknown() && ot.name != "Bool") diags_.error("E0319", "'not' requires Bool", e.loc);
            return builtin("Bool");
        }
        if (un->op == "-") {
            if (auto *il = std::get_if<ExprIntLit>(&un->operand->node)) {
                std::string txt = il->text;
                if (txt == "9223372036854775808") {
                    return builtin("Int");
                }
                __int128 val = 0;
                for (char c : txt) val = val*10 + (c-'0');
                if (val > (__int128)9223372036854775807ULL) {
                    diags_.error("E0316", "Integer literal out of range for Int", e.loc);
                    return builtin("Int");
                }
                return builtin("Int");
            }
            TypeRef ot = inferExpr(*un->operand);
            if (!ot.isUnknown() && ot.name != "Int" && ot.name != "Float") diags_.error("E0319", "Unary '-' requires numeric type", e.loc);
            return ot;
        }
        inferExpr(*un->operand);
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
            if (containsTypeParameter(lt) || containsTypeParameter(rt)) {
                diags_.error("E0350", "Equality requires types that are known in the generic body", e.loc);
                return builtin("Bool");
            }
            if (!lt.isUnknown() && !rt.isUnknown() && !typesCompatible(lt, rt)) {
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
        if (auto *member = std::get_if<ExprMember>(&call->callee->node)) {
            if (auto type = checkEnumConstruction(e, *member, &call->args)) {
                if (!call->typeArguments.empty()) diags_.error("E0350", "Variants do not take type arguments", e.loc);
                return *type;
            }
            if (auto type = checkMethodCall(*call, *member, e.loc)) return *type;
        }
        // resolve callee
        // cases: name(), module.func(), expr()
        if (auto *nm = std::get_if<ExprName>(&call->callee->node)) {
            Symbol *sym = lookup(nm->name);
            if (!sym) {
                for (const auto &import : currentFile_->imports) {
                    auto owner = modules.find(currentFile_->importId(import.name));
                    if (owner == modules.end()) continue;
                    auto candidate = owner->second.exports.find(nm->name);
                    if (candidate == owner->second.exports.end() || !candidate->second.function ||
                        candidate->second.function->constraints.empty()) continue;
                    if (sym && sym != &candidate->second) {
                        diags_.error("E0338", "Ambiguous restricted function '" + nm->name + "'", e.loc);
                        return builtin("<unknown>");
                    }
                    sym = &candidate->second;
                }
            }
            if (!sym) { diags_.error("E0318", "Unknown function '" + nm->name + "'", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
            if (!sym->isFunc) { diags_.error("E0324", "'" + nm->name + "' is not a function", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
            if (sym->function && !sym->function->typeParameters.empty()) return checkGenericCall(*call, *sym, e.loc);
            if (!call->typeArguments.empty()) diags_.error("E0350", "Function does not take type arguments", e.loc);
            if (call->args.size() != sym->paramTypes.size()) {
                diags_.error("E0325", "Function '" + nm->name + "' expects " + std::to_string(sym->paramTypes.size()) + " arguments, got " + std::to_string(call->args.size()), e.loc);
            }
            for (size_t i=0;i<call->args.size() && i<sym->paramTypes.size();i++) {
                TypeRef at = inferExpr(*call->args[i]);
                if (!at.isUnknown() && !sym->paramTypes[i].isUnknown() && !typesCompatible(at, sym->paramTypes[i])) {
                    // allow empty collection literal
                    bool ok=false;
                    if (emptyCollectionFits(at, sym->paramTypes[i])) ok=true;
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
                const auto &target = currentFile_->importId(mod);
                auto imported = modules.find(target);
                if (imported != modules.end() && importedModules_.contains(mod)) {
                    auto function = imported->second.exports.find(fnm);
                    if (function != imported->second.exports.end() && function->second.function &&
                        !function->second.function->typeParameters.empty()) {
                        return checkGenericCall(*call, function->second, e.loc);
                    }
                }
                if (!call->typeArguments.empty()) diags_.error("E0350", "Function does not take type arguments", e.loc);
                // import enforcement
                if (mod == "Console" || mod == "Process") {
                    if (!importedModules_.count("Core"))
                        diags_.error("E0335", "Module 'Core' must be imported to use '" + mod + "." + fnm + "'", e.loc);
                } else if (isBuiltinModuleName(mod)) {
                    if (!importedModules_.count(mod))
                        diags_.error("E0335", "Module '" + mod + "' must be imported to use '" + mod + "." + fnm + "'", e.loc);
                } else {
                    if (!importedModules_.count(mod))
                        diags_.error("E0335", "Module '" + mod + "' must be imported to use '" + mod + "." + fnm + "'", e.loc);
                }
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
                        if (!at.isUnknown() && !params[i].isUnknown() && !typesCompatible(at, params[i])) {
                            bool ok=false;
                            if (emptyCollectionFits(at, params[i])) ok=true;
                            if (params[i].name=="Map" && at.name=="Map" && at.args.size()==2 && at.args[0].isUnknown()) ok=true;
                            if (!ok) diags_.error("E0305", "Argument " + std::to_string(i+1) + " of '" + mod + "." + fnm + "' expects '" + params[i].str() + "' but got '" + at.str() + "'", call->args[i]->loc);
                        }
                    }
                    for (size_t i=params.size(); i<call->args.size(); i++) inferExpr(*call->args[i]);
                    return ret;
                };

                // Core
                if (mod == "Core" && fnm == "ToFloat") return checkArgs({builtin("Int")}, builtin("Float"));
                if (mod == "Core" && fnm == "ToFloatExact") {
                    return checkArgs({builtin("Int")}, TypeRef{"Result", {builtin("Float"), builtin("ConversionError")}});
                }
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
                if (mod == "CoreCollections" && (fnm == "Get" || fnm == "Concat")) {
                    if (call->args.size() != 2) {
                        diags_.error("E0325", "CoreCollections." + fnm + " expects 2 arguments", e.loc);
                        for (auto &arg : call->args) inferExpr(*arg);
                        return builtin("<unknown>");
                    }
                    TypeRef left = inferExpr(*call->args[0]);
                    TypeRef right = inferExpr(*call->args[1]);
                    if (left.name != "List" || left.args.size() != 1) {
                        if (!left.isUnknown()) diags_.error("E0305", "Expected a List", call->args[0]->loc);
                        return builtin("<unknown>");
                    }
                    if (fnm == "Get") {
                        if (!typesCompatible(right, builtin("Int"))) {
                            diags_.error("E0305", "List index must be Int", call->args[1]->loc);
                        }
                        return TypeRef{"Option", {left.args[0]}};
                    }
                    if (!typesCompatible(left, right)) {
                        diags_.error("E0305", "Both lists must have the same element type", call->args[1]->loc);
                    }
                    return left.args[0].isUnknown() ? right : left;
                }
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
                    if (lt.name=="List" && lt.args.size()==1 && !vt.isUnknown() && !lt.args[0].isUnknown() && !typesCompatible(lt.args[0], vt))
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
                        if (!kt.isUnknown() && !mt.args[0].isUnknown() && !typesCompatible(mt.args[0], kt)) diags_.error("E0305", "Map key type mismatch", call->args[1]->loc);
                        if (!vt.isUnknown() && !mt.args[1].isUnknown() && !typesCompatible(mt.args[1], vt)) diags_.error("E0305", "Map value type mismatch", call->args[2]->loc);
                    } else if (!mt.isUnknown()) diags_.error("E0305", "CoreCollections.Insert expects a Map", call->args[0]->loc);
                    return mt;
                }
                if (mod == "CoreCollections" && fnm == "Remove") {
                    if (call->args.size()!=2) { diags_.error("E0325", "CoreCollections.Remove expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("<unknown>"); }
                    TypeRef mt = inferExpr(*call->args[0]);
                    TypeRef kt = inferExpr(*call->args[1]);
                    if (mt.name=="Map" && mt.args.size()==2) {
                        if (!kt.isUnknown() && !mt.args[0].isUnknown() && !typesCompatible(mt.args[0], kt)) diags_.error("E0305", "Map key type mismatch", call->args[1]->loc);
                    } else if (!mt.isUnknown()) diags_.error("E0305", "CoreCollections.Remove expects a Map", call->args[0]->loc);
                    return mt;
                }
                if (mod == "CoreCollections" && fnm == "ContainsKey") {
                    if (call->args.size()!=2) { diags_.error("E0325", "CoreCollections.ContainsKey expects 2 arguments", e.loc); for(auto&a:call->args) inferExpr(*a); return builtin("Bool"); }
                    TypeRef mt = inferExpr(*call->args[0]);
                    TypeRef kt = inferExpr(*call->args[1]);
                    if (mt.name=="Map" && mt.args.size()==2) {
                        if (!kt.isUnknown() && !mt.args[0].isUnknown() && !typesCompatible(mt.args[0], kt)) diags_.error("E0305", "Map key type mismatch", call->args[1]->loc);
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
                    if (containsTypeParameter(a) || containsTypeParameter(b)) {
                        diags_.error("E0350", "AssertEqual requires types that are known in the generic body", e.loc);
                    }
                    if (!a.isUnknown() && !b.isUnknown() && !typesCompatible(a,b)) diags_.error("E0305","AssertEqual expects values of the same type", e.loc);
                    return builtin("Void");
                }

                // user module function call? mod could be imported module
                auto mit = modules.find(target);
                if (mit != modules.end()) {
                    auto fit = mit->second.exports.find(fnm);
                    if (fit != mit->second.exports.end() && fit->second.isFunc) {
                        auto &fs = fit->second;
                        if (call->args.size() != fs.paramTypes.size())
                            diags_.error("E0325", mod+"."+fnm+" expects "+std::to_string(fs.paramTypes.size())+" arguments", e.loc);
                        for (size_t i=0;i<call->args.size() && i<fs.paramTypes.size();i++) {
                            TypeRef at = inferExpr(*call->args[i]);
                            if (!at.isUnknown() && !fs.paramTypes[i].isUnknown() && !typesCompatible(at, fs.paramTypes[i]))
                                diags_.error("E0305","Argument type mismatch for "+mod+"."+fnm, call->args[i]->loc);
                        }
                        for (size_t i=fs.paramTypes.size(); i<call->args.size(); i++) inferExpr(*call->args[i]);
                        return fs.returnType;
                    }
                    auto priv = mit->second.members.find(fnm);
                    if (priv != mit->second.members.end()) {
                        diags_.error("E0337", "Declaration '" + fnm + "' in module '" + mod + "' is private", e.loc,
                                     "Mark it with 'export' in its module to use it from another module.");
                        for (auto &a : call->args) inferExpr(*a);
                        return builtin("<unknown>");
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
            if (!it.isUnknown() && !ot.args[0].isUnknown() && !typesCompatible(it, ot.args[0])) diags_.error("E0327", "Map key type mismatch", ix->index->loc);
            return TypeRef{"Option", {ot.args[1]}};
        }
        if (!ot.isUnknown()) diags_.error("E0327", "Indexing requires a List or Map", e.loc);
        return builtin("<unknown>");
    }
    if (auto *mem = std::get_if<ExprMember>(&e.node)) {
        if (auto type = checkEnumConstruction(e, *mem, nullptr)) return *type;
        // could be module.something or struct field
        if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
            std::string mod = mn->name;
            Symbol *ms = lookup(mod);
            bool isModulePrefix = ms ? ms->isModule :
                isBuiltinModuleName(mod) || mod == "Console" || mod == "Process" || moduleNames_.contains(mod);
            if (isModulePrefix) {
                if (mod == "Console" || mod == "Process") {
                    if (!importedModules_.count("Core"))
                        diags_.error("E0335", "Module 'Core' must be imported to use '" + mod + "." + mem->member + "'", e.loc);
                } else if (isBuiltinModuleName(mod)) {
                    if (!importedModules_.count(mod))
                        diags_.error("E0335", "Module '" + mod + "' must be imported to use '" + mod + "." + mem->member + "'", e.loc);
                    return builtin("<unknown>");
                } else {
                    if (!importedModules_.count(mod))
                        diags_.error("E0335", "Module '" + mod + "' must be imported to use '" + mod + "." + mem->member + "'", e.loc);
                    auto mit = modules.find(currentFile_->importId(mod));
                    if (mit != modules.end()) {
                        auto fit = mit->second.exports.find(mem->member);
                        if (fit != mit->second.exports.end()) {
                            if (fit->second.isProtocol) {
                                diags_.error("E0339", "Protocol '" + mem->member + "' is not a value type", e.loc);
                                return builtin("<unknown>");
                            }
                            return fit->second.type;
                        }
                        auto priv = mit->second.members.find(mem->member);
                        if (priv != mit->second.members.end()) {
                            diags_.error("E0337", "Declaration '" + mem->member + "' in module '" + mod + "' is private", e.loc,
                                         "Mark it with 'export' in its module to use it from another module.");
                            return builtin("<unknown>");
                        }
                        diags_.error("E0328", "Module '" + mod + "' has no export '" + mem->member + "'", e.loc);
                        return builtin("<unknown>");
                    }
                }
                return builtin("<unknown>");
            }
        }
        TypeRef ot = inferExpr(*mem->object);
        if (ot.name == "<module>") return builtin("<unknown>");
        if (isErrorTypeName(ot.name)) {
            if (mem->member == "Code" || mem->member == "Message") return builtin("String");
            diags_.error("E0328", "Error type '" + ot.name + "' has no member '" + mem->member + "'", e.loc);
            return builtin("<unknown>");
        }
        if (structs_.count(ot.name)) {
            auto &sd = structs_[ot.name];
            auto bindings = bindTypeArguments(sd.typeParameters, ot.args);
            for (auto &f : sd.fields) {
                if (f.name == mem->member) {
                    const auto *owner = sourceByPath_.at(sd.loc.file);
                    return identifyType(typeFromNode(f.type, bindings), owner->moduleId(), owner);
                }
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
        TypeNode declared{si->name, si->typeArguments, e.loc};
        validateType(declared);
        auto type = resolveType(declared);
        auto bindings = bindTypeArguments(sd.typeParameters, type.args);
        std::set<std::string> seen;
        for (auto &f : si->fields) {
            if (seen.count(f.name)) diags_.error("E0330", "Duplicate field '" + f.name + "' in initializer", f.loc);
            seen.insert(f.name);
            bool found = false;
            for (auto &sf : sd.fields) {
                if (sf.name == f.name) {
                    found = true;
                    TypeRef ft = typeFromNode(sf.type, bindings);
                    TypeRef vt = inferExpr(*f.value);
                    if (!vt.isUnknown() && !typesCompatible(ft, vt)) {
                        bool ok=false;
                        if (emptyCollectionFits(vt, ft)) ok=true;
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
        return type;
    }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) {
        if (ll->elements.empty()) return TypeRef{"List", {builtin("<unknown>")}};
        TypeRef first = inferExpr(*ll->elements[0]);
        for (size_t i=1;i<ll->elements.size();i++) {
            TypeRef t = inferExpr(*ll->elements[i]);
            if (!t.isUnknown() && !first.isUnknown() && !typesCompatible(first, t)) {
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
            if (!k.isUnknown() && !kt.isUnknown() && !typesCompatible(kt,k)) diags_.error("E0305", "Map key type mismatch", ml->entries[i].key->loc);
            if (!v.isUnknown() && !vt.isUnknown() && !typesCompatible(vt,v)) diags_.error("E0305", "Map value type mismatch", ml->entries[i].value->loc);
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
