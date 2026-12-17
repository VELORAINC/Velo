#include "Driver/Driver.h"

#include <filesystem>
#include <memory>
#include <ostream>
#include <string>

#include "Basic/Diagnostic.h"
#include "Basic/SourceManager.h"
#include "Lex/Lexer.h"
#include "Parse/Parser.h"

namespace velo {
namespace {

void collectSources(const std::string& input,
                    std::vector<std::string>& sources) {
  std::error_code error;
  if (std::filesystem::is_directory(input, error)) {
    for (const auto& entry :
         std::filesystem::recursive_directory_iterator(input, error)) {
      if (!entry.is_regular_file()) {
        continue;
      }
      if (entry.path().extension() == ".vl") {
        sources.push_back(entry.path().string());
      }
    }
    return;
  }
  sources.push_back(input);
}

}  // namespace

int runCheck(const CheckOptions& options, std::ostream& out, std::ostream& err) {
  if (options.inputs.empty()) {
    err << "velo: error: no input files\n";
    return 2;
  }

  std::vector<std::string> sources;
  for (const auto& input : options.inputs) {
    collectSources(input, sources);
  }

  if (sources.empty()) {
    err << "velo: error: no .vl files found\n";
    return 2;
  }

  SourceManager sourceManager;
  DiagnosticEngine diagnostics(sourceManager);

  for (const auto& path : sources) {
    std::string error;
    std::optional<std::string> contents = sourceManager.loadFile(path, error);
    if (!contents) {
      err << "velo: error: " << path << ": " << error << "\n";
      continue;
    }

    SourceFile& file = sourceManager.addFile(path, std::move(*contents));
    Lexer lexer(file, diagnostics);
    std::vector<Token> tokens = lexer.tokenize();
    Parser parser(std::move(tokens), file, diagnostics);
    parser.parseTranslationUnit();
  }

  if (options.format == DiagnosticsFormat::JSON) {
    diagnostics.printJSON(out);
  } else {
    diagnostics.printHuman(out);
  }

  return diagnostics.hasErrors() ? 1 : 0;
}

}  // namespace velo
