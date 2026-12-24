#include "Compiler/codegen.hpp"
#include <sstream>
#include <cassert>
#include <functional>
#include <iostream>
#include <unordered_map>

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

Codegen::Codegen(const std::vector<const SourceFile*> &files, DiagnosticEngine &diags, const CodegenOptions &opts)
    : files_(files), diags_(diags), opts_(opts) {}

std::string Codegen::newTmp() { return "%t" + std::to_string(tmp_++); }
std::string Codegen::newLabel(const std::string &base) { return base + std::to_string(label_++); }

void Codegen::pushScope() { scopes_.push_back({}); }
void Codegen::popScope() { if (!scopes_.empty()) scopes_.pop_back(); }
void Codegen::declareVar(const std::string &name, const VarInfo &v) { if (scopes_.empty()) pushScope(); scopes_.back()[name]=v; }
Codegen::VarInfo* Codegen::lookupVar(const std::string &name) {
    for (auto it=scopes_.rbegin(); it!=scopes_.rend(); ++it) { auto f=it->find(name); if (f!=it->end()) return &f->second; }
    return nullptr;
}

TypeRef Codegen::resolveTypeNode(const TypeNode &tn) {
    TypeRef t; t.name = tn.name; for (auto &a:tn.args) t.args.push_back(resolveTypeNode(a)); return t;
}

bool Codegen::isValueType(const TypeRef &t) const {
    return isPrim(t,"Int") || isPrim(t,"Float") || isPrim(t,"Bool") || isPrim(t,"Char") || isPrim(t,"Void");
}

std::string Codegen::llvmType(const TypeRef &t) {
    if (isPrim(t,"Int")) return "i64";
    if (isPrim(t,"Float")) return "double";
    if (isPrim(t,"Bool")) return "i1";
    if (isPrim(t,"Char")) return "i32";
    if (isPrim(t,"Void")) return "void";
    if (isPrim(t,"String")) return "%VeloString*";
    if (t.name == "List") return "%VeloList*";
    if (t.name == "Map") return "%VeloMap*";
    if (t.name == "Option") return "%VeloOption*";
    if (t.name == "Result") return "%VeloResult*";
    // user struct -> pointer to opaque heap object
    return "i8*";
}

std::string Codegen::boxFunc(const TypeRef &t) const {
    if (isPrim(t,"Int")) return "velo_box_int";
    if (isPrim(t,"Float")) return "velo_box_float";
    if (isPrim(t,"Bool")) return "velo_box_bool";
    if (isPrim(t,"Char")) return "velo_box_char";
    if (isPrim(t,"String")) return "velo_box_string";
    return ""; // already pointer/object
}
std::string Codegen::unboxFunc(const TypeRef &t) const {
    if (isPrim(t,"Int")) return "velo_unbox_int";
    if (isPrim(t,"Float")) return "velo_unbox_float";
    if (isPrim(t,"Bool")) return "velo_unbox_bool";
    if (isPrim(t,"Char")) return "velo_unbox_char";
    if (isPrim(t,"String")) return "velo_unbox_string";
    return "";
}

std::string Codegen::mangle(const std::string &module, const std::string &name) {
    std::string m = module.empty()?"main":module;
    std::string out = "v$" + m + "$" + name;
    for (auto &c: out) { if (!(isalnum((unsigned char)c) || c=='_' || c=='$')) c='_'; }
    return out;
}

static std::string symForFunc(const std::string &module, const std::string &name) {
    std::string m = module.empty()?"main":module;
    std::string out = "v$" + m + "$" + name;
    for (auto &c: out) { if (!(isalnum((unsigned char)c) || c=='_' || c=='$')) c='_'; }
    return out;
}

std::string Codegen::emitStringConst(const std::string &val) {
    auto it = stringGlobals_.find(val);
    if (it != stringGlobals_.end()) return it->second;
    std::string name = "@.str." + std::to_string(strId_++);
    stringGlobals_[val] = name;
    stringPool_.push_back({name, val});
    return name;
}

void Codegen::collectStrings(const Expr &e) {
    if (auto *s = std::get_if<ExprStringLit>(&e.node)) {
        // for interpolated strings, collect parts
        if (s->hasInterp) {
            for (auto &p : s->parts) emitStringConst(p);
        } else {
            emitStringConst(s->value);
        }
        return;
    }
    if (auto *u = std::get_if<ExprUnary>(&e.node)) collectStrings(*u->operand);
    if (auto *b = std::get_if<ExprBinary>(&e.node)) { collectStrings(*b->left); collectStrings(*b->right); }
    if (auto *c = std::get_if<ExprCall>(&e.node)) { collectStrings(*c->callee); for (auto &a:c->args) collectStrings(*a); }
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) { collectStrings(*ix->object); collectStrings(*ix->index); }
    if (auto *m = std::get_if<ExprMember>(&e.node)) collectStrings(*m->object);
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) { for (auto &f:si->fields) collectStrings(*f.value); }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) { for (auto &el:ll->elements) collectStrings(*el); }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) { for (auto &en:ml->entries){ collectStrings(*en.key); collectStrings(*en.value);} }
    if (auto *v = std::get_if<ExprVariant>(&e.node)) collectStrings(*v->value);
    if (auto *g = std::get_if<ExprGroup>(&e.node)) collectStrings(*g->inner);
}

void Codegen::collectStringsInBlock(const Block &b) {
    std::function<void(const Stmt&)> walkStmt = [&](const Stmt &s){
        if (auto *bs = std::get_if<BindingStmt>(&s.node)) collectStrings(*bs->init);
        else if (auto *rs = std::get_if<ReturnStmt>(&s.node)) { if (rs->value) collectStrings(*(*rs->value)); }
        else if (auto *es = std::get_if<ExprStmt>(&s.node)) { collectStrings(*es->expr); if (es->rhs) collectStrings(*(*es->rhs)); }
        else if (auto *ifs = std::get_if<IfStmt>(&s.node)) {
            auto walkBr = [&](const IfBranch &br){ if (br.condition) collectStrings(*br.condition); collectStringsInBlock(*br.block); };
            walkBr(ifs->ifBranch); for (auto &e: ifs->elifs) walkBr(e); if (ifs->elseBlock) collectStringsInBlock(*(*ifs->elseBlock));
        } else if (auto *ws = std::get_if<WhileStmt>(&s.node)) { collectStrings(*ws->condition); collectStringsInBlock(*ws->body); }
        else if (auto *fs = std::get_if<ForStmt>(&s.node)) { collectStrings(*fs->iterable); collectStringsInBlock(*fs->body); }
    };
    for (auto &st : b.statements) walkStmt(*st);
}

void Codegen::emitRuntimeDecls() {
    out_ << "%VeloString = type { i8*, i64, i64 }\n";
    out_ << "%VeloList = type { i8**, i64, i64 }\n";
    out_ << "%VeloMapEntry = type { %VeloString*, i8*, i1 }\n";
    out_ << "%VeloMap = type { %VeloMapEntry*, i64, i64 }\n";
    out_ << "%VeloOption = type { i32, i8* }\n";
    out_ << "%VeloResult = type { i32, i8* }\n";
    out_ << "\n";
    out_ << "declare void @velo_runtime_init(i32, i8**)\n";
    out_ << "declare void @velo_runtime_shutdown()\n";
    out_ << "declare %VeloString* @velo_string_from_cstr(i8*)\n";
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
    out_ << "declare %VeloResult* @velo_string_parse_int(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_string_parse_float(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_console_write(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_console_write_line(%VeloString*)\n";
    out_ << "declare %VeloResult* @velo_console_read_line()\n";
    out_ << "declare %VeloList* @velo_process_arguments()\n";
    out_ << "declare double @velo_to_float(i64)\n";
    out_ << "declare %VeloResult* @velo_to_int(double)\n";
    out_ << "declare %VeloList* @velo_list_new()\n";
    out_ << "declare %VeloList* @velo_list_clone(%VeloList*)\n";
    out_ << "declare %VeloList* @velo_list_append(%VeloList*, i8*)\n";
    out_ << "declare %VeloList* @velo_list_remove_at(%VeloList*, i64)\n";
    out_ << "declare i64 @velo_list_length(%VeloList*)\n";
    out_ << "declare i8* @velo_list_get(%VeloList*, i64)\n";
    out_ << "declare %VeloMap* @velo_map_new()\n";
    out_ << "declare %VeloMap* @velo_map_clone(%VeloMap*)\n";
    out_ << "declare %VeloMap* @velo_map_insert(%VeloMap*, %VeloString*, i8*)\n";
    out_ << "declare %VeloMap* @velo_map_remove(%VeloMap*, %VeloString*)\n";
    out_ << "declare i1 @velo_map_contains_key(%VeloMap*, %VeloString*)\n";
    out_ << "declare %VeloOption* @velo_map_get(%VeloMap*, %VeloString*)\n";
    out_ << "declare i64 @velo_map_length(%VeloMap*)\n";
    out_ << "declare %VeloOption* @velo_option_some(i8*)\n";
    out_ << "declare %VeloOption* @velo_option_none()\n";
    out_ << "declare i1 @velo_option_is_some(%VeloOption*)\n";
    out_ << "declare i8* @velo_option_unwrap(%VeloOption*)\n";
    out_ << "declare %VeloResult* @velo_result_ok(i8*)\n";
    out_ << "declare %VeloResult* @velo_result_err(i8*)\n";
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
    out_ << "declare void @velo_panic_index(i64, i64)\n";
    out_ << "declare void @velo_panic_divzero()\n";
    out_ << "declare void @velo_panic_overflow(i8*)\n";
    out_ << "declare void @velo_panic(i8*)\n";
    out_ << "declare i8* @velo_alloc(i64)\n";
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
    out_ << "declare i8* @memcpy(i8*, i8*, i64)\n";
    out_ << "\n";
}

static std::string fmtDouble(double v) {
    char buf[64];
    snprintf(buf, sizeof(buf), "%0.17e", v);
    return std::string(buf);
}

// forward decl
static bool isList(const TypeRef &t) { return t.name == "List" && t.args.size()==1; }
static bool isMap(const TypeRef &t) { return t.name == "Map" && t.args.size()==2; }
static bool isOption(const TypeRef &t) { return t.name == "Option" && t.args.size()==1; }
static bool isResult(const TypeRef &t) { return t.name == "Result" && t.args.size()==2; }

void Codegen::emitGlobals() {
    // string constants
    for (auto &kv : stringPool_) {
        std::string escaped = esc(kv.second);
        size_t n = kv.second.size() + 1;
        out_ << kv.first << " = private unnamed_addr constant [" << n << " x i8] c\"" << escaped << "\\00\"\n";
    }
    if (!stringPool_.empty()) out_ << "\n";
}

TypeRef Codegen::inferType(const Expr &e) {
    // lightweight for codegen: relies on sema having validated; just best-effort
    if (std::holds_alternative<ExprIntLit>(e.node)) return TypeRef{"Int",{}};
    if (std::holds_alternative<ExprFloatLit>(e.node)) return TypeRef{"Float",{}};
    if (auto *s = std::get_if<ExprStringLit>(&e.node)) { (void)s; return TypeRef{"String",{}}; }
    if (std::holds_alternative<ExprCharLit>(e.node)) return TypeRef{"Char",{}};
    if (std::holds_alternative<ExprBoolLit>(e.node)) return TypeRef{"Bool",{}};
    if (std::holds_alternative<ExprNoneLit>(e.node)) return TypeRef{"Option",{TypeRef{"<unknown>",{}}}};
    if (auto *n = std::get_if<ExprName>(&e.node)) {
        VarInfo *v = lookupVar(n->name);
        if (v) return v->type;
        auto it = globalSyms_.find(n->name);
        if (it != globalSyms_.end()) return it->second.type;
        return TypeRef{"<unknown>",{}};
    }
    if (auto *u = std::get_if<ExprUnary>(&e.node)) {
        if (u->op == "not") return TypeRef{"Bool",{}};
        return inferType(*u->operand);
    }
    if (auto *b = std::get_if<ExprBinary>(&e.node)) {
        const std::string &op = b->op;
        if (op=="and"||op=="or"||op=="=="||op=="!="||op=="<"||op=="<="||op==">"||op==">=") return TypeRef{"Bool",{}};
        return inferType(*b->left);
    }
    if (auto *c = std::get_if<ExprCall>(&e.node)) {
        if (auto *nm = std::get_if<ExprName>(&c->callee->node)) {
            // user func
            auto it = funcReturnTypes_.find(nm->name);
            if (it != funcReturnTypes_.end()) return it->second;
        }
        if (auto *mem = std::get_if<ExprMember>(&c->callee->node)) {
            if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
                std::string mod=mn->name, fnm=mem->member;
                if (mod=="Console"&&(fnm=="WriteLine"||fnm=="Write")) return TypeRef{"Result",{TypeRef{"Void",{}}, TypeRef{"IOError",{}}}};
                if (mod=="Console"&&fnm=="ReadLine") return TypeRef{"Result",{TypeRef{"Option",{TypeRef{"String",{}}}}, TypeRef{"IOError",{}}}};
                if (mod=="Process"&&fnm=="Arguments") return TypeRef{"List",{TypeRef{"String",{}}}};
                if (mod=="Core"&&fnm=="ToFloat") return TypeRef{"Float",{}};
                if (mod=="Core"&&fnm=="ToInt") return TypeRef{"Result",{TypeRef{"Int",{}}, TypeRef{"ConversionError",{}}}};
                if (mod=="Core"&&fnm=="ToString") return TypeRef{"String",{}};
                if (mod=="CoreText"&&fnm=="Length") return TypeRef{"Int",{}};
                if (mod=="CoreText"&&(fnm=="Contains"||fnm=="StartsWith"||fnm=="EndsWith")) return TypeRef{"Bool",{}};
                if (mod=="CoreText"&&fnm=="Trim") return TypeRef{"String",{}};
                if (mod=="CoreText"&&fnm=="Split") return TypeRef{"Result",{TypeRef{"List",{TypeRef{"String",{}}}}, TypeRef{"TextError",{}}}};
                if (mod=="CoreText"&&fnm=="ParseInt") return TypeRef{"Result",{TypeRef{"Int",{}}, TypeRef{"TextError",{}}}};
                if (mod=="CoreText"&&fnm=="ParseFloat") return TypeRef{"Result",{TypeRef{"Float",{}}, TypeRef{"TextError",{}}}};
                if (mod=="CoreCollections"&&fnm=="Length") return TypeRef{"Int",{}};
                if (mod=="CoreCollections"&&(fnm=="Append"||fnm=="RemoveAt")) { if(!c->args.empty()) return inferType(*c->args[0]); }
                if (mod=="CoreCollections"&&(fnm=="Insert"||fnm=="Remove")) { if(!c->args.empty()) return inferType(*c->args[0]); }
                if (mod=="CoreCollections"&&fnm=="ContainsKey") return TypeRef{"Bool",{}};
                if (mod=="CoreFileSystem"&&fnm=="ReadText") return TypeRef{"Result",{TypeRef{"String",{}}, TypeRef{"IOError",{}}}};
                if (mod=="CoreFileSystem"&&fnm=="WriteText") return TypeRef{"Result",{TypeRef{"Void",{}}, TypeRef{"IOError",{}}}};
                if (mod=="CoreFileSystem"&&fnm=="ListDirectory") return TypeRef{"Result",{TypeRef{"List",{TypeRef{"String",{}}}}, TypeRef{"IOError",{}}}};
                if (mod=="CoreFileSystem"&&fnm=="CreateDirectory") return TypeRef{"Result",{TypeRef{"Void",{}}, TypeRef{"IOError",{}}}};
                if (mod=="CoreMath"&&fnm=="Abs") { if(!c->args.empty()) return inferType(*c->args[0]); }
                if (mod=="CoreMath"&&(fnm=="Min"||fnm=="Max")) { if(!c->args.empty()) return inferType(*c->args[0]); }
                if (mod=="CoreMath"&&(fnm=="Floor"||fnm=="Ceil"||fnm=="Round")) return TypeRef{"Float",{}};
                if (mod=="CoreMath"&&fnm=="Sqrt") return TypeRef{"Result",{TypeRef{"Float",{}}, TypeRef{"MathError",{}}}};
                if (mod=="CoreTesting") return TypeRef{"Void",{}};
                // imported module
                auto mit = moduleFuncs_.find(mod);
                if (mit != moduleFuncs_.end()) {
                    auto fit = mit->second.find(fnm);
                    if (fit != mit->second.end()) {
                        auto *fn = fit->second;
                        if (fn->returnType) return resolveTypeNode(*fn->returnType);
                        return TypeRef{"Void",{}};
                    }
                }
            }
        }
        return TypeRef{"<unknown>",{}};
    }
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) {
        TypeRef ot = inferType(*ix->object);
        if (isList(ot)) return ot.args[0];
        if (isMap(ot)) return TypeRef{"Option",{ot.args[1]}};
        return TypeRef{"<unknown>",{}};
    }
    if (auto *m = std::get_if<ExprMember>(&e.node)) {
        TypeRef ot = inferType(*m->object);
        auto *sd = findStruct(ot.name);
        if (sd) {
            for (auto &f: sd->fields) if (f.name == m->member) return resolveTypeNode(f.type);
        }
        return TypeRef{"<unknown>",{}};
    }
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) return TypeRef{si->name,{}};
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) {
        if (ll->elements.empty()) return TypeRef{"List",{TypeRef{"<unknown>",{}}}};
        return TypeRef{"List",{inferType(*ll->elements[0])}};
    }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) {
        if (ml->entries.empty()) return TypeRef{"Map",{TypeRef{"<unknown>",{}}, TypeRef{"<unknown>",{}}}};
        return TypeRef{"Map",{inferType(*ml->entries[0].key), inferType(*ml->entries[0].value)}};
    }
    if (auto *v = std::get_if<ExprVariant>(&e.node)) {
        TypeRef inner = inferType(*v->value);
        if (v->variant=="Some") return TypeRef{"Option",{inner}};
        if (v->variant=="Ok") return TypeRef{"Result",{inner, TypeRef{"<unknown>",{}}}};
        if (v->variant=="Err") return TypeRef{"Result",{TypeRef{"<unknown>",{}}, inner}};
    }
    if (auto *g = std::get_if<ExprGroup>(&e.node)) return inferType(*g->inner);
    return TypeRef{"<unknown>",{}};
}

const StructDecl* Codegen::findStruct(const std::string &name) {
    auto it = structs_.find(name);
    if (it != structs_.end()) return it->second;
    // search by simple name across modules
    for (auto &kv : moduleStructs_) { auto it2 = kv.second.find(name); if (it2!=kv.second.end()) return it2->second; }
    return nullptr;
}

// --- codegen ---

Codegen::RVal Codegen::emitExpr(const Expr &e) {
    if (auto *il = std::get_if<ExprIntLit>(&e.node)) {
        // handle negative literal range in parser? we store text
        // 9223372036854775808 may appear as unary minus special-cased in sema, but codegen sees Int literal
        unsigned long long v = 0;
        for (char c : il->text) v = v*10 + (unsigned long long)(c-'0');
        return {std::to_string((long long)v), TypeRef{"Int",{}}};
    }
    if (auto *fl = std::get_if<ExprFloatLit>(&e.node)) {
        char *end=nullptr; double dv = strtod(fl->text.c_str(), &end);
        std::string tmp = newTmp();
        // llvm requires hex or decimal; easiest use decimal with enough precision
        char buf[64]; snprintf(buf,sizeof(buf), "%0.17e", dv);
        (void)tmp;
        return {std::string(buf), TypeRef{"Float",{}}};
    }
    if (auto *sl = std::get_if<ExprStringLit>(&e.node)) {
        if (!sl->hasInterp) {
            std::string g = emitStringConst(sl->value);
            size_t n = sl->value.size() + 1;
            std::string ptr = newTmp();
            out_ << "  " << ptr << " = getelementptr inbounds [" << n << " x i8], [" << n << " x i8]* " << g << ", i64 0, i64 0\n";
            std::string val = newTmp();
            out_ << "  " << val << " = call %VeloString* @velo_string_from_cstr(i8* " << ptr << ")\n";
            return {val, TypeRef{"String",{}}};
        } else {
            // build by concatenation
            // parts and interpNames interleaved: parts[0] + interpNames[0] + parts[1] + ...
            std::string cur;
            bool hasCur = false;
            auto appendStr = [&](std::string sval, TypeRef ty){
                if (!hasCur) { cur = sval; hasCur = true; }
                else {
                    std::string nxt = newTmp();
                    out_ << "  " << nxt << " = call %VeloString* @velo_string_concat(%VeloString* " << cur << ", %VeloString* " << sval << ")\n";
                    cur = nxt;
                }
            };
            auto strFromPart = [&](const std::string &p){
                std::string g = emitStringConst(p);
                size_t n = p.size()+1;
                std::string ptr = newTmp();
                out_ << "  " << ptr << " = getelementptr inbounds [" << n << " x i8], [" << n << " x i8]* " << g << ", i64 0, i64 0\n";
                std::string val = newTmp();
                out_ << "  " << val << " = call %VeloString* @velo_string_from_cstr(i8* " << ptr << ")\n";
                return val;
            };
            for (size_t i=0;i<sl->parts.size();i++) {
                if (!sl->parts[i].empty() || !hasCur) {
                    appendStr(strFromPart(sl->parts[i]), TypeRef{"String",{}});
                }
                if (i < sl->interpNames.size()) {
                    // load name
                    std::string nm = sl->interpNames[i];
                    VarInfo *vi = lookupVar(nm);
                    TypeRef vty = vi?vi->type:TypeRef{"String",{}};
                    std::string vval;
                    if (vi) {
                        vval = newTmp();
                        out_ << "  " << vval << " = load " << llvmType(vty) << ", " << llvmType(vty) << "* " << vi->ptr << "\n";
                    } else {
                        // fallback
                        vval = strFromPart("<unknown>");
                        appendStr(vval, TypeRef{"String",{}});
                        continue;
                    }
                    // convert to string
                    std::string sval;
                    if (isPrim(vty,"String")) sval = vval;
                    else if (isPrim(vty,"Int")) { sval=newTmp(); out_ << "  " << sval << " = call %VeloString* @velo_string_from_int(i64 " << vval << ")\n"; }
                    else if (isPrim(vty,"Float")) { sval=newTmp(); out_ << "  " << sval << " = call %VeloString* @velo_string_from_float(double " << vval << ")\n"; }
                    else if (isPrim(vty,"Bool")) { sval=newTmp(); out_ << "  " << sval << " = call %VeloString* @velo_string_from_bool(i1 " << vval << ")\n"; }
                    else if (isPrim(vty,"Char")) { sval=newTmp(); out_ << "  " << sval << " = call %VeloString* @velo_string_from_char(i32 " << vval << ")\n"; }
                    else { sval = strFromPart("<value>"); }
                    appendStr(sval, TypeRef{"String",{}});
                }
            }
            if (!hasCur) { cur = strFromPart(""); }
            return {cur, TypeRef{"String",{}}};
        }
    }
    if (auto *cl = std::get_if<ExprCharLit>(&e.node)) {
        // value is utf8 bytes of the char
        // decode first codepoint
        uint32_t cp = 0;
        const std::string &v = cl->value;
        if (!v.empty()) {
            unsigned char b=(unsigned char)v[0];
            if ((b&0x80)==0) cp=b;
            else if ((b&0xE0)==0xC0 && v.size()>=2) cp=((b&0x1F)<<6)|((unsigned char)v[1]&0x3F);
            else if ((b&0xF0)==0xE0 && v.size()>=3) cp=((b&0x0F)<<12)|(((unsigned char)v[1]&0x3F)<<6)|((unsigned char)v[2]&0x3F);
            else if ((b&0xF8)==0xF0 && v.size()>=4) cp=((b&0x07)<<18)|(((unsigned char)v[1]&0x3F)<<12)|(((unsigned char)v[2]&0x3F)<<6)|((unsigned char)v[3]&0x3F);
        }
        return {std::to_string((int32_t)cp), TypeRef{"Char",{}}};
    }
    if (auto *bl = std::get_if<ExprBoolLit>(&e.node)) return {bl->value?"1":"0", TypeRef{"Bool",{}}};
    if (std::holds_alternative<ExprNoneLit>(e.node)) {
        std::string v = newTmp();
        out_ << "  " << v << " = call %VeloOption* @velo_option_none()\n";
        return {v, TypeRef{"Option",{TypeRef{"<unknown>",{}}}}};
    }
    if (auto *nm = std::get_if<ExprName>(&e.node)) {
        VarInfo *vi = lookupVar(nm->name);
        if (vi) {
            std::string v = newTmp();
            out_ << "  " << v << " = load " << llvmType(vi->type) << ", " << llvmType(vi->type) << "* " << vi->ptr << "\n";
            return {v, vi->type};
        }
        // global
        auto it = globalSyms_.find(nm->name);
        if (it != globalSyms_.end()) {
            std::string gname = "@g$" + it->second.module + "$" + nm->name;
            std::string v = newTmp();
            out_ << "  " << v << " = load " << llvmType(it->second.type) << ", " << llvmType(it->second.type) << "* " << gname << "\n";
            return {v, it->second.type};
        }
        diags_.error("E1000", "Unknown name in codegen: " + nm->name, e.loc);
        return {"0", TypeRef{"Int",{}}};
    }
    if (auto *gr = std::get_if<ExprGroup>(&e.node)) return emitExpr(*gr->inner);
    if (auto *un = std::get_if<ExprUnary>(&e.node)) return emitUnary(*un, e.loc);
    if (auto *bin = std::get_if<ExprBinary>(&e.node)) return emitBinary(*bin, e.loc);
    if (auto *call = std::get_if<ExprCall>(&e.node)) return emitCall(*call, e.loc);
    if (auto *ix = std::get_if<ExprIndex>(&e.node)) {
        RVal obj = emitExpr(*ix->object);
        RVal idx = emitExpr(*ix->index);
        if (isList(obj.type)) {
            std::string raw = newTmp();
            out_ << "  " << raw << " = call i8* @velo_list_get(%VeloList* " << obj.val << ", i64 " << idx.val << ")\n";
            TypeRef elem = obj.type.args[0];
            if (isPrim(elem,"Int")) { std::string v=newTmp(); out_ << "  " << v << " = call i64 @velo_unbox_int(i8* " << raw << ")\n"; return {v,elem}; }
            if (isPrim(elem,"Float")) { std::string v=newTmp(); out_ << "  " << v << " = call double @velo_unbox_float(i8* " << raw << ")\n"; return {v,elem}; }
            if (isPrim(elem,"Bool")) { std::string v=newTmp(); out_ << "  " << v << " = call i1 @velo_unbox_bool(i8* " << raw << ")\n"; return {v,elem}; }
            if (isPrim(elem,"Char")) { std::string v=newTmp(); out_ << "  " << v << " = call i32 @velo_unbox_char(i8* " << raw << ")\n"; return {v,elem}; }
            if (isPrim(elem,"String")) { std::string v=newTmp(); out_ << "  " << v << " = call %VeloString* @velo_unbox_string(i8* " << raw << ")\n"; return {v,elem}; }
            // pointer types
            std::string v=newTmp();
            out_ << "  " << v << " = bitcast i8* " << raw << " to " << llvmType(elem) << "\n";
            return {v, elem};
        }
        if (isMap(obj.type)) {
            // key must be string for now in runtime map
            std::string res = newTmp();
            out_ << "  " << res << " = call %VeloOption* @velo_map_get(%VeloMap* " << obj.val << ", %VeloString* " << idx.val << ")\n";
            return {res, TypeRef{"Option",{obj.type.args[1]}}};
        }
        return {"0", TypeRef{"<unknown>",{}}};
    }
    if (auto *mem = std::get_if<ExprMember>(&e.node)) {
        RVal obj = emitExpr(*mem->object);
        auto *sd = findStruct(obj.type.name);
        if (sd) {
            // struct is i8* to heap-allocated block; layout: fields in order
            // compute offset
            int idx = -1; TypeRef ft;
            for (size_t i=0;i<sd->fields.size();i++) if (sd->fields[i].name==mem->member) { idx=(int)i; ft=resolveTypeNode(sd->fields[i].type); break; }
            if (idx>=0) {
                // get pointer to field: struct layout as { ... }
                // We represent struct as an LLVM struct type in memory
                std::string stName = "%struct." + sd->name;
                std::string typed = newTmp();
                out_ << "  " << typed << " = bitcast i8* " << obj.val << " to " << stName << "*\n";
                std::string fptr = newTmp();
                out_ << "  " << fptr << " = getelementptr inbounds " << stName << ", " << stName << "* " << typed << ", i32 0, i32 " << idx << "\n";
                std::string v = newTmp();
                out_ << "  " << v << " = load " << llvmType(ft) << ", " << llvmType(ft) << "* " << fptr << "\n";
                return {v, ft};
            }
        }
        return {"0", TypeRef{"<unknown>",{}}};
    }
    if (auto *si = std::get_if<ExprStructInit>(&e.node)) {
        auto *sd = findStruct(si->name);
        if (!sd) return {"null", TypeRef{si->name,{}}};
        // allocate struct
        // compute size by using gep trick
        std::string stName = "%struct." + sd->name;
        std::string szptr = newTmp();
        out_ << "  " << szptr << " = getelementptr " << stName << ", " << stName << "* null, i32 1\n";
        std::string sz = newTmp();
        out_ << "  " << sz << " = ptrtoint " << stName << "* " << szptr << " to i64\n";
        std::string memp = newTmp();
        out_ << "  " << memp << " = call i8* @velo_alloc(i64 " << sz << ")\n";
        std::string typed = newTmp();
        out_ << "  " << typed << " = bitcast i8* " << memp << " to " << stName << "*\n";
        // store fields
        // map by name
        std::map<std::string, Expr*> byName;
        for (auto &f: si->fields) byName[f.name] = f.value.get();
        for (size_t i=0;i<sd->fields.size();i++) {
            auto itf = byName.find(sd->fields[i].name);
            if (itf == byName.end()) continue;
            RVal fv = emitExpr(*itf->second);
            std::string fptr = newTmp();
            out_ << "  " << fptr << " = getelementptr inbounds " << stName << ", " << stName << "* " << typed << ", i32 0, i32 " << i << "\n";
            out_ << "  store " << llvmType(resolveTypeNode(sd->fields[i].type)) << " " << fv.val << ", " << llvmType(resolveTypeNode(sd->fields[i].type)) << "* " << fptr << "\n";
        }
        return {memp, TypeRef{si->name,{}}};
    }
    if (auto *ll = std::get_if<ExprListLit>(&e.node)) {
        std::string lst = newTmp();
        out_ << "  " << lst << " = call %VeloList* @velo_list_new()\n";
        TypeRef elemT = TypeRef{"<unknown>",{}};
        if (!ll->elements.empty()) elemT = inferType(*ll->elements[0]);
        std::string cur = lst;
        for (auto &el : ll->elements) {
            RVal ev = emitExpr(*el);
            TypeRef et = ev.type.name=="<unknown>"?elemT:ev.type;
            std::string boxed;
            if (isPrim(et,"Int")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_int(i64 " << ev.val << ")\n"; }
            else if (isPrim(et,"Float")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_float(double " << ev.val << ")\n"; }
            else if (isPrim(et,"Bool")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_bool(i1 " << ev.val << ")\n"; }
            else if (isPrim(et,"Char")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_char(i32 " << ev.val << ")\n"; }
            else if (isPrim(et,"String")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_string(%VeloString* " << ev.val << ")\n"; }
            else { boxed=newTmp(); out_ << "  " << boxed << " = bitcast " << llvmType(et) << " " << ev.val << " to i8*\n"; }
            std::string next = newTmp();
            out_ << "  " << next << " = call %VeloList* @velo_list_append(%VeloList* " << cur << ", i8* " << boxed << ")\n";
            cur = next;
        }
        return {cur, TypeRef{"List",{elemT}}};
    }
    if (auto *ml = std::get_if<ExprMapLit>(&e.node)) {
        std::string mp = newTmp();
        out_ << "  " << mp << " = call %VeloMap* @velo_map_new()\n";
        TypeRef kt=TypeRef{"<unknown>",{}}, vt=TypeRef{"<unknown>",{}};
        if (!ml->entries.empty()) { kt=inferType(*ml->entries[0].key); vt=inferType(*ml->entries[0].value); }
        std::string cur = mp;
        for (auto &en : ml->entries) {
            RVal k = emitExpr(*en.key);
            RVal v = emitExpr(*en.value);
            TypeRef et = v.type.name=="<unknown>"?vt:v.type;
            std::string boxed;
            if (isPrim(et,"Int")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_int(i64 " << v.val << ")\n"; }
            else if (isPrim(et,"Float")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_float(double " << v.val << ")\n"; }
            else if (isPrim(et,"Bool")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_bool(i1 " << v.val << ")\n"; }
            else if (isPrim(et,"Char")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_char(i32 " << v.val << ")\n"; }
            else if (isPrim(et,"String")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_string(%VeloString* " << v.val << ")\n"; }
            else { boxed=newTmp(); out_ << "  " << boxed << " = bitcast " << llvmType(et) << " " << v.val << " to i8*\n"; }
            std::string next = newTmp();
            out_ << "  " << next << " = call %VeloMap* @velo_map_insert(%VeloMap* " << cur << ", %VeloString* " << k.val << ", i8* " << boxed << ")\n";
            cur = next;
        }
        return {cur, TypeRef{"Map",{kt,vt}}};
    }
    if (auto *vr = std::get_if<ExprVariant>(&e.node)) {
        RVal inner = emitExpr(*vr->value);
        std::string boxed;
        TypeRef it = inner.type;
        if (isPrim(it,"Int")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_int(i64 " << inner.val << ")\n"; }
        else if (isPrim(it,"Float")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_float(double " << inner.val << ")\n"; }
        else if (isPrim(it,"Bool")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_bool(i1 " << inner.val << ")\n"; }
        else if (isPrim(it,"Char")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_char(i32 " << inner.val << ")\n"; }
        else if (isPrim(it,"String")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_string(%VeloString* " << inner.val << ")\n"; }
        else { boxed=newTmp(); out_ << "  " << boxed << " = bitcast " << llvmType(it) << " " << inner.val << " to i8*\n"; }
        if (vr->variant == "Some") {
            std::string v=newTmp(); out_ << "  " << v << " = call %VeloOption* @velo_option_some(i8* " << boxed << ")\n";
            return {v, TypeRef{"Option",{it}}};
        }
        if (vr->variant == "Ok") {
            std::string v=newTmp(); out_ << "  " << v << " = call %VeloResult* @velo_result_ok(i8* " << boxed << ")\n";
            return {v, TypeRef{"Result",{it, TypeRef{"<unknown>",{}}}}};
        }
        if (vr->variant == "Err") {
            std::string v=newTmp(); out_ << "  " << v << " = call %VeloResult* @velo_result_err(i8* " << boxed << ")\n";
            return {v, TypeRef{"Result",{TypeRef{"<unknown>",{}}, it}}};
        }
    }
    return {"0", TypeRef{"Int",{}}};
}

Codegen::RVal Codegen::emitUnary(const ExprUnary &u, const SourceLocation &loc) {
    RVal v = emitExpr(*u.operand);
    if (u.op == "not") {
        std::string r = newTmp();
        out_ << "  " << r << " = xor i1 " << v.val << ", 1\n";
        return {r, TypeRef{"Bool",{}}};
    }
    if (u.op == "-") {
        if (isPrim(v.type, "Int")) {
            // special case literal min handled at sema; at runtime just sub
            std::string r = newTmp();
            out_ << "  " << r << " = sub i64 0, " << v.val << "\n";
            return {r, TypeRef{"Int",{}}};
        }
        if (isPrim(v.type, "Float")) {
            std::string r = newTmp();
            out_ << "  " << r << " = fneg double " << v.val << "\n";
            return {r, TypeRef{"Float",{}}};
        }
    }
    return v;
}

Codegen::RVal Codegen::emitBinary(const ExprBinary &b, const SourceLocation &loc) {
    const std::string &op = b.op;
    if (op == "and" || op == "or") {
        RVal l = emitExpr(*b.left);
        std::string lhsBB = newLabel("sc.lhs.");
        std::string rhsBB = newLabel("sc.rhs.");
        std::string endBB = newLabel("sc.end.");
        // we need to capture current block by splitting. Since we emit linearly, we just emit branches.
        // store lhs result as default, branch
        std::string resPtr = newTmp();
        out_ << "  " << resPtr << " = alloca i1\n";
        out_ << "  store i1 " << l.val << ", i1* " << resPtr << "\n";
        if (op == "and") {
            out_ << "  br i1 " << l.val << ", label %" << rhsBB << ", label %" << endBB << "\n";
        } else {
            out_ << "  br i1 " << l.val << ", label %" << endBB << ", label %" << rhsBB << "\n";
        }
        out_ << rhsBB << ":\n";
        RVal r = emitExpr(*b.right);
        out_ << "  store i1 " << r.val << ", i1* " << resPtr << "\n";
        out_ << "  br label %" << endBB << "\n";
        out_ << endBB << ":\n";
        std::string res = newTmp();
        out_ << "  " << res << " = load i1, i1* " << resPtr << "\n";
        return {res, TypeRef{"Bool",{}}};
    }
    RVal l = emitExpr(*b.left);
    RVal r = emitExpr(*b.right);
    auto ty = l.type;
    if (op == "+") {
        if (isPrim(ty,"Int")) { std::string v=newTmp(); out_ << "  " << v << " = add i64 " << l.val << ", " << r.val << "\n"; return {v,ty}; }
        if (isPrim(ty,"Float")) { std::string v=newTmp(); out_ << "  " << v << " = fadd double " << l.val << ", " << r.val << "\n"; return {v,ty}; }
        if (isPrim(ty,"String")) { std::string v=newTmp(); out_ << "  " << v << " = call %VeloString* @velo_string_concat(%VeloString* " << l.val << ", %VeloString* " << r.val << ")\n"; return {v,ty}; }
    }
    if (op == "-") {
        if (isPrim(ty,"Int")) { std::string v=newTmp(); out_ << "  " << v << " = sub i64 " << l.val << ", " << r.val << "\n"; return {v,ty}; }
        if (isPrim(ty,"Float")) { std::string v=newTmp(); out_ << "  " << v << " = fsub double " << l.val << ", " << r.val << "\n"; return {v,ty}; }
    }
    if (op == "*") {
        if (isPrim(ty,"Int")) { std::string v=newTmp(); out_ << "  " << v << " = mul i64 " << l.val << ", " << r.val << "\n"; return {v,ty}; }
        if (isPrim(ty,"Float")) { std::string v=newTmp(); out_ << "  " << v << " = fmul double " << l.val << ", " << r.val << "\n"; return {v,ty}; }
    }
    if (op == "/") {
        if (isPrim(ty,"Int")) {
            // runtime checks: divzero and overflow (MIN / -1)
            std::string isZero = newTmp(); out_ << "  " << isZero << " = icmp eq i64 " << r.val << ", 0\n";
            std::string zBB=newLabel("div.zero."); std::string nzBB=newLabel("div.nz."); std::string ovBB=newLabel("div.ov."); std::string okBB=newLabel("div.ok.");
            out_ << "  br i1 " << isZero << ", label %" << zBB << ", label %" << nzBB << "\n";
            out_ << zBB << ":\n  call void @velo_panic_divzero()\n  unreachable\n";
            out_ << nzBB << ":\n";
            std::string isMin = newTmp(); out_ << "  " << isMin << " = icmp eq i64 " << l.val << ", -9223372036854775808\n";
            std::string isNeg1 = newTmp(); out_ << "  " << isNeg1 << " = icmp eq i64 " << r.val << ", -1\n";
            std::string both = newTmp(); out_ << "  " << both << " = and i1 " << isMin << ", " << isNeg1 << "\n";
            out_ << "  br i1 " << both << ", label %" << ovBB << ", label %" << okBB << "\n";
            out_ << ovBB << ":\n";
            std::string msg = "division";
            std::string msgG = emitStringConst(msg);
            size_t n=msg.size()+1; std::string mptr=newTmp(); out_ << "  " << mptr << " = getelementptr inbounds [" << n << " x i8], [" << n << " x i8]* " << msgG << ", i64 0, i64 0\n";
            out_ << "  call void @velo_panic_overflow(i8* " << mptr << ")\n  unreachable\n";
            out_ << okBB << ":\n";
            std::string v=newTmp(); out_ << "  " << v << " = sdiv i64 " << l.val << ", " << r.val << "\n"; return {v,ty};
        }
        if (isPrim(ty,"Float")) { std::string v=newTmp(); out_ << "  " << v << " = fdiv double " << l.val << ", " << r.val << "\n"; return {v,ty}; }
    }
    if (op == "%") {
        if (isPrim(ty,"Int")) {
            std::string isZero = newTmp(); out_ << "  " << isZero << " = icmp eq i64 " << r.val << ", 0\n";
            std::string zBB=newLabel("mod.zero."); std::string nzBB=newLabel("mod.nz."); std::string ovBB=newLabel("mod.ov."); std::string okBB=newLabel("mod.ok.");
            out_ << "  br i1 " << isZero << ", label %" << zBB << ", label %" << nzBB << "\n";
            out_ << zBB << ":\n  call void @velo_panic_divzero()\n  unreachable\n";
            out_ << nzBB << ":\n";
            std::string isMin = newTmp(); out_ << "  " << isMin << " = icmp eq i64 " << l.val << ", -9223372036854775808\n";
            std::string isNeg1 = newTmp(); out_ << "  " << isNeg1 << " = icmp eq i64 " << r.val << ", -1\n";
            std::string both = newTmp(); out_ << "  " << both << " = and i1 " << isMin << ", " << isNeg1 << "\n";
            out_ << "  br i1 " << both << ", label %" << ovBB << ", label %" << okBB << "\n";
            out_ << ovBB << ":\n";
            std::string msg = "remainder";
            std::string msgG = emitStringConst(msg);
            size_t n=msg.size()+1; std::string mptr=newTmp(); out_ << "  " << mptr << " = getelementptr inbounds [" << n << " x i8], [" << n << " x i8]* " << msgG << ", i64 0, i64 0\n";
            out_ << "  call void @velo_panic_overflow(i8* " << mptr << ")\n  unreachable\n";
            out_ << okBB << ":\n";
            std::string v=newTmp(); out_ << "  " << v << " = srem i64 " << l.val << ", " << r.val << "\n"; return {v,ty};
        }
    }
    if (op == "==" || op == "!=") {
        bool eq = op == "==";
        if (isPrim(ty,"Int") || isPrim(ty,"Char") || isPrim(ty,"Bool")) {
            std::string v=newTmp(); out_ << "  " << v << " = icmp " << (eq?"eq":"ne") << " " << llvmType(ty) << " " << l.val << ", " << r.val << "\n"; return {v,TypeRef{"Bool",{}}};
        }
        if (isPrim(ty,"Float")) {
            std::string v=newTmp(); out_ << "  " << v << " = fcmp " << (eq?"oeq":"une") << " double " << l.val << ", " << r.val << "\n"; return {v,TypeRef{"Bool",{}}};
        }
        if (isPrim(ty,"String")) {
            std::string v=newTmp(); out_ << "  " << v << " = call i1 @velo_string_eq(%VeloString* " << l.val << ", %VeloString* " << r.val << ")\n";
            if (!eq) { std::string n=newTmp(); out_ << "  " << n << " = xor i1 " << v << ", 1\n"; return {n,TypeRef{"Bool",{}}}; }
            return {v,TypeRef{"Bool",{}}};
        }
    }
    if (op == "<" || op == "<=" || op == ">" || op == ">=") {
        if (isPrim(ty,"Int")) {
            std::string pred = op=="<"?"slt":op=="<="?"sle":op==">"?"sgt":"sge";
            std::string v=newTmp(); out_ << "  " << v << " = icmp " << pred << " i64 " << l.val << ", " << r.val << "\n"; return {v,TypeRef{"Bool",{}}};
        }
        if (isPrim(ty,"Float")) {
            std::string pred = op=="<"?"olt":op=="<="?"ole":op==">"?"ogt":"oge";
            std::string v=newTmp(); out_ << "  " << v << " = fcmp " << pred << " double " << l.val << ", " << r.val << "\n"; return {v,TypeRef{"Bool",{}}};
        }
    }
    return {l.val, ty};
}

static std::string cstrGlobal(Codegen &cg, std::ostringstream &out, const std::string &s, std::map<std::string,std::string> &pool, int &strId, std::function<std::string(const std::string&)> emitStringConst) {
    // not used
    return "";
}

Codegen::RVal Codegen::emitCall(const ExprCall &c, const SourceLocation &loc) {
    // method-style: module.func(...)
    if (auto *mem = std::get_if<ExprMember>(&c.callee->node)) {
        if (auto *mn = std::get_if<ExprName>(&mem->object->node)) {
            std::string mod = mn->name;
            std::string fnm = mem->member;
            // Console
            if (mod == "Console" && (fnm == "WriteLine" || fnm == "Write")) {
                RVal arg = emitExpr(*c.args[0]);
                std::string r = newTmp();
                out_ << "  " << r << " = call %VeloResult* @" << (fnm=="WriteLine"?"velo_console_write_line":"velo_console_write") << "(%VeloString* " << arg.val << ")\n";
                return {r, TypeRef{"Result",{TypeRef{"Void",{}}, TypeRef{"IOError",{}}}}};
            }
            if (mod == "Console" && fnm == "ReadLine") {
                std::string r = newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_console_read_line()\n";
                return {r, TypeRef{"Result",{TypeRef{"Option",{TypeRef{"String",{}}}}, TypeRef{"IOError",{}}}}};
            }
            if (mod == "Process" && fnm == "Arguments") {
                std::string r = newTmp(); out_ << "  " << r << " = call %VeloList* @velo_process_arguments()\n";
                return {r, TypeRef{"List",{TypeRef{"String",{}}}}};
            }
            // Core
            if (mod == "Core" && fnm == "ToFloat") {
                RVal a = emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call double @velo_to_float(i64 " << a.val << ")\n"; return {r, TypeRef{"Float",{}}};
            }
            if (mod == "Core" && fnm == "ToInt") {
                RVal a = emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_to_int(double " << a.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"Int",{}},TypeRef{"ConversionError",{}}}}};
            }
            if (mod == "Core" && fnm == "ToString") {
                RVal a = emitExpr(*c.args[0]); std::string r=newTmp();
                if (isPrim(a.type,"Int")) out_ << "  " << r << " = call %VeloString* @velo_string_from_int(i64 " << a.val << ")\n";
                else if (isPrim(a.type,"Float")) out_ << "  " << r << " = call %VeloString* @velo_string_from_float(double " << a.val << ")\n";
                else if (isPrim(a.type,"Bool")) out_ << "  " << r << " = call %VeloString* @velo_string_from_bool(i1 " << a.val << ")\n";
                else if (isPrim(a.type,"Char")) out_ << "  " << r << " = call %VeloString* @velo_string_from_char(i32 " << a.val << ")\n";
                else if (isPrim(a.type,"String")) return a;
                else out_ << "  " << r << " = call %VeloString* @velo_string_from_cstr(i8* null)\n";
                return {r, TypeRef{"String",{}}};
            }
            // CoreText
            if (mod=="CoreText" && fnm=="Length") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call i64 @velo_string_length(%VeloString* " << a.val << ")\n"; return {r,TypeRef{"Int",{}}}; }
            if (mod=="CoreText" && fnm=="Contains") { RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]); std::string r=newTmp(); out_ << "  " << r << " = call i1 @velo_string_contains(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r,TypeRef{"Bool",{}}}; }
            if (mod=="CoreText" && fnm=="StartsWith") { RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]); std::string r=newTmp(); out_ << "  " << r << " = call i1 @velo_string_starts_with(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r,TypeRef{"Bool",{}}}; }
            if (mod=="CoreText" && fnm=="EndsWith") { RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]); std::string r=newTmp(); out_ << "  " << r << " = call i1 @velo_string_ends_with(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r,TypeRef{"Bool",{}}}; }
            if (mod=="CoreText" && fnm=="Trim") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloString* @velo_string_trim(%VeloString* " << a.val << ")\n"; return {r,TypeRef{"String",{}}}; }
            if (mod=="CoreText" && fnm=="Split") { RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]); std::string errPtr=newTmp(); out_ << "  " << errPtr << " = alloca i32\n  store i32 0, i32* " << errPtr << "\n"; std::string lst=newTmp(); out_ << "  " << lst << " = call %VeloList* @velo_string_split(%VeloString* " << a.val << ", %VeloString* " << b.val << ", i32* " << errPtr << ")\n"; std::string err=newTmp(); out_ << "  " << err << " = load i32, i32* " << errPtr << "\n"; std::string isErr=newTmp(); out_ << "  " << isErr << " = icmp ne i32 " << err << ", 0\n"; std::string errBB=newLabel("split.err."); std::string okBB=newLabel("split.ok."); std::string endBB=newLabel("split.end."); out_ << "  br i1 " << isErr << ", label %" << errBB << ", label %" << okBB << "\n"; out_ << errBB << ":\n"; // build TextError EmptySeparator
                std::string codeS="EmptySeparator"; std::string msgS="Separator must not be empty";
                std::string codeG=emitStringConst(codeS); std::string msgG=emitStringConst(msgS);
                std::string cp=newTmp(); out_ << "  " << cp << " = getelementptr inbounds [" << (codeS.size()+1) << " x i8], [" << (codeS.size()+1) << " x i8]* " << codeG << ", i64 0, i64 0\n";
                std::string mp=newTmp(); out_ << "  " << mp << " = getelementptr inbounds [" << (msgS.size()+1) << " x i8], [" << (msgS.size()+1) << " x i8]* " << msgG << ", i64 0, i64 0\n";
                std::string ec=newTmp(); out_ << "  " << ec << " = call %VeloString* @velo_string_from_cstr(i8* " << cp << ")\n";
                std::string em=newTmp(); out_ << "  " << em << " = call %VeloString* @velo_string_from_cstr(i8* " << mp << ")\n";
                // pack error as {code,msg} in a heap block (2x VeloString) and return Err
                std::string ep=newTmp(); out_ << "  " << ep << " = call i8* @velo_alloc(i64 48)\n";
                std::string etp=newTmp(); out_ << "  " << etp << " = bitcast i8* " << ep << " to %VeloString*\n";
                out_ << "  store %VeloString* " << ec << ", %VeloString* " << etp << "\n";
                std::string etp2=newTmp(); out_ << "  " << etp2 << " = getelementptr inbounds %VeloString*, %VeloString* " << etp << ", i32 1\n";
                out_ << "  store %VeloString* " << em << ", %VeloString* " << etp2 << "\n";
                std::string rerr=newTmp(); out_ << "  " << rerr << " = call %VeloResult* @velo_result_err(i8* " << ep << ")\n";
                out_ << "  br label %" << endBB << "\n";
                out_ << okBB << ":\n";
                std::string boxed=newTmp(); out_ << "  " << boxed << " = bitcast %VeloList* " << lst << " to i8*\n";
                std::string rok=newTmp(); out_ << "  " << rok << " = call %VeloResult* @velo_result_ok(i8* " << boxed << ")\n";
                out_ << "  br label %" << endBB << "\n";
                out_ << endBB << ":\n";
                std::string r=newTmp(); out_ << "  " << r << " = phi %VeloResult* [ " << rerr << ", %" << errBB << " ], [ " << rok << ", %" << okBB << " ]\n";
                return {r, TypeRef{"Result",{TypeRef{"List",{TypeRef{"String",{}}}}, TypeRef{"TextError",{}}}}};
            }
            if (mod=="CoreText" && fnm=="ParseInt") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_string_parse_int(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"Int",{}},TypeRef{"TextError",{}}}}}; }
            if (mod=="CoreText" && fnm=="ParseFloat") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_string_parse_float(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"Float",{}},TypeRef{"TextError",{}}}}}; }

            // CoreCollections
            if (mod=="CoreCollections" && fnm=="Length") {
                RVal a=emitExpr(*c.args[0]);
                if (isMap(a.type)) { std::string r=newTmp(); out_ << "  " << r << " = call i64 @velo_map_length(%VeloMap* " << a.val << ")\n"; return {r,TypeRef{"Int",{}}}; }
                std::string r=newTmp(); out_ << "  " << r << " = call i64 @velo_list_length(%VeloList* " << a.val << ")\n"; return {r,TypeRef{"Int",{}}};
            }
            if (mod=="CoreCollections" && fnm=="Append") {
                RVal lst=emitExpr(*c.args[0]); RVal v=emitExpr(*c.args[1]); TypeRef et=v.type; std::string boxed;
                if (isPrim(et,"Int")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_int(i64 " << v.val << ")\n"; }
                else if (isPrim(et,"Float")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_float(double " << v.val << ")\n"; }
                else if (isPrim(et,"Bool")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_bool(i1 " << v.val << ")\n"; }
                else if (isPrim(et,"Char")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_char(i32 " << v.val << ")\n"; }
                else if (isPrim(et,"String")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_string(%VeloString* " << v.val << ")\n"; }
                else { boxed=newTmp(); out_ << "  " << boxed << " = bitcast " << llvmType(et) << " " << v.val << " to i8*\n"; }
                std::string r=newTmp(); out_ << "  " << r << " = call %VeloList* @velo_list_append(%VeloList* " << lst.val << ", i8* " << boxed << ")\n"; return {r,lst.type};
            }
            if (mod=="CoreCollections" && fnm=="RemoveAt") { RVal lst=emitExpr(*c.args[0]); RVal idx=emitExpr(*c.args[1]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloList* @velo_list_remove_at(%VeloList* " << lst.val << ", i64 " << idx.val << ")\n"; return {r,lst.type}; }
            if (mod=="CoreCollections" && fnm=="Insert") {
                RVal mp=emitExpr(*c.args[0]); RVal k=emitExpr(*c.args[1]); RVal v=emitExpr(*c.args[2]); TypeRef et=v.type; std::string boxed;
                if (isPrim(et,"Int")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_int(i64 " << v.val << ")\n"; }
                else if (isPrim(et,"Float")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_float(double " << v.val << ")\n"; }
                else if (isPrim(et,"Bool")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_bool(i1 " << v.val << ")\n"; }
                else if (isPrim(et,"Char")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_char(i32 " << v.val << ")\n"; }
                else if (isPrim(et,"String")) { boxed=newTmp(); out_ << "  " << boxed << " = call i8* @velo_box_string(%VeloString* " << v.val << ")\n"; }
                else { boxed=newTmp(); out_ << "  " << boxed << " = bitcast " << llvmType(et) << " " << v.val << " to i8*\n"; }
                std::string r=newTmp(); out_ << "  " << r << " = call %VeloMap* @velo_map_insert(%VeloMap* " << mp.val << ", %VeloString* " << k.val << ", i8* " << boxed << ")\n"; return {r,mp.type};
            }
            if (mod=="CoreCollections" && fnm=="Remove") { RVal mp=emitExpr(*c.args[0]); RVal k=emitExpr(*c.args[1]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloMap* @velo_map_remove(%VeloMap* " << mp.val << ", %VeloString* " << k.val << ")\n"; return {r,mp.type}; }
            if (mod=="CoreCollections" && fnm=="ContainsKey") { RVal mp=emitExpr(*c.args[0]); RVal k=emitExpr(*c.args[1]); std::string r=newTmp(); out_ << "  " << r << " = call i1 @velo_map_contains_key(%VeloMap* " << mp.val << ", %VeloString* " << k.val << ")\n"; return {r,TypeRef{"Bool",{}}}; }

            // CoreFileSystem
            if (mod=="CoreFileSystem" && fnm=="ReadText") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_read_text(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"String",{}},TypeRef{"IOError",{}}}}}; }
            if (mod=="CoreFileSystem" && fnm=="WriteText") { RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_write_text(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"Void",{}},TypeRef{"IOError",{}}}}}; }
            if (mod=="CoreFileSystem" && fnm=="ListDirectory") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_list_directory(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"List",{TypeRef{"String",{}}}},TypeRef{"IOError",{}}}}}; }
            if (mod=="CoreFileSystem" && fnm=="CreateDirectory") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_fs_create_directory(%VeloString* " << a.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"Void",{}},TypeRef{"IOError",{}}}}}; }

            // CoreMath
            if (mod=="CoreMath" && fnm=="Abs") { RVal a=emitExpr(*c.args[0]); if(isPrim(a.type,"Int")){ std::string r=newTmp(); out_ << "  " << r << " = call i64 @velo_math_abs_int(i64 " << a.val << ")\n"; return {r,a.type}; } std::string r=newTmp(); out_ << "  " << r << " = call double @velo_math_abs_float(double " << a.val << ")\n"; return {r,a.type}; }
            if (mod=="CoreMath" && fnm=="Min") { RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]); if(isPrim(a.type,"Int")){ std::string r=newTmp(); out_ << "  " << r << " = call i64 @velo_math_min_int(i64 " << a.val << ", i64 " << b.val << ")\n"; return {r,a.type}; } std::string r=newTmp(); out_ << "  " << r << " = call double @velo_math_min_float(double " << a.val << ", double " << b.val << ")\n"; return {r,a.type}; }
            if (mod=="CoreMath" && fnm=="Max") { RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]); if(isPrim(a.type,"Int")){ std::string r=newTmp(); out_ << "  " << r << " = call i64 @velo_math_max_int(i64 " << a.val << ", i64 " << b.val << ")\n"; return {r,a.type}; } std::string r=newTmp(); out_ << "  " << r << " = call double @velo_math_max_float(double " << a.val << ", double " << b.val << ")\n"; return {r,a.type}; }
            if (mod=="CoreMath" && fnm=="Floor") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call double @velo_math_floor(double " << a.val << ")\n"; return {r,TypeRef{"Float",{}}}; }
            if (mod=="CoreMath" && fnm=="Ceil") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call double @velo_math_ceil(double " << a.val << ")\n"; return {r,TypeRef{"Float",{}}}; }
            if (mod=="CoreMath" && fnm=="Round") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call double @velo_math_round(double " << a.val << ")\n"; return {r,TypeRef{"Float",{}}}; }
            if (mod=="CoreMath" && fnm=="Sqrt") { RVal a=emitExpr(*c.args[0]); std::string r=newTmp(); out_ << "  " << r << " = call %VeloResult* @velo_math_sqrt(double " << a.val << ")\n"; return {r, TypeRef{"Result",{TypeRef{"Float",{}},TypeRef{"MathError",{}}}}}; }

            // CoreTesting
            if (mod=="CoreTesting" && (fnm=="AssertTrue"||fnm=="AssertFalse")) {
                RVal a=emitExpr(*c.args[0]);
                std::string cond = a.val;
                if (fnm=="AssertFalse") { std::string n=newTmp(); out_ << "  " << n << " = xor i1 " << a.val << ", 1\n"; cond=n; }
                std::string okBB=newLabel("assert.ok."); std::string badBB=newLabel("assert.bad.");
                out_ << "  br i1 " << cond << ", label %" << okBB << ", label %" << badBB << "\n";
                out_ << badBB << ":\n";
                std::string mmsg = "assertion failed";
                std::string mg = emitStringConst(mmsg);
                std::string mp=newTmp(); out_ << "  " << mp << " = getelementptr inbounds [" << (mmsg.size()+1) << " x i8], [" << (mmsg.size()+1) << " x i8]* " << mg << ", i64 0, i64 0\n";
                out_ << "  call void @velo_panic(i8* " << mp << ")\n  unreachable\n";
                out_ << okBB << ":\n";
                return {"0", TypeRef{"Void",{}}};
            }
            if (mod=="CoreTesting" && fnm=="AssertEqual") {
                RVal a=emitExpr(*c.args[0]); RVal b=emitExpr(*c.args[1]);
                std::string cond;
                if (isPrim(a.type,"Int")||isPrim(a.type,"Char")||isPrim(a.type,"Bool")) { cond=newTmp(); out_ << "  " << cond << " = icmp eq " << llvmType(a.type) << " " << a.val << ", " << b.val << "\n"; }
                else if (isPrim(a.type,"Float")) { cond=newTmp(); out_ << "  " << cond << " = fcmp oeq double " << a.val << ", " << b.val << "\n"; }
                else if (isPrim(a.type,"String")) { cond=newTmp(); out_ << "  " << cond << " = call i1 @velo_string_eq(%VeloString* " << a.val << ", %VeloString* " << b.val << ")\n"; }
                else { cond = "1"; }
                std::string okBB=newLabel("assert.ok."); std::string badBB=newLabel("assert.bad.");
                out_ << "  br i1 " << cond << ", label %" << okBB << ", label %" << badBB << "\n";
                out_ << badBB << ":\n";
                std::string mmsg = "assertion failed: values not equal";
                std::string mg = emitStringConst(mmsg);
                std::string mp=newTmp(); out_ << "  " << mp << " = getelementptr inbounds [" << (mmsg.size()+1) << " x i8], [" << (mmsg.size()+1) << " x i8]* " << mg << ", i64 0, i64 0\n";
                out_ << "  call void @velo_panic(i8* " << mp << ")\n  unreachable\n";
                out_ << okBB << ":\n";
                return {"0", TypeRef{"Void",{}}};
            }

            // imported module function
            auto mit = moduleFuncs_.find(mod);
            if (mit != moduleFuncs_.end()) {
                auto fit = mit->second.find(fnm);
                if (fit != mit->second.end()) {
                    const FunctionDecl *fn = fit->second;
                    std::string sym = symForFunc(mod, fnm);
                    std::vector<RVal> args; for (auto &a:c.args) args.push_back(emitExpr(*a));
                    TypeRef ret = fn->returnType?resolveTypeNode(*fn->returnType):TypeRef{"Void",{}};
                    std::string r = newTmp();
                    if (isPrim(ret,"Void")) {
                        out_ << "  call void @" << sym << "(";
                    } else {
                        out_ << "  " << r << " = call " << llvmType(ret) << " @" << sym << "(";
                    }
                    for (size_t i=0;i<args.size();i++){ if(i) out_ << ", "; out_ << llvmType(args[i].type) << " " << args[i].val; }
                    out_ << ")\n";
                    return {isPrim(ret,"Void")?"0":r, ret};
                }
            }
        }
    }
    // direct function call
    if (auto *nm = std::get_if<ExprName>(&c.callee->node)) {
        auto itf = funcs_.find(nm->name);
        if (itf != funcs_.end()) {
            const FunctionDecl *fn = itf->second;
            std::vector<RVal> args; for (auto &a:c.args) args.push_back(emitExpr(*a));
            TypeRef ret = fn->returnType?resolveTypeNode(*fn->returnType):TypeRef{"Void",{}};
            std::string sym = symForFunc(currentModule_, fn->name);
            std::string r = newTmp();
            if (isPrim(ret,"Void")) {
                out_ << "  call void @" << sym << "(";
            } else {
                out_ << "  " << r << " = call " << llvmType(ret) << " @" << sym << "(";
            }
            for (size_t i=0;i<args.size();i++){ if(i) out_ << ", "; out_ << llvmType(args[i].type) << " " << args[i].val; }
            out_ << ")\n";
            return {isPrim(ret,"Void")?"0":r, ret};
        }
    }
    // unknown
    for (auto &a:c.args) emitExpr(*a);
    return {"0", TypeRef{"Void",{}}};
}

void Codegen::emitStmt(const Stmt &s) {
    if (auto *b = std::get_if<BindingStmt>(&s.node)) {
        RVal v = emitExpr(*b->init);
        TypeRef t = b->type ? resolveTypeNode(*b->type) : v.type;
        // handle empty list/map typed
        if (t.name=="List" && v.type.name=="List" && v.type.args.size()==1 && v.type.args[0].name=="<unknown>") v.type = t;
        if (t.name=="Map" && v.type.name=="Map" && v.type.args.size()==2 && v.type.args[0].name=="<unknown>") v.type = t;
        std::string ptr = newTmp();
        out_ << "  " << ptr << " = alloca " << llvmType(t) << "\n";
        out_ << "  store " << llvmType(t) << " " << v.val << ", " << llvmType(t) << "* " << ptr << "\n";
        declareVar(b->name, {ptr, t, b->isConst});
        return;
    }
    if (auto *r = std::get_if<ReturnStmt>(&s.node)) {
        if (r->value) {
            RVal v = emitExpr(*(*r->value));
            if (isPrim(v.type,"Void")) { out_ << "  ret void\n"; }
            else out_ << "  ret " << llvmType(v.type) << " " << v.val << "\n";
        } else {
            out_ << "  ret void\n";
        }
        // emit unreachable block label continuation guard? caller should handle
        std::string dead = newLabel("after.ret.");
        out_ << dead << ":\n";
        return;
    }
    if (auto *es = std::get_if<ExprStmt>(&s.node)) {
        if (es->assignOp) {
            RVal rhs = emitExpr(*(*es->rhs));
            // determine target pointer
            if (auto *nm = std::get_if<ExprName>(&es->expr->node)) {
                VarInfo *vi = lookupVar(nm->name);
                if (vi) {
                    std::string val = rhs.val;
                    if (*es->assignOp != "=") {
                        RVal cur = emitExpr(*es->expr);
                        // apply op
                        std::string op = es->assignOp->substr(0, es->assignOp->size()-1);
                        if (isPrim(cur.type,"Int")) {
                            if (op=="+") { val=newTmp(); out_ << "  " << val << " = add i64 " << cur.val << ", " << rhs.val << "\n"; }
                            else if (op=="-") { val=newTmp(); out_ << "  " << val << " = sub i64 " << cur.val << ", " << rhs.val << "\n"; }
                            else if (op=="*") { val=newTmp(); out_ << "  " << val << " = mul i64 " << cur.val << ", " << rhs.val << "\n"; }
                            else if (op=="/") { val=newTmp(); out_ << "  " << val << " = sdiv i64 " << cur.val << ", " << rhs.val << "\n"; }
                            else if (op=="%") { val=newTmp(); out_ << "  " << val << " = srem i64 " << cur.val << ", " << rhs.val << "\n"; }
                        } else if (isPrim(cur.type,"Float")) {
                            if (op=="+") { val=newTmp(); out_ << "  " << val << " = fadd double " << cur.val << ", " << rhs.val << "\n"; }
                            else if (op=="-") { val=newTmp(); out_ << "  " << val << " = fsub double " << cur.val << ", " << rhs.val << "\n"; }
                            else if (op=="*") { val=newTmp(); out_ << "  " << val << " = fmul double " << cur.val << ", " << rhs.val << "\n"; }
                            else if (op=="/") { val=newTmp(); out_ << "  " << val << " = fdiv double " << cur.val << ", " << rhs.val << "\n"; }
                        }
                    }
                    out_ << "  store " << llvmType(vi->type) << " " << val << ", " << llvmType(vi->type) << "* " << vi->ptr << "\n";
                }
            } else if (auto *mem = std::get_if<ExprMember>(&es->expr->node)) {
                RVal obj = emitExpr(*mem->object);
                auto *sd = findStruct(obj.type.name);
                if (sd) {
                    int idx=-1; TypeRef ft; for (size_t i=0;i<sd->fields.size();i++) if (sd->fields[i].name==mem->member){idx=(int)i; ft=resolveTypeNode(sd->fields[i].type); break;}
                    if (idx>=0) {
                        std::string stName = "%struct." + sd->name;
                        std::string typed=newTmp(); out_ << "  " << typed << " = bitcast i8* " << obj.val << " to " << stName << "*\n";
                        std::string fptr=newTmp(); out_ << "  " << fptr << " = getelementptr inbounds " << stName << ", " << stName << "* " << typed << ", i32 0, i32 " << idx << "\n";
                        std::string val=rhs.val;
                        if (*es->assignOp != "=") {
                            std::string cur=newTmp(); out_ << "  " << cur << " = load " << llvmType(ft) << ", " << llvmType(ft) << "* " << fptr << "\n";
                            std::string op = es->assignOp->substr(0, es->assignOp->size()-1);
                            if (isPrim(ft,"Int")) {
                                if (op=="+") { val=newTmp(); out_ << "  " << val << " = add i64 " << cur << ", " << rhs.val << "\n"; }
                                else if (op=="-") { val=newTmp(); out_ << "  " << val << " = sub i64 " << cur << ", " << rhs.val << "\n"; }
                                else if (op=="*") { val=newTmp(); out_ << "  " << val << " = mul i64 " << cur << ", " << rhs.val << "\n"; }
                                else if (op=="/") { val=newTmp(); out_ << "  " << val << " = sdiv i64 " << cur << ", " << rhs.val << "\n"; }
                                else if (op=="%") { val=newTmp(); out_ << "  " << val << " = srem i64 " << cur << ", " << rhs.val << "\n"; }
                            } else if (isPrim(ft,"Float")) {
                                if (op=="+") { val=newTmp(); out_ << "  " << val << " = fadd double " << cur << ", " << rhs.val << "\n"; }
                                else if (op=="-") { val=newTmp(); out_ << "  " << val << " = fsub double " << cur << ", " << rhs.val << "\n"; }
                                else if (op=="*") { val=newTmp(); out_ << "  " << val << " = fmul double " << cur << ", " << rhs.val << "\n"; }
                                else if (op=="/") { val=newTmp(); out_ << "  " << val << " = fdiv double " << cur << ", " << rhs.val << "\n"; }
                            }
                        }
                        out_ << "  store " << llvmType(ft) << " " << val << ", " << llvmType(ft) << "* " << fptr << "\n";
                    }
                }
            } else if (auto *ix = std::get_if<ExprIndex>(&es->expr->node)) {
                // list/map index assignment not in spec (lists/maps are value types; mutation via index is not specified)
                // ignore for now
                emitExpr(*ix->object); emitExpr(*ix->index);
            }
        } else {
            emitExpr(*es->expr);
        }
        return;
    }
    if (auto *ifs = std::get_if<IfStmt>(&s.node)) {
        // handle if / elif / else
        std::function<void(const IfBranch&, std::string)> emitBranch;
        std::string endBB = newLabel("if.end.");
        emitBranch = [&](const IfBranch &br, std::string falseBB){
            if (br.isLet) {
                RVal cond = emitExpr(*br.condition);
                // condition is Option or Result
                std::string thenBB = newLabel("iflet.then.");
                std::string nextBB = falseBB;
                if (br.pattern.kind == "Some" || br.pattern.kind == "Ok") {
                    std::string isSome = newTmp();
                    if (cond.type.name == "Option") out_ << "  " << isSome << " = call i1 @velo_option_is_some(%VeloOption* " << cond.val << ")\n";
                    else out_ << "  " << isSome << " = call i1 @velo_result_is_ok(%VeloResult* " << cond.val << ")\n";
                    out_ << "  br i1 " << isSome << ", label %" << thenBB << ", label %" << nextBB << "\n";
                } else if (br.pattern.kind == "None") {
                    std::string isSome = newTmp();
                    out_ << "  " << isSome << " = call i1 @velo_option_is_some(%VeloOption* " << cond.val << ")\n";
                    std::string isNone = newTmp(); out_ << "  " << isNone << " = xor i1 " << isSome << ", 1\n";
                    out_ << "  br i1 " << isNone << ", label %" << thenBB << ", label %" << nextBB << "\n";
                } else { // Err
                    std::string isOk = newTmp(); out_ << "  " << isOk << " = call i1 @velo_result_is_ok(%VeloResult* " << cond.val << ")\n";
                    std::string isErr = newTmp(); out_ << "  " << isErr << " = xor i1 " << isOk << ", 1\n";
                    out_ << "  br i1 " << isErr << ", label %" << thenBB << ", label %" << nextBB << "\n";
                }
                out_ << thenBB << ":\n";
                pushScope();
                if (br.pattern.kind != "None") {
                    // bind payload
                    std::string raw = newTmp();
                    if (cond.type.name == "Option") out_ << "  " << raw << " = call i8* @velo_option_unwrap(%VeloOption* " << cond.val << ")\n";
                    else if (br.pattern.kind == "Ok") out_ << "  " << raw << " = call i8* @velo_result_unwrap(%VeloResult* " << cond.val << ")\n";
                    else out_ << "  " << raw << " = call i8* @velo_result_unwrap_err(%VeloResult* " << cond.val << ")\n";
                    // determine bound type
                    TypeRef bindT = TypeRef{"<unknown>",{}};
                    if (br.pattern.kind=="Some" && cond.type.name=="Option" && cond.type.args.size()==1) bindT = cond.type.args[0];
                    if (br.pattern.kind=="Ok" && cond.type.name=="Result" && cond.type.args.size()==2) bindT = cond.type.args[0];
                    if (br.pattern.kind=="Err" && cond.type.name=="Result" && cond.type.args.size()==2) bindT = cond.type.args[1];
                    std::string val;
                    if (isPrim(bindT,"Int")) { val=newTmp(); out_ << "  " << val << " = call i64 @velo_unbox_int(i8* " << raw << ")\n"; }
                    else if (isPrim(bindT,"Float")) { val=newTmp(); out_ << "  " << val << " = call double @velo_unbox_float(i8* " << raw << ")\n"; }
                    else if (isPrim(bindT,"Bool")) { val=newTmp(); out_ << "  " << val << " = call i1 @velo_unbox_bool(i8* " << raw << ")\n"; }
                    else if (isPrim(bindT,"Char")) { val=newTmp(); out_ << "  " << val << " = call i32 @velo_unbox_char(i8* " << raw << ")\n"; }
                    else if (isPrim(bindT,"String")) { val=newTmp(); out_ << "  " << val << " = call %VeloString* @velo_unbox_string(i8* " << raw << ")\n"; }
                    else { val=newTmp(); out_ << "  " << val << " = bitcast i8* " << raw << " to " << llvmType(bindT) << "\n"; }
                    std::string ptr=newTmp(); out_ << "  " << ptr << " = alloca " << llvmType(bindT) << "\n";
                    out_ << "  store " << llvmType(bindT) << " " << val << ", " << llvmType(bindT) << "* " << ptr << "\n";
                    declareVar(br.pattern.bindingName, {ptr, bindT, true});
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

        // build chain
        std::vector<const IfBranch*> branches;
        branches.push_back(&ifs->ifBranch);
        for (auto &e : ifs->elifs) branches.push_back(&e);
        for (size_t i=0;i<branches.size();i++) {
            std::string falseBB = (i+1 < branches.size()) ? newLabel("if.next.") : (ifs->elseBlock ? newLabel("if.else.") : endBB);
            // But if it's an intermediate, we need to emit label for it when we come back.
            // Simpler: linear nesting.
            (void)falseBB;
        }
        // simpler linear emission
        // emit first
        std::function<void(size_t)> emitAt = [&](size_t i){
            std::string falseBB;
            if (i + 1 < branches.size()) falseBB = newLabel("if.elif.");
            else if (ifs->elseBlock) falseBB = newLabel("if.else.");
            else falseBB = endBB;
            emitBranch(*branches[i], falseBB);
            if (i + 1 < branches.size()) {
                out_ << falseBB << ":\n";
                emitAt(i+1);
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
        std::string condBB = newLabel("while.cond.");
        std::string bodyBB = newLabel("while.body.");
        std::string endBB = newLabel("while.end.");
        out_ << "  br label %" << condBB << "\n";
        out_ << condBB << ":\n";
        RVal cond = emitExpr(*ws->condition);
        out_ << "  br i1 " << cond.val << ", label %" << bodyBB << ", label %" << endBB << "\n";
        out_ << bodyBB << ":\n";
        // for break/continue we need context; simple approach: store in stack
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
        std::string idxPtr = newTmp(); out_ << "  " << idxPtr << " = alloca i64\n  store i64 0, i64* " << idxPtr << "\n";
        std::string lenTmp = newTmp(); out_ << "  " << lenTmp << " = call i64 @velo_list_length(%VeloList* " << list.val << ")\n";
        std::string condBB=newLabel("for.cond."); std::string bodyBB=newLabel("for.body."); std::string stepBB=newLabel("for.step."); std::string endBB=newLabel("for.end.");
        out_ << "  br label %" << condBB << "\n";
        out_ << condBB << ":\n";
        std::string iv=newTmp(); out_ << "  " << iv << " = load i64, i64* " << idxPtr << "\n";
        std::string cmp=newTmp(); out_ << "  " << cmp << " = icmp slt i64 " << iv << ", " << lenTmp << "\n";
        out_ << "  br i1 " << cmp << ", label %" << bodyBB << ", label %" << endBB << "\n";
        out_ << bodyBB << ":\n";
        std::string raw=newTmp(); out_ << "  " << raw << " = call i8* @velo_list_get(%VeloList* " << list.val << ", i64 " << iv << ")\n";
        TypeRef elemT = list.type.args.size()==1?list.type.args[0]:TypeRef{"<unknown>",{}};
        std::string val;
        if (isPrim(elemT,"Int")) { val=newTmp(); out_ << "  " << val << " = call i64 @velo_unbox_int(i8* " << raw << ")\n"; }
        else if (isPrim(elemT,"Float")) { val=newTmp(); out_ << "  " << val << " = call double @velo_unbox_float(i8* " << raw << ")\n"; }
        else if (isPrim(elemT,"Bool")) { val=newTmp(); out_ << "  " << val << " = call i1 @velo_unbox_bool(i8* " << raw << ")\n"; }
        else if (isPrim(elemT,"Char")) { val=newTmp(); out_ << "  " << val << " = call i32 @velo_unbox_char(i8* " << raw << ")\n"; }
        else if (isPrim(elemT,"String")) { val=newTmp(); out_ << "  " << val << " = call %VeloString* @velo_unbox_string(i8* " << raw << ")\n"; }
        else { val=newTmp(); out_ << "  " << val << " = bitcast i8* " << raw << " to " << llvmType(elemT) << "\n"; }
        pushScope();
        std::string vptr=newTmp(); out_ << "  " << vptr << " = alloca " << llvmType(elemT) << "\n"; out_ << "  store " << llvmType(elemT) << " " << val << ", " << llvmType(elemT) << "* " << vptr << "\n";
        declareVar(fs->varName, {vptr, elemT, true});
        loopBreakStack_.push_back(endBB);
        loopContStack_.push_back(stepBB);
        for (auto &st : fs->body->statements) emitStmt(*st);
        loopBreakStack_.pop_back();
        loopContStack_.pop_back();
        popScope();
        out_ << "  br label %" << stepBB << "\n";
        out_ << stepBB << ":\n";
        std::string iv2=newTmp(); out_ << "  " << iv2 << " = load i64, i64* " << idxPtr << "\n";
        std::string iv3=newTmp(); out_ << "  " << iv3 << " = add i64 " << iv2 << ", 1\n";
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

void Codegen::emitFunction(const FunctionDecl &fn, const SourceFile &sf) {
    currentModule_ = sf.moduleName;
    scopes_.clear();
    pushScope();
    tmp_ = 0; label_ = 0;
    TypeRef ret = fn.returnType ? resolveTypeNode(*fn.returnType) : TypeRef{"Void",{}};
    std::string sym = symForFunc(sf.moduleName, fn.name);
    out_ << "define " << llvmType(ret) << " @" << sym << "(";
    for (size_t i=0;i<fn.params.size();i++) {
        if (i) out_ << ", ";
        TypeRef pt = resolveTypeNode(fn.params[i].type);
        out_ << llvmType(pt) << " %p." << fn.params[i].name;
    }
    out_ << ") {\nentry:\n";
    // allocas for params
    for (auto &p : fn.params) {
        TypeRef pt = resolveTypeNode(p.type);
        std::string ptr = newTmp();
        out_ << "  " << ptr << " = alloca " << llvmType(pt) << "\n";
        out_ << "  store " << llvmType(pt) << " %p." << p.name << ", " << llvmType(pt) << "* " << ptr << "\n";
        declareVar(p.name, {ptr, pt, false});
    }
    // body
    for (auto &st : fn.body->statements) emitStmt(*st);
    // default return
    if (isPrim(ret,"Void")) out_ << "  ret void\n";
    else if (isPrim(ret,"Int")) out_ << "  ret i64 0\n";
    else if (isPrim(ret,"Float")) out_ << "  ret double 0.0\n";
    else if (isPrim(ret,"Bool")) out_ << "  ret i1 0\n";
    else out_ << "  ret " << llvmType(ret) << " zeroinitializer\n";
    out_ << "}\n\n";
    popScope();
}

std::string Codegen::emitLLVM() {
    out_.str(""); out_.clear();
    tmp_=0; label_=0; strId_=0; stringGlobals_.clear(); stringPool_.clear();
    structs_.clear(); funcs_.clear(); funcReturnTypes_.clear(); funcParamTypes_.clear(); globalSyms_.clear();
    moduleFuncs_.clear(); moduleStructs_.clear(); moduleGlobals_.clear();

    // collect declarations
    for (auto *sf : files_) {
        moduleFiles_[sf->moduleName] = sf;
        for (auto &s : sf->structs) { structs_[s.name]=&s; moduleStructs_[sf->moduleName][s.name]=&s; }
        for (auto &fn : sf->functions) { funcs_[fn.name]=&fn; moduleFuncs_[sf->moduleName][fn.name]=&fn; funcReturnTypes_[fn.name] = fn.returnType?resolveTypeNode(*fn.returnType):TypeRef{"Void",{}}; }
    }

    // collect string constants from all functions/bindings
    for (auto *sf : files_) {
        for (auto &fn : sf->functions) collectStringsInBlock(*fn.body);
        for (auto &b : sf->bindings) collectStrings(*b.init);
        for (auto &t : sf->tests) collectStringsInBlock(*t.body);
    }
    // make sure common panic strings exist
    emitStringConst("division");
    emitStringConst("remainder");
    emitStringConst("assertion failed");
    emitStringConst("assertion failed: values not equal");

    emitRuntimeDecls();

    // struct type defs
    for (auto &kv : structs_) {
        out_ << "%struct." << kv.first << " = type {";
        for (size_t i=0;i<kv.second->fields.size();i++) { if(i) out_ << ", "; out_ << llvmType(resolveTypeNode(kv.second->fields[i].type)); }
        out_ << " }\n";
    }
    if (!structs_.empty()) out_ << "\n";

    emitGlobals();

    // global bindings
    for (auto *sf : files_) {
        for (auto &b : sf->bindings) {
            // only simple literal init supported for globals; for now emit as global with zeroinitializer and init in main
            TypeRef t = b.type?resolveTypeNode(*b.type):inferType(*b.init);
            std::string gname = "@g$" + sf->moduleName + "$" + b.name;
            std::string z = "zeroinitializer";
            if (isPrim(t,"Int")) z = "0";
            else if (isPrim(t,"Float")) z = "0.0";
            else if (isPrim(t,"Bool")) z = "0";
            else if (isPrim(t,"Char")) z = "0";
            out_ << gname << " = internal global " << llvmType(t) << " " << z << "\n";
            Symbol gs; gs.name=b.name; gs.type=t; gs.isConst=b.isConst; gs.isExport=b.isExport; gs.module=sf->moduleName; globalSyms_[b.name]=gs;
        }
    }
    if (!globalSyms_.empty()) out_ << "\n";

    // functions
    for (auto *sf : files_) {
        for (auto &fn : sf->functions) emitFunction(fn, *sf);
    }

    // entrypoint
    if (!opts_.isLibrary) {
        // find Main
        const FunctionDecl *mainFn = nullptr; const SourceFile *mainSf = nullptr;
        for (auto *sf : files_) {
            for (auto &fn : sf->functions) { if (fn.name == "Main") { mainFn=&fn; mainSf=sf; } }
        }
        out_ << "define i32 @main(i32 %argc, i8** %argv) {\nentry:\n";
        out_ << "  call void @velo_runtime_init(i32 %argc, i8** %argv)\n";
        // init globals
        for (auto *sf : files_) {
            for (auto &b : sf->bindings) {
                // evaluate initializer at runtime in main
                // We need to emit in current main function context; reuse a lightweight approach:
                // create a synthetic emission by temporarily setting scopes_.
                currentModule_ = sf->moduleName;
                scopes_.clear(); pushScope();
                RVal v = emitExpr(*b.init);
                TypeRef t = b.type?resolveTypeNode(*b.type):v.type;
                std::string gname = "@g$" + sf->moduleName + "$" + b.name;
                out_ << "  store " << llvmType(t) << " " << v.val << ", " << llvmType(t) << "* " << gname << "\n";
                popScope();
            }
        }
        if (mainFn) {
            TypeRef ret = mainFn->returnType?resolveTypeNode(*mainFn->returnType):TypeRef{"Void",{}};
            std::string sym = symForFunc(mainSf->moduleName, "Main");
            if (isPrim(ret,"Void")) {
                out_ << "  call void @" << sym << "()\n";
                out_ << "  call void @velo_runtime_shutdown()\n";
                out_ << "  ret i32 0\n";
            } else if (isPrim(ret,"Int")) {
                std::string rv=newTmp(); out_ << "  " << rv << " = call i64 @" << sym << "()\n";
                std::string rv32=newTmp(); out_ << "  " << rv32 << " = trunc i64 " << rv << " to i32\n";
                out_ << "  call void @velo_runtime_shutdown()\n";
                out_ << "  ret i32 " << rv32 << "\n";
            } else {
                out_ << "  call void @velo_runtime_shutdown()\n  ret i32 0\n";
            }
        } else {
            out_ << "  call void @velo_runtime_shutdown()\n  ret i32 0\n";
        }
        out_ << "}\n";
    }

    return out_.str();
}

} // namespace velo
