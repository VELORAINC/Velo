#pragma once

#include "Compiler/ast.hpp"

namespace velo {

struct GlobalInitializer {
    const SourceFile *file;
    const BindingStmt *binding;
};

// Files are already in route order and belong to one module. The returned
// order is stable for independent bindings and preserves module boundaries.
std::vector<GlobalInitializer> orderGlobalInitializers(const std::vector<const SourceFile *> &files,
                                                        DiagnosticEngine &diags);

} // namespace velo
