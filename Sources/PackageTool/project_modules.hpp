#pragma once

#include "Compiler/ast.hpp"
#include "PackageTool/resolver.hpp"
#include <optional>

namespace velo {

// Resolve per-file imports and return source units in dependency order.
std::optional<std::vector<SourceFile *>> planProjectModules(const std::vector<SourceFile *> &files,
                                                           const Manifest &project,
                                                           const std::string &projectRoot,
                                                           const ResolveResult &resolution,
                                                           DiagnosticEngine &diagnostics);

} // namespace velo
