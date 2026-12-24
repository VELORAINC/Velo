#include "Compiler/global_init.hpp"
#include <functional>
#include <set>

namespace velo {
namespace {

void collectReads(const Expr &expr, std::set<std::string> &reads) {
    std::visit([&](const auto &node) {
        using T = std::decay_t<decltype(node)>;
        auto read = [&](const ExprPtr &value) { collectReads(*value, reads); };
        if constexpr (std::is_same_v<T, ExprName>) {
            reads.insert(node.name);
        } else if constexpr (std::is_same_v<T, ExprStringLit>) {
            reads.insert(node.interpNames.begin(), node.interpNames.end());
        } else if constexpr (std::is_same_v<T, ExprBinary>) {
            read(node.left);
            // A conditional read is protected at runtime, so an untaken
            // short-circuit branch must not introduce a dependency.
            if (node.op != "and" && node.op != "or") read(node.right);
        } else if constexpr (std::is_same_v<T, ExprUnary>) read(node.operand);
        else if constexpr (std::is_same_v<T, ExprCall>) {
            read(node.callee);
            for (auto &argument : node.args) read(argument);
        } else if constexpr (std::is_same_v<T, ExprMember>) read(node.object);
        else if constexpr (std::is_same_v<T, ExprIndex>) {
            read(node.object);
            read(node.index);
        } else if constexpr (std::is_same_v<T, ExprStructInit>) {
            for (auto &field : node.fields) read(field.value);
        } else if constexpr (std::is_same_v<T, ExprListLit> || std::is_same_v<T, ExprTuple>) {
            for (auto &element : node.elements) read(element);
        } else if constexpr (std::is_same_v<T, ExprMapLit>) {
            for (auto &element : node.entries) {
                read(element.key);
                read(element.value);
            }
        } else if constexpr (std::is_same_v<T, ExprGroup>) read(node.inner);
        else if constexpr (std::is_same_v<T, ExprVariant>) read(node.value);
    }, expr.node);
}

} // namespace

std::vector<GlobalInitializer> orderGlobalInitializers(const std::vector<const SourceFile *> &files,
                                                        DiagnosticEngine &diags) {
    std::vector<GlobalInitializer> bindings;
    std::map<std::string, size_t> names;
    for (const auto *file : files) {
        for (const auto &binding : file->bindings) {
            names.emplace(binding.name, bindings.size());
            bindings.push_back({file, &binding});
        }
    }

    std::vector<std::set<size_t>> dependencies(bindings.size());
    std::vector<std::vector<size_t>> dependents(bindings.size());
    std::set<size_t> ready;
    for (size_t i = 0; i < bindings.size(); ++i) {
        std::set<std::string> reads;
        collectReads(*bindings[i].binding->init, reads);
        for (const auto &read : reads) {
            if (auto dependency = names.find(read); dependency != names.end()) {
                dependencies[i].insert(dependency->second);
                dependents[dependency->second].push_back(i);
            }
        }
        if (dependencies[i].empty()) ready.insert(i);
    }

    std::vector<GlobalInitializer> ordered;
    while (!ready.empty()) {
        auto index = *ready.begin();
        ready.erase(ready.begin());
        ordered.push_back(bindings[index]);
        for (auto dependent : dependents[index]) {
            dependencies[dependent].erase(index);
            if (dependencies[dependent].empty()) ready.insert(dependent);
        }
    }
    if (ordered.size() == bindings.size()) return ordered;

    size_t index = 0;
    while (dependencies[index].empty()) ++index;
    std::vector<size_t> path;
    std::map<size_t, size_t> seen;
    while (!seen.contains(index)) {
        seen.emplace(index, path.size());
        path.push_back(index);
        index = *dependencies[index].begin();
    }
    const auto *source = bindings[index].file;
    std::string cycle;
    for (size_t i = seen.at(index); i < path.size(); ++i) {
        cycle += bindings[path[i]].binding->name + " -> ";
    }
    cycle += bindings[index].binding->name;
    diags.error("E0633", "Cyclic global initializers in module '" + source->moduleName + "': " + cycle,
                bindings[index].binding->loc);
    return {};
}

} // namespace velo
