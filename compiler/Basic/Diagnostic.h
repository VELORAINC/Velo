#pragma once

#include <iosfwd>
#include <string>
#include <vector>

#include "Basic/SourceManager.h"

namespace velo {

enum class Severity { Error, Warning, Note };

struct Diagnostic {
  std::string code;
  Severity severity = Severity::Error;
  std::string message;
  const SourceFile* file = nullptr;
  Span span;
};

class DiagnosticEngine {
 public:
  explicit DiagnosticEngine(const SourceManager& sourceManager)
      : sourceManager_(sourceManager) {}

  void report(Diagnostic diagnostic);
  bool hasErrors() const;

  const std::vector<Diagnostic>& diagnostics() const { return diagnostics_; }

  void printHuman(std::ostream& out) const;
  void printJSON(std::ostream& out) const;

 private:
  const SourceManager& sourceManager_;
  std::vector<Diagnostic> diagnostics_;
};

const char* severityName(Severity severity);

}  // namespace velo
