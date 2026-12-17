#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "Basic/Diagnostic.h"
#include "Basic/SourceManager.h"
#include "Lex/Lexer.h"
#include "TestHarness.h"

using namespace velo;

namespace {

struct LexFixture {
  SourceManager sourceManager;
  std::unique_ptr<DiagnosticEngine> diagnostics;
  SourceFile* file = nullptr;

  explicit LexFixture(std::string source) {
    file = &sourceManager.addFile("test.vl", std::move(source));
    diagnostics = std::make_unique<DiagnosticEngine>(sourceManager);
  }

  std::vector<Token> lex() {
    Lexer lexer(*file, *diagnostics);
    return lexer.tokenize();
  }

  int errorCount() const {
    int count = 0;
    for (const auto& diagnostic : diagnostics->diagnostics()) {
      if (diagnostic.severity == Severity::Error) {
        ++count;
      }
    }
    return count;
  }
};

}  // namespace

VELO_TEST(LexerKeywords) {
  const std::vector<std::pair<std::string, TokenKind>> cases = {
      {"module", TokenKind::KwModule},   {"import", TokenKind::KwImport},
      {"pub", TokenKind::KwPub},         {"private", TokenKind::KwPrivate},
      {"internal", TokenKind::KwInternal}, {"trait", TokenKind::KwTrait},
      {"struct", TokenKind::KwStruct},   {"enum", TokenKind::KwEnum},
      {"class", TokenKind::KwClass},     {"extend", TokenKind::KwExtend},
      {"fn", TokenKind::KwFn},           {"init", TokenKind::KwInit},
      {"deinit", TokenKind::KwDeinit},   {"var", TokenKind::KwVar},
      {"const", TokenKind::KwConst},     {"return", TokenKind::KwReturn},
      {"if", TokenKind::KwIf},           {"else", TokenKind::KwElse},
      {"while", TokenKind::KwWhile},     {"for", TokenKind::KwFor},
      {"in", TokenKind::KwIn},           {"match", TokenKind::KwMatch},
      {"break", TokenKind::KwBreak},     {"continue", TokenKind::KwContinue},
      {"self", TokenKind::KwSelf},       {"nil", TokenKind::KwNil},
      {"true", TokenKind::KwTrue},       {"false", TokenKind::KwFalse},
      {"override", TokenKind::KwOverride}, {"mut", TokenKind::KwMut},
  };

  for (const auto& [text, kind] : cases) {
    LexFixture fixture(text);
    const auto tokens = fixture.lex();
    CHECK_EQ(tokens.size(), std::size_t(2));
    CHECK_EQ(static_cast<int>(tokens[0].kind), static_cast<int>(kind));
    CHECK_EQ(tokens[0].lexeme, text);
    CHECK_EQ(fixture.errorCount(), 0);
  }
}

VELO_TEST(LexerIdentifiersAndKeywordsAreDistinct) {
  LexFixture fixture("module_name fn1 _private Pub MODULE");
  const auto tokens = fixture.lex();
  CHECK_EQ(tokens.size(), std::size_t(6));
  for (std::size_t i = 0; i < 5; ++i) {
    CHECK_EQ(static_cast<int>(tokens[i].kind),
             static_cast<int>(TokenKind::Identifier));
  }
  CHECK_EQ(static_cast<int>(tokens[5].kind), static_cast<int>(TokenKind::Eof));
}

VELO_TEST(LexerPunctuationAndOperators) {
  const std::vector<std::pair<std::string, TokenKind>> cases = {
      {"(", TokenKind::LParen},       {")", TokenKind::RParen},
      {"{", TokenKind::LBrace},       {"}", TokenKind::RBrace},
      {"[", TokenKind::LBracket},     {"]", TokenKind::RBracket},
      {",", TokenKind::Comma},        {";", TokenKind::Semicolon},
      {":", TokenKind::Colon},        {".", TokenKind::Dot},
      {"->", TokenKind::Arrow},       {"=>", TokenKind::FatArrow},
      {"?", TokenKind::Question},     {"+", TokenKind::Plus},
      {"-", TokenKind::Minus},        {"*", TokenKind::Star},
      {"/", TokenKind::Slash},        {"%", TokenKind::Percent},
      {"=", TokenKind::Equal},        {"==", TokenKind::EqualEqual},
      {"!", TokenKind::Bang},         {"!=", TokenKind::BangEqual},
      {"<", TokenKind::Less},         {">", TokenKind::Greater},
      {"<=", TokenKind::LessEqual},   {">=", TokenKind::GreaterEqual},
      {"&&", TokenKind::AmpAmp},      {"||", TokenKind::PipePipe},
      {"??", TokenKind::QuestionQuestion},
      {"..<", TokenKind::DotDotLess}, {"...", TokenKind::DotDotDot},
  };

  for (const auto& [text, kind] : cases) {
    LexFixture fixture(text);
    const auto tokens = fixture.lex();
    CHECK_EQ(tokens.size(), std::size_t(2));
    CHECK_EQ(static_cast<int>(tokens[0].kind), static_cast<int>(kind));
    CHECK_EQ(fixture.errorCount(), 0);
  }
}

VELO_TEST(LexerIntegerLiterals) {
  const std::vector<std::string> cases = {"0",     "42",   "1_000_000",
                                          "0xFF",  "0X1a_2b", "0b1010",
                                          "0B11_00", "0o77", "0O10"};
  for (const auto& text : cases) {
    LexFixture fixture(text);
    const auto tokens = fixture.lex();
    CHECK_EQ(tokens.size(), std::size_t(2));
    CHECK_EQ(static_cast<int>(tokens[0].kind),
             static_cast<int>(TokenKind::IntegerLiteral));
    CHECK_EQ(fixture.errorCount(), 0);
  }
}

VELO_TEST(LexerFloatLiterals) {
  const std::vector<std::string> cases = {"3.14", "0.5",    "1e10",
                                          "2.5e-3", "1E+2", "1_000.25"};
  for (const auto& text : cases) {
    LexFixture fixture(text);
    const auto tokens = fixture.lex();
    CHECK_EQ(tokens.size(), std::size_t(2));
    CHECK_EQ(static_cast<int>(tokens[0].kind),
             static_cast<int>(TokenKind::FloatLiteral));
    CHECK_EQ(fixture.errorCount(), 0);
  }
}

VELO_TEST(LexerStringLiterals) {
  const std::vector<std::string> cases = {
      "\"hello\"", "\"Hi, {name}\"", "\"a\\\"b\"", "\"line\\nbreak\"",
      "\"\"\"multi\nline\"\"\""};
  for (const auto& text : cases) {
    LexFixture fixture(text);
    const auto tokens = fixture.lex();
    CHECK_EQ(tokens.size(), std::size_t(2));
    CHECK_EQ(static_cast<int>(tokens[0].kind),
             static_cast<int>(TokenKind::StringLiteral));
    CHECK_EQ(fixture.errorCount(), 0);
  }
}

VELO_TEST(LexerCharLiterals) {
  const std::vector<std::string> cases = {"'a'", "'\\n'", "'\\''", "'\\0'"};
  for (const auto& text : cases) {
    LexFixture fixture(text);
    const auto tokens = fixture.lex();
    CHECK_EQ(tokens.size(), std::size_t(2));
    CHECK_EQ(static_cast<int>(tokens[0].kind),
             static_cast<int>(TokenKind::CharLiteral));
    CHECK_EQ(fixture.errorCount(), 0);
  }
}

VELO_TEST(LexerCommentsAndTrivia) {
  LexFixture fixture(
      "// leading\n"
      "module /* block /* nested */ comment */ Hello;\n"
      "   \t\n"
      "// trailing");
  const auto tokens = fixture.lex();
  CHECK_EQ(tokens.size(), std::size_t(4));
  CHECK_EQ(static_cast<int>(tokens[0].kind), static_cast<int>(TokenKind::KwModule));
  CHECK_EQ(static_cast<int>(tokens[1].kind), static_cast<int>(TokenKind::Identifier));
  CHECK_EQ(static_cast<int>(tokens[2].kind), static_cast<int>(TokenKind::Semicolon));
  CHECK_EQ(fixture.errorCount(), 0);
}

VELO_TEST(LexerTracksLineAndColumn) {
  LexFixture fixture("module Hello;\n\n  fn main() {}");
  const auto tokens = fixture.lex();
  CHECK_EQ(static_cast<int>(tokens[3].kind), static_cast<int>(TokenKind::KwFn));
  CHECK_EQ(tokens[3].span.begin.line, std::uint32_t(3));
  CHECK_EQ(tokens[3].span.begin.column, std::uint32_t(3));
}

VELO_TEST(LexerReportsUnterminatedString) {
  LexFixture fixture("\"abc");
  fixture.lex();
  CHECK_EQ(fixture.errorCount(), 1);
  CHECK_EQ(fixture.diagnostics->diagnostics()[0].code, std::string("V0001"));
}

VELO_TEST(LexerReportsUnterminatedBlockComment) {
  LexFixture fixture("/* never closed");
  fixture.lex();
  CHECK_EQ(fixture.errorCount(), 1);
  CHECK_EQ(fixture.diagnostics->diagnostics()[0].code, std::string("V0002"));
}

VELO_TEST(LexerReportsUnexpectedCharacter) {
  LexFixture fixture("module @Hello;");
  fixture.lex();
  CHECK_EQ(fixture.errorCount(), 1);
  CHECK_EQ(fixture.diagnostics->diagnostics()[0].code, std::string("V0003"));
}

VELO_TEST(LexerReportsMalformedNumber) {
  const std::vector<std::string> cases = {"0x", "0b", "0o", "1e"};
  for (const auto& text : cases) {
    LexFixture fixture(text);
    fixture.lex();
    CHECK_EQ(fixture.errorCount(), 1);
    CHECK_EQ(fixture.diagnostics->diagnostics()[0].code, std::string("V0004"));
  }
}

VELO_TEST(LexerReportsUnterminatedChar) {
  LexFixture fixture("'a");
  fixture.lex();
  CHECK_EQ(fixture.errorCount(), 1);
  CHECK_EQ(fixture.diagnostics->diagnostics()[0].code, std::string("V0006"));
}
