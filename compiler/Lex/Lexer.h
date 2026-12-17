#pragma once

#include <vector>

#include "Basic/Diagnostic.h"
#include "Basic/SourceManager.h"
#include "Lex/Token.h"

namespace velo {

class Lexer {
 public:
  Lexer(SourceFile& file, DiagnosticEngine& diagnostics);

  std::vector<Token> tokenize();

 private:
  char peek(std::size_t offset = 0) const;
  bool atEnd() const;
  char advance();
  void skipTrivia();

  Token makeToken(TokenKind kind, Position start);
  void error(std::string code, std::string message, Position start);

  void lexIdentifier(std::vector<Token>& tokens, Position start);
  void lexNumber(std::vector<Token>& tokens, Position start);
  void lexString(std::vector<Token>& tokens, Position start);
  void lexChar(std::vector<Token>& tokens, Position start);

  SourceFile& file_;
  DiagnosticEngine& diagnostics_;
  std::size_t index_ = 0;
  std::uint32_t line_ = 1;
  std::uint32_t column_ = 1;
};

}  // namespace velo
