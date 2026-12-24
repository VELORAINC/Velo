#pragma once

#include "Compiler/ast.hpp"
#include "PackageTool/resolver.hpp"
#include <filesystem>

namespace velo {

inline constexpr char compilerVersion[] = "0.2.1";
inline constexpr char nativeTarget[] = "x86_64-pc-linux-gnu";

class LibraryDirectoryLock {
public:
    LibraryDirectoryLock(const std::filesystem::path &directory, bool exclusive);
    ~LibraryDirectoryLock();
    LibraryDirectoryLock(const LibraryDirectoryLock &) = delete;
    LibraryDirectoryLock(LibraryDirectoryLock &&other) noexcept;
    explicit operator bool() const { return fd_ >= 0; }

private:
    int fd_ = -1;
};

bool writeCompiledModule(const std::filesystem::path &artifact, const std::filesystem::path &nativeArchive,
                         const Manifest &manifest,
                         const ResolveResult &resolution, const std::vector<SourceFile> &files,
                         DiagnosticEngine &diagnostics);
bool readCompiledModule(const std::filesystem::path &artifact, const ResolvedDependency &dependency,
                        const ResolveResult &resolution, std::vector<SourceFile> &files,
                        DiagnosticEngine &diagnostics);

} // namespace velo
