#include "Compiler/codegen.hpp"

namespace velo {

Codegen::RVal Codegen::emitAggregate(const TypeRef &type, size_t variant, const std::vector<ExprPtr> &elements,
                                     const std::vector<TypeRef> &elementTypes) {
    std::string result = newTmp();
    out_ << "  " << result << " = call i8* @velo_aggregate_new(i32 " << variant << ", i64 " << elements.size() << ")\n";
    const auto previousType = expectedType_;
    const bool wasExpected = hasExpected_;
    for (size_t i = 0; i < elements.size(); ++i) {
        expectedType_ = elementTypes[i];
        hasExpected_ = true;
        auto value = emitExpr(*elements[i]);
        auto boxed = emitBox(value, expectedType_);
        out_ << "  call void @velo_aggregate_set(i8* " << result << ", i64 " << i << ", i8* " << boxed.val << ")\n";
    }
    expectedType_ = previousType;
    hasExpected_ = wasExpected;
    return {result, type};
}

void Codegen::emitMatchPattern(const MatchPattern &pattern, const RVal &value, const std::string &failure) {
    using Kind = MatchPattern::Kind;
    if (pattern.kind == Kind::Wildcard) return;
    if (pattern.kind == Kind::Binding) {
        auto binding = substituteType(pattern.type, typeBindings_);
        if (binding.name == "Void") return;
        auto copy = emitClone(value, binding);
        auto type = llvmType(binding);
        auto storage = newTmp();
        out_ << "  " << storage << " = alloca " << type << "\n";
        out_ << "  store " << type << " " << copy.val << ", " << type << "* " << storage << "\n";
        declareVar(pattern.name, {storage, binding, true});
        return;
    }

    const bool option = pattern.type.name == "Option";
    const bool result = pattern.type.name == "Result";
    if (pattern.kind == Kind::Variant) {
        std::string tag = newTmp();
        std::string condition = newTmp(), continuation = newLabel("match.field.");
        if (option || result) {
            out_ << "  " << tag << " = call i1 @" << (option ? "velo_option_is_some" : "velo_result_is_ok")
                 << "(" << llvmType(value.type) << " " << value.val << ")\n";
            const bool expectedTag = option ? pattern.constructor == 1 : pattern.constructor == 0;
            out_ << "  " << condition << " = icmp eq i1 " << tag << ", " << (expectedTag ? "true" : "false") << "\n";
        } else {
            out_ << "  " << tag << " = call i32 @velo_aggregate_variant(i8* " << value.val << ")\n";
            out_ << "  " << condition << " = icmp eq i32 " << tag << ", " << pattern.constructor << "\n";
        }
        out_ << "  br i1 " << condition << ", label %" << continuation << ", label %" << failure << "\n";
        out_ << continuation << ":\n";
    }
    for (size_t i = 0; i < pattern.children.size(); ++i) {
        const auto &child = pattern.children[i];
        auto childType = substituteType(child.type, typeBindings_);
        if (child.kind == Kind::Wildcard || childType.name == "Void") continue;
        std::string payload = newTmp();
        if (option || result) {
            const char *unwrap = option ? "velo_option_unwrap"
                                        : pattern.constructor == 0 ? "velo_result_unwrap" : "velo_result_unwrap_err";
            out_ << "  " << payload << " = call i8* @" << unwrap
                 << "(" << llvmType(value.type) << " " << value.val << ")\n";
        } else {
            out_ << "  " << payload << " = call i8* @velo_aggregate_get(i8* " << value.val << ", i64 " << i << ")\n";
        }
        emitMatchPattern(child, emitUnbox(payload, childType), failure);
    }
}

} // namespace velo
