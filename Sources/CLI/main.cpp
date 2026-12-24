#include "Compiler/lexer.hpp"
#include "Compiler/parser.hpp"
#include "Compiler/sema.hpp"
#include "Compiler/codegen.hpp"
#include "Compiler/diagnostic.hpp"
#include "PackageTool/manifest.hpp"
#include "PackageTool/resolver.hpp"
#include "PackageTool/compiled_module.hpp"
#include "Formatter/formatter.hpp"
#include "Linter/linter.hpp"
#include <filesystem>
#include <fstream>
#include <iostream>
#include <sstream>
#include <cstdlib>
#include <vector>
#include <string>
#include <algorithm>
#include <set>
#include <map>
#include <cerrno>
#include <cctype>
#include <spawn.h>
#include <sys/wait.h>

extern char **environ;

namespace fs = std::filesystem;
using namespace velo;

static std::string readFile(const fs::path &p) {
    std::ifstream in(p, std::ios::binary);
    if (!in) return {};
    std::ostringstream ss; ss << in.rdbuf();
    return ss.str();
}
static bool writeFile(const fs::path &p, const std::string &s) {
    if (p.has_parent_path()) fs::create_directories(p.parent_path());
    std::ofstream out(p, std::ios::binary);
    if (!out) return false;
    out << s;
    out.close();
    return static_cast<bool>(out);
}

static void printUsage() {
    std::cout <<
"Velo 0.2\n"
"Usage:\n"
"  Velo New <Name> -Console|-Library\n"
"  Velo Check\n"
"  Velo Build\n"
"  Velo Run [-- args...]\n"
"  Velo Test\n"
"  Velo Format [--check] [file]\n"
"  Velo Lint\n"
"  Velo Clean\n"
"  Velo Info\n"
"  Velo Doctor\n"
"  Velo Version\n"
"  Velo Help\n";
}

static int cmdVersion() { std::cout << "Velo " << compilerVersion << "\n"; return 0; }

static std::optional<Manifest> loadManifest(const fs::path &dir, DiagnosticEngine &diags) {
    fs::path mp = dir / "Package.vl";
    if (!fs::exists(mp)) { diags.error("E0600", "Package.vl not found in '" + dir.string() + "'", {}); return std::nullopt; }
    std::string src = readFile(mp);
    ManifestParser p(src, mp.string(), diags);
    auto m = p.parse();
    if (!m || diags.hasErrors() || !validateManifest(*m, diags)) return std::nullopt;
    return m;
}

static std::vector<fs::path> collectVeloFiles(const fs::path &dir) {
    std::vector<fs::path> out;
    if (!fs::exists(dir)) return out;
    for (auto &e : fs::recursive_directory_iterator(dir)) {
        if (e.is_regular_file() && e.path().extension() == ".vl") out.push_back(e.path());
    }
    std::sort(out.begin(), out.end());
    return out;
}

static bool parseAndCheckProject(const fs::path &projectDir, Manifest &m, DiagnosticEngine &diags,
                                 std::vector<SourceFile> &outFiles, bool forTest=false,
                                 ResolveResult *resolved=nullptr,
                                 std::vector<LibraryDirectoryLock> *linkLocks=nullptr) {
    // resolve dependencies
    ResolveResult rr = resolveDependencies(m, projectDir.string(), diags, forTest);
    if (!rr.ok) return false;

    // collect source files and record their package origin for module conflict checks
    std::vector<fs::path> sourceFiles = collectVeloFiles(projectDir / "Sources");
    std::vector<fs::path> testFiles;
    if (forTest) testFiles = collectVeloFiles(projectDir / m.tests.directory);

    std::vector<fs::path> depSourceFiles;
    std::vector<SourceFile> depFilesAst;
    std::vector<LibraryDirectoryLock> locks;
    std::set<fs::path> lockedDirectories;
    std::map<std::string, std::string> fileOrigin;
    for (auto &d : rr.deps) {
        if (!d.isLocal) continue;
        fs::path depSrc = fs::path(d.path) / "Sources";
        auto depFiles = collectVeloFiles(depSrc);
        if (depFiles.empty()) {
            fs::path output = fs::path(d.path) / d.outputDirectory;
            fs::path artifact = output / (d.name + ".vlm");
            fs::path archive = output / ("lib" + d.name + ".a");
            if (!fs::is_directory(output)) {
                diags.error("E0621", "Compiled module '" + artifact.string() + "' not found",
                            {artifact.string(), 1, 1}, "Build the library and distribute the resulting pair.");
                return false;
            }
            if (lockedDirectories.insert(fs::canonical(output)).second) {
                locks.emplace_back(output, false);
                if (!locks.back()) {
                    diags.error("E0621", "Could not lock library directory '" + output.string() + "'", {artifact.string(), 1, 1});
                    return false;
                }
            }
            size_t previous = depFilesAst.size();
            if (!readCompiledModule(artifact, d, rr, depFilesAst, diags)) return false;
            for (size_t i = previous; i < depFilesAst.size(); ++i) {
                fileOrigin[depFilesAst[i].path] = d.path;
                depFilesAst[i].nativeArchive = archive.string();
            }
        }
        for (auto &p : depFiles) {
            depSourceFiles.push_back(p);
            fileOrigin[p.string()] = d.path;
        }
    }
    for (auto &p : sourceFiles) fileOrigin[p.string()] = "__project__";
    for (auto &p : testFiles) fileOrigin[p.string()] = "__project__";

    auto parseFiles = [&](const std::vector<fs::path> &files, std::vector<SourceFile> &dst, bool allowTests) {
        for (auto &p : files) {
            std::string src = readFile(p);
            DiagnosticEngine lexDiags;
            Lexer lx(p.string(), src, lexDiags);
            auto toks = lx.lexAll();
            for (auto &d : lexDiags.all()) diags.error(d.code, d.message, d.loc, d.suggestion);
            if (lexDiags.hasErrors()) continue;
            Parser parser(toks, diags, p.string());
            SourceFile sf = parser.parseSourceFile();
            if (!allowTests && !sf.tests.empty()) {
                diags.error("E0601", "Test blocks are not allowed outside Tests/", {p.string(), 1, 1});
            }
            dst.push_back(std::move(sf));
        }
    };

    parseFiles(depSourceFiles, depFilesAst, false);
    std::vector<SourceFile> srcFilesAst;
    parseFiles(sourceFiles, srcFilesAst, false);
    std::vector<SourceFile> testFilesAst;
    if (forTest) parseFiles(testFiles, testFilesAst, true);

    if (diags.hasErrors()) return false;

    std::map<std::string, std::string> internalModules;
    for (const auto &dep : rr.deps) {
        if (!dep.isLocal) continue;
        bool foundPublicModule = false;
        for (const auto &sf : depFilesAst) {
            if (fileOrigin.at(sf.path) != dep.path) continue;
            if (sf.moduleName == dep.publicModule) foundPublicModule = true;
            else internalModules.emplace(sf.moduleName, dep.path);
        }
        if (!foundPublicModule) {
            diags.error("E0603", "Library PublicModule '" + dep.publicModule + "' not found in Sources",
                        {(fs::path(dep.path) / "Package.vl").string(), 1, 1});
        }
    }
    auto checkInternalImports = [&](const std::vector<SourceFile> &files) {
        for (const auto &sf : files) {
            for (const auto &imp : sf.imports) {
                auto module = internalModules.find(imp.name);
                if (module != internalModules.end() && module->second != fileOrigin.at(sf.path)) {
                    diags.error("E0337", "Module '" + imp.name + "' is private to its package", imp.loc);
                }
            }
        }
    };
    checkInternalImports(depFilesAst);
    checkInternalImports(srcFilesAst);
    checkInternalImports(testFilesAst);
    if (diags.hasErrors()) return false;

    // accessible modules must have a unique name per package
    {
        std::map<std::string, std::set<std::string>> moduleOrigins;
        std::set<std::string> reported;
        auto checkFile = [&](const SourceFile &sf) {
            if (sf.moduleName.empty()) return;
            std::string origin = fileOrigin.count(sf.path) ? fileOrigin[sf.path] : "__project__";
            auto &origins = moduleOrigins[sf.moduleName];
            origins.insert(origin);
            if (origins.size() > 1 && !reported.count(sf.moduleName)) {
                reported.insert(sf.moduleName);
                diags.error("E0338", "Module name conflict: '" + sf.moduleName + "' is declared by multiple packages",
                            {sf.path, sf.moduleLoc.line, sf.moduleLoc.column});
            }
        };
        for (auto &sf : depFilesAst) checkFile(sf);
        for (auto &sf : srcFilesAst) checkFile(sf);
        for (auto &sf : testFilesAst) checkFile(sf);
    }

    for (auto &sf : depFilesAst) {
        sf.isDependency = true;
        for (const auto &dependency : rr.deps) {
            if (dependency.isLocal && dependency.path == fileOrigin.at(sf.path)) {
                sf.packageName = dependency.name;
                sf.packageVersion = dependency.version;
                break;
            }
        }
    }
    for (auto *files : {&srcFilesAst, &testFilesAst}) {
        for (auto &sf : *files) {
            sf.packageName = m.name;
            sf.packageVersion = m.version;
        }
    }

    Sema sema(diags);
    for (auto &sf : depFilesAst) sema.registerModule(sf);
    for (auto &sf : srcFilesAst) sema.registerModule(sf);
    for (auto &sf : testFilesAst) sema.registerModule(sf);

    for (auto &sf : depFilesAst) sema.check(sf);
    for (auto &sf : srcFilesAst) sema.check(sf);
    for (auto &sf : testFilesAst) sema.check(sf);

    if (m.type == "Console") {
        fs::path entryPath = projectDir / m.entryPoint;
        bool entryFound = false, hasMain = false;
        for (auto &sf : srcFilesAst) {
            if (sf.path != entryPath.string()) continue;
            entryFound = true;
            for (auto &fn : sf.functions) {
                if (fn.name != "Main") continue;
                hasMain = true;
                if (!fn.params.empty()) diags.error("E1006", "'Main' must not declare parameters", fn.loc);
                if (!fn.typeParameters.empty()) diags.error("E1006", "'Main' must not declare type parameters", fn.loc);
                if (fn.returnType && !fn.returnType->isVoid() &&
                    !(fn.returnType->name == "Int" && fn.returnType->args.empty())) {
                    diags.error("E1007", "'Main' must return Void or Int", fn.loc);
                }
            }
        }
        if (!entryFound) {
            diags.error("E0602", "EntryPoint '" + m.entryPoint + "' not found in Sources/",
                        {(projectDir / "Package.vl").string(), 1, 1});
        } else if (!hasMain) {
            diags.error("E0602", "Console project must define 'Main' in '" + m.entryPoint + "'",
                        {(projectDir / m.entryPoint).string(), 1, 1});
        }
    }
    if (m.type == "Library") {
        bool found = false;
        for (auto &sf : srcFilesAst) if (sf.moduleName == m.publicModule) found = true;
        if (!found) {
            diags.error("E0603", "Library PublicModule '" + m.publicModule + "' not found in Sources",
                        {(projectDir / "Package.vl").string(), 1, 1});
        }
    }

    if (diags.hasErrors()) return false;

    outFiles.clear();
    for (auto *files : {&depFilesAst, &srcFilesAst, &testFilesAst}) {
        for (auto &sf : *files) outFiles.push_back(std::move(sf));
    }
    if (resolved) *resolved = std::move(rr);
    if (linkLocks) *linkLocks = std::move(locks);
    return true;
}

static int cmdNew(const std::vector<std::string> &args) {
    if (args.size() != 4) { std::cerr << "error E0200: Usage: Velo New <Name> -Console|-Library\n"; return 2; }
    std::string name = args[2];
    std::string type;
    if (args[3] == "-Console") type = "Console";
    else if (args[3] == "-Library") type = "Library";
    else { std::cerr << "error E0201: Unknown option '" << args[3] << "'\n"; return 2; }
    if (name.empty() || !std::isupper(static_cast<unsigned char>(name.front())) ||
        !std::all_of(name.begin(), name.end(), [](unsigned char c) { return std::isalnum(c); })) {
        std::cerr << "error E0202: Project name must be a PascalCase identifier\n";
        return 2;
    }
    fs::path dir = fs::current_path() / name;
    if (fs::exists(dir)) { std::cerr << "error E0203: Directory '" << dir.string() << "' already exists\n"; return 1; }
    fs::create_directories(dir / "Sources");
    fs::create_directories(dir / "Tests");
    std::ostringstream m;
    m << "import PackageTool;\n\npackage {\n";
    m << "    Name: \"" << name << "\",\n";
    m << "    Version: \"0.1.0\",\n";
    m << "    Type: \"" << type << "\",\n";
    if (type == "Console") m << "    EntryPoint: \"Sources/Main.vl\",\n";
    else m << "    PublicModule: \"" << name << "\",\n";
    m << "    Platforms {\n        Linux(v1.0)\n    };\n";
    m << "};\n";
    writeFile(dir/"Package.vl", m.str());
    if (type == "Console") {
        writeFile(dir/"Sources"/"Main.vl",
            "module " + name + ";\n\nimport Core;\n\nfn Main() {\n    Console.WriteLine(\"Hello from " + name + "\");\n}\n");
    } else {
        writeFile(dir/"Sources"/(name + ".vl"),
            "module " + name + ";\n\nexport fn Hello() => String {\n    return \"Hello from " + name + "\";\n}\n");
        writeFile(dir/"Tests"/(name + "Tests.vl"),
            "module " + name + "Tests;\n\nimport CoreTesting;\nimport " + name + ";\n\ntest \"Hello returns greeting\" {\n    CoreTesting.AssertEqual(" + name + ".Hello(), \"Hello from " + name + "\");\n}\n");
    }
    std::cout << "Created " << type << " project at " << dir.string() << "\n";
    return 0;
}

static int cmdCheck(const fs::path &projectDir) {
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (!m) { diags.printAll(); return 1; }
    std::vector<SourceFile> files;
    if (!parseAndCheckProject(projectDir, *m, diags, files)) {
        diags.printAll();
        return 1;
    }
    std::vector<const SourceFile *> sources;
    for (const auto &file : files) sources.push_back(&file);
    CodegenOptions options;
    options.isLibrary = m->type == "Library";
    options.entryPoint = (projectDir / m->entryPoint).string();
    Codegen generator(sources, diags, options);
    generator.emitLLVM();
    if (diags.hasErrors()) { diags.printAll(); return 1; }
    std::cout << "Check passed.\n";
    return 0;
}

static bool locateRuntime(fs::path &runtimeC, fs::path &runtimeH) {
    fs::path exePath = fs::read_symlink("/proc/self/exe");
    fs::path exeDir = exePath.parent_path();
    runtimeC = exeDir / "../share/velo/runtime/runtime.c";
    runtimeH = exeDir / "../share/velo/runtime/runtime.h";
    if (!fs::exists(runtimeC)) {
        std::vector<fs::path> candidates = {
            exeDir / "runtime.c",
            exeDir / "../lib/velo/runtime.c",
            fs::current_path() / "Sources/Runtime/runtime.c",
            exeDir.parent_path() / "Sources/Runtime/runtime.c"
        };
        for (auto &c : candidates) {
            if (fs::exists(c)) { runtimeC = c; runtimeH = c.parent_path() / "runtime.h"; break; }
        }
    }
    if (!fs::exists(runtimeC)) {
        const char *rt = std::getenv("VELO_RUNTIME_C");
        if (rt) { runtimeC = rt; runtimeH = fs::path(rt).parent_path() / "runtime.h"; }
    }
    return fs::exists(runtimeC);
}

static int runProcess(std::vector<std::string> args) {
    std::vector<char *> argv;
    for (auto &arg : args) argv.push_back(arg.data());
    argv.push_back(nullptr);
    pid_t pid;
    std::cout.flush();
    if (posix_spawnp(&pid, argv.front(), nullptr, nullptr, argv.data(), environ) != 0) return 1;
    int status;
    while (waitpid(pid, &status, 0) == -1) {
        if (errno != EINTR) return 1;
    }
    return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}

static bool compileRuntimeObject(const fs::path &runtimeC, const fs::path &runtimeH, const fs::path &rtObj) {
    return runProcess({"cc", "-std=c11", "-O2", "-c", runtimeC.string(),
                       "-I", runtimeH.parent_path().string(), "-o", rtObj.string()}) == 0;
}

static bool linkExecutable(const fs::path &object, const fs::path &runtime, const fs::path &output,
                           const std::vector<SourceFile> &files) {
    std::vector<std::string> args{"cc", object.string(), runtime.string()};
    std::set<std::string> seen;
    args.push_back("-Wl,--start-group");
    for (const auto &file : files) {
        if (!file.nativeArchive.empty() && seen.insert(file.nativeArchive).second) args.push_back(file.nativeArchive);
    }
    args.push_back("-Wl,--end-group");
    args.insert(args.end(), {"-lm", "-o", output.string()});
    return runProcess(std::move(args)) == 0;
}

static bool hasExecutableTarget(const Manifest &manifest) {
    if (std::ranges::any_of(manifest.platforms, [](const auto &platform) { return platform.name == "Linux"; })) {
        return true;
    }
    std::cerr << "error E0604: XoraOS target is declarative; Linux is required for native builds.\n";
    return false;
}

static int buildProject(const fs::path &projectDir, bool forRun, std::string &outExe) {
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (!m) { diags.printAll(); return 1; }
    if (forRun && m->type != "Console") {
        std::cerr << "error E0611: 'Velo Run' is only supported for Console projects\n";
        return 1;
    }

    if (!hasExecutableTarget(*m)) return 1;

    std::vector<SourceFile> files;
    ResolveResult resolution;
    std::vector<LibraryDirectoryLock> linkLocks;
    if (!parseAndCheckProject(projectDir, *m, diags, files, false, &resolution,
                              m->type == "Library" ? nullptr : &linkLocks)) { diags.printAll(); return 1; }

    // codegen
    CodegenOptions opts;
    opts.isLibrary = (m->type == "Library");
    opts.entryPoint = (projectDir / m->entryPoint).string();
    opts.moduleName = m->name;
    std::vector<const SourceFile*> ptrs; for (auto &f: files) ptrs.push_back(&f);
    Codegen cg(ptrs, diags, opts);
    std::string ir = cg.emitLLVM();
    if (diags.hasErrors()) { diags.printAll(); return 1; }
    if (!writeResolvedDependencies(projectDir.string(), resolution, diags)) { diags.printAll(); return 1; }

    fs::path buildDir = projectDir / m->build.outputDirectory;
    fs::path interDir = projectDir / m->build.intermediateDirectory;
    fs::create_directories(buildDir);
    fs::create_directories(interDir);
    std::optional<LibraryDirectoryLock> outputLock;
    if (m->type == "Library") {
        outputLock.emplace(buildDir, true);
        if (!*outputLock) {
            std::cerr << "error E0620: Could not lock library directory '" << buildDir.string() << "'\n";
            return 1;
        }
    }
    fs::path irPath = interDir / (m->name + ".ll");
    if (!writeFile(irPath, ir)) { std::cerr << "error E0605: Could not write IR file\n"; return 1; }

    fs::path runtimeC, runtimeH;
    if (!locateRuntime(runtimeC, runtimeH)) {
        std::cerr << "error E0606: Velo runtime not found. Set VELO_RUNTIME_C to runtime.c path.\n";
        return 1;
    }
    fs::path rtObj = interDir / "runtime.o";
    if (!compileRuntimeObject(runtimeC, runtimeH, rtObj)) { std::cerr << "error E0607: Failed to compile runtime\n"; return 1; }

    fs::path objPath = interDir / (m->name + ".o");
    const char *optimization = m->build.optimization == "Release" ? "-O2" : "-O0";
    if (runProcess({"clang", "-c", optimization, irPath.string(), "-o", objPath.string()}) != 0) {
        std::cerr << "error E0608: Failed to compile IR\n";
        return 1;
    }
    if (m->type == "Library") {
        fs::path libPath = buildDir / ("lib" + m->name + ".a");
        fs::path stagedArchive = buildDir / (".lib" + m->name + ".a.pending");
        fs::path stagedModule = buildDir / ("." + m->name + ".vlm.pending");
        std::error_code installError;
        fs::remove(stagedArchive, installError);
        if (installError ||
            runProcess({"ar", "rcs", stagedArchive.string(), objPath.string(), rtObj.string()}) != 0) {
            std::cerr << "error E0609: Failed to create static library\n";
            return 1;
        }
        if (!writeCompiledModule(stagedModule, stagedArchive, *m, resolution, files, diags)) {
            diags.printAll();
            return 1;
        }
        fs::rename(stagedArchive, libPath, installError);
        if (!installError) fs::rename(stagedModule, buildDir / (m->name + ".vlm"), installError);
        if (installError) {
            std::cerr << "error E0620: Could not install library artifacts: " << installError.message() << "\n";
            return 1;
        }
        std::cout << "Built library: " << libPath.string() << "\n";
        outExe = libPath.string();
        return 0;
    } else {
        fs::path exePath = buildDir / m->name;
        if (!linkExecutable(objPath, rtObj, exePath, files)) {
            std::cerr << "error E0610: Failed to link executable\n";
            return 1;
        }
        std::cout << "Built executable: " << exePath.string() << "\n";
        outExe = exePath.string();
        return 0;
    }
}

static int cmdBuild(const fs::path &projectDir) {
    std::string out;
    return buildProject(projectDir, false, out);
}

static int cmdRun(const fs::path &projectDir, const std::vector<std::string> &progArgs) {
    std::string exe;
    int rc = buildProject(projectDir, true, exe);
    if (rc != 0) return rc;
    std::vector<std::string> command{exe};
    command.insert(command.end(), progArgs.begin(), progArgs.end());
    return runProcess(std::move(command));
}

static int cmdTest(const fs::path &projectDir) {
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (!m) { diags.printAll(); return 1; }
    if (!m->tests.enabled) {
        std::cout << "Tests are disabled in Package.vl.\n";
        return 0;
    }
    if (!hasExecutableTarget(*m)) return 1;
    std::vector<SourceFile> files;
    ResolveResult resolution;
    std::vector<LibraryDirectoryLock> linkLocks;
    if (!parseAndCheckProject(projectDir, *m, diags, files, true, &resolution, &linkLocks)) {
        diags.printAll();
        return 1;
    }

    CodegenOptions opts;
    opts.isLibrary = false;
    opts.isTestRunner = true;
    opts.moduleName = m->name;
    std::vector<const SourceFile*> ptrs;
    for (auto &f : files) ptrs.push_back(&f);
    Codegen cg(ptrs, diags, opts);
    std::string ir = cg.emitLLVM();
    if (diags.hasErrors()) { diags.printAll(); return 1; }
    if (!writeResolvedDependencies(projectDir.string(), resolution, diags)) { diags.printAll(); return 1; }

    fs::path buildDir = projectDir / m->build.outputDirectory;
    fs::path interDir = projectDir / m->build.intermediateDirectory;
    fs::create_directories(buildDir);
    fs::create_directories(interDir);
    fs::path irPath = interDir / (m->name + ".tests.ll");
    if (!writeFile(irPath, ir)) { std::cerr << "error E0612: Could not write test runner IR\n"; return 1; }

    fs::path runtimeC, runtimeH;
    if (!locateRuntime(runtimeC, runtimeH)) {
        std::cerr << "error E0606: Velo runtime not found. Set VELO_RUNTIME_C to runtime.c path.\n";
        return 1;
    }
    fs::path rtObj = interDir / "runtime.o";
    if (!compileRuntimeObject(runtimeC, runtimeH, rtObj)) { std::cerr << "error E0607: Failed to compile runtime\n"; return 1; }

    fs::path objPath = interDir / (m->name + ".tests.o");
    const char *optimization = m->build.optimization == "Release" ? "-O2" : "-O0";
    if (runProcess({"clang", "-c", optimization, irPath.string(), "-o", objPath.string()}) != 0) {
        std::cerr << "error E0613: Failed to compile test runner IR\n";
        return 1;
    }
    fs::path exePath = buildDir / (m->name + "Tests");
    if (!linkExecutable(objPath, rtObj, exePath, files)) {
        std::cerr << "error E0614: Failed to link test runner\n";
        return 1;
    }
    return runProcess({exePath.string()});
}

static int cmdFormat(const fs::path &projectDir, const std::vector<std::string> &args) {
    bool checkOnly = false;
    std::vector<std::string> files;
    for (size_t i=2;i<args.size();i++) {
        if (args[i] == "--check" && !checkOnly) checkOnly = true;
        else if (args[i].starts_with("-") || !files.empty()) {
            std::cerr << "error E0206: Usage: Velo Format [--check] [file]\n";
            return 2;
        }
        else files.push_back(args[i]);
    }
    std::vector<fs::path> targets;
    if (files.empty()) {
        for (auto &p : collectVeloFiles(projectDir/"Sources")) targets.push_back(p);
        for (auto &p : collectVeloFiles(projectDir/"Tests")) targets.push_back(p);
        if (fs::exists(projectDir/"Package.vl")) targets.push_back(projectDir/"Package.vl");
    } else {
        for (auto &f : files) targets.push_back(f);
    }
    bool anyChanged=false;
    for (auto &p : targets) {
        std::string src = readFile(p);
        if (src.empty() && !fs::exists(p)) { std::cerr << "error E0700: Cannot read '" << p.string() << "'\n"; return 1; }
        auto res = formatSource(src, p.string(), p.filename() == "Package.vl");
        if (!res.error.empty()) { std::cerr << res.error << "\n"; return 1; }
        if (res.changed) {
            anyChanged = true;
            if (checkOnly) {
                std::cout << "Would format: " << p.string() << "\n";
            } else {
                if (!writeFile(p, res.formatted)) {
                    std::cerr << "error E0701: Cannot write '" << p.string() << "'\n";
                    return 1;
                }
                std::cout << "Formatted: " << p.string() << "\n";
            }
        }
    }
    if (checkOnly && anyChanged) return 1;
    return 0;
}

static int cmdLint(const fs::path &projectDir) {
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (!m) { diags.printAll(); return 1; }
    std::vector<SourceFile> files;
    auto parseFiles = [&](const fs::path &path, DiagnosticEngine &diagnostics) {
        for (const auto &file : collectVeloFiles(path)) {
            DiagnosticEngine syntax;
            Lexer lexer(file.string(), readFile(file), syntax);
            auto tokens = lexer.lexAll();
            if (!syntax.hasErrors()) {
                Parser parser(std::move(tokens), syntax, file.string());
                auto parsed = parser.parseSourceFile();
                if (!syntax.hasErrors()) files.push_back(std::move(parsed));
            }
            for (const auto &d : syntax.all()) diagnostics.error(d.code, d.message, d.loc, d.suggestion);
        }
    };
    parseFiles(projectDir/"Sources", diags);
    if (m->tests.enabled) parseFiles(projectDir/m->tests.directory, diags);
    const size_t projectFiles = files.size();
    // Dependency syntax is handled by Check; here only exported types are needed.
    DiagnosticEngine dependencyDiags;
    auto resolution = resolveDependencies(*m, projectDir.string(), dependencyDiags, m->tests.enabled);
    for (const auto &dependency : resolution.deps) {
        if (!dependency.isLocal) continue;
        const auto root = fs::path(dependency.path);
        if (collectVeloFiles(root / "Sources").empty()) {
            const auto output = root / dependency.outputDirectory;
            LibraryDirectoryLock lock(output, false);
            if (lock) readCompiledModule(output / (dependency.name + ".vlm"),
                                         dependency, resolution, files, dependencyDiags);
        } else {
            parseFiles(root / "Sources", dependencyDiags);
        }
    }
    for (size_t i = 0; i < projectFiles; ++i) lintSourceFile(files[i], files, diags);
    diags.printAll();
    // return 1 if any warnings/errors
    for (auto &d : diags.all()) { if (d.level == DiagLevel::Warning || d.level == DiagLevel::Error) return 1; }
    std::cout << "Lint passed.\n";
    return 0;
}

static int cmdClean(const fs::path &projectDir) {
    std::error_code ec;
    fs::remove_all(projectDir/"Build", ec);
    fs::remove_all(projectDir/".Velo", ec);
    std::cout << "Cleaned.\n";
    return 0;
}

static int cmdInfo(const fs::path &projectDir) {
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (!m) { diags.printAll(); return 1; }
    std::cout << "Name: " << m->name << "\n";
    std::cout << "Version: " << m->version << "\n";
    std::cout << "Type: " << m->type << "\n";
    std::cout << "Platforms:";
    for (auto &p : m->platforms) std::cout << " " << p.name << "(" << p.version << ")";
    std::cout << "\n";
    return 0;
}

static int cmdDoctor() {
    auto has = [](const char *cmd){ std::string c = std::string("which ") + cmd + " >/dev/null 2>&1"; return std::system(c.c_str())==0; };
    std::cout << "Velo Doctor\n";
    std::cout << "clang: " << (has("clang")?"ok":"missing") << "\n";
    std::cout << "cc: " << (has("cc")?"ok":"missing") << "\n";
    std::cout << "ar: " << (has("ar")?"ok":"missing") << "\n";
    std::cout << "sha256sum: " << (has("sha256sum")?"ok":"missing") << "\n";
    return (has("clang") && has("cc") && has("ar") && has("sha256sum")) ? 0 : 1;
}

int main(int argc, char **argv) {
    std::vector<std::string> args;
    for (int i=0;i<argc;i++) args.push_back(argv[i]);
    if (args.size() < 2) { printUsage(); return 2; }
    std::string cmd = args[1];
    if (args.size() > 2 && cmd != "New" && cmd != "Format" &&
        !(cmd == "Run" && args[2] == "--")) {
        std::cerr << "error E0204: Unexpected argument '" << args[2] << "' for " << cmd << "\n";
        return 2;
    }
    fs::path cwd = fs::current_path();

    if (cmd == "Help" || cmd == "--help" || cmd == "-h") { printUsage(); return 0; }
    if (cmd == "Version" || cmd == "--version") { return cmdVersion(); }
    if (cmd == "Doctor") return cmdDoctor();
    if (cmd == "New") return cmdNew(args);

    // Set runtime path for dev tree
    if (!std::getenv("VELO_RUNTIME_C")) {
        fs::path exe = fs::canonical("/proc/self/exe");
        fs::path devRt = exe.parent_path().parent_path() / "Sources/Runtime/runtime.c";
        if (fs::exists(devRt)) {
            setenv("VELO_RUNTIME_C", devRt.string().c_str(), 0);
        }
    }

    if (cmd == "Check") return cmdCheck(cwd);
    if (cmd == "Build") return cmdBuild(cwd);
    if (cmd == "Run") {
        std::vector<std::string> progArgs;
        bool seenDash=false;
        for (size_t i=2;i<args.size();i++) { if (!seenDash && args[i]=="--") { seenDash=true; continue; } if (seenDash) progArgs.push_back(args[i]); }
        if (!seenDash && args.size() > 2) { std::cerr << "error E0204: Use 'Velo Run -- <args>' to pass program arguments\n"; return 2; }
        return cmdRun(cwd, progArgs);
    }
    if (cmd == "Test") return cmdTest(cwd);
    if (cmd == "Format") return cmdFormat(cwd, args);
    if (cmd == "Lint") return cmdLint(cwd);
    if (cmd == "Clean") return cmdClean(cwd);
    if (cmd == "Info") return cmdInfo(cwd);

    std::cerr << "error E0205: Unknown command '" << cmd << "'\n";
    printUsage();
    return 2;
}
