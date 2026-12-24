#include "Compiler/diagnostic.hpp"
#include <iostream>
#include <sstream>

namespace velo {

void DiagnosticEngine::error(const std::string &code, const std::string &message,
                             const SourceLocation &loc, const std::string &suggestion) {
    diags_.push_back({DiagLevel::Error, code, message, suggestion, loc});
}

void DiagnosticEngine::warning(const std::string &code, const std::string &message,
                               const SourceLocation &loc, const std::string &suggestion) {
    diags_.push_back({DiagLevel::Warning, code, message, suggestion, loc});
}

bool DiagnosticEngine::hasErrors() const {
    for (const auto &d : diags_) {
        if (d.level == DiagLevel::Error) return true;
    }
    return false;
}

std::string DiagnosticEngine::format(const Diagnostic &d) const {
    std::ostringstream out;
    std::string sev = d.level == DiagLevel::Error ? "error" : "warning";
    if (d.loc.valid()) {
        out << d.loc.file << ":" << d.loc.line << ":" << d.loc.column << ": ";
    }
    out << sev << " " << d.code << ": " << d.message;
    if (!d.suggestion.empty()) {
        out << "\n  suggestion: " << d.suggestion;
    }
    return out.str();
}

void DiagnosticEngine::printAll() const {
    for (const auto &d : diags_) {
        std::cerr << format(d) << "\n";
    }
}

} // namespace velo
