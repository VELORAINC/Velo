#include "Compiler/codegen.hpp"
#include <algorithm>
#include <cctype>
#include <cstdio>
#include <cstdlib>
#include <functional>
#include <iostream>
#include <set>
#include <tuple>

namespace velo {

static std::string esc(const std::string &s) {
    std::string out;
    char buf[8];
    for (unsigned char c : s) {
        if (c == '\\') out += "\\5C";
        else if (c == '"') out += "\\22";
        else if (c == '\n') out += "\\0A";
        else if (c == '\r') out += "\\0D";
        else if (c == '\t') out += "\\09";
        else if (c >= 32 && c < 127) out += (char)c;
        else { snprintf(buf, sizeof(buf), "\\%02X", c); out += buf; }
    }
    return out;
}

static bool isPrim(const TypeRef &t, const char *n) { return t.name == n && t.args.empty(); }
static bool isList(const TypeRef &t) { return t.name == "List" && t.args.size() == 1; }
static bool isMap(const TypeRef &t) { return t.name == "Map" && t.args.size() == 2; }
static bool isOption(const TypeRef &t) { return t.name == "Option" && t.args.size() == 1; }
static bool isResult(const TypeRef &t) { return t.name == "Result" && t.args.size() == 2; }
static bool isErrorType(const std::string &n) {
    return n == "IOError" || n == "ConversionError" || n == "TextError" || n == "MathError";
}
static bool isManagedComposite(const TypeRef &t) {
    return t.name == "String" || t.name == "List" || t.name == "Map" ||
           t.name == "Option" || t.name == "Result" ||
           (!isPrim(t, "Int") && !isPrim(t, "Float") && !isPrim(t, "Bool") &&
            !isPrim(t, "Char") && !isPrim(t, "Void") && !isErrorType(t.name) &&
            t.name != "<unknown>");
}
static bool isPointerLike(const TypeRef &t) {
    return !(isPrim(t, "Int") || isPrim(t, "Float") || isPrim(t, "Bool") || isPrim(t, "Char") || isPrim(t, "Void"));
}

Codegen::Codegen(const std::vector<const SourceFile*> &files, DiagnosticEngine &diags, const CodegenOptions &opts)
    : files_(files), diags_(diags), opts_(opts) {}

std::string Codegen::newTmp() { return "%t" + std::to_string(tmp_++); }
std::string Codegen::newLabel(const std::string &base) { return base + std::to_string(label_++); }

void Codegen::pushScope() { scopes_.push_back({}); }
void Codegen::popScope() { if (!scopes_.empty()) scopes_.pop_back(); }
void Codegen::declareVar(const std::string &name, const VarInfo &v) { if (scopes_.empty()) pushScope(); scopes_.back()[name] = v; }
Codegen::VarInfo* Codegen::lookupVar(const std::string &name) {
    for (auto it = scopes_.rbegin(); it != scopes_.rend(); ++it) {
        auto f = it->find(name);
        if (f != it->end()) return &f->second;
    }
    return nullptr;
}

TypeRef Codegen::resolveTypeNode(const TypeNode &tn) {
    return typeFromNode(tn, typeBindings_);
}

bool Codegen::isValueType(const TypeRef &t) const {
    return isPrim(t, "Int") || isPrim(t, "Float") || isPrim(t, "Bool") || isPrim(t, "Char") || isPrim(t, "Void");
}

std::string Codegen::llvmType(const TypeRef &t) {
    if (isPrim(t, "Int")) return "i64";
    if (isPrim(t, "Float")) return "double";
    if (isPrim(t, "Bool")) return "i1";
    if (isPrim(t, "Char")) return "i32";
    if (isPrim(t, "Void")) return "void";
    if (isPrim(t, "String")) return "%VeloString*";
    if (t.name == "List") return "%VeloList*";
    if (t.name == "Map") return "%VeloMap*";
    if (t.name == "Option") return "%VeloOption*";
    if (t.name == "Result") return "%VeloResult*";
    if (isErrorType(t.name)) return "i8*";
    return "i8*";
}

std::string Codegen::llvmTypeName(const TypeRef &t) {
    return llvmType(t);
}

std::string Codegen::emitStringConst(const std::string &val) {
    auto it = stringGlobals_.find(val);
    if (it != stringGlobals_.end()) return it->second;
    std::string name = "@.str." + std::to_string(strId_++);
    stringGlobals_[val] = name;
    stringPool_.push_back({name, val});
    return name;
}

std::string Codegen::emitCStr(const std::string &val) {
    std::string g = emitStringConst(val);
    size_t n = val.size() + 1;
    std::string p = newTmp();
    out_ << "  " << p << " = getelementptr inbounds [" << n << " x i8], [" << n << " x i8]* " << g << ", i64 0, i64 0\n";
    return p;
}

std::string Codegen::emitPanicCall(const std::string &kind, const std::string &msg,
                                   const SourceLocation &loc, const std::string &extraI64) {
    std::string file = loc.valid() ? loc.file : "";
    std::string fp = emitCStr(file);
    int64_t line = loc.valid() ? (int64_t)loc.line : 0;
    int64_t col = loc.valid() ? (int64_t)loc.column : 0;
    std::ostringstream ss;
    if (kind == "divzero") {
        ss << "  call void @velo_panic_divzero_at(i8* " << fp << ", i64 " << line << ", i64 " << col << ")\n  unreachable\n";
    } else if (kind == "index") {
        ss << "  call void @velo_panic_index_at(" << extraI64 << ", i8* " << fp << ", i64 " << line << ", i64 " << col << ")\n  unreachable\n";
    } else if (kind == "overflow") {
        std::string mp = emitCStr(msg);
        ss << "  call void @velo_panic_overflow_at(i8* " << mp << ", i8* " << fp << ", i64 " << line << ", i64 " << col << ")\n  unreachable\n";
    } else if (kind == "assert") {
        std::string mp = emitCStr(msg);
        ss << "  call void @velo_test_assert_fail(i8* " << mp << ", i8* " << fp << ", i64 " << line << ", i64 " << col << ")\n  unreachable\n";
    } else {
        std::string mp = emitCStr(msg);
        ss << "  call void @velo_panic_at(i8* " << mp << ", i8* " << fp << ", i64 " << line << ", i64 " << col << ")\n  unreachable\n";
    }
    return ss.str();
}

void Codegen::collectStrings(const Expr &e) {
    if (auto *s = std::get_if<ExprStringLit>(&e.node)) {
        if (s->hasInterp) { for (auto &p : s->parts) emitStringConst(p); }
        else emitStringConst(s->value);
        return;
    }
    if (auto *u = std::get_if<ExprUnary>(&e.node)) collectStrings(*u->operand);
    if (auto *b = std::get_if<ExprBinary>(&e.node)) { collectStrings(*b->left); collectStrings(*b->right); }
    if (auto *c = std::get_if<ExprCall>(&e.node)) { collectStrings(*c->callee); for (auto &a : c->args) collectStrings(*a); }
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) { collectStrings(*ix->object); collectStrings(*ix->index); }
    if (auto *m = std::get_if<ExprMember>(&e.node)) collectStrings(*m->object);
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) { for (auto &f : si->fields) collectStrings(*f.value); }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) { for (auto &el : ll->elements) collectStrings(*el); }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) { for (auto &en : ml->entries) { collectStrings(*en.key); collectStrings(*en.value); } }
    if (auto *v = std::get_if<ExprVariant>(&e.node)) collectStrings(*v->value);
    if (auto *g = std::get_if<ExprGroup>(&e.node)) collectStrings(*g->inner);
    if (auto *tuple = std::get_if<ExprTuple>(&e.node)) {
        for (const auto &element : tuple->elements) collectStrings(*element);
    }
}

void Codegen::collectStringsInBlock(const Block &b) {
    std::function<void(const Stmt&)> walkStmt = [&](const Stmt &s) {
        if (auto *bs = std::get_if<BindingStmt>(&s.node)) collectStrings(*bs->init);
        else if (auto *rs = std::get_if<ReturnStmt>(&s.node)) { if (rs->value) collectStrings(*(*rs->value)); }
        else if (auto *es = std::get_if<ExprStmt>(&s.node)) { collectStrings(*es->expr); if (es->rhs) collectStrings(*(*es->rhs)); }
        else if (auto *ifs = std::get_if<IfStmt>(&s.node)) {
            auto walkBr = [&](const IfBranch &br) { if (br.condition) collectStrings(*br.condition); collectStringsInBlock(*br.block); };
            walkBr(ifs->ifBranch); for (auto &e : ifs->elifs) walkBr(e);
            if (ifs->elseBlock) collectStringsInBlock(*(*ifs->elseBlock));
        } else if (auto *ws = std::get_if<WhileStmt>(&s.node)) { collectStrings(*ws->condition); collectStringsInBlock(*ws->body); }
        else if (auto *fs = std::get_if<ForStmt>(&s.node)) { collectStrings(*fs->iterable); collectStringsInBlock(*fs->body); }
        else if (auto *match = std::get_if<MatchStmt>(&s.node)) {
            collectStrings(*match->value);
            for (const auto &arm : match->arms) collectStringsInBlock(*arm.body);
        }
    };
    for (auto &st : b.statements) walkStmt(*st);
}

void Codegen::emitRuntimeDecls() {
    out_ << "%VeloString = type { i8*, i64, i64 }\n";
    out_ << "%VeloList = type { i8**, i64, i64 }\n";
    out_ << "%VeloMapEntry = type { i8*, i8*, i1 }\n";
    out_ << "%VeloMap = type { %VeloMapEntry*, i64, i64 }\n";
    out_ << "%VeloOption = type { i32, i8* }\n";
    out_ << "%VeloResult = type { i32, i8* }\n";
    out_ << "\n";
    out_ << "declare void @velo_runtime_init(i32, i8**)\n";
    out_ << "declare void @velo_runtime_shutdown()\n";
    out_ << "declare i8* @velo_alloc(i64)\n";
    out_ << "declare i8* @velo_alloc_obj(i32, i8*, i8*, i64)\n";
    out_ << "declare i8* @velo_aggregate_new(i32, i64)\n";
    out_ << "declare i32 @velo_aggregate_variant(i8*)\n";
    out_ << "declare i8* @velo_aggregate_get(i8*, i64)\n";
    out_ << "declare void @velo_aggregate_set(i8*, i64, i8*)\n";
    out_ << "declare i8* @velo_value_clone(i8*)\n";
    out_ << "declare i1 @velo_value_equal(i8*, i8*)\n";
    out_ << "declare %VeloString* @velo_string_from_cstr(i8*)\n";
    out_ << "declare %VeloString* @velo_string_from_bytes(i8*, i64)\n";
    out_ << "declare %VeloString* @velo_string_concat(%VeloString*, %VeloString*)\n";
    out_ << "declare %VeloString* @velo_string_from_int(i64)\n";
    out_ << "declare %VeloString* @velo_string_from_float(double)\n";
    out_ << "declare %VeloString* @velo_string_from_bool(i1)\n";
    out_ << "declare %VeloString* @velo_string_from_char(i32)\n";
    out_ << "declare i1 @velo_string_eq(%VeloString*, %VeloString*)\n";
    out_ << "declare %VeloString* @velo_string_trim(%VeloString*)\n";
    out_ << "declare i64 @velo_string_length(%VeloString*)\n";
    out_ << "declare i1 @velo_string_contains(%VeloString*, %VeloString*)\n";
    out_ << "declare i1 @velo_string_starts_with(%VeloString*, %VeloString*)\n";
    out_ << "declare i1 @velo_string_ends_with(%VeloString*, %VeloString*)\n";
    out_ << "declare %VeloList* @velo_string_split(%VeloString*, %VeloString*, i32*)\n";
    out_ << "declare %VeloResult* @velo_string_split_result(%VeloString*, %VeloString*)\n";
    out_ << "declare %VeloResult* @velo_string_parse_int(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_string_parse_float(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_console_write(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_console_write_line(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_console_read_line()\n";
    out_ << "declare %VeloList* @velo_process_arguments()\n";
    out_ << "declare double @velo_to_float(i64)\n";
    out_ << "declare %VeloResult* @velo_to_float_exact(i64)\n";
    out_ << "declare %VeloResult* @velo_to_int(double)\n";
    out_ << "declare %VeloList* @velo_list_new()\n";
    out_ << "declare %VeloList* @velo_list_clone(%VeloList*)\n";
    out_ << "declare void @velo_list_append_inplace(%VeloList*, i8*)\n";
    out_ << "declare %VeloList* @velo_list_append(%VeloList*, i8*)\n";
    out_ << "declare %VeloList* @velo_list_concat(%VeloList*, %VeloList*)\n";
    out_ << "declare %VeloOption* @velo_list_get_option(%VeloList*, i64)\n";
    out_ << "declare %VeloList* @velo_list_remove_at(%VeloList*, i64)\n";
    out_ << "declare i64 @velo_list_length(%VeloList*)\n";
    out_ << "declare i8* @velo_list_get(%VeloList*, i64)\n";
    out_ << "declare void @velo_list_set(%VeloList*, i64, i8*)\n";
    out_ << "declare %VeloMap* @velo_map_new()\n";
    out_ << "declare %VeloMap* @velo_map_clone(%VeloMap*)\n";
    out_ << "declare %VeloMap* @velo_map_insert(%VeloMap*, i8*, i8*)\n";
    out_ << "declare %VeloMap* @velo_map_remove(%VeloMap*, i8*)\n";
    out_ << "declare i1 @velo_map_contains_key(%VeloMap*, i8*)\n";
    out_ << "declare %VeloOption* @velo_map_get(%VeloMap*, i8*)\n";
    out_ << "declare i64 @velo_map_length(%VeloMap*)\n";
    out_ << "declare %VeloOption* @velo_option_some(i8*)\n";
    out_ << "declare %VeloOption* @velo_option_none()\n";
    out_ << "declare %VeloOption* @velo_option_clone(%VeloOption*)\n";
    out_ << "declare i1 @velo_option_is_some(%VeloOption*)\n";
    out_ << "declare i8* @velo_option_unwrap(%VeloOption*)\n";
    out_ << "declare %VeloResult* @velo_result_ok(i8*)\n";
    out_ << "declare %VeloResult* @velo_result_err(i8*)\n";
    out_ << "declare %VeloResult* @velo_result_clone(%VeloResult*)\n";
    out_ << "declare i1 @velo_result_is_ok(%VeloResult*)\n";
    out_ << "declare i8* @velo_result_unwrap(%VeloResult*)\n";
    out_ << "declare i8* @velo_result_unwrap_err(%VeloResult*)\n";
    out_ << "declare %VeloString* @velo_error_code(i8*)\n";
    out_ << "declare %VeloString* @velo_error_message(i8*)\n";
    out_ << "declare %VeloResult* @velo_fs_read_text(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_fs_write_text(%VeloString*, %VeloString*)\n";
    out_ << "declare %VeloResult* @velo_fs_list_directory(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_fs_create_directory(%VeloString*)\n";
    out_ << "declare i64 @velo_math_abs_int(i64)\n";
    out_ << "declare double @velo_math_abs_float(double)\n";
    out_ << "declare i64 @velo_math_min_int(i64, i64)\n";
    out_ << "declare double @velo_math_min_float(double, double)\n";
    out_ << "declare i64 @velo_math_max_int(i64, i64)\n";
    out_ << "declare double @velo_math_max_float(double, double)\n";
    out_ << "declare double @velo_math_floor(double)\n";
    out_ << "declare double @velo_math_ceil(double)\n";
    out_ << "declare double @velo_math_round(double)\n";
    out_ << "declare %VeloResult* @velo_math_sqrt(double)\n";
    out_ << "declare void @velo_panic(i8*)\n";
    out_ << "declare void @velo_panic_at(i8*, i8*, i64, i64)\n";
    out_ << "declare void @velo_panic_index(i64, i64)\n";
    out_ << "declare void @velo_panic_index_at(i64, i64, i8*, i64, i64)\n";
    out_ << "declare void @velo_panic_divzero()\n";
    out_ << "declare void @velo_panic_divzero_at(i8*, i64, i64)\n";
    out_ << "declare void @velo_panic_overflow(i8*)\n";
    out_ << "declare void @velo_panic_overflow_at(i8*, i8*, i64, i64)\n";
    out_ << "declare i8* @velo_box_int(i64)\n";
    out_ << "declare i8* @velo_box_float(double)\n";
    out_ << "declare i8* @velo_box_bool(i1)\n";
    out_ << "declare i8* @velo_box_char(i32)\n";
    out_ << "declare i8* @velo_box_string(%VeloString*)\n";
    out_ << "declare i64 @velo_unbox_int(i8*)\n";
    out_ << "declare double @velo_unbox_float(i8*)\n";
    out_ << "declare i1 @velo_unbox_bool(i8*)\n";
    out_ << "declare i32 @velo_unbox_char(i8*)\n";
    out_ << "declare %VeloString* @velo_unbox_string(i8*)\n";
    out_ << "declare i1 @velo_test_execute(void ()*, i8*)\n";
    out_ << "declare i8* @velo_test_last_failure()\n";
    out_ << "declare void @velo_test_assert_fail(i8*, i8*, i64, i64)\n";
    out_ << "declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)\n";
    out_ << "declare { i64, i1 } @llvm.ssub.with.overflow.i64(i64, i64)\n";
    out_ << "declare { i64, i1 } @llvm.smul.with.overflow.i64(i64, i64)\n";
    out_ << "\n";
}

static __attribute__((unused)) std::string sanitizeSymPlaceholder(const std::string &s) { return s; }
static std::string sanitizeSym(const std::string &s) {
    std::string out;
    for (char c : s) {
        if (isalnum((unsigned char)c) || c == '_' || c == '$') out += c;
        else out += '_';
    }
    return out;
}

std::string Codegen::structKeyFor(const StructDecl *sd) const {
    if (!sd) return "";
    auto it = structModule_.find(sd);
    std::string mod = it == structModule_.end() ? "" : it->second;
    return sanitizeSym(mod + "_" + sd->name);
}

static std::string structTypeName(const StructDecl *sd, const std::string &key) {
    (void)sd;
    return "%struct." + key;
}

const StructDecl* Codegen::findStruct(const std::string &name) {
    auto mit = moduleStructs_.find(currentModule_);
    if (mit != moduleStructs_.end()) {
        auto it = mit->second.find(name);
        if (it != mit->second.end()) return it->second;
    }
    if (currentFile_) {
        for (const auto &import : currentFile_->imports) {
            auto module = moduleStructs_.find(import.name);
            if (module == moduleStructs_.end()) continue;
            auto structure = module->second.find(name);
            if (structure != module->second.end() && structure->second->isExport) return structure->second;
        }
    }
    for (auto &kv : moduleStructs_) {
        auto it = kv.second.find(name);
        if (it != kv.second.end()) return it->second;
    }
    return nullptr;
}

const FunctionDecl* Codegen::findFunction(const std::string &module, const std::string &name) {
    auto mit = moduleFuncs_.find(module);
    if (mit == moduleFuncs_.end()) return nullptr;
    auto it = mit->second.find(name);
    return it == mit->second.end() ? nullptr : it->second;
}

std::string Codegen::funcSymbol(const std::string &module, const std::string &name) const {
    return "v$" + sanitizeSym(module.empty() ? "main" : module) + "$" + sanitizeSym(name);
}
std::string Codegen::globalSymbol(const std::string &module, const std::string &name) const {
    return "@g$" + sanitizeSym(module) + "$" + sanitizeSym(name);
}
std::string Codegen::cloneSymbol(const StructDecl *sd) const {
    return "clone$" + structKeyFor(sd);
}
std::string Codegen::equalSymbol(const StructDecl *sd) const {
    return "eq$" + structKeyFor(sd);
}

// ------------------------------------------------------------------
// Type inference (lightweight, codegen-side; sema already validated)
// ------------------------------------------------------------------

TypeRef Codegen::inferType(const Expr &e) {
    if (e.enumConstruction) return e.enumConstruction->type;
    if (auto *tuple = std::get_if<ExprTuple>(&e.node)) {
        TypeRef type{"<tuple>", {}};
        for (const auto &element : tuple->elements) type.args.push_back(inferType(*element));
        return type;
    }
    if (std::holds_alternative<ExprIntLit>(e.node)) return TypeRef{"Int", {}};
    if (std::holds_alternative<ExprFloatLit>(e.node)) return TypeRef{"Float", {}};
    if (std::holds_alternative<ExprStringLit>(e.node)) return TypeRef{"String", {}};
    if (std::holds_alternative<ExprCharLit>(e.node)) return TypeRef{"Char", {}};
    if (std::holds_alternative<ExprBoolLit>(e.node)) return TypeRef{"Bool", {}};
    if (std::holds_alternative<ExprNoneLit>(e.node)) {
        if (hasExpected_ && isOption(expectedType_)) return expectedType_;
        return TypeRef{"Option", {TypeRef{"<unknown>", {}}}};
    }
    if (auto *n = std::get_if<ExprName>(&e.node)) {
        if (VarInfo *v = lookupVar(n->name)) return v->type;
        auto mit = moduleGlobals_.find(currentModule_);
        if (mit != moduleGlobals_.end()) {
            auto it = mit->second.find(n->name);
            if (it != mit->second.end()) return it->second.type;
        }
        return TypeRef{"<unknown>", {}};
    }
    if (auto *u = std::get_if<ExprUnary>(&e.node)) {
        if (u->op == "not") return TypeRef{"Bool", {}};
        return inferType(*u->operand);
    }
    if (auto *b = std::get_if<ExprBinary>(&e.node)) {
        const std::string &op = b->op;
        if (op == "and" || op == "or" || op == "==" || op == "!=" || op == "<" || op == "<=" || op == ">" || op == ">=")
            return TypeRef{"Bool", {}};
        TypeRef lt = inferType(*b->left);
        if (lt.isUnknown()) return inferType(*b->right);
        return lt;
    }
    if (auto *c = std::get_if<ExprCall>(&e.node)) {
        if (c->resolved) return substituteType(c->resolved->result, typeBindings_);
        if (auto *nm = std::get_if<ExprName>(&c->callee->node)) {
            if (const FunctionDecl *fn = findFunction(currentModule_, nm->name)) {
                if (fn->returnType) return resolveTypeNode(*fn->returnType);
                return TypeRef{"Void", {}};
            }
        }
        if (auto *mem = std::get_if<ExprMember>(&c->callee->node)) {
            if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
                std::string mod = mn->name, fnm = mem->member;
                if (mod == "Console" && (fnm == "WriteLine" || fnm == "Write")) return TypeRef{"Result", {TypeRef{"Void", {}}, TypeRef{"IOError", {}}}};
                if (mod == "Console" && fnm == "ReadLine") return TypeRef{"Result", {TypeRef{"Option", {TypeRef{"String", {}}}}, TypeRef{"IOError", {}}}};
                if (mod == "Process" && fnm == "Arguments") return TypeRef{"List", {TypeRef{"String", {}}}};
                if (mod == "Core" && fnm == "ToFloat") return TypeRef{"Float", {}};
                if (mod == "Core" && fnm == "ToFloatExact") return TypeRef{"Result", {TypeRef{"Float", {}}, TypeRef{"ConversionError", {}}}};
                if (mod == "Core" && fnm == "ToInt") return TypeRef{"Result", {TypeRef{"Int", {}}, TypeRef{"ConversionError", {}}}};
                if (mod == "Core" && fnm == "ToString") return TypeRef{"String", {}};
                if (mod == "CoreText" && fnm == "Length") return TypeRef{"Int", {}};
                if (mod == "CoreText" && (fnm == "Contains" || fnm == "StartsWith" || fnm == "EndsWith")) return TypeRef{"Bool", {}};
                if (mod == "CoreText" && fnm == "Trim") return TypeRef{"String", {}};
                if (mod == "CoreText" && fnm == "Split") return TypeRef{"Result", {TypeRef{"List", {TypeRef{"String", {}}}}, TypeRef{"TextError", {}}}};
                if (mod == "CoreText" && fnm == "ParseInt") return TypeRef{"Result", {TypeRef{"Int", {}}, TypeRef{"TextError", {}}}};
                if (mod == "CoreText" && fnm == "ParseFloat") return TypeRef{"Result", {TypeRef{"Float", {}}, TypeRef{"TextError", {}}}};
                if (mod == "CoreCollections" && fnm == "Length") return TypeRef{"Int", {}};
                if (mod == "CoreCollections" && fnm == "Get" && !c->args.empty()) {
                    auto list = inferType(*c->args[0]);
                    if (isList(list)) return TypeRef{"Option", {list.args[0]}};
                }
                if (mod == "CoreCollections" && fnm == "Concat" && c->args.size() == 2) {
                    auto list = inferType(*c->args[0]);
                    return isList(list) && !list.args[0].isUnknown() ? list : inferType(*c->args[1]);
                }
                if (mod == "CoreCollections" && (fnm == "Append" || fnm == "RemoveAt" || fnm == "Insert" || fnm == "Remove")) {
                    if (!c->args.empty()) return inferType(*c->args[0]);
                }
                if (mod == "CoreCollections" && fnm == "ContainsKey") return TypeRef{"Bool", {}};
                if (mod == "CoreFileSystem" && fnm == "ReadText") return TypeRef{"Result", {TypeRef{"String", {}}, TypeRef{"IOError", {}}}};
                if (mod == "CoreFileSystem" && fnm == "WriteText") return TypeRef{"Result", {TypeRef{"Void", {}}, TypeRef{"IOError", {}}}};
                if (mod == "CoreFileSystem" && fnm == "ListDirectory") return TypeRef{"Result", {TypeRef{"List", {TypeRef{"String", {}}}}, TypeRef{"IOError", {}}}};
                if (mod == "CoreFileSystem" && fnm == "CreateDirectory") return TypeRef{"Result", {TypeRef{"Void", {}}, TypeRef{"IOError", {}}}};
                if (mod == "CoreMath" && fnm == "Abs") { if (!c->args.empty()) return inferType(*c->args[0]); }
                if (mod == "CoreMath" && (fnm == "Min" || fnm == "Max")) { if (!c->args.empty()) return inferType(*c->args[0]); }
                if (mod == "CoreMath" && (fnm == "Floor" || fnm == "Ceil" || fnm == "Round")) return TypeRef{"Float", {}};
                if (mod == "CoreMath" && fnm == "Sqrt") return TypeRef{"Result", {TypeRef{"Float", {}}, TypeRef{"MathError", {}}}};
                if (mod == "CoreTesting") return TypeRef{"Void", {}};
                if (const FunctionDecl *fn = findFunction(mod, fnm)) {
                    if (fn->returnType) return resolveTypeNode(*fn->returnType);
                    return TypeRef{"Void", {}};
                }
            }
        }
        return TypeRef{"<unknown>", {}};
    }
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) {
        TypeRef ot = inferType(*ix->object);
        if (isList(ot)) return ot.args[0];
        if (isMap(ot)) return TypeRef{"Option", {ot.args[1]}};
        return TypeRef{"<unknown>", {}};
    }
    if (auto *m = std::get_if<ExprMember>(&e.node)) {
        if (auto *mn = std::get_if<ExprName>(&m->object->node)) {
            auto mit = moduleGlobals_.find(mn->name);
            if (mit != moduleGlobals_.end()) {
                auto it = mit->second.find(m->member);
                if (it != mit->second.end()) return it->second.type;
            }
        }
        TypeRef ot = inferType(*m->object);
        if (isErrorType(ot.name) || ot.name == "<unknown>") {
            if (m->member == "Code" || m->member == "Message") return TypeRef{"String", {}};
        }
        if (const StructDecl *sd = findStruct(ot.name)) {
            auto bindings = bindTypeArguments(sd->typeParameters, ot.args);
            for (auto &f : sd->fields) if (f.name == m->member) return typeFromNode(f.type, bindings);
        }
        return TypeRef{"<unknown>", {}};
    }
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) {
        return resolveTypeNode(TypeNode{si->name, si->typeArguments, e.loc});
    }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) {
        if (ll->elements.empty()) {
            if (hasExpected_ && expectedType_.name == "List") return expectedType_;
            if (hasExpected_ && expectedType_.name == "Map") return expectedType_;
            return TypeRef{"List", {TypeRef{"<unknown>", {}}}};
        }
        return TypeRef{"List", {inferType(*ll->elements[0])}};
    }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) {
        if (ml->entries.empty()) {
            if (hasExpected_ && expectedType_.name == "Map") return expectedType_;
            return TypeRef{"Map", {TypeRef{"<unknown>", {}}, TypeRef{"<unknown>", {}}}};
        }
        return TypeRef{"Map", {inferType(*ml->entries[0].key), inferType(*ml->entries[0].value)}};
    }
    if (auto *v = std::get_if<ExprVariant>(&e.node)) {
        TypeRef inner = inferType(*v->value);
        if (v->variant == "Some") {
            if (hasExpected_ && isOption(expectedType_)) return expectedType_;
            return TypeRef{"Option", {inner}};
        }
        if (v->variant == "Ok") {
            if (hasExpected_ && isResult(expectedType_)) return expectedType_;
            return TypeRef{"Result", {inner, TypeRef{"<unknown>", {}}}};
        }
        if (v->variant == "Err") {
            if (hasExpected_ && isResult(expectedType_)) return expectedType_;
            return TypeRef{"Result", {TypeRef{"<unknown>", {}}, inner}};
        }
    }
    if (auto *g = std::get_if<ExprGroup>(&e.node)) return inferType(*g->inner);
    return TypeRef{"<unknown>", {}};
}

// ------------------------------------------------------------------
// Clone / box / unbox helpers
// ------------------------------------------------------------------

Codegen::RVal Codegen::emitClone(RVal v, const TypeRef &t) {
    if (!isManagedComposite(t)) return v;
    if (t.name == "String") return v; /* strings are immutable */
    std::string r = newTmp();
    if (t.name == "List") {
        out_ << "  " << r << " = call %VeloList* @velo_list_clone(%VeloList* " << v.val << ")\n";
    } else if (t.name == "Map") {
        out_ << "  " << r << " = call %VeloMap* @velo_map_clone(%VeloMap* " << v.val << ")\n";
    } else if (t.name == "Option") {
        out_ << "  " << r << " = call %VeloOption* @velo_option_clone(%VeloOption* " << v.val << ")\n";
    } else if (t.name == "Result") {
        out_ << "  " << r << " = call %VeloResult* @velo_result_clone(%VeloResult* " << v.val << ")\n";
    } else {
        out_ << "  " << r << " = call i8* @velo_value_clone(i8* " << v.val << ")\n";
    }
    return {r, t};
}

Codegen::RVal Codegen::emitBox(RVal v, const TypeRef &t) {
    std::string r;
    if (isPrim(t, "Int")) { r = newTmp(); out_ << "  " << r << " = call i8* @velo_box_int(i64 " << v.val << ")\n"; }
    else if (isPrim(t, "Float")) { r = newTmp(); out_ << "  " << r << " = call i8* @velo_box_float(double " << v.val << ")\n"; }
    else if (isPrim(t, "Bool")) { r = newTmp(); out_ << "  " << r << " = call i8* @velo_box_bool(i1 " << v.val << ")\n"; }
    else if (isPrim(t, "Char")) { r = newTmp(); out_ << "  " << r << " = call i8* @velo_box_char(i32 " << v.val << ")\n"; }
    else if (isPrim(t, "String")) { r = newTmp(); out_ << "  " << r << " = call i8* @velo_box_string(%VeloString* " << v.val << ")\n"; }
    else if (isManagedComposite(t)) {
        RVal c = emitClone(v, t);
        if (llvmType(t) == "i8*") r = c.val;
        else { r = newTmp(); out_ << "  " << r << " = bitcast " << llvmType(t) << " " << c.val << " to i8*\n"; }
    } else if (isErrorType(t.name) || llvmType(t) == "i8*") {
        r = v.val;
    } else {
        r = newTmp();
        out_ << "  " << r << " = call i8* @velo_box_int(i64 0)\n";
    }
    return {r, TypeRef{"i8*", {}}};
}

Codegen::RVal Codegen::emitUnbox(const std::string &raw, const TypeRef &t) {
    if (isPrim(t, "Int")) { std::string v = newTmp(); out_ << "  " << v << " = call i64 @velo_unbox_int(i8* " << raw << ")\n"; return {v, t}; }
    if (isPrim(t, "Float")) { std::string v = newTmp(); out_ << "  " << v << " = call double @velo_unbox_float(i8* " << raw << ")\n"; return {v, t}; }
    if (isPrim(t, "Bool")) { std::string v = newTmp(); out_ << "  " << v << " = call i1 @velo_unbox_bool(i8* " << raw << ")\n"; return {v, t}; }
    if (isPrim(t, "Char")) { std::string v = newTmp(); out_ << "  " << v << " = call i32 @velo_unbox_char(i8* " << raw << ")\n"; return {v, t}; }
    if (isPrim(t, "String")) { std::string v = newTmp(); out_ << "  " << v << " = call %VeloString* @velo_unbox_string(i8* " << raw << ")\n"; return {v, t}; }
    std::string lt = llvmType(t);
    if (lt == "i8*") return {raw, t};
    std::string v = newTmp();
    out_ << "  " << v << " = bitcast i8* " << raw << " to " << lt << "\n";
    return {v, t};
}

std::string Codegen::emitBoxed(const std::string &raw, const TypeRef &t) {
    return emitUnbox(raw, t).val;
}

// ------------------------------------------------------------------
// Expressions
// ------------------------------------------------------------------

Codegen::RVal Codegen::emitArith(const std::string &op, RVal l, RVal r, const SourceLocation &loc) {
    TypeRef ty = l.type;
    if (isPrim(ty, "Int")) {
        if (op == "+" || op == "-" || op == "*") {
            std::string intr = op == "+" ? "@llvm.sadd.with.overflow.i64" : op == "-" ? "@llvm.ssub.with.overflow.i64" : "@llvm.smul.with.overflow.i64";
            std::string pair = newTmp();
            out_ << "  " << pair << " = call { i64, i1 } " << intr << "(i64 " << l.val << ", i64 " << r.val << ")\n";
            std::string v = newTmp(), ov = newTmp();
            out_ << "  " << v << " = extractvalue { i64, i1 } " << pair << ", 0\n";
            out_ << "  " << ov << " = extractvalue { i64, i1 } " << pair << ", 1\n";
            std::string ovBB = newLabel("ovf."), okBB = newLabel("ovf.ok.");
            out_ << "  br i1 " << ov << ", label %" << ovBB << ", label %" << okBB << "\n";
            out_ << ovBB << ":\n";
            out_ << emitPanicCall("overflow", op == "+" ? "addition" : op == "-" ? "subtraction" : "multiplication", loc);
            out_ << okBB << ":\n";
            return {v, ty};
        }
        if (op == "/" || op == "%") {
            std::string zero = newTmp();
            out_ << "  " << zero << " = icmp eq i64 " << r.val << ", 0\n";
            std::string zBB = newLabel("div.zero."), nzBB = newLabel("div.nz.");
            out_ << "  br i1 " << zero << ", label %" << zBB << ", label %" << nzBB << "\n";
            out_ << zBB << ":\n";
            out_ << emitPanicCall("divzero", "", loc);
            out_ << nzBB << ":\n";
            std::string isMin = newTmp(), isNeg1 = newTmp(), both = newTmp();
            out_ << "  " << isMin << " = icmp eq i64 " << l.val << ", -9223372036854775808\n";
            out_ << "  " << isNeg1 << " = icmp eq i64 " << r.val << ", -1\n";
            out_ << "  " << both << " = and i1 " << isMin << ", " << isNeg1 << "\n";
            std::string ovBB = newLabel("div.ov."), okBB = newLabel("div.ok.");
            out_ << "  br i1 " << both << ", label %" << ovBB << ", label %" << okBB << "\n";
            out_ << ovBB << ":\n";
            out_ << emitPanicCall("overflow", op == "/" ? "division" : "remainder", loc);
            out_ << okBB << ":\n";
            std::string v = newTmp();
            out_ << "  " << v << " = " << (op == "/" ? "sdiv" : "srem") << " i64 " << l.val << ", " << r.val << "\n";
            return {v, ty};
        }
    }
    if (isPrim(ty, "Float")) {
        std::string instr = op == "+" ? "fadd" : op == "-" ? "fsub" : op == "*" ? "fmul" : "fdiv";
        std::string v = newTmp();
        out_ << "  " << v << " = " << instr << " double " << l.val << ", " << r.val << "\n";
        return {v, ty};
    }
    if (isPrim(ty, "String") && op == "+") {
        std::string v = newTmp();
        out_ << "  " << v << " = call %VeloString* @velo_string_concat(%VeloString* " << l.val << ", %VeloString* " << r.val << ")\n";
        return {v, ty};
    }
    return l;
}

Codegen::RVal Codegen::emitCompare(const std::string &op, RVal l, RVal r, const SourceLocation &loc) {
    TypeRef ty = l.type;
    bool eq = (op == "==");
    if (isPrim(ty, "Int") || isPrim(ty, "Char") || isPrim(ty, "Bool")) {
        std::string v = newTmp();
        out_ << "  " << v << " = icmp " << (eq ? "eq" : "ne") << " " << llvmType(ty) << " " << l.val << ", " << r.val << "\n";
        return {v, TypeRef{"Bool", {}}};
    }
    if (isPrim(ty, "Float")) {
        std::string v = newTmp();
        out_ << "  " << v << " = fcmp " << (eq ? "oeq" : "une") << " double " << l.val << ", " << r.val << "\n";
        return {v, TypeRef{"Bool", {}}};
    }
    if (isPrim(ty, "String")) {
        std::string v = newTmp();
        out_ << "  " << v << " = call i1 @velo_string_eq(%VeloString* " << l.val << ", %VeloString* " << r.val << ")\n";
        if (!eq) { std::string n = newTmp(); out_ << "  " << n << " = xor i1 " << v << ", 1\n"; return {n, TypeRef{"Bool", {}}}; }
        return {v, TypeRef{"Bool", {}}};
    }
    std::string la = newTmp(), lb = newTmp(), v = newTmp();
    auto toI8 = [&](const std::string &val, const TypeRef &t) {
        if (llvmType(t) == "i8*") return val;
        std::string o = newTmp();
        out_ << "  " << o << " = bitcast " << llvmType(t) << " " << val << " to i8*\n";
        return o;
    };
    if (ty.name == "<unknown>") {
        // best effort pointer compare
        if (llvmType(ty) != "i8*") return {"0", TypeRef{"Bool", {}}};
    }
    std::string ca = toI8(l.val, l.type), cb = toI8(r.val, r.type);
    out_ << "  " << v << " = call i1 @velo_value_equal(i8* " << ca << ", i8* " << cb << ")\n";
    if (!eq) { std::string n = newTmp(); out_ << "  " << n << " = xor i1 " << v << ", 1\n"; return {n, TypeRef{"Bool", {}}}; }
    return {v, TypeRef{"Bool", {}}};
}

Codegen::RVal Codegen::emitUnary(const ExprUnary &u, const SourceLocation &loc) {
    if (u.op == "not") {
        RVal v = emitExpr(*u.operand);
        std::string r = newTmp();
        out_ << "  " << r << " = xor i1 " << v.val << ", 1\n";
        return {r, TypeRef{"Bool", {}}};
    }
    if (u.op == "-") {
        // special case: direct minimum Int literal
        if (auto *il = std::get_if<ExprIntLit>(&u.operand->node)) {
            if (il->text == "9223372036854775808") return {"-9223372036854775808", TypeRef{"Int", {}}};
        }
        RVal v = emitExpr(*u.operand);
        if (isPrim(v.type, "Int")) {
            std::string isMin = newTmp();
            out_ << "  " << isMin << " = icmp eq i64 " << v.val << ", -9223372036854775808\n";
            std::string ovBB = newLabel("neg.ov."), okBB = newLabel("neg.ok.");
            out_ << "  br i1 " << isMin << ", label %" << ovBB << ", label %" << okBB << "\n";
            out_ << ovBB << ":\n";
            out_ << emitPanicCall("overflow", "negation", loc);
            out_ << okBB << ":\n";
            std::string r = newTmp();
            out_ << "  " << r << " = sub i64 0, " << v.val << "\n";
            return {r, TypeRef{"Int", {}}};
        }
        if (isPrim(v.type, "Float")) {
            std::string r = newTmp();
            out_ << "  " << r << " = fneg double " << v.val << "\n";
            return {r, TypeRef{"Float", {}}};
        }
        return v;
    }
    return emitExpr(*u.operand);
}

Codegen::RVal Codegen::emitBinary(const ExprBinary &b, const SourceLocation &loc) {
    const std::string &op = b.op;
    if (op == "and" || op == "or") {
        RVal l = emitExpr(*b.left);
        std::string rhsBB = newLabel("sc.rhs."), endBB = newLabel("sc.end.");
        std::string resPtr = newTmp();
        out_ << "  " << resPtr << " = alloca i1\n";
        out_ << "  store i1 " << l.val << ", i1* " << resPtr << "\n";
        if (op == "and") out_ << "  br i1 " << l.val << ", label %" << rhsBB << ", label %" << endBB << "\n";
        else out_ << "  br i1 " << l.val << ", label %" << endBB << ", label %" << rhsBB << "\n";
        out_ << rhsBB << ":\n";
        RVal r = emitExpr(*b.right);
        out_ << "  store i1 " << r.val << ", i1* " << resPtr << "\n";
        out_ << "  br label %" << endBB << "\n";
        out_ << endBB << ":\n";
        std::string res = newTmp();
        out_ << "  " << res << " = load i1, i1* " << resPtr << "\n";
        return {res, TypeRef{"Bool", {}}};
    }
    RVal l = emitExpr(*b.left);
    RVal r = emitExpr(*b.right);
    if (op == "+" || op == "-" || op == "*" || op == "/" || op == "%") return emitArith(op, l, r, loc);
    if (op == "==" || op == "!=") return emitCompare(op, l, r, loc);
    if (op == "<" || op == "<=" || op == ">" || op == ">=") {
        if (isPrim(l.type, "Int")) {
            std::string pred = op == "<" ? "slt" : op == "<=" ? "sle" : op == ">" ? "sgt" : "sge";
            std::string v = newTmp();
            out_ << "  " << v << " = icmp " << pred << " i64 " << l.val << ", " << r.val << "\n";
            return {v, TypeRef{"Bool", {}}};
        }
        if (isPrim(l.type, "Float")) {
            std::string pred = op == "<" ? "olt" : op == "<=" ? "ole" : op == ">" ? "ogt" : "oge";
            std::string v = newTmp();
            out_ << "  " << v << " = fcmp " << pred << " double " << l.val << ", " << r.val << "\n";
            return {v, TypeRef{"Bool", {}}};
        }
    }
    return l;
}

Codegen::RVal Codegen::emitExpr(const Expr &e) {
    if (e.enumConstruction) {
        const auto &construction = *e.enumConstruction;
        if (auto *call = std::get_if<ExprCall>(&e.node)) {
            return emitAggregate(construction.type, construction.variant, call->args, construction.parameters);
        }
        return emitAggregate(construction.type, construction.variant, {}, {});
    }
    if (auto *tuple = std::get_if<ExprTuple>(&e.node)) {
        auto type = hasExpected_ && expectedType_.name == "<tuple>" ? expectedType_ : inferType(e);
        return emitAggregate(type, 0, tuple->elements, type.args);
    }
    if (auto *il = std::get_if<ExprIntLit>(&e.node)) {
        if (il->text == "9223372036854775808") return {"-9223372036854775808", TypeRef{"Int", {}}};
        return {il->text, TypeRef{"Int", {}}};
    }
    if (auto *fl = std::get_if<ExprFloatLit>(&e.node)) {
        char *end = nullptr;
        double dv = strtod(fl->text.c_str(), &end);
        char buf[64];
        snprintf(buf, sizeof(buf), "%0.17e", dv);
        return {std::string(buf), TypeRef{"Float", {}}};
    }
    if (auto *sl = std::get_if<ExprStringLit>(&e.node)) {
        auto makeFromCStr = [&](const std::string &s) {
            std::string g = emitStringConst(s);
            size_t n = s.size() + 1;
            std::string p = newTmp();
            out_ << "  " << p << " = getelementptr inbounds [" << n << " x i8], [" << n << " x i8]* " << g << ", i64 0, i64 0\n";
            std::string v = newTmp();
            out_ << "  " << v << " = call %VeloString* @velo_string_from_bytes(i8* " << p << ", i64 " << s.size() << ")\n";
            return v;
        };
        auto valueToString = [&](RVal v) -> std::string {
            if (isPrim(v.type, "String")) return v.val;
            std::string out = newTmp();
            if (isPrim(v.type, "Int")) out_ << "  " << out << " = call %VeloString* @velo_string_from_int(i64 " << v.val << ")\n";
            else if (isPrim(v.type, "Float")) out_ << "  " << out << " = call %VeloString* @velo_string_from_float(double " << v.val << ")\n";
            else if (isPrim(v.type, "Bool")) out_ << "  " << out << " = call %VeloString* @velo_string_from_bool(i1 " << v.val << ")\n";
            else if (isPrim(v.type, "Char")) out_ << "  " << out << " = call %VeloString* @velo_string_from_char(i32 " << v.val << ")\n";
            else out_ << "  " << out << " = call %VeloString* @velo_string_from_cstr(i8* " << emitCStr("") << ")\n";
            return out;
        };
        if (!sl->hasInterp) {
            return {makeFromCStr(sl->value), TypeRef{"String", {}}};
        }
        std::string cur = makeFromCStr(sl->parts.empty() ? "" : sl->parts[0]);
        for (size_t i = 0; i < sl->interpNames.size(); i++) {
            std::string nm = sl->interpNames[i];
            RVal v;
            if (VarInfo *vi = lookupVar(nm)) {
                std::string val = newTmp();
                out_ << "  " << val << " = load " << llvmType(vi->type) << ", " << llvmType(vi->type) << "* " << vi->ptr << "\n";
                v = {val, vi->type};
            } else {
                auto mit = moduleGlobals_.find(currentModule_);
                if (mit != moduleGlobals_.end() && mit->second.count(nm)) {
                    auto &gi = mit->second[nm];
                    std::string val = newTmp();
                    out_ << "  " << val << " = load " << llvmType(gi.type) << ", " << llvmType(gi.type) << "* " << gi.symbol << "\n";
                    v = {val, gi.type};
                } else {
                    v = {makeFromCStr(""), TypeRef{"String", {}}};
                }
            }
            std::string sv = valueToString(v);
            std::string nxt = newTmp();
            out_ << "  " << nxt << " = call %VeloString* @velo_string_concat(%VeloString* " << cur << ", %VeloString* " << sv << ")\n";
            cur = nxt;
            if (i + 1 < sl->parts.size() && !sl->parts[i + 1].empty()) {
                std::string pv = makeFromCStr(sl->parts[i + 1]);
                std::string n2 = newTmp();
                out_ << "  " << n2 << " = call %VeloString* @velo_string_concat(%VeloString* " << cur << ", %VeloString* " << pv << ")\n";
                cur = n2;
            }
        }
        return {cur, TypeRef{"String", {}}};
    }
    if (auto *cl = std::get_if<ExprCharLit>(&e.node)) {
        uint32_t cp = 0;
        const std::string &v = cl->value;
        if (!v.empty()) {
            unsigned char b = (unsigned char)v[0];
            if ((b & 0x80) == 0) cp = b;
            else if ((b & 0xE0) == 0xC0 && v.size() >= 2) cp = ((b & 0x1F) << 6) | ((unsigned char)v[1] & 0x3F);
            else if ((b & 0xF0) == 0xE0 && v.size() >= 3) cp = ((b & 0x0F) << 12) | (((unsigned char)v[1] & 0x3F) << 6) | ((unsigned char)v[2] & 0x3F);
            else if ((b & 0xF8) == 0xF0 && v.size() >= 4) cp = ((b & 0x07) << 18) | (((unsigned char)v[1] & 0x3F) << 12) | (((unsigned char)v[2] & 0x3F) << 6) | ((unsigned char)v[3] & 0x3F);
        }
        return {std::to_string((int32_t)cp), TypeRef{"Char", {}}};
    }
    if (auto *bl = std::get_if<ExprBoolLit>(&e.node)) return {bl->value ? "1" : "0", TypeRef{"Bool", {}}};
    if (std::holds_alternative<ExprNoneLit>(e.node)) {
        TypeRef t;
        if (hasExpected_ && isOption(expectedType_)) t = expectedType_;
        else t = TypeRef{"Option", {TypeRef{"<unknown>", {}}}};
        std::string v = newTmp();
        out_ << "  " << v << " = call %VeloOption* @velo_option_none()\n";
        return {v, t};
    }
    if (auto *nm = std::get_if<ExprName>(&e.node)) {
        if (VarInfo *vi = lookupVar(nm->name)) {
            std::string v = newTmp();
            out_ << "  " << v << " = load " << llvmType(vi->type) << ", " << llvmType(vi->type) << "* " << vi->ptr << "\n";
            return {v, vi->type};
        }
        auto mit = moduleGlobals_.find(currentModule_);
        if (mit != moduleGlobals_.end()) {
            auto it = mit->second.find(nm->name);
            if (it != mit->second.end()) {
                std::string v = newTmp();
                out_ << "  " << v << " = load " << llvmType(it->second.type) << ", " << llvmType(it->second.type) << "* " << it->second.symbol << "\n";
                return {v, it->second.type};
            }
        }
        diags_.error("E1000", "Unknown name in codegen: " + nm->name, e.loc);
        return {"0", TypeRef{"Int", {}}};
    }
    if (auto *gr = std::get_if<ExprGroup>(&e.node)) return emitExpr(*gr->inner);
    if (auto *un = std::get_if<ExprUnary>(&e.node)) return emitUnary(*un, e.loc);
    if (auto *bin = std::get_if<ExprBinary>(&e.node)) return emitBinary(*bin, e.loc);
    if (auto *call = std::get_if<ExprCall>(&e.node)) return emitCall(*call, e.loc);
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) {
        RVal obj = emitExpr(*ix->object);
        RVal idx = emitExpr(*ix->index);
        if (isList(obj.type)) {
            TypeRef elem = obj.type.args[0];
            std::string len = newTmp();
            out_ << "  " << len << " = call i64 @velo_list_length(%VeloList* " << obj.val << ")\n";
            std::string neg = newTmp(), tooBig = newTmp(), bad = newTmp();
            out_ << "  " << neg << " = icmp slt i64 " << idx.val << ", 0\n";
            out_ << "  " << tooBig << " = icmp sge i64 " << idx.val << ", " << len << "\n";
            out_ << "  " << bad << " = or i1 " << neg << ", " << tooBig << "\n";
            std::string badBB = newLabel("idx.bad."), okBB = newLabel("idx.ok.");
            out_ << "  br i1 " << bad << ", label %" << badBB << ", label %" << okBB << "\n";
            out_ << badBB << ":\n";
            out_ << emitPanicCall("index", "", e.loc, "i64 " + idx.val + ", i64 " + len);
            out_ << okBB << ":\n";
            std::string raw = newTmp();
            out_ << "  " << raw << " = call i8* @velo_list_get(%VeloList* " << obj.val << ", i64 " << idx.val << ")\n";
            return emitUnbox(raw, elem);
        }
        if (isMap(obj.type)) {
            RVal key = emitBox(idx, obj.type.args[0]);
            std::string res = newTmp();
            out_ << "  " << res << " = call %VeloOption* @velo_map_get(%VeloMap* " << obj.val << ", i8* " << key.val << ")\n";
            return {res, TypeRef{"Option", {obj.type.args[1]}}};
        }
        return {"0", TypeRef{"<unknown>", {}}};
    }
    if (auto *mem = std::get_if<ExprMember>(&e.node)) {
        // module-qualified global binding
        if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
            auto mit = moduleGlobals_.find(mn->name);
            if (mit != moduleGlobals_.end()) {
                auto it = mit->second.find(mem->member);
                if (it != mit->second.end()) {
                    std::string v = newTmp();
                    out_ << "  " << v << " = load " << llvmType(it->second.type) << ", " << llvmType(it->second.type) << "* " << it->second.symbol << "\n";
                    return {v, it->second.type};
                }
            }
        }
        RVal obj = emitExpr(*mem->object);
        if (isErrorType(obj.type.name) || mem->member == "Code" || mem->member == "Message") {
            const StructDecl *sdBefore = findStruct(obj.type.name);
            if (!sdBefore && (isErrorType(obj.type.name) || obj.type.name == "<unknown>")) {
                std::string r = newTmp();
                if (mem->member == "Code") out_ << "  " << r << " = call %VeloString* @velo_error_code(i8* " << obj.val << ")\n";
                else if (mem->member == "Message") out_ << "  " << r << " = call %VeloString* @velo_error_message(i8* " << obj.val << ")\n";
                else return {"0", TypeRef{"<unknown>", {}}};
                return {r, TypeRef{"String", {}}};
            }
        }
        if (const StructDecl *sd = findStruct(obj.type.name)) {
            auto bindings = bindTypeArguments(sd->typeParameters, obj.type.args);
            int idx = -1; TypeRef ft;
            for (size_t i = 0; i < sd->fields.size(); i++) {
                if (sd->fields[i].name == mem->member) { idx = (int)i; ft = typeFromNode(sd->fields[i].type, bindings); break; }
            }
            if (idx >= 0) {
                if (!sd->typeParameters.empty()) {
                    std::string raw = newTmp();
                    out_ << "  " << raw << " = call i8* @velo_aggregate_get(i8* " << obj.val << ", i64 " << idx << ")\n";
                    return emitUnbox(raw, ft);
                }
                std::string stName = structTypeName(sd, structKeyFor(sd));
                std::string typed = newTmp();
                out_ << "  " << typed << " = bitcast i8* " << obj.val << " to " << stName << "*\n";
                std::string fptr = newTmp();
                out_ << "  " << fptr << " = getelementptr inbounds " << stName << ", " << stName << "* " << typed << ", i32 0, i32 " << idx << "\n";
                std::string v = newTmp();
                out_ << "  " << v << " = load " << llvmType(ft) << ", " << llvmType(ft) << "* " << fptr << "\n";
                return {v, ft};
            }
        }
        return {"0", TypeRef{"<unknown>", {}}};
    }
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) {
        const StructDecl *sd = findStruct(si->name);
        if (!sd) return {"null", TypeRef{si->name, {}}};
        if (!sd->typeParameters.empty()) {
            auto type = resolveTypeNode(TypeNode{si->name, si->typeArguments, e.loc});
            auto bindings = bindTypeArguments(sd->typeParameters, type.args);
            std::string result = newTmp();
            out_ << "  " << result << " = call i8* @velo_aggregate_new(i32 0, i64 " << sd->fields.size() << ")\n";
            auto previousType = expectedType_;
            bool previouslyExpected = hasExpected_;
            for (size_t i = 0; i < sd->fields.size(); ++i) {
                const auto &field = sd->fields[i];
                auto initializer = std::ranges::find(si->fields, field.name, &FieldInit::name);
                auto fieldType = typeFromNode(field.type, bindings);
                expectedType_ = fieldType;
                hasExpected_ = true;
                auto value = emitExpr(*initializer->value);
                auto boxed = emitBox(value, fieldType);
                out_ << "  call void @velo_aggregate_set(i8* " << result << ", i64 " << i << ", i8* " << boxed.val << ")\n";
            }
            expectedType_ = previousType;
            hasExpected_ = previouslyExpected;
            return {result, type};
        }
        std::string stName = structTypeName(sd, structKeyFor(sd));
        std::string szptr = newTmp();
        out_ << "  " << szptr << " = getelementptr " << stName << ", " << stName << "* null, i32 1\n";
        std::string sz = newTmp();
        out_ << "  " << sz << " = ptrtoint " << stName << "* " << szptr << " to i64\n";
        std::string cloneFn = newTmp(), eqFn = newTmp(), memp = newTmp();
        out_ << "  " << cloneFn << " = bitcast i8* (i8*)* @" << cloneSymbol(sd) << " to i8*\n";
        out_ << "  " << eqFn << " = bitcast i1 (i8*, i8*)* @" << equalSymbol(sd) << " to i8*\n";
        out_ << "  " << memp << " = call i8* @velo_alloc_obj(i32 8, i8* " << cloneFn << ", i8* " << eqFn << ", i64 " << sz << ")\n";
        std::string typed = newTmp();
        out_ << "  " << typed << " = bitcast i8* " << memp << " to " << stName << "*\n";
        std::map<std::string, const Expr*> byName;
        for (auto &f : si->fields) byName[f.name] = f.value.get();
        for (size_t i = 0; i < sd->fields.size(); i++) {
            auto itf = byName.find(sd->fields[i].name);
            if (itf == byName.end()) continue;
            TypeRef ft = resolveTypeNode(sd->fields[i].type);
            bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
            hasExpected_ = true; expectedType_ = ft;
            RVal fv = emitExpr(*itf->second);
            hasExpected_ = prevHas; expectedType_ = prevExp;
            fv = emitClone(fv, ft);
            std::string fptr = newTmp();
            out_ << "  " << fptr << " = getelementptr inbounds " << stName << ", " << stName << "* " << typed << ", i32 0, i32 " << i << "\n";
            out_ << "  store " << llvmType(ft) << " " << fv.val << ", " << llvmType(ft) << "* " << fptr << "\n";
        }
        return {memp, TypeRef{si->name, {}}};
    }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) {
        if (ll->elements.empty() && hasExpected_ && expectedType_.name == "Map") {
            std::string mp = newTmp();
            out_ << "  " << mp << " = call %VeloMap* @velo_map_new()\n";
            return {mp, expectedType_};
        }
        TypeRef elemT = TypeRef{"<unknown>", {}};
        if (hasExpected_ && expectedType_.name == "List" && expectedType_.args.size() == 1) elemT = expectedType_.args[0];
        else if (!ll->elements.empty()) elemT = inferType(*ll->elements[0]);
        std::string lst = newTmp();
        out_ << "  " << lst << " = call %VeloList* @velo_list_new()\n";
        for (auto &el : ll->elements) {
            bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
            hasExpected_ = true; expectedType_ = elemT;
            RVal ev = emitExpr(*el);
            hasExpected_ = prevHas; expectedType_ = prevExp;
            TypeRef et = ev.type.name == "<unknown>" ? elemT : ev.type;
            RVal bx = emitBox(ev, et);
            out_ << "  call void @velo_list_append_inplace(%VeloList* " << lst << ", i8* " << bx.val << ")\n";
        }
        return {lst, TypeRef{"List", {elemT}}};
    }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) {
        TypeRef kt = TypeRef{"<unknown>", {}}, vt = TypeRef{"<unknown>", {}};
        if (hasExpected_ && expectedType_.name == "Map" && expectedType_.args.size() == 2) {
            kt = expectedType_.args[0]; vt = expectedType_.args[1];
        } else if (!ml->entries.empty()) {
            kt = inferType(*ml->entries[0].key); vt = inferType(*ml->entries[0].value);
        }
        std::string cur = newTmp();
        out_ << "  " << cur << " = call %VeloMap* @velo_map_new()\n";
        for (auto &en : ml->entries) {
            bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
            hasExpected_ = true; expectedType_ = kt;
            RVal k = emitExpr(*en.key);
            expectedType_ = vt;
            RVal v = emitExpr(*en.value);
            hasExpected_ = prevHas; expectedType_ = prevExp;
            RVal kb = emitBox(k, kt);
            RVal vb = emitBox(v, vt);
            std::string nxt = newTmp();
            out_ << "  " << nxt << " = call %VeloMap* @velo_map_insert(%VeloMap* " << cur << ", i8* " << kb.val << ", i8* " << vb.val << ")\n";
            cur = nxt;
        }
        return {cur, TypeRef{"Map", {kt, vt}}};
    }
    if (auto *vr = std::get_if<ExprVariant>(&e.node)) {
        TypeRef outT;
        TypeRef innerExpected = TypeRef{"<unknown>", {}};
        if (vr->variant == "Some") {
            if (hasExpected_ && isOption(expectedType_)) { outT = expectedType_; innerExpected = expectedType_.args[0]; }
            else outT = TypeRef{"Option", {inferType(*vr->value)}};
        } else if (vr->variant == "Ok") {
            if (hasExpected_ && isResult(expectedType_)) { outT = expectedType_; innerExpected = expectedType_.args[0]; }
            else outT = TypeRef{"Result", {inferType(*vr->value), TypeRef{"<unknown>", {}}}};
        } else {
            if (hasExpected_ && isResult(expectedType_)) { outT = expectedType_; innerExpected = expectedType_.args[1]; }
            else outT = TypeRef{"Result", {TypeRef{"<unknown>", {}}, inferType(*vr->value)}};
        }
        bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
        hasExpected_ = true; expectedType_ = innerExpected;
        RVal inner = emitExpr(*vr->value);
        hasExpected_ = prevHas; expectedType_ = prevExp;
        TypeRef it = inner.type.name == "<unknown>" ? innerExpected : inner.type;
        RVal boxed = emitBox(inner, it);
        std::string v = newTmp();
        if (vr->variant == "Some") out_ << "  " << v << " = call %VeloOption* @velo_option_some(i8* " << boxed.val << ")\n";
        else if (vr->variant == "Ok") out_ << "  " << v << " = call %VeloResult* @velo_result_ok(i8* " << boxed.val << ")\n";
        else out_ << "  " << v << " = call %VeloResult* @velo_result_err(i8* " << boxed.val << ")\n";
        return {v, outT};
    }
    return {"0", TypeRef{"Int", {}}};
}

// ------------------------------------------------------------------
// Calls
// ------------------------------------------------------------------

Codegen::RVal Codegen::emitCall(const ExprCall &c, const SourceLocation &loc) {
    if (c.resolved) {
        auto call = *c.resolved;
        for (auto &parameter : call.parameters) parameter = substituteType(parameter, typeBindings_);
        for (auto &argument : call.typeArguments) argument = substituteType(argument, typeBindings_);
        call.result = substituteType(call.result, typeBindings_);
        auto symbol = callSymbol(call);
        std::vector<RVal> arguments;
        const auto savedType = expectedType_;
        const bool savedExpected = hasExpected_;
        for (size_t i = 0; i < call.parameters.size(); ++i) {
            const auto &parameter = call.parameters[i];
            const Expr &argument = call.hasReceiver && i == 0
                ? *std::get<ExprMember>(c.callee->node).object
                : *c.args[i - call.hasReceiver];
            expectedType_ = parameter;
            hasExpected_ = true;
            auto value = emitExpr(argument);
            arguments.push_back(emitClone(value, parameter));
        }
        expectedType_ = savedType;
        hasExpected_ = savedExpected;
        std::string result;
        out_ << "  ";
        if (!isPrim(call.result, "Void")) {
            result = newTmp();
            out_ << result << " = ";
        }
        out_ << "call " << llvmType(call.result) << " @" << symbol << "(";
        for (size_t i = 0; i < arguments.size(); ++i) {
            if (i != 0) out_ << ", ";
            out_ << llvmType(call.parameters[i]) << " " << arguments[i].val;
        }
        out_ << ")\n";
        return {result, call.result};
    }
    if (auto *mem = std::get_if<ExprMember>(&c.callee->node)) {
        if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
            std::string mod = mn->name;
            std::string fnm = mem->member;
            auto argEval = [&](size_t i) -> RVal {
                if (i >= c.args.size()) return {"0", TypeRef{"Int", {}}};
                return emitExpr(*c.args[i]);
            };
            if (mod == "Console" && (fnm == "WriteLine" || fnm == "Write")) {
                RVal arg = argEval(0);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloResult* @" << (fnm == "WriteLine" ? "velo_console_write_line" : "velo_console_write") << "(%VeloString* " << arg.val << ")\n";
                return {r, TypeRef{"Result", {TypeRef{"Void", {}}, TypeRef{"IOError", {}}}}};
            }
            if (mod == "Console" && fnm == "ReadLine") {
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloResult* @velo_console_read_line()\n";
                return {r, TypeRef{"Result", {TypeRef{"Option", {TypeRef{"String", {}}}}, TypeRef{"IOError", {}}}}};
            }
            if (mod == "Process" && fnm == "Arguments") {
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloList* @velo_process_arguments()\n";
                return {r, TypeRef{"List", {TypeRef{"String", {}}}}};
            }
            if (mod == "Core" && fnm == "ToFloat") {
                RVal a = argEval(0); std::string r = newTmp();
                out_ << "  " << r << " = call double @velo_to_float(i64 " << a.val << ")\n";
                return {r, TypeRef{"Float", {}}};
            }
            if (mod == "Core" && fnm == "ToFloatExact") {
                RVal a = argEval(0);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloResult* @velo_to_float_exact(i64 " << a.val << ")\n";
                return {r, TypeRef{"Result", {TypeRef{"Float", {}}, TypeRef{"ConversionError", {}}}}};
            }
            if (mod == "Core" && fnm == "ToInt") {
                RVal a = argEval(0); std::string r = newTmp();
                out_ << "  " << r << " = call %VeloResult* @velo_to_int(double " << a.val << ")\n";
                return {r, TypeRef{"Result", {TypeRef{"Int", {}}, TypeRef{"ConversionError", {}}}}};
            }
            if (mod == "Core" && fnm == "ToString") {
                RVal a = argEval(0);
                if (isPrim(a.type, "String")) return a;
                std::string r = newTmp();
                if (isPrim(a.type, "Int")) out_ << "  " << r << " = call %VeloString* @velo_string_from_int(i64 " << a.val << ")\n";
                else if (isPrim(a.type, "Float")) out_ << "  " << r << " = call %VeloString* @velo_string_from_float(double " << a.val << ")\n";
                else if (isPrim(a.type, "Bool")) out_ << "  " << r << " = call %VeloString* @velo_string_from_bool(i1 " << a.val << ")\n";
                else if (isPrim(a.type, "Char")) out_ << "  " << r << " = call %VeloString* @velo_string_from_char(i32 " << a.val << ")\n";
                else out_ << "  " << r << " = call %VeloString* @velo_string_from_cstr(i8* " << emitCStr("") << ")\n";
                return {r, TypeRef{"String", {}}};
            }
            if (mod == "CoreText" && fnm == "Length") { RVal a = argEval(0); std::string r = newTmp(); out_ << "  " << r << " = call i64 @velo_string_length(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Int", {}}}; }
            if (mod == "CoreText" && fnm == "Contains") { RVal a = argEval(0), b = argEval(1); std::string r = newTmp(); out_ << "  " << r << " = call i1 @velo_string_contains(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r, TypeRef{"Bool", {}}}; }
            if (mod == "CoreText" && fnm == "StartsWith") { RVal a = argEval(0), b = argEval(1); std::string r = newTmp(); out_ << "  " << r << " = call i1 @velo_string_starts_with(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r, TypeRef{"Bool", {}}}; }
            if (mod == "CoreText" && fnm == "EndsWith") { RVal a = argEval(0), b = argEval(1); std::string r = newTmp(); out_ << "  " << r << " = call i1 @velo_string_ends_with(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r, TypeRef{"Bool", {}}}; }
            if (mod == "CoreText" && fnm == "Trim") { RVal a = argEval(0); std::string r = newTmp(); out_ << "  " << r << " = call %VeloString* @velo_string_trim(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"String", {}}}; }
            if (mod == "CoreText" && fnm == "Split") { RVal a = argEval(0), b = argEval(1); std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_string_split_result(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r, TypeRef{"Result", {TypeRef{"List", {TypeRef{"String", {}}}}, TypeRef{"TextError", {}}}}}; }
            if (mod == "CoreText" && fnm == "ParseInt") { RVal a = argEval(0); std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_string_parse_int(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result", {TypeRef{"Int", {}}, TypeRef{"TextError", {}}}}}; }
            if (mod == "CoreText" && fnm == "ParseFloat") { RVal a = argEval(0); std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_string_parse_float(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result", {TypeRef{"Float", {}}, TypeRef{"TextError", {}}}}}; }

            if (mod == "CoreCollections" && fnm == "Get") {
                RVal list = argEval(0), index = argEval(1);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloOption* @velo_list_get_option(%VeloList* "
                     << list.val << ", i64 " << index.val << ")\n";
                return {r, TypeRef{"Option", {list.type.args[0]}}};
            }
            if (mod == "CoreCollections" && fnm == "Concat") {
                RVal left = argEval(0), right = argEval(1);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloList* @velo_list_concat(%VeloList* "
                     << left.val << ", %VeloList* " << right.val << ")\n";
                return {r, left.type.args[0].isUnknown() ? right.type : left.type};
            }
            if (mod == "CoreCollections" && fnm == "Length") {
                RVal a = argEval(0);
                std::string r = newTmp();
                if (isMap(a.type)) out_ << "  " << r << " = call i64 @velo_map_length(%VeloMap* " << a.val << ")\n";
                else out_ << "  " << r << " = call i64 @velo_list_length(%VeloList* " << a.val << ")\n";
                return {r, TypeRef{"Int", {}}};
            }
            if (mod == "CoreCollections" && fnm == "Append") {
                RVal lst = argEval(0), v = argEval(1);
                TypeRef et = isList(lst.type) ? lst.type.args[0] : v.type;
                RVal bx = emitBox(v, et);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloList* @velo_list_append(%VeloList* " << lst.val << ", i8* " << bx.val << ")\n";
                return {r, lst.type};
            }
            if (mod == "CoreCollections" && fnm == "RemoveAt") {
                RVal lst = argEval(0), idx = argEval(1);
                std::string len = newTmp();
                out_ << "  " << len << " = call i64 @velo_list_length(%VeloList* " << lst.val << ")\n";
                std::string neg = newTmp(), big = newTmp(), bad = newTmp();
                out_ << "  " << neg << " = icmp slt i64 " << idx.val << ", 0\n";
                out_ << "  " << big << " = icmp sge i64 " << idx.val << ", " << len << "\n";
                out_ << "  " << bad << " = or i1 " << neg << ", " << big << "\n";
                std::string badBB = newLabel("rm.bad."), okBB = newLabel("rm.ok.");
                out_ << "  br i1 " << bad << ", label %" << badBB << ", label %" << okBB << "\n";
                out_ << badBB << ":\n";
                out_ << emitPanicCall("index", "", loc, "i64 " + idx.val + ", i64 " + len);
                out_ << okBB << ":\n";
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloList* @velo_list_remove_at(%VeloList* " << lst.val << ", i64 " << idx.val << ")\n";
                return {r, lst.type};
            }
            if (mod == "CoreCollections" && fnm == "Insert") {
                RVal mp = argEval(0), k = argEval(1), v = argEval(2);
                TypeRef kt = isMap(mp.type) ? mp.type.args[0] : k.type;
                TypeRef vt = isMap(mp.type) ? mp.type.args[1] : v.type;
                RVal kb = emitBox(k, kt), vb = emitBox(v, vt);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloMap* @velo_map_insert(%VeloMap* " << mp.val << ", i8* " << kb.val << ", i8* " << vb.val << ")\n";
                return {r, mp.type};
            }
            if (mod == "CoreCollections" && fnm == "Remove") {
                RVal mp = argEval(0), k = argEval(1);
                TypeRef kt = isMap(mp.type) ? mp.type.args[0] : k.type;
                RVal kb = emitBox(k, kt);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloMap* @velo_map_remove(%VeloMap* " << mp.val << ", i8* " << kb.val << ")\n";
                return {r, mp.type};
            }
            if (mod == "CoreCollections" && fnm == "ContainsKey") {
                RVal mp = argEval(0), k = argEval(1);
                TypeRef kt = isMap(mp.type) ? mp.type.args[0] : k.type;
                RVal kb = emitBox(k, kt);
                std::string r = newTmp();
                out_ << "  " << r << " = call i1 @velo_map_contains_key(%VeloMap* " << mp.val << ", i8* " << kb.val << ")\n";
                return {r, TypeRef{"Bool", {}}};
            }

            if (mod == "CoreFileSystem" && fnm == "ReadText") { RVal a = argEval(0); std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_read_text(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result", {TypeRef{"String", {}}, TypeRef{"IOError", {}}}}}; }
            if (mod == "CoreFileSystem" && fnm == "WriteText") { RVal a = argEval(0), b = argEval(1); std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_write_text(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r, TypeRef{"Result", {TypeRef{"Void", {}}, TypeRef{"IOError", {}}}}}; }
            if (mod == "CoreFileSystem" && fnm == "ListDirectory") { RVal a = argEval(0); std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_list_directory(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result", {TypeRef{"List", {TypeRef{"String", {}}}}, TypeRef{"IOError", {}}}}}; }
            if (mod == "CoreFileSystem" && fnm == "CreateDirectory") { RVal a = argEval(0); std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_create_directory(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result", {TypeRef{"Void", {}}, TypeRef{"IOError", {}}}}}; }

            if (mod == "CoreMath" && fnm == "Abs") {
                RVal a = argEval(0); std::string r = newTmp();
                if (isPrim(a.type, "Int")) out_ << "  " << r << " = call i64 @velo_math_abs_int(i64 " << a.val << ")\n";
                else out_ << "  " << r << " = call double @velo_math_abs_float(double " << a.val << ")\n";
                return {r, a.type};
            }
            if (mod == "CoreMath" && (fnm == "Min" || fnm == "Max")) {
                RVal a = argEval(0), b = argEval(1); std::string r = newTmp();
                if (isPrim(a.type, "Int")) out_ << "  " << r << " = call i64 @velo_math_" << (fnm == "Min" ? "min" : "max") << "_int(i64 " << a.val << ", i64 " << b.val << ")\n";
                else out_ << "  " << r << " = call double @velo_math_" << (fnm == "Min" ? "min" : "max") << "_float(double " << a.val << ", double " << b.val << ")\n";
                return {r, a.type};
            }
            if (mod == "CoreMath" && (fnm == "Floor" || fnm == "Ceil" || fnm == "Round")) {
                RVal a = argEval(0); std::string r = newTmp();
                out_ << "  " << r << " = call double @velo_math_" << (fnm == "Floor" ? "floor" : fnm == "Ceil" ? "ceil" : "round") << "(double " << a.val << ")\n";
                return {r, TypeRef{"Float", {}}};
            }
            if (mod == "CoreMath" && fnm == "Sqrt") {
                RVal a = argEval(0); std::string r = newTmp();
                out_ << "  " << r << " = call %VeloResult* @velo_math_sqrt(double " << a.val << ")\n";
                return {r, TypeRef{"Result", {TypeRef{"Float", {}}, TypeRef{"MathError", {}}}}};
            }

            if (mod == "CoreTesting" && (fnm == "AssertTrue" || fnm == "AssertFalse")) {
                RVal a = argEval(0);
                std::string cond = a.val;
                if (fnm == "AssertFalse") { cond = newTmp(); out_ << "  " << cond << " = xor i1 " << a.val << ", 1\n"; }
                std::string okBB = newLabel("assert.ok."), badBB = newLabel("assert.bad.");
                out_ << "  br i1 " << cond << ", label %" << okBB << ", label %" << badBB << "\n";
                out_ << badBB << ":\n";
                out_ << emitPanicCall("assert", fnm == "AssertTrue" ? "assertion failed: condition is false" : "assertion failed: condition is true", loc);
                out_ << okBB << ":\n";
                return {"0", TypeRef{"Void", {}}};
            }
            if (mod == "CoreTesting" && fnm == "AssertEqual") {
                RVal a = argEval(0), b = argEval(1);
                RVal cmp = emitCompare("==", a, b, loc);
                std::string okBB = newLabel("assert.ok."), badBB = newLabel("assert.bad.");
                out_ << "  br i1 " << cmp.val << ", label %" << okBB << ", label %" << badBB << "\n";
                out_ << badBB << ":\n";
                out_ << emitPanicCall("assert", "assertion failed: values not equal", loc);
                out_ << okBB << ":\n";
                return {"0", TypeRef{"Void", {}}};
            }

            if (const FunctionDecl *fn = findFunction(mod, fnm)) {
                TypeRef ret = fn->returnType ? resolveTypeNode(*fn->returnType) : TypeRef{"Void", {}};
                std::vector<RVal> args;
                for (size_t i = 0; i < c.args.size(); i++) {
                    TypeRef pt = i < fn->params.size() ? resolveTypeNode(fn->params[i].type) : TypeRef{"<unknown>", {}};
                    bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
                    hasExpected_ = true; expectedType_ = pt;
                    RVal av = emitExpr(*c.args[i]);
                    hasExpected_ = prevHas; expectedType_ = prevExp;
                    av = emitClone(av, pt);
                    args.push_back(av);
                }
                std::string r = newTmp();
                bool isVoid = isPrim(ret, "Void");
                if (isVoid) out_ << "  call void @" << funcSymbol(mod, fnm) << "(";
                else out_ << "  " << r << " = call " << llvmType(ret) << " @" << funcSymbol(mod, fnm) << "(";
                for (size_t i = 0; i < args.size(); i++) {
                    if (i) out_ << ", ";
                    out_ << llvmType(args[i].type) << " " << args[i].val;
                }
                out_ << ")\n";
                return {isVoid ? "0" : r, ret};
            }
        }
    }
    if (auto *nm = std::get_if<ExprName>(&c.callee->node)) {
        if (const FunctionDecl *fn = findFunction(currentModule_, nm->name)) {
            TypeRef ret = fn->returnType ? resolveTypeNode(*fn->returnType) : TypeRef{"Void", {}};
            std::vector<RVal> args;
            for (size_t i = 0; i < c.args.size(); i++) {
                TypeRef pt = i < fn->params.size() ? resolveTypeNode(fn->params[i].type) : TypeRef{"<unknown>", {}};
                bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
                hasExpected_ = true; expectedType_ = pt;
                RVal av = emitExpr(*c.args[i]);
                hasExpected_ = prevHas; expectedType_ = prevExp;
                av = emitClone(av, pt);
                args.push_back(av);
            }
            std::string r = newTmp();
            bool isVoid = isPrim(ret, "Void");
            if (isVoid) out_ << "  call void @" << funcSymbol(currentModule_, fn->name) << "(";
            else out_ << "  " << r << " = call " << llvmType(ret) << " @" << funcSymbol(currentModule_, fn->name) << "(";
            for (size_t i = 0; i < args.size(); i++) {
                if (i) out_ << ", ";
                out_ << llvmType(args[i].type) << " " << args[i].val;
            }
            out_ << ")\n";
            return {isVoid ? "0" : r, ret};
        }
    }
    for (auto &a : c.args) emitExpr(*a);
    return {"0", TypeRef{"Void", {}}};
}

// ------------------------------------------------------------------
// Statements
// ------------------------------------------------------------------

void Codegen::emitAssignment(const Expr &lhs, const std::string &op, const Expr &rhsExpr, const SourceLocation &loc) {
    std::string baseOp = op == "=" ? "" : op.substr(0, op.size() - 1);
    auto computeValue = [&](const TypeRef &targetT, const std::string &curVal) -> RVal {
        bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
        hasExpected_ = true; expectedType_ = targetT;
        RVal rhs = emitExpr(rhsExpr);
        hasExpected_ = prevHas; expectedType_ = prevExp;
        RVal result;
        if (op == "=") result = rhs;
        else result = emitArith(baseOp, {curVal, targetT}, rhs, loc);
        result = emitClone(result, targetT);
        return result;
    };
    if (auto *nm = std::get_if<ExprName>(&lhs.node)) {
        VarInfo *vi = lookupVar(nm->name);
        if (vi) {
            std::string val;
            if (op == "=") {
                RVal r = computeValue(vi->type, "");
                val = r.val;
            } else {
                std::string cur = newTmp();
                out_ << "  " << cur << " = load " << llvmType(vi->type) << ", " << llvmType(vi->type) << "* " << vi->ptr << "\n";
                val = computeValue(vi->type, cur).val;
            }
            out_ << "  store " << llvmType(vi->type) << " " << val << ", " << llvmType(vi->type) << "* " << vi->ptr << "\n";
            return;
        }
        // module global assignment
        auto mit = moduleGlobals_.find(currentModule_);
        if (mit != moduleGlobals_.end() && mit->second.count(nm->name)) {
            auto &gi = mit->second[nm->name];
            std::string val;
            if (op == "=") val = computeValue(gi.type, "").val;
            else {
                std::string cur = newTmp();
                out_ << "  " << cur << " = load " << llvmType(gi.type) << ", " << llvmType(gi.type) << "* " << gi.symbol << "\n";
                val = computeValue(gi.type, cur).val;
            }
            out_ << "  store " << llvmType(gi.type) << " " << val << ", " << llvmType(gi.type) << "* " << gi.symbol << "\n";
        }
        return;
    }
    if (auto *mem = std::get_if<ExprMember>(&lhs.node)) {
        if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
            auto mit = moduleGlobals_.find(mn->name);
            if (mit != moduleGlobals_.end() && mit->second.count(mem->member)) {
                auto &gi = mit->second[mem->member];
                std::string val;
                if (op == "=") val = computeValue(gi.type, "").val;
                else {
                    std::string cur = newTmp();
                    out_ << "  " << cur << " = load " << llvmType(gi.type) << ", " << llvmType(gi.type) << "* " << gi.symbol << "\n";
                    val = computeValue(gi.type, cur).val;
                }
                out_ << "  store " << llvmType(gi.type) << " " << val << ", " << llvmType(gi.type) << "* " << gi.symbol << "\n";
                return;
            }
        }
        RVal obj = emitExpr(*mem->object);
        if (const StructDecl *sd = findStruct(obj.type.name)) {
            auto bindings = bindTypeArguments(sd->typeParameters, obj.type.args);
            int idx = -1; TypeRef ft;
            for (size_t i = 0; i < sd->fields.size(); i++) {
                if (sd->fields[i].name == mem->member) { idx = (int)i; ft = typeFromNode(sd->fields[i].type, bindings); break; }
            }
            if (idx >= 0) {
                if (!sd->typeParameters.empty()) {
                    std::string current;
                    if (op != "=") {
                        auto raw = newTmp();
                        out_ << "  " << raw << " = call i8* @velo_aggregate_get(i8* " << obj.val << ", i64 " << idx << ")\n";
                        current = emitUnbox(raw, ft).val;
                    }
                    auto value = computeValue(ft, current);
                    auto boxed = emitBox(value, ft);
                    out_ << "  call void @velo_aggregate_set(i8* " << obj.val << ", i64 " << idx << ", i8* " << boxed.val << ")\n";
                    return;
                }
                std::string stName = structTypeName(sd, structKeyFor(sd));
                std::string typed = newTmp();
                out_ << "  " << typed << " = bitcast i8* " << obj.val << " to " << stName << "*\n";
                std::string fptr = newTmp();
                out_ << "  " << fptr << " = getelementptr inbounds " << stName << ", " << stName << "* " << typed << ", i32 0, i32 " << idx << "\n";
                std::string val;
                if (op == "=") val = computeValue(ft, "").val;
                else {
                    std::string cur = newTmp();
                    out_ << "  " << cur << " = load " << llvmType(ft) << ", " << llvmType(ft) << "* " << fptr << "\n";
                    val = computeValue(ft, cur).val;
                }
                out_ << "  store " << llvmType(ft) << " " << val << ", " << llvmType(ft) << "* " << fptr << "\n";
            }
        }
        return;
    }
    if (auto *ix = std::get_if<ExprIndex>(&lhs.node)) {
        RVal obj = emitExpr(*ix->object);
        if (!isList(obj.type)) return; // maps are not assignable through index
        TypeRef elemT = obj.type.args[0];
        RVal idx = emitExpr(*ix->index);
        // bounds check
        std::string len = newTmp();
        out_ << "  " << len << " = call i64 @velo_list_length(%VeloList* " << obj.val << ")\n";
        std::string neg = newTmp(), big = newTmp(), bad = newTmp();
        out_ << "  " << neg << " = icmp slt i64 " << idx.val << ", 0\n";
        out_ << "  " << big << " = icmp sge i64 " << idx.val << ", " << len << "\n";
        out_ << "  " << bad << " = or i1 " << neg << ", " << big << "\n";
        std::string badBB = newLabel("set.bad."), okBB = newLabel("set.ok.");
        out_ << "  br i1 " << bad << ", label %" << badBB << ", label %" << okBB << "\n";
        out_ << badBB << ":\n";
        out_ << emitPanicCall("index", "", loc, "i64 " + idx.val + ", i64 " + len);
        out_ << okBB << ":\n";
        std::string cur;
        if (op != "=") {
            std::string raw = newTmp();
            out_ << "  " << raw << " = call i8* @velo_list_get(%VeloList* " << obj.val << ", i64 " << idx.val << ")\n";
            cur = emitUnbox(raw, elemT).val;
        }
        RVal val = computeValue(elemT, cur);
        RVal boxed = emitBox(val, elemT);
        out_ << "  call void @velo_list_set(%VeloList* " << obj.val << ", i64 " << idx.val << ", i8* " << boxed.val << ")\n";
        return;
    }
}

void Codegen::emitStmt(const Stmt &s) {
    if (auto *match = std::get_if<MatchStmt>(&s.node)) {
        RVal value = emitExpr(*match->value);
        std::string end = newLabel("match.end.");
        for (const auto &arm : match->arms) {
            std::string next = newLabel("match.next.");
            pushScope();
            emitMatchPattern(arm.pattern, value, next);
            for (const auto &statement : arm.body->statements) emitStmt(*statement);
            popScope();
            out_ << "  br label %" << end << "\n";
            out_ << next << ":\n";
        }
        out_ << "  unreachable\n" << end << ":\n";
        return;
    }
    if (auto *b = std::get_if<BindingStmt>(&s.node)) {
        bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
        bool hasDecl = b->type.has_value();
        if (hasDecl) { hasExpected_ = true; expectedType_ = resolveTypeNode(*b->type); }
        else { hasExpected_ = false; }
        RVal v = emitExpr(*b->init);
        hasExpected_ = prevHas; expectedType_ = prevExp;
        TypeRef t = hasDecl ? resolveTypeNode(*b->type) : v.type;
        if (t.name == "List" && t.args.size() == 1 && t.args[0].name == "<unknown>" && v.type.name == "List" && v.type.args.size() == 1) t = v.type;
        if (t.name == "Map" && v.type.name == "Map" && v.type.args.size() == 2) {
            if (t.args.size() != 2 || t.args[0].name == "<unknown>") t = v.type;
        }
        v = emitClone(v, t);
        std::string ptr = newTmp();
        out_ << "  " << ptr << " = alloca " << llvmType(t) << "\n";
        out_ << "  store " << llvmType(t) << " " << v.val << ", " << llvmType(t) << "* " << ptr << "\n";
        declareVar(b->name, {ptr, t, b->isConst});
        return;
    }
    if (auto *r = std::get_if<ReturnStmt>(&s.node)) {
        if (r->value) {
            bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
            if (!currentReturn_.name.empty()) { hasExpected_ = true; expectedType_ = currentReturn_; }
            RVal v = emitExpr(*(*r->value));
            hasExpected_ = prevHas; expectedType_ = prevExp;
            v = emitClone(v, currentReturn_);
            if (isPrim(v.type, "Void")) out_ << "  ret void\n";
            else out_ << "  ret " << llvmType(v.type) << " " << v.val << "\n";
        } else {
            out_ << "  ret void\n";
        }
        out_ << newLabel("after.ret.") << ":\n";
        return;
    }
    if (auto *es = std::get_if<ExprStmt>(&s.node)) {
        if (es->assignOp) emitAssignment(*es->expr, *es->assignOp, *(*es->rhs), s.loc);
        else emitExpr(*es->expr);
        return;
    }
    if (auto *ifs = std::get_if<IfStmt>(&s.node)) {
        std::string endBB = newLabel("if.end.");
        std::function<void(const IfBranch&, const std::string&)> emitBranch = [&](const IfBranch &br, const std::string &falseBB) {
            if (br.isLet) {
                RVal cond = emitExpr(*br.condition);
                std::string thenBB = newLabel("iflet.then.");
                if (br.pattern.kind == "Some" || br.pattern.kind == "Ok") {
                    std::string isSome = newTmp();
                    if (cond.type.name == "Result") out_ << "  " << isSome << " = call i1 @velo_result_is_ok(%VeloResult* " << cond.val << ")\n";
                    else out_ << "  " << isSome << " = call i1 @velo_option_is_some(%VeloOption* " << cond.val << ")\n";
                    out_ << "  br i1 " << isSome << ", label %" << thenBB << ", label %" << falseBB << "\n";
                } else if (br.pattern.kind == "None") {
                    std::string isSome = newTmp(), isNone = newTmp();
                    out_ << "  " << isSome << " = call i1 @velo_option_is_some(%VeloOption* " << cond.val << ")\n";
                    out_ << "  " << isNone << " = xor i1 " << isSome << ", 1\n";
                    out_ << "  br i1 " << isNone << ", label %" << thenBB << ", label %" << falseBB << "\n";
                } else {
                    std::string isOk = newTmp(), isErr = newTmp();
                    out_ << "  " << isOk << " = call i1 @velo_result_is_ok(%VeloResult* " << cond.val << ")\n";
                    out_ << "  " << isErr << " = xor i1 " << isOk << ", 1\n";
                    out_ << "  br i1 " << isErr << ", label %" << thenBB << ", label %" << falseBB << "\n";
                }
                out_ << thenBB << ":\n";
                pushScope();
                if (br.pattern.kind != "None") {
                    std::string raw = newTmp();
                    if (br.pattern.kind == "Some") out_ << "  " << raw << " = call i8* @velo_option_unwrap(%VeloOption* " << cond.val << ")\n";
                    else if (br.pattern.kind == "Ok") out_ << "  " << raw << " = call i8* @velo_result_unwrap(%VeloResult* " << cond.val << ")\n";
                    else out_ << "  " << raw << " = call i8* @velo_result_unwrap_err(%VeloResult* " << cond.val << ")\n";
                    TypeRef bindT = TypeRef{"<unknown>", {}};
                    if (br.pattern.kind == "Some" && isOption(cond.type)) bindT = cond.type.args[0];
                    if (br.pattern.kind == "Ok" && isResult(cond.type)) bindT = cond.type.args[0];
                    if (br.pattern.kind == "Err" && isResult(cond.type)) bindT = cond.type.args[1];
                    if (!isPrim(bindT, "Void")) {
                        RVal val = emitUnbox(raw, bindT);
                        val = emitClone(val, bindT);
                        std::string ptr = newTmp();
                        out_ << "  " << ptr << " = alloca " << llvmType(bindT) << "\n";
                        out_ << "  store " << llvmType(bindT) << " " << val.val << ", " << llvmType(bindT) << "* " << ptr << "\n";
                        declareVar(br.pattern.bindingName, {ptr, bindT, true});
                    }
                }
                for (auto &st : br.block->statements) emitStmt(*st);
                popScope();
                out_ << "  br label %" << endBB << "\n";
            } else {
                RVal cond = emitExpr(*br.condition);
                std::string thenBB = newLabel("if.then.");
                out_ << "  br i1 " << cond.val << ", label %" << thenBB << ", label %" << falseBB << "\n";
                out_ << thenBB << ":\n";
                pushScope();
                for (auto &st : br.block->statements) emitStmt(*st);
                popScope();
                out_ << "  br label %" << endBB << "\n";
            }
        };
        std::vector<const IfBranch*> branches;
        branches.push_back(&ifs->ifBranch);
        for (auto &e : ifs->elifs) branches.push_back(&e);
        std::function<void(size_t)> emitAt = [&](size_t i) {
            std::string falseBB;
            if (i + 1 < branches.size()) falseBB = newLabel("if.elif.");
            else if (ifs->elseBlock) falseBB = newLabel("if.else.");
            else falseBB = endBB;
            emitBranch(*branches[i], falseBB);
            if (i + 1 < branches.size()) {
                out_ << falseBB << ":\n";
                emitAt(i + 1);
            } else if (ifs->elseBlock) {
                out_ << falseBB << ":\n";
                pushScope();
                for (auto &st : (*ifs->elseBlock)->statements) emitStmt(*st);
                popScope();
                out_ << "  br label %" << endBB << "\n";
            }
        };
        emitAt(0);
        out_ << endBB << ":\n";
        return;
    }
    if (auto *ws = std::get_if<WhileStmt>(&s.node)) {
        std::string condBB = newLabel("while.cond."), bodyBB = newLabel("while.body."), endBB = newLabel("while.end.");
        out_ << "  br label %" << condBB << "\n";
        out_ << condBB << ":\n";
        RVal cond = emitExpr(*ws->condition);
        out_ << "  br i1 " << cond.val << ", label %" << bodyBB << ", label %" << endBB << "\n";
        out_ << bodyBB << ":\n";
        loopBreakStack_.push_back(endBB);
        loopContStack_.push_back(condBB);
        pushScope();
        for (auto &st : ws->body->statements) emitStmt(*st);
        popScope();
        loopBreakStack_.pop_back();
        loopContStack_.pop_back();
        out_ << "  br label %" << condBB << "\n";
        out_ << endBB << ":\n";
        return;
    }
    if (auto *fs = std::get_if<ForStmt>(&s.node)) {
        RVal list = emitExpr(*fs->iterable);
        TypeRef elemT = isList(list.type) ? list.type.args[0] : TypeRef{"<unknown>", {}};
        std::string idxPtr = newTmp();
        out_ << "  " << idxPtr << " = alloca i64\n  store i64 0, i64* " << idxPtr << "\n";
        std::string lenTmp = newTmp();
        out_ << "  " << lenTmp << " = call i64 @velo_list_length(%VeloList* " << list.val << ")\n";
        std::string condBB = newLabel("for.cond."), bodyBB = newLabel("for.body."), stepBB = newLabel("for.step."), endBB = newLabel("for.end.");
        out_ << "  br label %" << condBB << "\n";
        out_ << condBB << ":\n";
        std::string iv = newTmp();
        out_ << "  " << iv << " = load i64, i64* " << idxPtr << "\n";
        std::string cmp = newTmp();
        out_ << "  " << cmp << " = icmp slt i64 " << iv << ", " << lenTmp << "\n";
        out_ << "  br i1 " << cmp << ", label %" << bodyBB << ", label %" << endBB << "\n";
        out_ << bodyBB << ":\n";
        std::string raw = newTmp();
        out_ << "  " << raw << " = call i8* @velo_list_get(%VeloList* " << list.val << ", i64 " << iv << ")\n";
        RVal val = emitUnbox(raw, elemT);
        pushScope();
        std::string vptr = newTmp();
        out_ << "  " << vptr << " = alloca " << llvmType(elemT) << "\n";
        out_ << "  store " << llvmType(elemT) << " " << val.val << ", " << llvmType(elemT) << "* " << vptr << "\n";
        declareVar(fs->varName, {vptr, elemT, true});
        loopBreakStack_.push_back(endBB);
        loopContStack_.push_back(stepBB);
        for (auto &st : fs->body->statements) emitStmt(*st);
        loopBreakStack_.pop_back();
        loopContStack_.pop_back();
        popScope();
        out_ << "  br label %" << stepBB << "\n";
        out_ << stepBB << ":\n";
        std::string iv2 = newTmp(), iv3 = newTmp();
        out_ << "  " << iv2 << " = load i64, i64* " << idxPtr << "\n";
        out_ << "  " << iv3 << " = add i64 " << iv2 << ", 1\n";
        out_ << "  store i64 " << iv3 << ", i64* " << idxPtr << "\n";
        out_ << "  br label %" << condBB << "\n";
        out_ << endBB << ":\n";
        return;
    }
    if (std::holds_alternative<BreakStmt>(s.node)) {
        if (!loopBreakStack_.empty()) out_ << "  br label %" << loopBreakStack_.back() << "\n";
        out_ << newLabel("after.break.") << ":\n";
        return;
    }
    if (std::holds_alternative<ContinueStmt>(s.node)) {
        if (!loopContStack_.empty()) out_ << "  br label %" << loopContStack_.back() << "\n";
        out_ << newLabel("after.cont.") << ":\n";
        return;
    }
}

void Codegen::emitBlock(const Block &b) {
    pushScope();
    for (auto &s : b.statements) emitStmt(*s);
    popScope();
}

// ------------------------------------------------------------------
// Structs, functions, globals, main
// ------------------------------------------------------------------

void Codegen::emitStructTypes() {
    for (auto &kv : structs_) {
        const StructDecl *sd = kv.second;
        std::string mod = structKeyFor(sd);
        // structKeyFor currently stores module in structModule_ under pointer key; fix via helper below
        (void)mod;
    }
}

void Codegen::emitStructHelpers(const std::string &module, const StructDecl &sd) {
    (void)module;
    std::string key = structKeyFor(&sd);
    std::string stName = "%struct." + key;
    std::string cloneName = "clone$" + key;
    std::string eqName = "eq$" + key;
    // clone function
    tmp_ = 0; label_ = 0;
    out_ << "define i8* @" << cloneName << "(i8* %src) {\nentry:\n";
    std::string isNull = newTmp();
    out_ << "  " << isNull << " = icmp eq i8* %src, null\n";
    std::string nullBB = newLabel("cl.null."), contBB = newLabel("cl.cont.");
    out_ << "  br i1 " << isNull << ", label %" << nullBB << ", label %" << contBB << "\n";
    out_ << nullBB << ":\n  ret i8* null\n";
    out_ << contBB << ":\n";
    std::string szptr = newTmp(), sz = newTmp(), cloneFn = newTmp(), eqFn = newTmp(), memp = newTmp();
    out_ << "  " << szptr << " = getelementptr " << stName << ", " << stName << "* null, i32 1\n";
    out_ << "  " << sz << " = ptrtoint " << stName << "* " << szptr << " to i64\n";
    out_ << "  " << cloneFn << " = bitcast i8* (i8*)* @" << cloneName << " to i8*\n";
    out_ << "  " << eqFn << " = bitcast i1 (i8*, i8*)* @" << eqName << " to i8*\n";
    out_ << "  " << memp << " = call i8* @velo_alloc_obj(i32 8, i8* " << cloneFn << ", i8* " << eqFn << ", i64 " << sz << ")\n";
    std::string sp = newTmp(), dp = newTmp();
    out_ << "  " << sp << " = bitcast i8* %src to " << stName << "*\n";
    out_ << "  " << dp << " = bitcast i8* " << memp << " to " << stName << "*\n";
    for (size_t i = 0; i < sd.fields.size(); i++) {
        TypeRef ft = resolveTypeNode(sd.fields[i].type);
        std::string sfp = newTmp(), dfp = newTmp(), fv = newTmp();
        out_ << "  " << sfp << " = getelementptr inbounds " << stName << ", " << stName << "* " << sp << ", i32 0, i32 " << i << "\n";
        out_ << "  " << fv << " = load " << llvmType(ft) << ", " << llvmType(ft) << "* " << sfp << "\n";
        RVal cloned = emitClone({fv, ft}, ft);
        out_ << "  " << dfp << " = getelementptr inbounds " << stName << ", " << stName << "* " << dp << ", i32 0, i32 " << i << "\n";
        out_ << "  store " << llvmType(ft) << " " << cloned.val << ", " << llvmType(ft) << "* " << dfp << "\n";
    }
    out_ << "  ret i8* " << memp << "\n}\n\n";

    // equal function
    tmp_ = 0; label_ = 0;
    out_ << "define i1 @" << eqName << "(i8* %a, i8* %b) {\nentry:\n";
    std::string same = newTmp();
    out_ << "  " << same << " = icmp eq i8* %a, %b\n";
    std::string trueBB = newLabel("eq.true."), checkNullBB = newLabel("eq.chk.");
    out_ << "  br i1 " << same << ", label %" << trueBB << ", label %" << checkNullBB << "\n";
    out_ << trueBB << ":\n  ret i1 1\n";
    out_ << checkNullBB << ":\n";
    std::string an = newTmp(), bn = newTmp(), eitherNull = newTmp();
    out_ << "  " << an << " = icmp eq i8* %a, null\n";
    out_ << "  " << bn << " = icmp eq i8* %b, null\n";
    out_ << "  " << eitherNull << " = or i1 " << an << ", " << bn << "\n";
    std::string falseBB = newLabel("eq.false."), fieldsBB = newLabel("eq.fields.");
    out_ << "  br i1 " << eitherNull << ", label %" << falseBB << ", label %" << fieldsBB << "\n";
    out_ << falseBB << ":\n  ret i1 0\n";
    out_ << fieldsBB << ":\n";
    std::string ap = newTmp(), bp = newTmp();
    out_ << "  " << ap << " = bitcast i8* %a to " << stName << "*\n";
    out_ << "  " << bp << " = bitcast i8* %b to " << stName << "*\n";
    std::string acc = "1";
    for (size_t i = 0; i < sd.fields.size(); i++) {
        TypeRef ft = resolveTypeNode(sd.fields[i].type);
        if (isPrim(ft, "Void")) continue;
        std::string afp = newTmp(), bfp = newTmp(), av = newTmp(), bv = newTmp();
        out_ << "  " << afp << " = getelementptr inbounds " << stName << ", " << stName << "* " << ap << ", i32 0, i32 " << i << "\n";
        out_ << "  " << bfp << " = getelementptr inbounds " << stName << ", " << stName << "* " << bp << ", i32 0, i32 " << i << "\n";
        out_ << "  " << av << " = load " << llvmType(ft) << ", " << llvmType(ft) << "* " << afp << "\n";
        out_ << "  " << bv << " = load " << llvmType(ft) << ", " << llvmType(ft) << "* " << bfp << "\n";
        std::string cmp;
        if (isPrim(ft, "Int") || isPrim(ft, "Char") || isPrim(ft, "Bool")) {
            cmp = newTmp();
            out_ << "  " << cmp << " = icmp eq " << llvmType(ft) << " " << av << ", " << bv << "\n";
        } else if (isPrim(ft, "Float")) {
            cmp = newTmp();
            out_ << "  " << cmp << " = fcmp oeq double " << av << ", " << bv << "\n";
        } else if (isPrim(ft, "String")) {
            cmp = newTmp();
            out_ << "  " << cmp << " = call i1 @velo_string_eq(%VeloString* " << av << ", %VeloString* " << bv << ")\n";
        } else {
            auto toI8 = [&](const std::string &v) {
                if (llvmType(ft) == "i8*") return v;
                std::string o = newTmp();
                out_ << "  " << o << " = bitcast " << llvmType(ft) << " " << v << " to i8*\n";
                return o;
            };
            std::string ai = toI8(av), bi = toI8(bv);
            cmp = newTmp();
            out_ << "  " << cmp << " = call i1 @velo_value_equal(i8* " << ai << ", i8* " << bi << ")\n";
        }
        if (acc == "1") acc = cmp;
        else { std::string n = newTmp(); out_ << "  " << n << " = and i1 " << acc << ", " << cmp << "\n"; acc = n; }
    }
    out_ << "  ret i1 " << acc << "\n}\n\n";
}

void Codegen::emitFunction(const FunctionDecl &fn, const SourceFile &sf, const std::string &symbol, bool specialized) {
    currentModule_ = sf.moduleName;
    currentFile_ = &sf;
    scopes_.clear();
    pushScope();
    tmp_ = 0; label_ = 0;
    TypeRef ret = fn.returnType ? resolveTypeNode(*fn.returnType) : TypeRef{"Void", {}};
    currentReturn_ = ret;
    std::string sym = symbol.empty() ? funcSymbol(sf.moduleName, fn.name) : symbol;
    out_ << "define " << (specialized ? "linkonce_odr " : "") << llvmType(ret) << " @" << sym << "(";
    for (size_t i = 0; i < fn.params.size(); i++) {
        if (i) out_ << ", ";
        TypeRef pt = resolveTypeNode(fn.params[i].type);
        out_ << llvmType(pt) << " %p." << fn.params[i].name;
    }
    out_ << ") {\nentry:\n";
    for (auto &p : fn.params) {
        TypeRef pt = resolveTypeNode(p.type);
        std::string ptr = newTmp();
        out_ << "  " << ptr << " = alloca " << llvmType(pt) << "\n";
        out_ << "  store " << llvmType(pt) << " %p." << p.name << ", " << llvmType(pt) << "* " << ptr << "\n";
        declareVar(p.name, {ptr, pt, false});
    }
    for (auto &st : fn.body->statements) emitStmt(*st);
    if (isPrim(ret, "Void")) out_ << "  ret void\n";
    else if (isPrim(ret, "Int")) out_ << "  ret i64 0\n";
    else if (isPrim(ret, "Float")) out_ << "  ret double 0.0\n";
    else if (isPrim(ret, "Bool")) out_ << "  ret i1 false\n";
    else if (isPrim(ret, "Char")) out_ << "  ret i32 0\n";
    else out_ << "  ret " << llvmType(ret) << " null\n";
    out_ << "}\n\n";
    popScope();
}

void Codegen::emitTestFunction(const TestDecl &td, const SourceFile &sf, int idx, const std::string &sym) {
    (void)idx;
    currentModule_ = sf.moduleName;
    currentFile_ = &sf;
    scopes_.clear();
    pushScope();
    tmp_ = 0; label_ = 0;
    currentReturn_ = TypeRef{"Void", {}};
    out_ << "define void @" << sym << "() {\nentry:\n";
    for (auto &st : td.body->statements) emitStmt(*st);
    out_ << "  ret void\n}\n\n";
    popScope();
}

void Codegen::emitGlobalInitializers() {
    for (auto &mod : moduleOrder_) {
        std::string sym = "init$" + sanitizeSym(mod);
        const auto &module = moduleFiles_.at(mod);
        if (externalFile(*module.front())) {
            out_ << "declare void @" << sym << "()\n";
            continue;
        }
        out_ << "@init.done$" << sanitizeSym(mod) << " = internal global i1 false\n";
        out_ << "define void @" << sym << "() {\nentry:\n";
        std::string done = newTmp();
        out_ << "  " << done << " = load i1, i1* @init.done$" << sanitizeSym(mod) << "\n";
        std::string skipBB = newLabel("init.skip."), doBB = newLabel("init.do.");
        out_ << "  br i1 " << done << ", label %" << skipBB << ", label %" << doBB << "\n";
        out_ << doBB << ":\n";
        out_ << "  store i1 true, i1* @init.done$" << sanitizeSym(mod) << "\n";
        auto fit = moduleFiles_.find(mod);
        if (fit != moduleFiles_.end()) {
            for (const SourceFile *sf : fit->second) {
                for (auto &b : sf->bindings) {
                    currentModule_ = mod;
                    currentFile_ = sf;
                    scopes_.clear();
                    pushScope();
                    bool prevHas = hasExpected_; TypeRef prevExp = expectedType_;
                    bool hasDecl = b.type.has_value();
                    if (hasDecl) { hasExpected_ = true; expectedType_ = resolveTypeNode(*b.type); }
                    else hasExpected_ = false;
                    RVal v = emitExpr(*b.init);
                    hasExpected_ = prevHas; expectedType_ = prevExp;
                    TypeRef t = hasDecl ? resolveTypeNode(*b.type) : v.type;
                    v = emitClone(v, t);
                    std::string gname = globalSymbol(mod, b.name);
                    out_ << "  store " << llvmType(t) << " " << v.val << ", " << llvmType(t) << "* " << gname << "\n";
                    popScope();
                }
            }
        }
        out_ << "  br label %" << skipBB << "\n";
        out_ << skipBB << ":\n  ret void\n}\n\n";
    }
}

void Codegen::emitStringConstants() {
    for (auto &kv : stringPool_) {
        std::string escaped = esc(kv.second);
        size_t n = kv.second.size() + 1;
        out_ << kv.first << " = private unnamed_addr constant [" << n << " x i8] c\"" << escaped << "\\00\"\n";
    }
    if (!stringPool_.empty()) out_ << "\n";
}

void Codegen::emitMain() {
    if (opts_.isTestRunner) {
        std::vector<std::pair<std::string, std::pair<std::string, const SourceFile*>>> tests; // sym, (name, file)
        int idx = 0;
        std::vector<const TestDecl*> testDecls;
        std::vector<std::string> testSyms;
        std::vector<const SourceFile*> testFiles;
        for (auto *sf : files_) {
            for (auto &td : sf->tests) {
                std::string sym = "test$" + std::to_string(idx);
                testDecls.push_back(&td);
                testSyms.push_back(sym);
                testFiles.push_back(sf);
                tests.push_back({sym, {td.name, sf}});
                idx++;
            }
        }
        for (size_t i = 0; i < testDecls.size(); i++) {
            emitTestFunction(*testDecls[i], *testFiles[i], (int)i, testSyms[i]);
        }
        out_ << "define i32 @main(i32 %argc, i8** %argv) {\nentry:\n";
        out_ << "  call void @velo_runtime_init(i32 %argc, i8** %argv)\n";
        for (auto &mod : moduleOrder_) out_ << "  call void @" << "init$" << sanitizeSym(mod) << "()\n";
        std::string failPtr = newTmp();
        out_ << "  " << failPtr << " = alloca i32\n  store i32 0, i32* " << failPtr << "\n";
        for (size_t i = 0; i < tests.size(); i++) {
            const std::string &sym = tests[i].first;
            const std::string &name = tests[i].second.first;
            std::string runLine = emitCStr("RUN " + name);
            std::string runStr = newTmp();
            out_ << "  " << runStr << " = call %VeloString* @velo_string_from_cstr(i8* " << runLine << ")\n";
            out_ << "  call %VeloResult* @velo_console_write_line(%VeloString* " << runStr << ")\n";
            std::string nameCStr = emitCStr(name);
            std::string ok = newTmp();
            out_ << "  " << ok << " = call i1 @velo_test_execute(void ()* @" << sym << ", i8* " << nameCStr << ")\n";
            std::string passBB = newLabel("test.pass."), failBB = newLabel("test.fail."), endBB = newLabel("test.end.");
            out_ << "  br i1 " << ok << ", label %" << passBB << ", label %" << failBB << "\n";
            out_ << passBB << ":\n";
            std::string passLine = emitCStr("PASS " + name);
            std::string passStr = newTmp();
            out_ << "  " << passStr << " = call %VeloString* @velo_string_from_cstr(i8* " << passLine << ")\n";
            out_ << "  call %VeloResult* @velo_console_write_line(%VeloString* " << passStr << ")\n";
            out_ << "  br label %" << endBB << "\n";
            out_ << failBB << ":\n";
            std::string fl = newTmp();
            out_ << "  " << fl << " = load i32, i32* " << failPtr << "\n";
            std::string fl2 = newTmp();
            out_ << "  " << fl2 << " = add i32 " << fl << ", 1\n";
            out_ << "  store i32 " << fl2 << ", i32* " << failPtr << "\n";
            std::string failPrefix = emitCStr("FAIL " + name + ": ");
            std::string prefixStr = newTmp();
            out_ << "  " << prefixStr << " = call %VeloString* @velo_string_from_cstr(i8* " << failPrefix << ")\n";
            std::string msgRaw = newTmp();
            out_ << "  " << msgRaw << " = call i8* @velo_test_last_failure()\n";
            std::string msgStr = newTmp();
            out_ << "  " << msgStr << " = call %VeloString* @velo_string_from_cstr(i8* " << msgRaw << ")\n";
            std::string lineStr = newTmp();
            out_ << "  " << lineStr << " = call %VeloString* @velo_string_concat(%VeloString* " << prefixStr << ", %VeloString* " << msgStr << ")\n";
            out_ << "  call %VeloResult* @velo_console_write_line(%VeloString* " << lineStr << ")\n";
            out_ << "  br label %" << endBB << "\n";
            out_ << endBB << ":\n";
        }
        std::string failures = newTmp();
        out_ << "  " << failures << " = load i32, i32* " << failPtr << "\n";
        std::string failed = newTmp();
        out_ << "  " << failed << " = icmp ne i32 " << failures << ", 0\n";
        std::string ret1 = newTmp(), ret0 = newTmp();
        out_ << "  " << ret1 << " = zext i1 " << failed << " to i32\n";
        out_ << "  call void @velo_runtime_shutdown()\n";
        out_ << "  ret i32 " << ret1 << "\n}\n";
        return;
    }
    if (opts_.isLibrary) return;
    const FunctionDecl *mainFn = nullptr; const SourceFile *mainSf = nullptr;
    for (auto *sf : files_) {
        for (auto &fn : sf->functions) {
            if (fn.name == "Main" && sf->path == opts_.entryPoint) {
                mainFn = &fn;
                mainSf = sf;
            }
        }
    }
    out_ << "define i32 @main(i32 %argc, i8** %argv) {\nentry:\n";
    out_ << "  call void @velo_runtime_init(i32 %argc, i8** %argv)\n";
    for (auto &mod : moduleOrder_) out_ << "  call void @init$" << sanitizeSym(mod) << "()\n";
    if (mainFn) {
        if (!mainFn->params.empty()) {
            diags_.error("E1006", "'Main' must not declare parameters", mainFn->loc);
        }
        TypeRef ret = mainFn->returnType ? resolveTypeNode(*mainFn->returnType) : TypeRef{"Void", {}};
        std::string sym = funcSymbol(mainSf->moduleName, "Main");
        if (isPrim(ret, "Void")) {
            out_ << "  call void @" << sym << "()\n";
        } else if (isPrim(ret, "Int")) {
            std::string rv = newTmp(), rv32 = newTmp();
            out_ << "  " << rv << " = call i64 @" << sym << "()\n";
            out_ << "  " << rv32 << " = trunc i64 " << rv << " to i32\n";
            out_ << "  call void @velo_runtime_shutdown()\n";
            out_ << "  ret i32 " << rv32 << "\n";
            out_ << "}\n";
            return;
        } else {
            diags_.error("E1007", "'Main' must return Void or Int", mainFn->loc);
            out_ << "  call " << llvmType(ret) << " @" << sym << "()\n";
        }
    }
    out_ << "  call void @velo_runtime_shutdown()\n";
    out_ << "  ret i32 0\n}\n";
}

std::string Codegen::emitLLVM() {
    out_.str("");
    out_.clear();
    tmp_ = 0; label_ = 0; strId_ = 0;
    stringGlobals_.clear(); stringPool_.clear();
    structs_.clear(); structModule_.clear();
    callables_.clear(); specializations_.clear(); specializationSymbols_.clear(); typeBindings_.clear();
    moduleFuncs_.clear(); moduleStructs_.clear(); moduleGlobals_.clear();
    filesOrder_.clear(); moduleFiles_.clear(); moduleOrder_.clear();
    scopes_.clear(); loopBreakStack_.clear(); loopContStack_.clear();

    // collect modules and declarations
    for (auto *sf : files_) {
        filesOrder_.push_back(sf);
        if (!moduleFiles_.count(sf->moduleName)) moduleOrder_.push_back(sf->moduleName);
        moduleFiles_[sf->moduleName].push_back(sf);
        for (auto &s : sf->structs) {
            moduleStructs_[sf->moduleName][s.name] = &s;
            structs_[sanitizeSym(sf->moduleName + "_" + s.name)] = &s;
            structModule_[&s] = sf->moduleName;
            for (const auto &method : s.methods) {
                callables_.emplace(std::pair{sf->moduleName, s.name + "$" + method->name},
                                   Callable{method.get(), sf, &s.typeParameters});
            }
        }
        for (auto &fn : sf->functions) {
            moduleFuncs_[sf->moduleName][fn.name] = &fn;
            callables_.emplace(std::pair{sf->moduleName, fn.name}, Callable{&fn, sf, &fn.typeParameters});
        }
    }
    // topological order of modules by imports so dependency initializers run first
    {
        std::vector<std::string> topo;
        std::set<std::string> visited, visiting;
        std::function<bool(const std::string&)> visit = [&](const std::string &m) -> bool {
            if (visited.count(m)) return true;
            if (visiting.count(m)) {
                diags_.error("E1008", "Cyclic module import dependency involving '" + m + "'",
                             moduleFiles_.at(m).front()->moduleLoc);
                return false;
            }
            visiting.insert(m);
            for (auto *sf : moduleFiles_[m]) {
                for (auto &imp : sf->imports) {
                    if (moduleFiles_.count(imp.name)) {
                        if (!visit(imp.name)) return false;
                    }
                }
            }
            visiting.erase(m);
            visited.insert(m);
            topo.push_back(m);
            return true;
        };
        for (auto &m : moduleOrder_) if (!visit(m)) return {};
        moduleOrder_ = topo;
    }
    // infer global types in dependency/source order
    for (auto &mod : moduleOrder_) {
        for (auto *sf : moduleFiles_[mod]) {
            currentModule_ = sf->moduleName;
            currentFile_ = sf;
            for (auto &b : sf->bindings) {
                TypeRef t = b.type ? resolveTypeNode(*b.type) : inferType(*b.init);
                GlobalInfo gi;
                gi.symbol = globalSymbol(sf->moduleName, b.name);
                gi.type = t;
                gi.isConst = b.isConst;
                gi.isExport = b.isExport;
                moduleGlobals_[sf->moduleName][b.name] = gi;
            }
        }
    }
    // collect string literals and source paths
    for (auto *sf : files_) {
        emitStringConst(sf->path);
        for (auto &fn : sf->functions) collectStringsInBlock(*fn.body);
        for (auto &b : sf->bindings) collectStrings(*b.init);
        for (auto &t : sf->tests) collectStringsInBlock(*t.body);
        for (auto &sd : sf->structs) (void)sd;
    }

    emitRuntimeDecls();

    // struct type definitions
    for (auto *sf : files_) {
        for (auto &sd : sf->structs) {
            if (!sd.typeParameters.empty()) continue;
            std::string key = sanitizeSym(sf->moduleName + "_" + sd.name);
            out_ << "%struct." << key << " = type {";
            for (size_t i = 0; i < sd.fields.size(); i++) {
                if (i) out_ << ", ";
                out_ << llvmType(resolveTypeNode(sd.fields[i].type));
            }
            out_ << " }\n";
        }
    }
    out_ << "\n";

    // global declarations
    for (auto *sf : files_) {
        for (auto &b : sf->bindings) {
            auto &gi = moduleGlobals_[sf->moduleName][b.name];
            if (externalFile(*sf)) {
                out_ << gi.symbol << " = external global " << llvmType(gi.type) << "\n";
                continue;
            }
            std::string zero = "zeroinitializer";
            if (isPrim(gi.type, "Int") || isPrim(gi.type, "Char")) zero = "0";
            else if (isPrim(gi.type, "Float")) zero = "0.000000e+00";
            else if (isPrim(gi.type, "Bool")) zero = "false";
            else zero = "null";
            out_ << gi.symbol << " = global " << llvmType(gi.type) << " " << zero << "\n";
        }
    }
    out_ << "\n";

    // struct clone/equality helper functions
    for (auto *sf : files_) {
        for (auto &sd : sf->structs) {
            if (!sd.typeParameters.empty()) continue;
            if (externalFile(*sf)) {
                out_ << "declare i8* @" << cloneSymbol(&sd) << "(i8*)\n";
                out_ << "declare i1 @" << equalSymbol(&sd) << "(i8*, i8*)\n";
            } else emitStructHelpers(sf->moduleName, sd);
        }
    }

    // functions
    for (auto *sf : files_) {
        bool external = externalFile(*sf);
        for (auto &fn : sf->functions) {
            if (!fn.typeParameters.empty()) continue;
            if (external) declareFunction(fn, funcSymbol(sf->moduleName, fn.name));
            else emitFunction(fn, *sf);
        }
        for (const auto &structure : sf->structs) {
            if (!structure.typeParameters.empty()) continue;
            for (const auto &method : structure.methods) {
                auto symbol = "method$" + funcSymbol(sf->moduleName, structure.name + "$" + method->name);
                if (external) declareFunction(*method, symbol);
                else emitFunction(*method, *sf, symbol);
            }
        }
    }

    // global initializers
    emitGlobalInitializers();

    // main / test runner
    emitMain();
    emitSpecializations();

    // string constants at the end (allow late registration)
    emitStringConstants();

    // target triple
    std::string result = out_.str();
    return "target triple = \"" + opts_.targetTriple + "\"\n\n" + result;
}

bool Codegen::externalFile(const SourceFile &file) const {
    return !file.nativeArchive.empty() || (opts_.isLibrary && file.isDependency);
}

void Codegen::declareFunction(const FunctionDecl &fn, const std::string &symbol) {
    auto result = fn.returnType ? resolveTypeNode(*fn.returnType) : TypeRef{"Void", {}};
    out_ << "declare " << llvmType(result) << " @" << symbol << "(";
    for (size_t i = 0; i < fn.params.size(); ++i) {
        if (i) out_ << ", ";
        out_ << llvmType(resolveTypeNode(fn.params[i].type));
    }
    out_ << ")\n";
}

} // namespace velo
