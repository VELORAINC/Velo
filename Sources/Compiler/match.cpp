#include "Compiler/sema.hpp"
#include <algorithm>
#include <functional>

namespace velo {

std::optional<TypeRef> Sema::checkEnumConstruction(Expr &expr, const ExprMember &member,
                                                    std::vector<ExprPtr> *arguments) {
    auto *name = std::get_if<ExprName>(&member.object->node);
    if (!name) return std::nullopt;
    auto entry = enums_.find(name->name);
    if (entry == enums_.end()) return std::nullopt;
    if (const auto *symbol = lookup(name->name); symbol && !symbol->isType) return std::nullopt;
    const auto &variants = entry->second->cases;
    auto variant = std::ranges::find(variants, member.member, &EnumCase::name);
    if (variant == variants.end()) {
        diags_.error("E0343", "Unknown variant '" + member.member + "' of '" + name->name + "'", expr.loc);
        return builtin("<unknown>");
    }
    EnumConstruction construction{identifyType(builtin(name->name), currentModule_),
                                  static_cast<size_t>(variant - variants.begin()), {}};
    for (const auto &parameter : variant->parameters) construction.parameters.push_back(resolveType(parameter));
    const auto argumentCount = arguments ? arguments->size() : 0;
    if (argumentCount != construction.parameters.size() || (arguments && construction.parameters.empty())) {
        diags_.error("E0325", "Incorrect payload arity for variant '" + member.member + "'", expr.loc);
    }
    for (size_t i = 0; i < argumentCount; ++i) {
        auto actual = inferExpr(*(*arguments)[i]);
        if (i < construction.parameters.size() && !contextualTypeCompatible(construction.parameters[i], actual)) {
            diags_.error("E0305", "Variant payload expects '" + construction.parameters[i].str() +
                         "' but got '" + actual.str() + "'", (*arguments)[i]->loc);
        }
    }
    auto type = construction.type;
    expr.enumConstruction = std::move(construction);
    return type;
}

std::vector<std::vector<TypeRef>> Sema::patternConstructors(const TypeRef &type) {
    if (type.name == "<tuple>") return {type.args};
    if (type.name == "Option" && type.args.size() == 1) return {{}, {type.args[0]}};
    if (type.name == "Result" && type.args.size() == 2) return {{type.args[0]}, {type.args[1]}};
    if (auto enumeration = enums_.find(type.name); enumeration != enums_.end()) {
        std::vector<std::vector<TypeRef>> constructors;
        for (const auto &variant : enumeration->second->cases) {
            std::vector<TypeRef> parameters;
            for (const auto &parameter : variant.parameters) parameters.push_back(resolveType(parameter));
            constructors.push_back(std::move(parameters));
        }
        return constructors;
    }
    return {};
}

bool Sema::checkMatchPattern(MatchPattern &pattern, const TypeRef &type) {
    using Kind = MatchPattern::Kind;
    pattern.type = type;
    if (pattern.kind == Kind::Wildcard) return true;
    if (pattern.kind == Kind::Binding) {
        if (lookupLocal(pattern.name)) {
            diags_.error("E0344", "Duplicate pattern binding '" + pattern.name + "'", pattern.loc);
            return false;
        }
        Symbol symbol;
        symbol.name = pattern.name;
        symbol.type = type;
        symbol.isConst = true;
        declare(symbol, pattern.loc);
        return true;
    }

    auto constructors = patternConstructors(type);
    size_t index = constructors.size();
    if (pattern.kind == Kind::Tuple && type.name == "<tuple>") index = 0;
    else if (pattern.kind == Kind::Variant && pattern.qualifier.empty()) {
        if (type.name == "Option" && pattern.name == "None") index = 0;
        if (type.name == "Option" && pattern.name == "Some") index = 1;
        if (type.name == "Result" && pattern.name == "Ok") index = 0;
        if (type.name == "Result" && pattern.name == "Err") index = 1;
    } else if (pattern.kind == Kind::Variant && pattern.qualifier == type.name) {
        if (auto enumeration = enums_.find(type.name); enumeration != enums_.end()) {
            const auto &cases = enumeration->second->cases;
            index = std::ranges::find(cases, pattern.name, &EnumCase::name) - cases.begin();
        }
    }
    if (index >= constructors.size()) {
        if (!type.isUnknown()) diags_.error("E0345", "Pattern does not match type '" + type.str() + "'", pattern.loc);
        return false;
    }
    pattern.constructor = index;
    if (pattern.children.size() != constructors[index].size()) {
        diags_.error("E0345", "Pattern has the wrong number of components", pattern.loc);
        return false;
    }
    bool valid = true;
    for (size_t i = 0; i < pattern.children.size(); ++i) {
        valid = checkMatchPattern(pattern.children[i], constructors[index][i]) && valid;
    }
    return valid;
}

void Sema::checkMatch(MatchStmt &statement, const SourceLocation &loc) {
    using Pattern = const MatchPattern *;
    using Row = std::vector<Pattern>;
    using Matrix = std::vector<Row>;
    using Kind = MatchPattern::Kind;
    auto any = [](Pattern pattern) {
        return !pattern || pattern->kind == Kind::Binding || pattern->kind == Kind::Wildcard;
    };

    // A row is useful if it covers a value not covered by any preceding row.
    // Split on a constructor, then check its fields as independent columns.
    std::function<bool(const Matrix &, const Row &, const std::vector<TypeRef> &)> useful;
    useful = [&](const Matrix &rows, const Row &candidate, const std::vector<TypeRef> &types) {
        if (rows.empty()) return true;
        if (candidate.empty()) return false;
        if (std::ranges::all_of(rows, [&](const Row &row) { return any(row.front()); }) && any(candidate.front())) {
            Matrix tails;
            for (const auto &row : rows) tails.emplace_back(row.begin() + 1, row.end());
            return useful(tails, Row(candidate.begin() + 1, candidate.end()),
                          std::vector<TypeRef>(types.begin() + 1, types.end()));
        }
        auto constructors = patternConstructors(types.front());
        auto split = [&](size_t index) {
            const auto &fields = constructors[index];
            auto specialize = [&](const Row &row) {
                Row output;
                if (any(row.front())) output.resize(fields.size(), nullptr);
                else for (const auto &child : row.front()->children) output.push_back(&child);
                output.insert(output.end(), row.begin() + 1, row.end());
                return output;
            };
            Matrix specialized;
            for (const auto &row : rows) {
                if (any(row.front()) || row.front()->constructor == index) specialized.push_back(specialize(row));
            }
            auto nextTypes = fields;
            nextTypes.insert(nextTypes.end(), types.begin() + 1, types.end());
            return useful(specialized, specialize(candidate), nextTypes);
        };
        if (!any(candidate.front())) return split(candidate.front()->constructor);
        for (size_t i = 0; i < constructors.size(); ++i) if (split(i)) return true;
        return false;
    };

    auto type = inferExpr(*statement.value);
    if (type.name == "Void") diags_.error("E0345", "Cannot match a Void expression", statement.value->loc);
    Matrix covered;
    bool valid = !type.isUnknown() && type.name != "Void";
    for (auto &arm : statement.arms) {
        pushScope();
        if (checkMatchPattern(arm.pattern, type)) {
            Row row{&arm.pattern};
            if (valid && !useful(covered, row, {type})) {
                diags_.error("E0346", "Unreachable match arm", arm.pattern.loc);
            }
            covered.push_back(std::move(row));
        } else {
            valid = false;
        }
        for (auto &stmt : arm.body->statements) checkStmt(*stmt);
        popScope();
    }
    if (valid && useful(covered, Row{nullptr}, {type})) {
        diags_.error("E0347", "Non-exhaustive match", loc, "Add the missing cases or a final wildcard arm.");
    }
}

} // namespace velo
