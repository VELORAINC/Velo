#include "Compiler/sema.hpp"
#include <algorithm>

namespace velo {

const Sema::ProtocolInfo *Sema::resolveProtocol(const ProtocolRef &reference, const SourceFile &file,
                                                const StructDecl *adopter) {
    std::set<const ProtocolInfo *> visible;
    bool inaccessible = false;
    bool nonProtocol = isTypeKnown(reference.name);
    auto probe = [&](const std::string &key, bool local) {
        auto entry = protocols_.find({key, reference.name});
        if (entry != protocols_.end()) {
            if (local || entry->second.declaration->isExport) visible.insert(&entry->second);
            else inaccessible = true;
        } else if (auto module = modules.find(key); module != modules.end()) {
            nonProtocol |= (local ? module->second.members : module->second.exports).contains(reference.name);
        }
    };
    probe(file.moduleId(), true);
    for (const auto &import : file.imports) probe(file.importId(import.name), false);
    if (visible.size() == 1) return *visible.begin();
    if (visible.size() > 1) {
        diags_.error("E0401", "Ambiguous protocol '" + reference.name + "'", reference.loc,
                     "Remove the conflicting import or use distinct protocol names.");
    } else if (inaccessible) {
        diags_.error("E0401", "Protocol '" + reference.name + "' is private to its module", reference.loc);
    } else if (adopter && nonProtocol) {
        diags_.error("E0403", "Structure '" + adopter->name + "' cannot adopt '" + reference.name +
                     "' because it is not a protocol", reference.loc);
    } else {
        diags_.error("E0401", "Protocol '" + reference.name + "' is not visible; check its declaration and imports", reference.loc);
    }
    return nullptr;
}

void Sema::validateProtocols(const std::vector<SourceFile *> &files) {
    if (protocols_.empty()) {
        // References still need diagnostics when no module declares a protocol.
        bool referenced = false;
        for (const auto *file : files) {
            referenced |= std::ranges::any_of(file->functions, [](const auto &fn) { return !fn.constraints.empty(); });
            referenced |= std::ranges::any_of(file->structs, [](const auto &sd) { return !sd.conformances.empty(); });
        }
        if (!referenced) return;
    }
    for (auto &[key, protocol] : protocols_) {
        prepareFile(*protocol.file, false);
        auto before = diags_.all().size();
        for (const auto &requirement : protocol.declaration->requirements) {
            MethodSignature signature;
            for (const auto &parameter : requirement.params) {
                validateType(parameter.type);
                signature.parameters.push_back(resolveType(parameter.type));
            }
            if (requirement.returnType) {
                validateType(*requirement.returnType);
                signature.result = resolveType(*requirement.returnType);
            } else signature.result = builtin("Void");
            if (protocol.file->isPublicLibraryModule && protocol.declaration->isExport) {
                for (size_t i = 0; i < requirement.params.size(); ++i) {
                    checkPublicType(signature.parameters[i], requirement.params[i].type.loc);
                }
                if (requirement.returnType) checkPublicType(signature.result, requirement.returnType->loc);
            }
            protocol.requirements.emplace(requirement.name, std::move(signature));
        }
        protocol.valid = diags_.all().size() == before;
    }
    for (const auto *file : files) {
        prepareFile(*file, false);
        for (const auto &structure : file->structs) checkConformances(*file, structure);
        for (const auto &function : file->functions) {
            if (function.constraints.empty()) continue;
            auto &constraints = functionConstraints_[&function];
            for (const auto &constraint : function.constraints) {
                const auto *protocol = resolveProtocol(constraint.protocol, *file);
                constraints.emplace(constraint.parameter, protocol);
                if (protocol && function.isExport &&
                    (!protocol->declaration->isExport ||
                     (file->isPublicLibraryModule && protocol->file->moduleId().starts_with("$internal$")))) {
                    diags_.error("E0406", "Public function '" + function.name + "' exposes inaccessible protocol '" +
                                 protocol->declaration->name + "' from module '" + protocol->file->moduleName + "'",
                                 constraint.protocol.loc);
                }
            }
        }
    }
}

static std::string signatureText(const std::string &name, const std::vector<TypeRef> &parameters, const TypeRef &result) {
    std::string resultText = name + "(";
    for (size_t i = 0; i < parameters.size(); ++i) {
        if (i != 0) resultText += ", ";
        resultText += parameters[i].str();
    }
    return resultText + ") => " + result.str();
}

void Sema::checkConformances(const SourceFile &file, const StructDecl &structure) {
    if (structure.conformances.empty()) return;
    typeBindings_ = declareTypeParameters(structure.typeParameters, structure.loc, false);
    const auto key = std::pair{moduleIdentities_.at(file.moduleId()), structure.name};
    auto &conformances = conformances_[key];
    for (const auto &adoption : structure.conformances) {
        const auto *protocol = resolveProtocol(adoption, file, &structure);
        if (!protocol) {
            unresolvedConformances_[key].insert(adoption.name);
            continue;
        }
        if (!conformances.insert(protocol).second) {
            diags_.error("E0403", "Structure '" + structure.name + "' adopts protocol '" + adoption.name + "' twice", adoption.loc);
            continue;
        }
        if (!protocol->valid) continue;
        for (const auto &[name, required] : protocol->requirements) {
            auto method = std::ranges::find_if(structure.methods, [&](const auto &candidate) { return candidate->name == name; });
            auto expected = signatureText(name, required.parameters, required.result);
            if (method == structure.methods.end()) {
                diags_.error("E0404", "Structure '" + structure.name + "' is missing required method " + expected, adoption.loc);
                continue;
            }
            std::vector<TypeRef> parameters;
            const auto &declaration = **method;
            if (declaration.params.empty() || declaration.params.front().name != "Self") {
                // The receiver is diagnosed by checkStruct.
                continue;
            }
            for (size_t i = 1; i < declaration.params.size(); ++i) parameters.push_back(resolveType(declaration.params[i].type));
            auto result = declaration.returnType ? resolveType(*declaration.returnType) : builtin("Void");
            if (!std::ranges::equal(parameters, required.parameters, typeEq) || !typeEq(result, required.result)) {
                diags_.error("E0404", "Method signature does not satisfy protocol '" + adoption.name + "'", declaration.loc,
                             "Expected " + expected + "; found " + signatureText(name, parameters, result) + ".");
            }
        }
    }
    typeBindings_.clear();
}

TypeRef Sema::checkProtocolMethod(ExprCall &call, const ExprMember &member, const TypeRef &receiver,
                                  const SourceLocation &loc) {
    std::vector<TypeRef> actual;
    for (auto &argument : call.args) actual.push_back(inferExpr(*argument));
    const auto parameter = receiver.name.substr(1);
    const auto constraint = activeConstraints_.find(parameter);
    if (constraint != activeConstraints_.end() && (!constraint->second || !constraint->second->valid)) {
        return builtin("<unknown>");
    }
    if (constraint != activeConstraints_.end()) {
        const auto &requirements = constraint->second->requirements;
        if (const auto requirement = requirements.find(member.member); requirement != requirements.end()) {
            const auto &signature = requirement->second;
            if (!call.typeArguments.empty() || actual.size() != signature.parameters.size()) {
                diags_.error("E0325", "Incorrect arguments for required method '" + member.member + "'", loc);
            }
            for (size_t i = 0; i < std::min(actual.size(), signature.parameters.size()); ++i) {
                if (!contextualTypeCompatible(signature.parameters[i], actual[i])) {
                    diags_.error("E0305", "Required method argument expects '" + signature.parameters[i].str() +
                                 "' but got '" + actual[i].str() + "'", call.args[i]->loc);
                }
            }
            ResolvedCall resolved;
            resolved.name = member.member;
            resolved.parameters.push_back(receiver);
            resolved.parameters.insert(resolved.parameters.end(), signature.parameters.begin(), signature.parameters.end());
            resolved.result = signature.result;
            resolved.hasReceiver = true;
            resolved.protocolRequirement = true;
            call.resolved = std::move(resolved);
            return signature.result;
        }
    }
    diags_.error("E0407", "Type parameter '" + parameter + "' does not guarantee method '" + member.member + "'", loc);
    return builtin("<unknown>");
}

bool Sema::satisfiesProtocol(const TypeRef &type, const ProtocolInfo &protocol) {
    if (type.isUnknown() || !protocol.valid) return true;
    if (type.name.starts_with("$")) {
        auto constraint = activeConstraints_.find(type.name.substr(1));
        return constraint != activeConstraints_.end() && (!constraint->second || constraint->second == &protocol);
    }
    auto nominal = identifyType(type, currentModule_, currentFile_);
    const auto key = std::pair{nominal.identity, nominal.name};
    const auto structure = conformances_.find(key);
    const auto unresolved = unresolvedConformances_.find(key);
    // Invalid conformances already emitted a primary error; do not repeat it
    // at every call.
    return (structure != conformances_.end() && structure->second.contains(&protocol)) ||
           (unresolved != unresolvedConformances_.end() && unresolved->second.contains(protocol.declaration->name));
}

} // namespace velo
