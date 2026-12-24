#pragma once
#include "Compiler/diagnostic.hpp"
#include "Compiler/ast.hpp"
#include <vector>
#include <string>
namespace velo {
void lintSourceFile(const SourceFile &sf, const std::string &source, DiagnosticEngine &diags);
}
