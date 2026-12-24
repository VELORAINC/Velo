#pragma once

#include "Compiler/ast.hpp"
#include "PackageTool/resolver.hpp"
#include <filesystem>

namespace velo {

inline constexpr char compilerVersion[] = "0.2";
inline constexpr char nativeTarget[] = "x86_64-pc-linux-gnu";

bool writeCompiledModule(const std::filesystem::path &artifact, const Manifest &manifest,
                         const ResolveResult &resolution, const std::vector<SourceFile> &files,
                         DiagnosticEngine &diagnostics);
bool readCompiledModule(const std::filesystem::path &artifact, const ResolvedDependency &dependency,
                        const ResolveResult &resolution, std::vector<SourceFile> &files,
                        DiagnosticEngine &diagnostics);

} // namespace velo
