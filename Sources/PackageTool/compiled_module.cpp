#include "PackageTool/compiled_module.hpp"
#include <algorithm>
#include <cerrno>
#include <cstdint>
#include <fcntl.h>
#include <fstream>
#include <spawn.h>
#include <stdexcept>
#include <sys/file.h>
#include <sys/wait.h>
#include <type_traits>
#include <unistd.h>
#include <utility>

extern char **environ;

namespace velo {
namespace {

constexpr char magic[] = "VELOMOD\n";
constexpr size_t formatVersion = 5; // protocol requirements, conformances and generic constraints
// The 0.4.1 build driver changes do not alter the 0.4 module or runtime contract.
constexpr char moduleCompilerVersion[] = "0.4";
constexpr size_t maxItems = 1'000'000;
constexpr size_t maxString = 16'000'000;

using DependencyIdentity = std::vector<std::string>;
struct Header {
    size_t format = formatVersion;
    std::string compiler = moduleCompilerVersion;
    std::string target = nativeTarget;
    std::string package;
    std::string version;
    std::string publicModule;
    std::vector<DependencyIdentity> dependencies;
    std::string archiveDigest;
};

struct IncompatibleModule : std::runtime_error {
    using std::runtime_error::runtime_error;
};

std::string archiveSHA256(const std::filesystem::path &archive) {
    // Give the established SHA-256 tool the archive on stdin so names containing
    // spaces, newlines or leading dashes cannot affect the output format.
    int output[2];
    if (pipe2(output, O_CLOEXEC) != 0) throw std::runtime_error("could not open SHA-256 output pipe");
    posix_spawn_file_actions_t actions;
    int result = posix_spawn_file_actions_init(&actions);
    if (result == 0) {
        result = posix_spawn_file_actions_addopen(&actions, STDIN_FILENO, archive.c_str(), O_RDONLY, 0);
        if (result == 0) result = posix_spawn_file_actions_adddup2(&actions, output[1], STDOUT_FILENO);
    } else {
        close(output[0]);
        close(output[1]);
        throw std::runtime_error("could not initialize SHA-256 process");
    }
    pid_t child;
    char command[] = "sha256sum";
    char *argv[] = {command, nullptr};
    if (result == 0) result = posix_spawnp(&child, command, &actions, nullptr, argv, environ);
    posix_spawn_file_actions_destroy(&actions);
    close(output[1]);
    if (result != 0) {
        close(output[0]);
        throw std::runtime_error("could not run sha256sum on '" + archive.string() + "'");
    }
    std::string line;
    char buffer[128];
    for (;;) {
        ssize_t bytes = read(output[0], buffer, sizeof(buffer));
        if (bytes == -1 && errno == EINTR) continue;
        if (bytes <= 0) break;
        if (line.size() <= sizeof(buffer)) line.append(buffer, static_cast<size_t>(bytes));
    }
    close(output[0]);
    int status;
    pid_t waited;
    do { waited = waitpid(child, &status, 0); } while (waited == -1 && errno == EINTR);
    constexpr size_t sha256HexLength = 64;
    if (waited == -1 || !WIFEXITED(status) || WEXITSTATUS(status) != 0 ||
        line.size() != sha256HexLength + 4 || line.substr(sha256HexLength) != "  -\n" ||
        line.find_first_not_of("0123456789abcdef") != sha256HexLength) {
        throw std::runtime_error("could not compute SHA-256 of '" + archive.string() + "'");
    }
    return line.substr(0, sha256HexLength);
}

std::vector<DependencyIdentity> identities(const ResolveResult &resolution) {
    std::vector<DependencyIdentity> entries;
    for (const auto &dep : resolution.deps) {
        entries.push_back({dep.name, dep.version, dep.isLocal ? "library" : "SDK"});
    }
    std::ranges::sort(entries);
    entries.erase(std::unique(entries.begin(), entries.end()), entries.end());
    return entries;
}

// The module format stores parsed declarations and executable bodies. Derived
// types and call targets are checked again when the consumer loads the module.
template<bool Reading> class Archive {
public:
    using Stream = std::conditional_t<Reading, std::istream, std::ostream>;
    explicit Archive(Stream &stream) : stream_(stream) {}
    void useLocationFile(std::string path) { locationFile_ = std::move(path); }

    template<class ...Fields> void fields(Fields &...members) { (value(members), ...); }

    template<class T> void value(T &node) {
        if (++depth_ > 512) throw std::runtime_error("module nesting limit exceeded");
        const auto &nodeView = node;
        using U = std::remove_cv_t<T>;
        if constexpr (std::is_same_v<U, bool> || std::is_same_v<U, size_t> || std::is_enum_v<U>) {
            size_t number = static_cast<size_t>(nodeView);
            integer(number);
            if constexpr (Reading) {
                if constexpr (std::is_same_v<U, bool>) {
                    if (number > 1) throw std::runtime_error("invalid Boolean field");
                } else if constexpr (std::is_same_v<U, MatchPattern::Kind>) {
                    if (number > static_cast<size_t>(MatchPattern::Kind::Variant)) throw std::runtime_error("invalid pattern");
                }
                node = static_cast<U>(number);
            }
        } else if constexpr (std::is_same_v<U, std::string>) {
            size_t count = node.size();
            integer(count);
            if (count > maxString) throw std::runtime_error("module string limit exceeded");
            if constexpr (Reading) {
                node.resize(count);
                stream_.read(node.data(), count);
            } else stream_.write(node.data(), count);
        } else if constexpr (requires { node.index(); std::variant_size<U>::value; }) {
            size_t index = node.index();
            integer(index);
            if constexpr (Reading) select(node, index);
            std::visit([&](auto &item) { value(item); }, node);
        } else if constexpr (requires { node.has_value(); }) {
            bool present = node.has_value();
            value(present);
            if constexpr (Reading) {
                if (present) node.emplace();
                else node.reset();
            }
            if (present) value(*node);
        } else if constexpr (requires { typename U::element_type; node.get(); }) {
            if constexpr (Reading) node.reset(new typename U::element_type{});
            if (!node) throw std::runtime_error("module AST is incomplete");
            value(*node);
        } else if constexpr (requires { node.size(); node.begin(); typename U::value_type; }) {
            size_t count = node.size();
            integer(count);
            if (count > maxItems) throw std::runtime_error("module collection limit exceeded");
            if constexpr (Reading) node.resize(count);
            for (auto &item : node) value(item);
        } else {
            record(node);
        }
        --depth_;
        if (!stream_) throw std::runtime_error("incomplete module data");
    }

private:
    Stream &stream_;
    unsigned depth_ = 0;
    std::string locationFile_;

    void integer(size_t &number) {
        if constexpr (Reading) {
            number = 0;
            for (unsigned shift = 0; shift < 64; shift += 8) {
                int byte = stream_.get();
                if (byte == std::char_traits<char>::eof()) throw std::runtime_error("incomplete module data");
                number |= static_cast<uint64_t>(byte) << shift;
            }
        } else {
            for (unsigned shift = 0; shift < 64; shift += 8) {
                stream_.put(static_cast<char>((static_cast<uint64_t>(number) >> shift) & 255));
            }
        }
    }

    template<size_t I = 0, class Variant> void select(Variant &node, size_t index) {
        if constexpr (I == std::variant_size_v<Variant>) throw std::runtime_error("unknown AST variant");
        else {
            if (index == I) node.template emplace<I>();
            else select<I + 1>(node, index);
        }
    }

    template<class T> void record(T &n) {
        using U = std::remove_cv_t<T>;
        if constexpr (std::is_same_v<U, Header>) fields(n.format, n.compiler, n.target, n.package, n.version, n.publicModule, n.dependencies, n.archiveDigest);
        else if constexpr (std::is_same_v<U, SourceFile>) fields(n.path, n.moduleName, n.moduleLoc, n.imports, n.functions, n.structs, n.enums, n.bindings, n.protocols);
        else if constexpr (std::is_same_v<U, SourceLocation>) {
            fields(n.file, n.line, n.column);
            if constexpr (Reading) n.file = locationFile_;
        }
        else if constexpr (std::is_same_v<U, TypeNode>) fields(n.name, n.args, n.loc);
        else if constexpr (std::is_same_v<U, ImportDecl>) fields(n.name, n.loc);
        else if constexpr (std::is_same_v<U, FunctionDecl>) fields(n.isExport, n.name, n.params, n.returnType, n.body, n.loc, n.typeParameters, n.constraints);
        else if constexpr (std::is_same_v<U, StructDecl>) fields(n.isExport, n.name, n.fields, n.loc, n.methods, n.typeParameters, n.conformances);
        else if constexpr (std::is_same_v<U, ProtocolRef>) fields(n.name, n.loc);
        else if constexpr (std::is_same_v<U, ProtocolConstraint>) fields(n.parameter, n.protocol);
        else if constexpr (std::is_same_v<U, MethodRequirement>) fields(n.name, n.params, n.returnType, n.loc);
        else if constexpr (std::is_same_v<U, ProtocolDecl>) fields(n.isExport, n.name, n.requirements, n.loc);
        else if constexpr (std::is_same_v<U, FieldDecl>) fields(n.isConst, n.name, n.type, n.loc);
        else if constexpr (std::is_same_v<U, EnumDecl>) fields(n.isExport, n.name, n.cases, n.loc);
        else if constexpr (std::is_same_v<U, EnumCase>) fields(n.name, n.parameters, n.loc);
        else if constexpr (std::is_same_v<U, Param>) fields(n.name, n.type, n.loc);
        else if constexpr (std::is_same_v<U, Block>) fields(n.statements, n.loc);
        else if constexpr (std::is_same_v<U, Stmt> || std::is_same_v<U, Expr>) fields(n.loc, n.node);
        else if constexpr (std::is_same_v<U, BindingStmt>) fields(n.isExport, n.isConst, n.name, n.type, n.init, n.loc);
        else if constexpr (std::is_same_v<U, ReturnStmt>) fields(n.value);
        else if constexpr (std::is_same_v<U, ExprStmt>) fields(n.expr, n.assignOp, n.rhs);
        else if constexpr (std::is_same_v<U, Pattern>) fields(n.kind, n.bindingName, n.loc);
        else if constexpr (std::is_same_v<U, IfBranch>) {
            fields(n.isLet);
            if (n.isLet) fields(n.pattern);
            fields(n.condition, n.block);
        }
        else if constexpr (std::is_same_v<U, IfStmt>) fields(n.ifBranch, n.elifs, n.elseBlock);
        else if constexpr (std::is_same_v<U, WhileStmt>) fields(n.condition, n.body);
        else if constexpr (std::is_same_v<U, ForStmt>) fields(n.varName, n.iterable, n.body, n.varLoc);
        else if constexpr (std::is_same_v<U, MatchStmt>) fields(n.value, n.arms);
        else if constexpr (std::is_same_v<U, MatchArm>) fields(n.pattern, n.body);
        else if constexpr (std::is_same_v<U, MatchPattern>) fields(n.kind, n.loc, n.qualifier, n.name, n.children);
        else if constexpr (std::is_same_v<U, ExprIntLit> || std::is_same_v<U, ExprFloatLit>) fields(n.text);
        else if constexpr (std::is_same_v<U, ExprStringLit>) fields(n.raw, n.value, n.parts, n.interpNames, n.interpPositions, n.hasInterp);
        else if constexpr (std::is_same_v<U, ExprCharLit> || std::is_same_v<U, ExprBoolLit>) fields(n.value);
        else if constexpr (std::is_same_v<U, ExprName>) fields(n.name);
        else if constexpr (std::is_same_v<U, ExprUnary>) fields(n.op, n.operand);
        else if constexpr (std::is_same_v<U, ExprBinary>) fields(n.op, n.left, n.right);
        else if constexpr (std::is_same_v<U, ExprCall>) fields(n.callee, n.args, n.typeArguments);
        else if constexpr (std::is_same_v<U, ExprIndex>) fields(n.object, n.index);
        else if constexpr (std::is_same_v<U, ExprMember>) fields(n.object, n.member);
        else if constexpr (std::is_same_v<U, FieldInit>) fields(n.name, n.value, n.loc);
        else if constexpr (std::is_same_v<U, ExprStructInit>) fields(n.name, n.fields, n.typeArguments);
        else if constexpr (std::is_same_v<U, ExprListLit> || std::is_same_v<U, ExprTuple>) fields(n.elements);
        else if constexpr (std::is_same_v<U, MapEntry>) fields(n.key, n.value);
        else if constexpr (std::is_same_v<U, ExprMapLit>) fields(n.entries);
        else if constexpr (std::is_same_v<U, ExprVariant>) fields(n.variant, n.value);
        else if constexpr (std::is_same_v<U, ExprGroup>) fields(n.inner);
        else static_assert(std::is_same_v<U, ExprNoneLit> || std::is_same_v<U, BreakStmt> || std::is_same_v<U, ContinueStmt>);
    }
};

} // namespace

LibraryDirectoryLock::LibraryDirectoryLock(const std::filesystem::path &directory, bool exclusive)
    : fd_(open(directory.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC)) {
    if (fd_ < 0) return;
    int result;
    do { result = flock(fd_, exclusive ? LOCK_EX : LOCK_SH); } while (result == -1 && errno == EINTR);
    if (result == -1) {
        close(fd_);
        fd_ = -1;
    }
}

LibraryDirectoryLock::~LibraryDirectoryLock() {
    if (fd_ >= 0) close(fd_);
}

LibraryDirectoryLock::LibraryDirectoryLock(LibraryDirectoryLock &&other) noexcept
    : fd_(std::exchange(other.fd_, -1)) {}

bool writeCompiledModule(const std::filesystem::path &artifact, const std::filesystem::path &nativeArchive,
                         const Manifest &manifest,
                         const ResolveResult &resolution, const std::vector<SourceFile> &files,
                         DiagnosticEngine &diagnostics) {
    try {
        auto digest = archiveSHA256(nativeArchive);
        std::ofstream output(artifact, std::ios::binary);
        output.write(magic, sizeof(magic) - 1);
        Archive<false> archive(output);
        Header header;
        header.package = manifest.name;
        header.version = manifest.version;
        header.publicModule = manifest.publicModule;
        header.dependencies = identities(resolution);
        header.archiveDigest = std::move(digest);
        auto count = static_cast<size_t>(std::ranges::count_if(files, [](const auto &file) { return !file.isDependency; }));
        archive.fields(header, count);
        for (const auto &file : files) if (!file.isDependency) archive.value(file);
        output.close();
        if (!output) throw std::runtime_error("could not finish writing data");
        return true;
    } catch (const std::exception &error) {
        diagnostics.error("E0620", "Could not write compiled module: " + std::string(error.what()),
                          {artifact.string(), 1, 1});
        return false;
    }
}

bool readCompiledModule(const std::filesystem::path &artifact, const ResolvedDependency &dependency,
                        const ResolveResult &resolution, std::vector<SourceFile> &files,
                        DiagnosticEngine &diagnostics) {
    try {
        std::ifstream input(artifact, std::ios::binary);
        char signature[sizeof(magic) - 1]{};
        input.read(signature, sizeof(signature));
        if (std::string(signature, sizeof(signature)) != magic) throw IncompatibleModule("unrecognized format");
        Archive<true> archive(input);
        Header header;
        archive.value(header.format);
        if (header.format != formatVersion) throw IncompatibleModule("unsupported format version");
        archive.fields(header.compiler, header.target, header.package, header.version,
                       header.publicModule, header.dependencies, header.archiveDigest);
        if (header.compiler != moduleCompilerVersion) throw IncompatibleModule("compiler version differs");
        if (header.target != nativeTarget) throw IncompatibleModule("target differs");
        if (header.package != dependency.name || header.version != dependency.version ||
            header.publicModule != dependency.publicModule) throw std::runtime_error("package identity differs");
        auto available = identities(resolution);
        for (const auto &required : header.dependencies) {
            if (std::ranges::find(available, required) == available.end()) throw std::runtime_error("resolved dependencies differ");
        }
        auto nativeArchive = artifact.parent_path() / ("lib" + dependency.name + ".a");
        if (!std::filesystem::is_regular_file(nativeArchive)) {
            diagnostics.error("E0622", "Compiled module requires native archive '" + nativeArchive.string() + "'",
                              {artifact.string(), 1, 1}, "Rebuild or recover both files from the same library build.");
            return false;
        }
        if (header.archiveDigest != archiveSHA256(nativeArchive)) {
            diagnostics.error("E0623", "Compiled module '" + artifact.string() + "' does not match native archive '" +
                              nativeArchive.string() + "'", {artifact.string(), 1, 1},
                              "Rebuild or recover both files from the same library build.");
            return false;
        }
        size_t count = 0;
        archive.value(count);
        if (count == 0 || count > maxItems) throw std::runtime_error("invalid module source count");
        std::vector<SourceFile> parsed(count);
        for (size_t i = 0; i < parsed.size(); ++i) {
            auto path = artifact.string() + "#" + std::to_string(i);
            archive.useLocationFile(path);
            archive.value(parsed[i]);
            parsed[i].path = std::move(path);
        }
        if (input.peek() != std::char_traits<char>::eof()) throw std::runtime_error("unexpected data after module");
        for (size_t i = 0; i < parsed.size(); ++i) {
            parsed[i].isDependency = true;
            files.push_back(std::move(parsed[i]));
        }
        return true;
    } catch (const IncompatibleModule &error) {
        diagnostics.error("E0409", "Incompatible compiled module: " + std::string(error.what()),
                          {artifact.string(), 1, 1},
                          "Rebuild the library for " + std::string(nativeTarget) + " with Velo " + compilerVersion +
                          " and use the resulting pair.");
        return false;
    } catch (const std::exception &error) {
        diagnostics.error("E0621", "Incompatible compiled module: " + std::string(error.what()),
                          {artifact.string(), 1, 1}, "Rebuild the library that produced this artifact and use the resulting pair.");
        return false;
    }
}

} // namespace velo
