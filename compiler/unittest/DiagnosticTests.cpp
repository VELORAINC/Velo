#include <memory>
#include <sstream>
#include <string>

#include "Basic/Diagnostic.h"
#include "Basic/SourceManager.h"
#include "Lex/Lexer.h"
#include "Parse/Parser.h"
#include "TestHarness.h"

using namespace velo;

namespace {

struct DiagnosticFixture {
  SourceManager sourceManager;
  std::unique_ptr<DiagnosticEngine> diagnostics;
  SourceFile* file = nullptr;

  explicit DiagnosticFixture(std::string source) {
    file = &sourceManager.addFile("sample.vl", std::move(source));
    diagnostics = std::make_unique<DiagnosticEngine>(sourceManager);
  }

  void check() {
    Lexer lexer(*file, *diagnostics);
    Parser parser(lexer.tokenize(), *file, *diagnostics);
    parser.parseTranslationUnit();
  }
};

}  // namespace

VELO_TEST(DiagnosticHumanOutputFormat) {
  DiagnosticFixture fixture("42;\n");
  fixture.check();
  std::ostringstream out;
  fixture.diagnostics->printHuman(out);
  const std::string text = out.str();
  CHECK(text.find("sample.vl:1:") != std::string::npos);
  CHECK(text.find("error[V") != std::string::npos);
  CHECK(text.find("^") != std::string::npos);
}

VELO_TEST(DiagnosticJSONOutputFormat) {
  DiagnosticFixture fixture("42;\n");
  fixture.check();
  std::ostringstream out;
  fixture.diagnostics->printJSON(out);
  const std::string text = out.str();
  CHECK(text.rfind("{\"diagnostics\":[", 0) == 0);
  CHECK(text.find("\"code\":\"V") != std::string::npos);
  CHECK(text.find("\"severity\":\"error\"") != std::string::npos);
  CHECK(text.find("\"line\":1") != std::string::npos);
}

VELO_TEST(DiagnosticSeverityNames) {
  CHECK_EQ(std::string(severityName(Severity::Error)), std::string("error"));
  CHECK_EQ(std::string(severityName(Severity::Warning)), std::string("warning"));
  CHECK_EQ(std::string(severityName(Severity::Note)), std::string("note"));
}

VELO_TEST(DiagnosticHasErrorsReflectsState) {
  DiagnosticFixture fixture("module Hello;\n");
  fixture.check();
  CHECK(!fixture.diagnostics->hasErrors());

  DiagnosticFixture broken("module\n");
  broken.check();
  CHECK(broken.diagnostics->hasErrors());
}
