#include "PackageTool/resolver.hpp"
#include <filesystem>
#include <fstream>
#include <sstream>
#include <set>
#include <functional>

namespace fs = std::filesystem;
namespace velo {

bool isSdkModule(const std::string &name) {
    return name=="Core"||name=="CoreText"||name=="CoreCollections"||name=="CoreFileSystem"||name=="CoreMath"||name=="CoreErrors"||name=="CoreTesting";
}

ResolveResult resolveDependencies(const Manifest &m, const std::string &projectDir,
                                  DiagnosticEngine &diags, bool includeDev) {
    ResolveResult r;
    r.ok = true;
    std::set<std::string> visiting;
    std::set<std::string> resolved;

    std::function<bool(const std::string&, const std::vector<ManifestDependency>&, std::vector<ResolvedDependency>&)> walk;
    walk = [&](const std::string &ctx, const std::vector<ManifestDependency> &deps, std::vector<ResolvedDependency> &out)->bool{
        for (auto &d : deps) {
            if (!d.isLocal && isSdkModule(d.name)) {
                out.push_back({d.name, d.version, "", false, {}, {}, {}});
                continue;
            }
            if (!d.isLocal) {
                diags.error("E0500", "Unknown SDK module or unsupported remote dependency '" + d.name + "'", d.loc,
                    "Use an SDK module (Core, CoreText, CoreCollections, CoreFileSystem, CoreMath, CoreErrors, CoreTesting) or a local dependency.");
                r.ok=false; return false;
            }
            fs::path depPath = fs::path(ctx) / d.path;
            std::error_code ec;
            depPath = fs::weakly_canonical(depPath, ec);
            if (ec) depPath = fs::absolute(fs::path(ctx) / d.path);
            auto manifestPath = depPath / "Package.vl";
            if (!fs::exists(manifestPath)) {
                diags.error("E0501", "Dependency '" + d.name + "' not found at '" + depPath.string() + "'", d.loc);
                r.ok=false; return false;
            }
            // load dependency manifest
            std::ifstream in(manifestPath);
            std::stringstream ss; ss << in.rdbuf();
            DiagnosticEngine depDiags;
            ManifestParser mp(ss.str(), manifestPath.string(), depDiags);
            auto dm = mp.parse();
            if (!dm || depDiags.hasErrors() || !validateManifest(*dm, depDiags)) {
                diags.error("E0502", "Dependency '" + d.name + "' has an invalid manifest", d.loc);
                for (auto &dd: depDiags.all()) diags.error(dd.code, "  " + dd.message, dd.loc);
                r.ok=false; return false;
            }
            if (dm->name != d.name) {
                diags.error("E0503", "Dependency name mismatch: expected '" + d.name + "' but found '" + dm->name + "'", d.loc);
                r.ok=false; return false;
            }
            if (dm->type != "Library") {
                diags.error("E0502", "Local dependency '" + d.name + "' must be a Library", d.loc);
                r.ok = false; return false;
            }
            // version check (simple string equality for 0.1 local deps)
            if (!d.version.empty() && d.version != dm->version) {
                diags.error("E0504", "Dependency version mismatch for '" + d.name + "': expected '" + d.version + "' but found '" + dm->version + "'", d.loc);
                r.ok=false; return false;
            }
            std::string key = depPath.string();
            if (visiting.count(key)) {
                diags.error("E0505", "Dependency cycle detected involving '" + d.name + "'", d.loc);
                r.ok=false; return false;
            }
            r.libraryImports[ctx].insert(key);
            if (resolved.count(key)) continue;
            visiting.insert(key);
            out.push_back({dm->name, dm->version, depPath.string(), true, dm->publicModule,
                           dm->build.outputDirectory, dm->tests.directory});
            // recurse
            if (!walk(depPath.string(), dm->dependencies, out)) return false;
            visiting.erase(key);
            resolved.insert(key);
        }
        return true;
    };

    std::vector<ResolvedDependency> out;
    if (!walk(projectDir, m.dependencies, out)) return r;
    r.productionLibraries = resolved;
    if (includeDev && !walk(projectDir, m.devDependencies, out)) return r;
    // dedupe
    std::vector<ResolvedDependency> uniq;
    std::set<std::string> seen;
    for (auto &d : out) {
        std::string k = d.name + "|" + d.version + "|" + d.path;
        if (seen.insert(k).second) uniq.push_back(d);
    }
    r.deps = uniq;
    return r;
}

bool writeResolvedDependencies(const std::string &projectDir, const ResolveResult &r, DiagnosticEngine &diags) {
    fs::path dir = fs::path(projectDir) / ".Velo";
    std::error_code ec;
    fs::create_directories(dir, ec);
    if (ec) { diags.error("E0506", "Could not create .Velo directory: " + ec.message(), {}); return false; }
    fs::path out = dir / "ResolvedDependencies.vl";
    std::ofstream f(out);
    if (!f) { diags.error("E0506", "Could not write ResolvedDependencies.vl", {}); return false; }
    f << "// Generated - do not hand edit.\n";
    for (auto &d : r.deps) {
        f << "dependency " << d.name << " version \"" << d.version << "\"";
        if (d.isLocal) f << " path \"" << d.path << "\"";
        f << "\n";
    }
    return true;
}

} // namespace velo
