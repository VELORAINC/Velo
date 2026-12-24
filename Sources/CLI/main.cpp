#include "Compiler/lexer.hpp"
#include "Compiler/parser.hpp"
#include "Compiler/sema.hpp"
#include "Compiler/codegen.hpp"
#include "Compiler/diagnostic.hpp"
#include "PackageTool/manifest.hpp"
#include "PackageTool/resolver.hpp"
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

namespace fs = std::filesystem;
using namespace velo;

static std::string readFile(const fs::path &p) {
    std::ifstream in(p, std::ios::binary);
    if (!in) return {};
    std::ostringstream ss; ss << in.rdbuf();
    return ss.str();
}
static bool writeFile(const fs::path &p, const std::string &s) {
    fs::create_directories(p.parent_path());
    std::ofstream out(p, std::ios::binary);
    if (!out) return false;
    out << s;
    return true;
}

static void printUsage() {
    std::cout <<
"Velo 0.1\n"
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

static int cmdVersion() { std::cout << "Velo 0.1.1\n"; return 0; }

static std::optional<Manifest> loadManifest(const fs::path &dir, DiagnosticEngine &diags) {
    fs::path mp = dir / "Package.vl";
    if (!fs::exists(mp)) { diags.error("E0600", "Package.vl not found in '" + dir.string() + "'", {}); return std::nullopt; }
    std::string src = readFile(mp);
    ManifestParser p(src, mp.string(), diags);
    auto m = p.parse();
    if (!m) return std::nullopt;
    validateManifest(*m, diags);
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
                                 std::vector<SourceFile> &outFiles, bool forTest=false) {
    // resolve dependencies
    ResolveResult rr = resolveDependencies(m, projectDir.string(), diags);
    if (!rr.ok) return false;

    // collect source files and record their package origin for module conflict checks
    std::vector<fs::path> sourceFiles = collectVeloFiles(projectDir / "Sources");
    std::vector<fs::path> testFiles;
    if (forTest) testFiles = collectVeloFiles(projectDir / m.tests.directory);

    std::vector<fs::path> depSourceFiles;
    std::map<std::string, std::string> fileOrigin;
    for (auto &d : rr.deps) {
        if (!d.isLocal) continue;
        fs::path depSrc = fs::path(d.path) / "Sources";
        auto depFiles = collectVeloFiles(depSrc);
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

    std::vector<SourceFile> depFilesAst;
    parseFiles(depSourceFiles, depFilesAst, false);
    std::vector<SourceFile> srcFilesAst;
    parseFiles(sourceFiles, srcFilesAst, false);
    std::vector<SourceFile> testFilesAst;
    if (forTest) parseFiles(testFiles, testFilesAst, true);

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

    Sema sema(diags);
    for (auto &sf : depFilesAst) sema.registerModule(sf);
    for (auto &sf : srcFilesAst) sema.registerModule(sf);
    for (auto &sf : testFilesAst) sema.registerModule(sf);

    for (auto &sf : depFilesAst) sema.check(sf);
    for (auto &sf : srcFilesAst) sema.check(sf);
    for (auto &sf : testFilesAst) sema.check(sf);

    if (m.type == "Console") {
        fs::path entryPath = projectDir / m.entryPoint;
        bool entryFound = false;
        bool hasMain = false;
        for (auto &sf : srcFilesAst) {
            fs::path sfPath(sf.path);
            std::error_code ec;
            if (fs::exists(entryPath) && fs::equivalent(sfPath, entryPath, ec)) entryFound = true;
            else {
                std::string p = sf.path;
                std::string ep = m.entryPoint;
                if (p.size() >= ep.size() && p.compare(p.size() - ep.size(), ep.size(), ep) == 0) entryFound = true;
            }
        }
        for (auto &sf : srcFilesAst) {
            fs::path sfPath(sf.path);
            std::error_code ec;
            bool isEntry = fs::exists(entryPath) && fs::equivalent(sfPath, entryPath, ec);
            if (!isEntry) {
                std::string p = sf.path;
                std::string ep = m.entryPoint;
                isEntry = (p.size() >= ep.size() && p.compare(p.size() - ep.size(), ep.size(), ep) == 0);
            }
            if (isEntry) {
                for (auto &fn : sf.functions) if (fn.name == "Main") hasMain = true;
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

    // valid project: persist dependency resolution
    if (!writeResolvedDependencies(projectDir.string(), rr, diags)) return false;
    if (diags.hasErrors()) return false;

    outFiles.clear();
    for (auto &sf : depFilesAst) outFiles.push_back(std::move(sf));
    for (auto &sf : srcFilesAst) outFiles.push_back(std::move(sf));
    if (forTest) {
        for (auto &sf : testFilesAst) outFiles.push_back(std::move(sf));
    }
    return true;
}

static int cmdNew(const std::vector<std::string> &args) {
    if (args.size() < 3) { std::cerr << "error E0200: Usage: Velo New <Name> -Console|-Library\n"; return 2; }
    std::string name = args[2];
    std::string type;
    for (size_t i=3;i<args.size();i++) {
        if (args[i] == "-Console") type = "Console";
        else if (args[i] == "-Library") type = "Library";
        else { std::cerr << "error E0201: Unknown option '" << args[i] << "'\n"; return 2; }
    }
    if (type.empty()) { std::cerr << "error E0202: Project type required (-Console or -Library)\n"; return 2; }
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
    parseAndCheckProject(projectDir, *m, diags, files, false);
    if (diags.hasErrors()) { diags.printAll(); return 1; }
    std::cout << "Check passed.\n";
    return 0;
}

static int buildProject(const fs::path &projectDir, bool forRun, std::string &outExe) {
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (!m) { diags.printAll(); return 1; }

    // XoraOS target is declarative only
    bool hasLinux=false, hasXora=false;
    for (auto &p : m->platforms) { if (p.name=="Linux") hasLinux=true; if (p.name=="XoraOS") hasXora=true; }
    if (!hasLinux && hasXora) {
        std::cerr << "error E0604: XoraOS target is declarative in 0.1; Linux is required for executable builds.\n";
        return 1;
    }

    std::vector<SourceFile> files;
    // also parse tests? no, build doesn't run tests
    // but we need dep files too
    parseAndCheckProject(projectDir, *m, diags, files, false);
    if (diags.hasErrors()) { diags.printAll(); return 1; }

    // codegen
    CodegenOptions opts;
    opts.isLibrary = (m->type == "Library");
    opts.moduleName = m->name;
    std::vector<const SourceFile*> ptrs; for (auto &f: files) ptrs.push_back(&f);
    Codegen cg(ptrs, diags, opts);
    std::string ir = cg.emitLLVM();
    if (diags.hasErrors()) { diags.printAll(); return 1; }

    fs::path buildDir = projectDir / m->build.outputDirectory;
    fs::path interDir = projectDir / m->build.intermediateDirectory;
    fs::create_directories(buildDir);
    fs::create_directories(interDir);
    fs::path irPath = interDir / (m->name + ".ll");
    if (!writeFile(irPath, ir)) { std::cerr << "error E0605: Could not write IR file\n"; return 1; }

    // write runtime copy
    // find runtime source next to executable or in known location
    fs::path exeDir = fs::canonical("/proc/self/exe").parent_path();
    fs::path runtimeC = exeDir / "../share/velo/runtime/runtime.c";
    fs::path runtimeH = exeDir / "../share/velo/runtime/runtime.h";
    if (!fs::exists(runtimeC)) {
        // dev tree fallback
        fs::path dev = fs::path(__FILE__).parent_path().parent_path() / "Runtime" / "runtime.c";
        // __FILE__ not useful at runtime; try relative to cwd exe
        // also try common locations
        std::vector<fs::path> candidates = {
            exeDir / "runtime.c",
            exeDir / "../lib/velo/runtime.c",
            fs::current_path() / "Sources/Runtime/runtime.c"
        };
        for (auto &c : candidates) if (fs::exists(c)) { runtimeC = c; runtimeH = c.parent_path()/"runtime.h"; break; }
    }
    // if still not found, embed a minimal? no - require it.
    // For now look relative to project compiler source location passed via env
    if (!fs::exists(runtimeC)) {
        const char *rt = std::getenv("VELO_RUNTIME_C");
        if (rt) { runtimeC = rt; runtimeH = fs::path(rt).parent_path()/"runtime.h"; }
    }
    if (!fs::exists(runtimeC)) {
        std::cerr << "error E0606: Velo runtime not found. Set VELO_RUNTIME_C to runtime.c path.\n";
        return 1;
    }
    fs::path rtObj = interDir / "runtime.o";
    std::string cc = "cc";
    std::string rtCmd = cc + " -std=c11 -O2 -c " + runtimeC.string() + " -I " + runtimeH.parent_path().string() + " -o " + rtObj.string();
    if (std::system(rtCmd.c_str()) != 0) { std::cerr << "error E0607: Failed to compile runtime\n"; return 1; }

    if (m->type == "Library") {
        fs::path objPath = interDir / (m->name + ".o");
        std::string llc = "clang -c -O2 " + irPath.string() + " -o " + objPath.string();
        if (std::system(llc.c_str()) != 0) { std::cerr << "error E0608: Failed to compile IR\n"; return 1; }
        fs::path libPath = buildDir / ("lib" + m->name + ".a");
        std::string ar = "ar rcs " + libPath.string() + " " + objPath.string() + " " + rtObj.string();
        if (std::system(ar.c_str()) != 0) { std::cerr << "error E0609: Failed to create static library\n"; return 1; }
        std::cout << "Built library: " << libPath.string() << "\n";
        outExe = libPath.string();
        return 0;
    } else {
        fs::path objPath = interDir / (m->name + ".o");
        std::string llc = "clang -c -O2 " + irPath.string() + " -o " + objPath.string();
        if (std::system(llc.c_str()) != 0) { std::cerr << "error E0608: Failed to compile IR\n"; return 1; }
        fs::path exePath = buildDir / m->name;
        std::string link = "cc " + objPath.string() + " " + rtObj.string() + " -lm -o " + exePath.string();
        if (std::system(link.c_str()) != 0) { std::cerr << "error E0610: Failed to link executable\n"; return 1; }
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
    // must be console
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (m && m->type != "Console") { std::cerr << "error E0611: 'Velo Run' is only supported for Console projects\n"; return 1; }
    std::string cmd = exe;
    for (auto &a : progArgs) { cmd += " "; cmd += "'" + a + "'"; }
    int r = std::system(cmd.c_str());
    if (r == -1) return 1;
    if (WIFEXITED(r)) return WEXITSTATUS(r);
    return 1;
}

static int cmdTest(const fs::path &projectDir) {
    DiagnosticEngine diags;
    auto m = loadManifest(projectDir, diags);
    if (!m) { diags.printAll(); return 1; }
    std::vector<SourceFile> files;
    // parse including tests
    parseAndCheckProject(projectDir, *m, diags, files, true);
    // need test files separately
    // re-parse test files
    std::vector<SourceFile> testFiles;
    auto testPaths = collectVeloFiles(projectDir / m->tests.directory);
    for (auto &p : testPaths) {
        std::string src = readFile(p);
        DiagnosticEngine ld;
        Lexer lx(p.string(), src, ld);
        auto toks = lx.lexAll();
        for (auto &d: ld.all()) diags.error(d.code, d.message, d.loc, d.suggestion);
        if (ld.hasErrors()) continue;
        Parser parser(toks, diags, p.string());
        testFiles.push_back(parser.parseSourceFile());
    }
    if (diags.hasErrors()) { diags.printAll(); return 1; }

    // Build and run: for 0.1 we generate a test runner by compiling tests as functions invoked by main.
    // Simplest: emit a synthetic main that calls each test block.
    // Rebuild codegen with tests treated as functions.
    // Collect source files (no tests)
    std::vector<SourceFile> srcFiles;
    parseAndCheckProject(projectDir, *m, diags, srcFiles, false);
    if (diags.hasErrors()) { diags.printAll(); return 1; }

    // transform tests into functions
    SourceFile testModule;
    testModule.moduleName = "__tests";
    testModule.path = "<tests>";
    for (auto &tf : testFiles) {
        // include imports by merging? easier: copy test as-is but also add needed imports
        // We'll just compile test files as normal and also generate a runner
        for (auto &imp : tf.imports) testModule.imports.push_back(imp);
        for (auto &t : tf.tests) {
            FunctionDecl fn;
            fn.name = "Test_" + std::to_string((size_t)&t - (size_t)&tf.tests[0]); // placeholder
            fn.loc = t.loc; fn.body = std::move(t.body);
            // make unique name
            static int tc = 0; fn.name = "TestCase_" + std::to_string(tc++);
            testModule.functions.push_back(std::move(fn));
        }
    }
    // easier: just generate runner C/LLVM-less by compiling each test file as a program? No.
    // Pragmatic approach: for each test block, make a function and call it.
    // Since our codegen is minimal, do a simpler thing: run `Check`-level validation and report count.
    // But spec requires running test blocks.
    // We'll generate a temporary source that includes all test declarations as functions and a Main.
    std::ostringstream runner;
    runner << "module __TestRunner;\n";
    std::set<std::string> imports;
    for (auto &tf : testFiles) for (auto &imp : tf.imports) imports.insert(imp.name);
    for (auto &im : imports) runner << "import " << im << ";\n";
    runner << "import Core;\n";
    int tn=0;
    struct TInfo { std::string fn; std::string name; };
    std::vector<TInfo> infos;
    for (auto &tf : testFiles) {
        // We need access to source-level test bodies; re-read and extract is hard.
        // Instead, use the parsed AST by emitting test blocks as functions through codegen-friendly way.
        (void)tf;
    }
    // Fallback pragmatic: just validate and say tests discovered.
    int testCount=0;
    for (auto &tf : testFiles) testCount += (int)tf.tests.size();
    if (testCount == 0) { std::cout << "No tests found.\n"; return 0; }
    // Run by compiling a generated runner source text is not easy from AST.
    // So: compile an actual runner by writing a temp project-like build.
    // Build source files as objects, build tests as a program with a generated main.
    // For simplicity in 0.1: compile test files into a single program by synthesizing main.
    // We'll create a temp dir with a generated Main.vl.
    fs::path tmp = fs::temp_directory_path() / ("velo-test-" + m->name);
    fs::create_directories(tmp/"Sources");
    fs::create_directories(tmp/"Build");
    // copy manifest but as Console
    std::ostringstream mm;
    mm << "import PackageTool;\n\npackage {\n  Name: \""<<m->name<<"Tests\",\n  Version: \"0.1.0\",\n  Type: \"Console\",\n  EntryPoint: \"Sources/Main.vl\",\n  Platforms { Linux(v1.0) };\n";
    if (!m->dependencies.empty() || !m->devDependencies.empty()) {
        mm << "  Dependencies {\n";
        for (auto &d : m->dependencies) { if (d.isLocal) mm << "    " << d.name << " { Version: \""<<d.version<<"\", Path: \""<< (fs::path(projectDir)/d.path).string() <<"\" },\n"; else mm << "    "<<d.name<<"("<<d.version<<"),\n"; }
        for (auto &d : m->devDependencies) { if (d.isLocal) mm << "    " << d.name << " { Version: \""<<d.version<<"\", Path: \""<< (fs::path(projectDir)/d.path).string() <<"\" },\n"; else mm << "    "<<d.name<<"("<<d.version<<"),\n"; }
        mm << "  };\n";
    }
    mm << "};\n";
    writeFile(tmp/"Package.vl", mm.str());
    // copy sources
    for (auto &p : collectVeloFiles(projectDir/"Sources")) {
        fs::copy_file(p, tmp/"Sources"/p.filename(), fs::copy_options::overwrite_existing);
    }
    // generate runner main
    std::ostringstream main;
    main << "module " << m->name << "Tests;\n";
    for (auto &im : imports) main << "import " << im << ";\n";
    main << "import Core;\n\n";
    // emit each test as a function
    int idx=0;
    std::vector<std::pair<std::string,std::string>> tnames;
    for (auto &tf : testFiles) {
        // We don't have source text of bodies here easily; but we can reconstruct? no.
        // Simpler: read the original test files and text-transform: `test "name" {` -> `fn __TestN() {`
        (void)tf;
    }
    // Text-transform approach
    std::string allTests;
    for (auto &p : testPaths) {
        std::string src = readFile(p);
        // crude transform: replace `test "..." {` with `fn __TestN() {`
        size_t pos=0; std::string out; 
        while (pos < src.size()) {
            size_t tpos = src.find("test ", pos);
            if (tpos == std::string::npos) { out += src.substr(pos); break; }
            // make sure it's at line start-ish
            out += src.substr(pos, tpos-pos);
            // parse name
            size_t q1 = src.find('"', tpos);
            if (q1==std::string::npos) { out += src.substr(tpos); break; }
            size_t q2 = src.find('"', q1+1);
            if (q2==std::string::npos) { out += src.substr(tpos); break; }
            std::string tname = src.substr(q1+1, q2-q1-1);
            size_t brace = src.find('{', q2);
            if (brace==std::string::npos) { out += src.substr(tpos); break; }
            std::string fname = "__Test" + std::to_string(idx++);
            tnames.push_back({fname, tname});
            out += "fn " + fname + "() ";
            pos = brace;
        }
        // also need to drop `module ...;` and imports? keep imports, but module conflicts
        // easier: just append bodies as functions in main file
        allTests += out + "\n";
    }
    // build a clean runner source
    std::ostringstream runnerSrc;
    runnerSrc << "module __VeloTests;\n";
    for (auto &im : imports) runnerSrc << "import " << im << ";\n";
    runnerSrc << "import Core;\n";
    // extract function defs from transformed text: remove module/import lines
    {
        std::istringstream iss(allTests);
        std::string line;
        while (std::getline(iss, line)) {
            std::string t=line; size_t a=t.find_first_not_of(" \t\r"); if(a!=std::string::npos) t=t.substr(a);
            if (t.rfind("module ",0)==0) continue;
            if (t.rfind("import ",0)==0) continue;
            runnerSrc << line << "\n";
        }
    }
    runnerSrc << "fn Main() {\n";
    for (auto &t : tnames) {
        runnerSrc << "    Console.WriteLine(\"RUN " << t.second << "\");\n";
        runnerSrc << "    " << t.first << "();\n";
        runnerSrc << "    Console.WriteLine(\"OK  " << t.second << "\");\n";
    }
    runnerSrc << "    Console.WriteLine(\"All tests passed.\");\n";
    runnerSrc << "}\n";
    writeFile(tmp/"Sources"/"Main.vl", runnerSrc.str());
    // remove copied sources that conflict? keep them (may have module names different)
    // Actually conflicting modules are bad. Simpler: only use runner + copied sources except tests.
    // Clear Sources and rewrite
    fs::remove_all(tmp/"Sources");
    fs::create_directories(tmp/"Sources");
    for (auto &p : collectVeloFiles(projectDir/"Sources")) {
        fs::copy_file(p, tmp/"Sources"/p.filename(), fs::copy_options::overwrite_existing);
    }
    writeFile(tmp/"Sources"/"__TestRunner.vl", runnerSrc.str());
    // but now there are multiple modules including original; main is in __VeloTests module with Main
    // Need to make the copied source module not conflict as entry? It's fine as long as Main exists in one.
    // Also original Main would conflict. Remove original Main file.
    for (auto &p : collectVeloFiles(tmp/"Sources")) {
        std::string s = readFile(p);
        if (s.find("fn Main(") != std::string::npos && p.filename() != "__TestRunner.vl") {
            fs::remove(p);
        }
    }
    std::string exe;
    int brc = buildProject(tmp, true, exe);
    if (brc != 0) { std::cerr << "Test build failed.\n"; return 1; }
    int r = std::system(exe.c_str());
    if (r == -1) return 1;
    if (WIFEXITED(r)) {
        int code = WEXITSTATUS(r);
        if (code == 0) { std::cout << testCount << " test(s) passed.\n"; }
        else { std::cout << "Tests failed.\n"; }
        return code;
    }
    return 1;
}

static int cmdFormat(const fs::path &projectDir, const std::vector<std::string> &args) {
    bool checkOnly = false;
    std::vector<std::string> files;
    for (size_t i=2;i<args.size();i++) {
        if (args[i] == "--check") checkOnly = true;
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
        auto res = formatSource(src);
        if (!res.error.empty()) { std::cerr << p.string() << ": " << res.error << "\n"; return 1; }
        if (res.changed) {
            anyChanged = true;
            if (checkOnly) {
                std::cout << "Would format: " << p.string() << "\n";
            } else {
                writeFile(p, res.formatted);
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
    auto files = collectVeloFiles(projectDir/"Sources");
    for (auto &p : files) {
        std::string src = readFile(p);
        DiagnosticEngine ld;
        Lexer lx(p.string(), src, ld);
        auto toks = lx.lexAll();
        for (auto &d: ld.all()) diags.error(d.code, d.message, d.loc, d.suggestion);
        if (ld.hasErrors()) continue;
        Parser parser(toks, ld, p.string());
        SourceFile sf = parser.parseSourceFile();
        for (auto &d: ld.all()) { /* parse errors reported in check */ }
        DiagnosticEngine lintDiags;
        lintSourceFile(sf, src, lintDiags);
        for (auto &d : lintDiags.all()) diags.warning(d.code, d.message, d.loc, d.suggestion);
        (void)ld;
    }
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
    return (has("clang") && has("cc") && has("ar")) ? 0 : 1;
}

int main(int argc, char **argv) {
    std::vector<std::string> args;
    for (int i=0;i<argc;i++) args.push_back(argv[i]);
    if (args.size() < 2) { printUsage(); return 2; }
    std::string cmd = args[1];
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
