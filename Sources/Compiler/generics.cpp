#include "Compiler/sema.hpp"
#include <algorithm>

namespace velo {

TypeRef typeFromNode(const TypeNode &node, const TypeBindings &bindings) {
    if (auto binding = bindings.find(node.name); binding != bindings.end()) return binding->second;
    TypeRef type{node.name, {}};
    for (const auto &argument : node.args) type.args.push_back(typeFromNode(argument, bindings));
    return type;
}

TypeRef substituteType(const TypeRef &type, const TypeBindings &bindings) {
    if (type.name.starts_with("$")) {
        auto binding = bindings.find(type.name.substr(1));
        if (binding != bindings.end()) return binding->second;
    }
    TypeRef concrete{type.name, {}, type.identity};
    for (const auto &argument : type.args) concrete.args.push_back(substituteType(argument, bindings));
    return concrete;
}

TypeBindings bindTypeArguments(const std::vector<std::string> &parameters, const std::vector<TypeRef> &arguments) {
    TypeBindings bindings;
    for (size_t i = 0; i < parameters.size(); ++i) {
        bindings.emplace(parameters[i], i < arguments.size() ? arguments[i] : TypeRef{"<unknown>", {}});
    }
    return bindings;
}

bool containsTypeParameter(const TypeRef &type) {
    return type.name.starts_with("$") || std::ranges::any_of(type.args, containsTypeParameter);
}

TypeBindings Sema::declareTypeParameters(const std::vector<std::string> &parameters,
                                          const SourceLocation &loc, bool diagnose) {
    static const std::set<std::string> reserved{"Int", "Float", "Bool", "Char", "String", "Void", "List",
                                               "Map", "Option", "Result", "IOError", "TextError",
                                               "ConversionError", "MathError"};
    TypeBindings bindings;
    for (const auto &name : parameters) {
        bool fresh = bindings.emplace(name, TypeRef{"$" + name, {}}).second;
        if (diagnose && (!fresh || reserved.contains(name) || structs_.contains(name) || enums_.contains(name))) {
            diags_.error("E0350", "Duplicate or reserved type parameter '" + name + "'", loc);
        }
    }
    return bindings;
}

static bool unknownComponent(const TypeRef &type) {
    return type.isUnknown() || std::ranges::any_of(type.args, unknownComponent);
}

static bool inferTypeArguments(const TypeRef &parameter, const TypeRef &actual,
                               const std::vector<std::string> &names, TypeBindings &inferred) {
    if (std::ranges::find(names, parameter.name) != names.end()) {
        if (unknownComponent(actual)) return true;
        auto [position, inserted] = inferred.try_emplace(parameter.name, actual);
        return inserted || typeEq(position->second, actual);
    }
    if (parameter.name == actual.name && parameter.args.size() == actual.args.size()) {
        for (size_t i = 0; i < parameter.args.size(); ++i) {
            if (!inferTypeArguments(parameter.args[i], actual.args[i], names, inferred)) return false;
        }
    }
    return true;
}

bool contextualTypeCompatible(const TypeRef &expected, const TypeRef &actual) {
    if (actual.isUnknown() || expected.isUnknown()) return true;
    if (expected.name == "Map" && actual.name == "List" && actual.args.size() == 1 && actual.args[0].isUnknown()) return true;
    if (expected.name != actual.name || expected.args.size() != actual.args.size() ||
        (!expected.identity.empty() && !actual.identity.empty() && expected.identity != actual.identity)) return false;
    for (size_t i = 0; i < expected.args.size(); ++i) {
        if (!contextualTypeCompatible(expected.args[i], actual.args[i])) return false;
    }
    return true;
}

TypeRef Sema::checkGenericCall(ExprCall &call, const Symbol &symbol, const SourceLocation &loc) {
    const auto &function = *symbol.function;
    std::vector<TypeRef> actual;
    for (const auto &argument : call.args) actual.push_back(inferExpr(*argument));
    if (actual.size() != function.params.size()) {
        diags_.error("E0325", "Incorrect number of arguments for '" + function.name + "'", loc);
        return builtin("<unknown>");
    }
    TypeBindings bindings;
    std::map<std::string, SourceLocation> argumentLocations;
    if (!call.typeArguments.empty()) {
        if (call.typeArguments.size() != function.typeParameters.size()) {
            diags_.error("E0351", "Write all type arguments for '" + function.name + "'", loc);
            return builtin("<unknown>");
        }
        for (size_t i = 0; i < call.typeArguments.size(); ++i) {
            validateType(call.typeArguments[i]);
            auto type = resolveType(call.typeArguments[i]);
            if (type.name == "Void") {
                diags_.error("E0350", "Type arguments must have a value type", call.typeArguments[i].loc);
                return builtin("<unknown>");
            }
            bindings.emplace(function.typeParameters[i], std::move(type));
            argumentLocations.emplace(function.typeParameters[i], call.typeArguments[i].loc);
        }
    } else {
        for (size_t i = 0; i < actual.size(); ++i) {
            if (!inferTypeArguments(typeFromNode(function.params[i].type), actual[i], function.typeParameters, bindings)) {
                diags_.error("E0352", "Conflicting type deduction for '" + function.name + "'", call.args[i]->loc);
                return builtin("<unknown>");
            }
            for (const auto &parameter : function.typeParameters) {
                if (bindings.contains(parameter)) argumentLocations.try_emplace(parameter, call.args[i]->loc);
            }
        }
    }
    ResolvedCall resolved;
    resolved.name = function.name;
    resolved.module = symbol.module;
    for (const auto &name : function.typeParameters) {
        auto binding = bindings.find(name);
        if (binding == bindings.end()) {
            diags_.error("E0353", "Cannot infer type argument '" + name + "'", loc, "Write the type arguments explicitly.");
            return builtin("<unknown>");
        }
        if (binding->second.name == "Void") {
            diags_.error("E0350", "Type arguments must have a value type", loc);
            return builtin("<unknown>");
        }
        binding->second = identifyType(binding->second, currentModule_, currentFile_);
        if (auto requirements = functionConstraints_.find(&function); requirements != functionConstraints_.end()) {
            if (auto requirement = requirements->second.find(name); requirement != requirements->second.end()) {
                if (const auto *protocol = requirement->second; protocol && !satisfiesProtocol(binding->second, *protocol)) {
                    diags_.error("E0405", "Function '" + function.name + "' requires '" + binding->second.str() +
                                 "' to adopt protocol '" + protocol->declaration->name + "'", argumentLocations.at(name));
                }
            }
        }
        resolved.typeArguments.push_back(binding->second);
    }
    for (size_t i = 0; i < actual.size(); ++i) {
        auto expected = identifyType(typeFromNode(function.params[i].type, bindings), symbol.module,
                                     sourceByPath_.at(symbol.file));
        if (!contextualTypeCompatible(expected, actual[i])) {
            diags_.error("E0305", "Argument expects '" + expected.str() + "' but got '" + actual[i].str() + "'", call.args[i]->loc);
        }
        resolved.parameters.push_back(std::move(expected));
    }
    resolved.result = function.returnType
        ? identifyType(typeFromNode(*function.returnType, bindings), symbol.module, sourceByPath_.at(symbol.file))
        : builtin("Void");
    auto result = resolved.result;
    call.resolved = std::move(resolved);
    return result;
}

} // namespace velo
