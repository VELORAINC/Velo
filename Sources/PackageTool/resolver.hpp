#pragma once
#include "PackageTool/manifest.hpp"
#include "Compiler/diagnostic.hpp"
#include <string>
#include <map>
#include <set>
#include <vector>

namespace velo {

struct ResolvedDependency {
    std::string name;
    std::string version;
    std::string path; // resolved absolute/local path
    bool isLocal = false;
    std::string publicModule;
    std::string outputDirectory;
    std::string testsDirectory;
};

struct ResolveResult {
    std::vector<ResolvedDependency> deps;
    std::map<std::string, std::set<std::string>> libraryImports;
    std::set<std::string> productionLibraries;
    bool ok = false;
};

bool isSdkModule(const std::string &name);
ResolveResult resolveDependencies(const Manifest &m, const std::string &projectDir,
                                  DiagnosticEngine &diags, bool includeDev = false);
bool writeResolvedDependencies(const std::string &projectDir, const ResolveResult &r, DiagnosticEngine &diags);

} // namespace velo
