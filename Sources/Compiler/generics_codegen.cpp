#include "Compiler/codegen.hpp"

namespace velo {

static void encodeName(std::string &out, const std::string &name) {
    static constexpr char digits[] = "0123456789abcdef";
    out += std::to_string(name.size()) + "_";
    for (unsigned char byte : name) {
        out += digits[byte >> 4];
        out += digits[byte & 15];
    }
    out += "$";
}

static void encodeType(std::string &out, const TypeRef &type) {
    encodeName(out, type.name);
    encodeName(out, type.identity);
    out += std::to_string(type.args.size()) + "$";
    for (const auto &argument : type.args) encodeType(out, argument);
}

std::string Codegen::callSymbol(const ResolvedCall &call) {
    if (call.typeArguments.empty()) {
        return (call.hasReceiver ? "method$" : "") + funcSymbol(call.module, call.name);
    }
    const auto &callable = callables_.at({call.module, call.name});
    std::string symbol = "specialized$";
    encodeName(symbol, callable.file->packageName);
    encodeName(symbol, callable.file->packageVersion);
    encodeName(symbol, call.module);
    encodeName(symbol, call.name);
    for (const auto &argument : call.typeArguments) encodeType(symbol, argument);
    if (specializationSymbols_.insert(symbol).second) {
        if (specializationDepth_ >= 128) {
            diags_.error("E0354", "Generic specialization did not converge", callable.declaration->loc);
        } else {
            specializations_.push_back({callable, bindTypeArguments(*callable.typeParameters, call.typeArguments),
                                        symbol, specializationDepth_ + 1});
        }
    }
    return symbol;
}

void Codegen::emitSpecializations() {
    while (!specializations_.empty() && !diags_.hasErrors()) {
        auto specialization = std::move(specializations_.front());
        specializations_.pop_front();
        typeBindings_ = std::move(specialization.types);
        specializationDepth_ = specialization.depth;
        emitFunction(*specialization.callable.declaration, *specialization.callable.file, specialization.symbol, true);
    }
    typeBindings_.clear();
    specializationDepth_ = 0;
}

} // namespace velo
