#pragma once
#include "Compiler/diagnostic.hpp"
#include <string>
#include <vector>
#include <optional>

namespace velo {

struct ManifestDependency {
    std::string name;
    std::string version; // e.g. v1.0 or 0.1.0
    std::string path;    // for local deps
    bool isLocal = false;
    SourceLocation loc;
};

struct ManifestPlatform {
    std::string name; // Linux/XoraOS
    std::string version; // v1.0
};

struct ManifestBuild {
    std::string optimization = "Debug";
    std::string outputDirectory = "Build";
    std::string intermediateDirectory = "Build/Intermediate";
    std::string warnings = "All";
    bool treatWarningsAsErrors = false;
    bool hasOptimization=false, hasOutputDirectory=false, hasIntermediateDirectory=false, hasWarnings=false, hasTreatWarningsAsErrors=false;
};

struct ManifestTests {
    std::string directory = "Tests";
    bool enabled = true;
    bool hasDirectory=false, hasEnabled=false;
};

struct Manifest {
    std::string name;
    std::string description;
    std::string version;
    std::vector<std::string> authors;
    std::string entryPoint;
    std::string type; // Console/Library/Application/Component
    std::string architecture;
    std::string publicModule;
    std::vector<ManifestPlatform> platforms;
    std::vector<ManifestDependency> dependencies;
    std::vector<ManifestDependency> devDependencies;
    ManifestBuild build;
    ManifestTests tests;
    bool hasName=false, hasVersion=false, hasType=false, hasPlatforms=false;
    bool hasDescription=false, hasArchitecture=false, hasEntryPoint=false, hasPublicModule=false;
    bool hasAuthors=false, hasDependencies=false, hasDevDependencies=false, hasBuild=false, hasTests=false;
    std::string path;
};

class ManifestParser {
public:
    ManifestParser(std::string source, std::string path, DiagnosticEngine &diags);
    std::optional<Manifest> parse();
private:
    std::string src_; std::string path_; DiagnosticEngine &diags_;
    size_t pos_=0; size_t line_=1; size_t col_=1;
    char peek(size_t o=0) const;
    char get();
    bool eof() const;
    void skipWsComments();
    bool matchChar(char c);
    void expectChar(char c, const std::string &msg);
    std::string parseIdent();
    std::string parseString();
    int64_t parseInt();
    bool parseBool();
    std::string parseVersionRef();
    SourceLocation loc() const;
};

bool validateManifest(const Manifest &m, DiagnosticEngine &diags);

} // namespace velo
