#include "Basic/Diagnostic.h"

#include <ostream>
#include <sstream>

namespace velo {
namespace {

std::string escapeJSON(const std::string& text) {
  std::string result;
  result.reserve(text.size() + 8);
  for (char c : text) {
    switch (c) {
      case '"':
        result += "\\\"";
        break;
      case '\\':
        result += "\\\\";
        break;
      case '\n':
        result += "\\n";
        break;
      case '\r':
        result += "\\r";
        break;
      case '\t':
        result += "\\t";
        break;
      default:
        result += c;
        break;
    }
  }
  return result;
}

}  // namespace

const char* severityName(Severity severity) {
  switch (severity) {
    case Severity::Error:
      return "error";
    case Severity::Warning:
      return "warning";
    case Severity::Note:
      return "note";
  }
  return "error";
}

void DiagnosticEngine::report(Diagnostic diagnostic) {
  diagnostics_.push_back(std::move(diagnostic));
}

bool DiagnosticEngine::hasErrors() const {
  for (const auto& diagnostic : diagnostics_) {
    if (diagnostic.severity == Severity::Error) {
      return true;
    }
  }
  return false;
}

void DiagnosticEngine::printHuman(std::ostream& out) const {
  for (const auto& diagnostic : diagnostics_) {
    const std::string path =
        diagnostic.file != nullptr ? diagnostic.file->path() : std::string("<input>");
    out << path << ":" << diagnostic.span.begin.line << ":"
        << diagnostic.span.begin.column << ": "
        << severityName(diagnostic.severity) << "[" << diagnostic.code
        << "]: " << diagnostic.message << "\n";

    if (diagnostic.file == nullptr) {
      continue;
    }

    const std::string_view line =
        diagnostic.file->line(diagnostic.span.begin.line);
    out << "  " << line << "\n  ";
    const std::uint32_t column =
        diagnostic.span.begin.column > 0 ? diagnostic.span.begin.column : 1;
    for (std::uint32_t i = 1; i < column; ++i) {
      out << (i - 1 < line.size() && line[i - 1] == '\t' ? '\t' : ' ');
    }
    out << "^\n";
  }
}

void DiagnosticEngine::printJSON(std::ostream& out) const {
  out << "{\"diagnostics\":[";
  bool first = true;
  for (const auto& diagnostic : diagnostics_) {
    if (!first) {
      out << ",";
    }
    first = false;
    const std::string path =
        diagnostic.file != nullptr ? diagnostic.file->path() : std::string("<input>");
    out << "{\"code\":\"" << escapeJSON(diagnostic.code)
        << "\",\"severity\":\"" << severityName(diagnostic.severity)
        << "\",\"message\":\"" << escapeJSON(diagnostic.message)
        << "\",\"file\":\"" << escapeJSON(path) << "\",\"line\":"
        << diagnostic.span.begin.line << ",\"column\":"
        << diagnostic.span.begin.column << "}";
  }
  out << "]}\n";
}

}  // namespace velo
