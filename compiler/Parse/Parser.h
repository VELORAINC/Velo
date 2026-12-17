#pragma once

#include <memory>
#include <string>
#include <vector>

#include "Basic/Diagnostic.h"
#include "Basic/SourceManager.h"
#include "Lex/Token.h"
#include "Parse/AST.h"

namespace velo {

class Parser {
 public:
  Parser(std::vector<Token> tokens, SourceFile& file, DiagnosticEngine& diagnostics);

  std::unique_ptr<TranslationUnit> parseTranslationUnit();

 private:
  const Token& peek(std::size_t offset = 0) const;
  const Token& previous() const;
  bool check(TokenKind kind) const;
  bool match(TokenKind kind);
  Token advance();

  Token expect(TokenKind kind, const std::string& code,
               const std::string& message);
  void error(const std::string& code, const std::string& message,
             const Span& span);
  void synchronize();

  Visibility parseVisibility();
  std::vector<TypeParam> parseTypeParameters();
  TypeExprPtr parseType();
  TypeExprPtr parsePrimaryType();
  std::vector<Param> parseParameters();
  std::vector<TypeExprPtr> parseTypeList();

  DeclPtr parseDeclaration();
  DeclPtr parseFunction(Visibility visibility, bool isMutating, bool isOverride);
  DeclPtr parseInitializer(Visibility visibility);
  DeclPtr parseDeinitializer(Visibility visibility);
  DeclPtr parseStruct(Visibility visibility);
  DeclPtr parseClass(Visibility visibility);
  DeclPtr parseEnum(Visibility visibility);
  DeclPtr parseTrait(Visibility visibility);
  DeclPtr parseExtension(Visibility visibility);
  DeclPtr parseVariableDeclaration(Visibility visibility);
  std::vector<DeclPtr> parseMembers();

  StmtPtr parseStatement();
  StmtPtr parseBlock();
  StmtPtr parseVariableStatement();
  StmtPtr parseIfStatement();
  StmtPtr parseWhileStatement();
  StmtPtr parseForStatement();
  StmtPtr parseMatchStatement();
  StmtPtr parseReturnStatement();

  ExprPtr parseExpression();
  ExprPtr parseAssignment();
  ExprPtr parseCoalescing();
  ExprPtr parseLogicalOr();
  ExprPtr parseLogicalAnd();
  ExprPtr parseEquality();
  ExprPtr parseComparison();
  ExprPtr parseRange();
  ExprPtr parseAdditive();
  ExprPtr parseMultiplicative();
  ExprPtr parseUnary();
  ExprPtr parsePostfix();
  ExprPtr parsePrimary();
  ExprPtr parseClosure();

  TypeExprPtr makeType(TypeExpr::Kind kind, const Span& span);

  std::vector<Token> tokens_;
  std::size_t index_ = 0;
  SourceFile& file_;
  DiagnosticEngine& diagnostics_;
  bool panicMode_ = false;
};

}  // namespace velo
