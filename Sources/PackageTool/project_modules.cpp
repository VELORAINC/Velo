#include "PackageTool/project_modules.hpp"
#include <algorithm>
#include <filesystem>
#include <functional>
#include <tuple>

namespace velo {
namespace {

struct Package {
    std::string publicModule;
    std::string manifestPath;
};

using ModuleKey = std::tuple<std::string, std::string, bool>; // name, package origin, test role

struct Module {
    std::vector<SourceFile *> files;
    std::map<ModuleKey, SourceLocation> dependencies;
};

std::string libraryModuleKey(const SourceFile &file, const std::string &publicModule) {
    std::string key = "$internal$";
    for (const auto *part : {&file.packageName, &file.packageVersion, &publicModule}) {
        constexpr char digits[] = "0123456789abcdef";
        for (unsigned char byte : *part) {
            key += digits[byte >> 4];
            key += digits[byte & 15];
        }
        key += '$';
    }
    return key + file.moduleName;
}

std::set<std::string> reachableLibraries(const std::string &root, const ResolveResult &resolution) {
    std::set<std::string> reachable;
    std::vector<std::string> pending{root};
    while (!pending.empty()) {
        auto owner = std::move(pending.back());
        pending.pop_back();
        auto dependencies = resolution.libraryImports.find(owner);
        if (dependencies == resolution.libraryImports.end()) continue;
        for (const auto &dependency : dependencies->second) {
            if (reachable.insert(dependency).second) pending.push_back(dependency);
        }
    }
    return reachable;
}

} // namespace

std::optional<std::vector<SourceFile *>> planProjectModules(const std::vector<SourceFile *> &files,
                                                           const Manifest &project,
                                                           const std::string &projectRoot,
                                                           const ResolveResult &resolution,
                                                           DiagnosticEngine &diagnostics) {
    std::map<std::string, Package> packages;
    packages.emplace(projectRoot, Package{project.type == "Library" ? project.publicModule : "", project.path});
    for (const auto &dependency : resolution.deps) {
        if (dependency.isLocal) {
            packages.emplace(dependency.path, Package{dependency.publicModule,
                (std::filesystem::path(dependency.path) / "Package.vl").string()});
        }
    }

    std::map<ModuleKey, Module> modules;
    std::map<std::string, std::vector<ModuleKey>> byName;
    for (auto *file : files) {
        const auto &package = packages.at(file->packageOrigin);
        file->isPublicLibraryModule = !file->isTest && !package.publicModule.empty() &&
                                      package.publicModule == file->moduleName;
        if (file->isTest) file->moduleKey = "$test$" + file->moduleName;
        else if (!package.publicModule.empty() && !file->isPublicLibraryModule) {
            file->moduleKey = libraryModuleKey(*file, package.publicModule);
        }
        const ModuleKey key{file->moduleName, file->packageOrigin, file->isTest};
        auto [module, inserted] = modules.try_emplace(key);
        if (inserted) byName[file->moduleName].push_back(key);
        module->second.files.push_back(file);
    }

    for (const auto &[origin, package] : packages) {
        if (!package.publicModule.empty() && !modules.contains({package.publicModule, origin, false})) {
            diagnostics.error("E0603", "Library PublicModule '" + package.publicModule + "' not found",
                              {package.manifestPath, 1, 1});
        }
    }

    auto describes = [&](const ModuleKey &key) {
        auto *file = modules.at(key).files.front();
        return "'" + file->moduleName + "' (" + file->path + ")";
    };
    auto reportConflict = [&](const SourceLocation &location, const std::string &name,
                              const std::vector<ModuleKey> &candidates) {
        std::string message = "Module name conflict for '" + name + "': ";
        for (size_t i = 0; i < candidates.size(); ++i) {
            if (i != 0) message += ", ";
            message += describes(candidates[i]);
        }
        diagnostics.error("E0338", message, location);
    };
    std::map<std::string, std::set<std::string>> reachable;
    for (const auto &[origin, package] : packages) reachable.emplace(origin, reachableLibraries(origin, resolution));
    for (const auto &[name, candidates] : byName) {
        std::vector<ModuleKey> publicNames;
        for (const auto &key : candidates) {
            auto *file = modules.at(key).files.front();
            if (isSdkModule(name) || name == "Console" || name == "Process" || name == "PackageTool") {
                diagnostics.error("E0338", "Module name conflict between " + describes(key) +
                                  " and SDK namespace '" + name + "'", file->moduleLoc);
            }
            if (file->moduleKey.empty()) publicNames.push_back(key);
        }
        if (publicNames.size() > 1) {
            reportConflict(modules.at(publicNames.front()).files.front()->moduleLoc, name, publicNames);
        } else if (!publicNames.empty()) {
            const auto &external = publicNames.front();
            for (const auto &key : candidates) {
                const auto *file = modules.at(key).files.front();
                if (!file->moduleKey.starts_with("$internal$")) continue;
                const auto &libraries = file->packageOrigin == projectRoot
                    ? resolution.productionLibraries : reachable.at(file->packageOrigin);
                if (libraries.contains(std::get<1>(external))) {
                    reportConflict(file->moduleLoc, name, {key, external});
                }
            }
        }
    }
    if (diagnostics.hasErrors()) return std::nullopt;

    for (auto &[key, module] : modules) {
        std::ranges::sort(module.files, {}, &SourceFile::path);
        for (auto *file : module.files) {
            const auto &libraries = file->packageOrigin == projectRoot && !file->isTest
                ? resolution.productionLibraries : reachable.at(file->packageOrigin);
            for (auto &import : file->imports) {
                if (isSdkModule(import.name)) continue;
                if (import.name == "PackageTool") {
                    diagnostics.error("E0334", "'PackageTool' can only be imported in Package.vl", import.loc);
                    continue;
                }
                std::vector<ModuleKey> candidates;
                bool hasPrivate = false, hasTestOnly = false;
                if (auto names = byName.find(import.name); names != byName.end()) {
                    for (const auto &targetKey : names->second) {
                        const auto *target = modules.at(targetKey).files.front();
                        if (target->packageOrigin == file->packageOrigin) {
                            if (!target->isTest || file->isTest) candidates.push_back(targetKey);
                            else hasTestOnly = true;
                        } else if (target->isTest) hasTestOnly = true;
                        else if (!target->isPublicLibraryModule) hasPrivate = true;
                        else if (libraries.contains(target->packageOrigin)) candidates.push_back(targetKey);
                        else if (!resolution.productionLibraries.contains(target->packageOrigin)) hasTestOnly = true;
                    }
                }
                // A test unit may share the spelling of a production module;
                // its explicit import then selects the production module.
                if (file->isTest && candidates.size() > 1) std::erase(candidates, key);
                if (candidates.size() > 1) {
                    reportConflict(import.loc, import.name, candidates);
                } else if (candidates.empty()) {
                    if (hasTestOnly) {
                        diagnostics.error("E0631", "Module '" + import.name + "' is only available to tests", import.loc);
                    } else if (hasPrivate) {
                        diagnostics.error("E0337", "Module '" + import.name + "' is private to its package", import.loc);
                    } else {
                        diagnostics.error("E0333", "Module '" + import.name + "' not found for import in '" +
                                          file->moduleName + "'", import.loc);
                    }
                } else {
                    const auto &target = candidates.front();
                    import.target = modules.at(target).files.front()->moduleId();
                    module.dependencies.try_emplace(target, import.loc);
                }
            }
        }
    }
    if (diagnostics.hasErrors()) return std::nullopt;

    std::vector<SourceFile *> order;
    std::set<ModuleKey> visited;
    std::vector<ModuleKey> stack;
    std::function<bool(const ModuleKey &, const SourceLocation &)> visit;
    visit = [&](const ModuleKey &key, const SourceLocation &location) {
        if (visited.contains(key)) return true;
        auto start = std::ranges::find(stack, key);
        if (start != stack.end()) {
            std::string cycle = std::get<0>(*start);
            while (++start != stack.end()) cycle += " -> " + std::get<0>(*start);
            cycle += " -> " + std::get<0>(key);
            diagnostics.error("E1008", "Cyclic module imports: " + cycle, location);
            return false;
        }
        stack.push_back(key);
        const auto &module = modules.at(key);
        for (const auto &[dependency, importLocation] : module.dependencies) {
            if (!visit(dependency, importLocation)) return false;
        }
        stack.pop_back();
        visited.insert(key);
        order.insert(order.end(), module.files.begin(), module.files.end());
        return true;
    };
    for (const auto &[key, module] : modules) {
        if (!visit(key, module.files.front()->moduleLoc)) return std::nullopt;
    }
    return order;
}

} // namespace velo
