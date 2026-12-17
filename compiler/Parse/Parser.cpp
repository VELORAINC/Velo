#include "Parse/Parser.h"

#include <utility>

namespace velo {
namespace {

Span spanBetween(const Position& begin, const Position& end) {
  return Span{begin, end};
}

std::string textOf(const Token& token) {
  return std::string(token.lexeme);
}

}  // namespace

Parser::Parser(std::vector<Token> tokens, SourceFile& file,
               DiagnosticEngine& diagnostics)
    : tokens_(std::move(tokens)), file_(file), diagnostics_(diagnostics) {}

const Token& Parser::peek(std::size_t offset) const {
  const std::size_t position = index_ + offset;
  if (position >= tokens_.size()) {
    return tokens_.back();
  }
  return tokens_[position];
}

const Token& Parser::previous() const {
  return index_ == 0 ? tokens_.front() : tokens_[index_ - 1];
}

bool Parser::check(TokenKind kind) const { return peek().kind == kind; }

bool Parser::match(TokenKind kind) {
  if (!check(kind)) {
    return false;
  }
  advance();
  return true;
}

Token Parser::advance() {
  const Token token = peek();
  if (index_ + 1 < tokens_.size()) {
    ++index_;
  }
  panicMode_ = false;
  return token;
}

void Parser::error(const std::string& code, const std::string& message,
                   const Span& span) {
  if (panicMode_) {
    return;
  }
  diagnostics_.report(Diagnostic{code, Severity::Error, message, &file_, span});
  panicMode_ = true;
}

Token Parser::expect(TokenKind kind, const std::string& code,
                     const std::string& message) {
  if (check(kind)) {
    return advance();
  }
  error(code, message + ", found " + tokenKindName(peek().kind), peek().span);
  return peek();
}

void Parser::synchronize() {
  while (!check(TokenKind::Eof)) {
    if (match(TokenKind::Semicolon)) {
      return;
    }
    if (check(TokenKind::RBrace)) {
      return;
    }
    if (check(TokenKind::KwModule) || check(TokenKind::KwImport) ||
        check(TokenKind::KwPub) || check(TokenKind::KwPrivate) ||
        check(TokenKind::KwInternal) || check(TokenKind::KwFn) ||
        check(TokenKind::KwStruct) || check(TokenKind::KwClass) ||
        check(TokenKind::KwEnum) || check(TokenKind::KwTrait) ||
        check(TokenKind::KwExtend) || check(TokenKind::KwVar) ||
        check(TokenKind::KwConst) || check(TokenKind::KwInit) ||
        check(TokenKind::KwDeinit)) {
      return;
    }
    advance();
  }
}

Visibility Parser::parseVisibility() {
  if (match(TokenKind::KwPub)) {
    return Visibility::Public;
  }
  if (match(TokenKind::KwPrivate)) {
    return Visibility::Private;
  }
  if (match(TokenKind::KwInternal)) {
    return Visibility::Internal;
  }
  return Visibility::Internal;
}

TypeExprPtr Parser::makeType(TypeExpr::Kind kind, const Span& span) {
  auto type = std::make_unique<TypeExpr>();
  type->kind = kind;
  type->span = span;
  return type;
}

std::vector<TypeParam> Parser::parseTypeParameters() {
  std::vector<TypeParam> parameters;
  if (!check(TokenKind::LBracket)) {
    return parameters;
  }
  advance();
  while (!check(TokenKind::RBracket) && !check(TokenKind::Eof)) {
    TypeParam parameter;
    parameter.name = textOf(
        expect(TokenKind::Identifier, "V0012", "expected type parameter name"));
    if (match(TokenKind::Colon)) {
      parameter.constraint = parseType();
    }
    parameters.push_back(std::move(parameter));
    if (!match(TokenKind::Comma)) {
      break;
    }
  }
  expect(TokenKind::RBracket, "V0005", "expected ']' after type parameters");
  return parameters;
}

std::vector<TypeExprPtr> Parser::parseTypeList() {
  std::vector<TypeExprPtr> types;
  types.push_back(parseType());
  while (match(TokenKind::Comma)) {
    types.push_back(parseType());
  }
  return types;
}

TypeExprPtr Parser::parseType() {
  TypeExprPtr type = parsePrimaryType();
  if (!type) {
    return nullptr;
  }
  while (check(TokenKind::Question)) {
    const Token question = advance();
    auto optional = makeType(TypeExpr::Kind::Optional,
                             spanBetween(type->span.begin, question.span.end));
    optional->arguments.push_back(std::move(type));
    type = std::move(optional);
  }
  return type;
}

TypeExprPtr Parser::parsePrimaryType() {
  const Token& token = peek();
  switch (token.kind) {
    case TokenKind::LBracket: {
      const Position begin = token.span.begin;
      advance();
      if (match(TokenKind::RBracket)) {
        return makeType(TypeExpr::Kind::Array,
                        spanBetween(begin, previous().span.end));
      }
      TypeExprPtr first = parseType();
      if (!first) {
        return nullptr;
      }
      TypeExpr::Kind kind = TypeExpr::Kind::Array;
      TypeExprPtr second;
      if (match(TokenKind::Colon)) {
        kind = TypeExpr::Kind::Dictionary;
        second = parseType();
      }
      auto result = makeType(kind, spanBetween(begin, peek().span.end));
      result->arguments.push_back(std::move(first));
      if (second) {
        result->arguments.push_back(std::move(second));
      }
      expect(TokenKind::RBracket, "V0005", "expected ']' after type");
      result->span.end = previous().span.end;
      return result;
    }

    case TokenKind::LParen: {
      const Position begin = token.span.begin;
      advance();
      auto tuple = makeType(TypeExpr::Kind::Tuple, spanBetween(begin, token.span.end));
      if (!check(TokenKind::RParen)) {
        tuple->arguments = parseTypeList();
      }
      expect(TokenKind::RParen, "V0005", "expected ')' after tuple type");
      tuple->span.end = previous().span.end;
      return tuple;
    }

    case TokenKind::Identifier: {
      advance();
      const Position begin = token.span.begin;
      auto named = makeType(TypeExpr::Kind::Named,
                            spanBetween(begin, token.span.end));
      named->name = textOf(token);
      if (match(TokenKind::LBracket)) {
        named->arguments = parseTypeList();
        expect(TokenKind::RBracket, "V0005",
               "expected ']' after generic arguments");
        named->span.end = previous().span.end;
      }
      return named;
    }

    case TokenKind::KwFn: {
      const Position begin = token.span.begin;
      advance();
      expect(TokenKind::LParen, "V0005", "expected '(' in function type");
      std::vector<TypeExprPtr> parameters;
      if (!check(TokenKind::RParen)) {
        parameters = parseTypeList();
      }
      expect(TokenKind::RParen, "V0005", "expected ')' in function type");
      auto function = makeType(TypeExpr::Kind::Function, spanBetween(begin, previous().span.end));
      function->arguments = std::move(parameters);
      if (match(TokenKind::FatArrow)) {
        function->returnType = parseType();
        function->span.end = previous().span.end;
      }
      return function;
    }

    default:
      error("V0010", "expected a type", token.span);
      return nullptr;
  }
}

std::vector<Param> Parser::parseParameters() {
  std::vector<Param> parameters;
  expect(TokenKind::LParen, "V0005", "expected '(' before parameters");
  if (check(TokenKind::RParen)) {
    advance();
    return parameters;
  }
  while (!check(TokenKind::Eof)) {
    Param parameter;
    bool hasLabel = false;
    if (check(TokenKind::Identifier) && peek().lexeme == "_") {
      advance();
      hasLabel = true;
      parameter.label.clear();
    }

    const Token first =
        expect(TokenKind::Identifier, "V0012", "expected parameter name");
    if (hasLabel) {
      parameter.name = textOf(first);
    } else if (check(TokenKind::Identifier)) {
      parameter.label = textOf(first);
      parameter.name = textOf(advance());
    } else {
      parameter.label = textOf(first);
      parameter.name = parameter.label;
    }

    expect(TokenKind::Colon, "V0005", "expected ':' after parameter name");
    parameter.type = parseType();
    parameters.push_back(std::move(parameter));

    if (!match(TokenKind::Comma)) {
      break;
    }
    if (check(TokenKind::RParen)) {
      break;
    }
  }
  expect(TokenKind::RParen, "V0005", "expected ')' after parameters");
  return parameters;
}

std::unique_ptr<TranslationUnit> Parser::parseTranslationUnit() {
  auto unit = std::make_unique<TranslationUnit>();

  if (match(TokenKind::KwModule)) {
    auto module = std::make_unique<ModuleDecl>();
    module->span.begin = previous().span.begin;
    module->name = textOf(
        expect(TokenKind::Identifier, "V0012", "expected module name"));
    expect(TokenKind::Semicolon, "V0014", "expected ';' after module declaration");
    module->span.end = previous().span.end;
    unit->module = std::move(module);
  }

  while (check(TokenKind::KwImport)) {
    auto import = std::make_unique<ImportDecl>();
    import->span.begin = peek().span.begin;
    advance();
    import->path.push_back(
        textOf(expect(TokenKind::Identifier, "V0012", "expected import name")));
    while (match(TokenKind::Dot)) {
      import->path.push_back(textOf(
          expect(TokenKind::Identifier, "V0012", "expected name after '.'")));
    }
    expect(TokenKind::Semicolon, "V0014", "expected ';' after import");
    import->span.end = previous().span.end;
    unit->imports.push_back(std::move(import));
  }

  while (!check(TokenKind::Eof)) {
    if (match(TokenKind::Semicolon)) {
      continue;
    }
    DeclPtr declaration = parseDeclaration();
    if (declaration) {
      unit->declarations.push_back(std::move(declaration));
    } else {
      synchronize();
      if (!check(TokenKind::Eof) && !check(TokenKind::RBrace)) {
        advance();
      }
    }
  }

  return unit;
}

DeclPtr Parser::parseDeclaration() {
  const Position begin = peek().span.begin;
  const Visibility visibility = parseVisibility();

  bool isMutating = false;
  bool isOverride = false;
  while (true) {
    if (match(TokenKind::KwMut)) {
      isMutating = true;
    } else if (match(TokenKind::KwOverride)) {
      isOverride = true;
    } else {
      break;
    }
  }

  DeclPtr declaration;
  switch (peek().kind) {
    case TokenKind::KwFn:
      declaration = parseFunction(visibility, isMutating, isOverride);
      break;
    case TokenKind::KwInit:
      declaration = parseInitializer(visibility);
      break;
    case TokenKind::KwDeinit:
      declaration = parseDeinitializer(visibility);
      break;
    case TokenKind::KwStruct:
      declaration = parseStruct(visibility);
      break;
    case TokenKind::KwClass:
      declaration = parseClass(visibility);
      break;
    case TokenKind::KwEnum:
      declaration = parseEnum(visibility);
      break;
    case TokenKind::KwTrait:
      declaration = parseTrait(visibility);
      break;
    case TokenKind::KwExtend:
      declaration = parseExtension(visibility);
      break;
    case TokenKind::KwVar:
    case TokenKind::KwConst:
      declaration = parseVariableDeclaration(visibility);
      break;
    default:
      error("V0007", "expected a declaration", peek().span);
      return nullptr;
  }

  if (declaration) {
    declaration->span.begin = begin;
  }
  return declaration;
}

DeclPtr Parser::parseFunction(Visibility visibility, bool isMutating,
                              bool isOverride) {
  auto function = std::make_unique<FunctionDecl>();
  function->visibility = visibility;
  function->isMutating = isMutating;
  function->isOverride = isOverride;
  function->span.begin = peek().span.begin;
  expect(TokenKind::KwFn, "V0005", "expected 'fn'");
  function->name = textOf(
      expect(TokenKind::Identifier, "V0012", "expected function name"));
  function->typeParameters = parseTypeParameters();
  function->parameters = parseParameters();
  if (match(TokenKind::FatArrow)) {
    function->returnType = parseType();
  }
  if (check(TokenKind::LBrace)) {
    function->body = parseBlock();
  } else {
    expect(TokenKind::Semicolon, "V0014",
           "expected ';' after function signature");
  }
  function->span.end = previous().span.end;
  return function;
}

DeclPtr Parser::parseInitializer(Visibility visibility) {
  auto initializer = std::make_unique<InitDecl>();
  initializer->visibility = visibility;
  initializer->span.begin = peek().span.begin;
  expect(TokenKind::KwInit, "V0005", "expected 'init'");
  initializer->parameters = parseParameters();
  initializer->body = parseBlock();
  initializer->span.end = previous().span.end;
  return initializer;
}

DeclPtr Parser::parseDeinitializer(Visibility visibility) {
  auto deinitializer = std::make_unique<DeinitDecl>();
  deinitializer->visibility = visibility;
  deinitializer->span.begin = peek().span.begin;
  expect(TokenKind::KwDeinit, "V0005", "expected 'deinit'");
  deinitializer->body = parseBlock();
  deinitializer->span.end = previous().span.end;
  return deinitializer;
}

std::vector<DeclPtr> Parser::parseMembers() {
  std::vector<DeclPtr> members;
  expect(TokenKind::LBrace, "V0005", "expected '{'");
  while (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
    if (match(TokenKind::Semicolon)) {
      continue;
    }
    const Position begin = peek().span.begin;
    const Visibility visibility = parseVisibility();
    bool isMutating = false;
    bool isOverride = false;
    while (true) {
      if (match(TokenKind::KwMut)) {
        isMutating = true;
      } else if (match(TokenKind::KwOverride)) {
        isOverride = true;
      } else {
        break;
      }
    }

    DeclPtr member;
    switch (peek().kind) {
      case TokenKind::KwFn:
        member = parseFunction(visibility, isMutating, isOverride);
        break;
      case TokenKind::KwInit:
        member = parseInitializer(visibility);
        break;
      case TokenKind::KwDeinit:
        member = parseDeinitializer(visibility);
        break;
      case TokenKind::KwVar:
      case TokenKind::KwConst:
        member = parseVariableDeclaration(visibility);
        break;
      default:
        error("V0008", "expected a member declaration", peek().span);
        synchronize();
        if (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
          advance();
        }
        continue;
    }
    if (member) {
      member->span.begin = begin;
      members.push_back(std::move(member));
    }
  }
  expect(TokenKind::RBrace, "V0005", "expected '}'");
  return members;
}

DeclPtr Parser::parseStruct(Visibility visibility) {
  auto structure = std::make_unique<StructDecl>();
  structure->visibility = visibility;
  structure->span.begin = peek().span.begin;
  advance();
  structure->name = textOf(
      expect(TokenKind::Identifier, "V0012", "expected struct name"));
  structure->typeParameters = parseTypeParameters();
  structure->members = parseMembers();
  structure->span.end = previous().span.end;
  return structure;
}

DeclPtr Parser::parseClass(Visibility visibility) {
  auto klass = std::make_unique<ClassDecl>();
  klass->visibility = visibility;
  klass->span.begin = peek().span.begin;
  advance();
  klass->name =
      textOf(expect(TokenKind::Identifier, "V0012", "expected class name"));
  klass->typeParameters = parseTypeParameters();
  if (match(TokenKind::Colon)) {
    klass->baseTypes = parseTypeList();
  }
  klass->members = parseMembers();
  klass->span.end = previous().span.end;
  return klass;
}

DeclPtr Parser::parseEnum(Visibility visibility) {
  auto enumeration = std::make_unique<EnumDecl>();
  enumeration->visibility = visibility;
  enumeration->span.begin = peek().span.begin;
  advance();
  enumeration->name =
      textOf(expect(TokenKind::Identifier, "V0012", "expected enum name"));
  enumeration->typeParameters = parseTypeParameters();
  expect(TokenKind::LBrace, "V0005", "expected '{' after enum name");
  while (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
    if (match(TokenKind::Semicolon)) {
      continue;
    }
    EnumCase enumCase;
    enumCase.name = textOf(expect(TokenKind::Identifier, "V0012",
                                  "expected enum case name"));
    if (check(TokenKind::LParen)) {
      enumCase.parameters = parseParameters();
    }
    expect(TokenKind::Semicolon, "V0014", "expected ';' after enum case");
    enumeration->cases.push_back(std::move(enumCase));
  }
  expect(TokenKind::RBrace, "V0005", "expected '}' after enum cases");
  enumeration->span.end = previous().span.end;
  return enumeration;
}

DeclPtr Parser::parseTrait(Visibility visibility) {
  auto trait = std::make_unique<TraitDecl>();
  trait->visibility = visibility;
  trait->span.begin = peek().span.begin;
  advance();
  trait->name =
      textOf(expect(TokenKind::Identifier, "V0012", "expected trait name"));
  trait->typeParameters = parseTypeParameters();
  trait->members = parseMembers();
  trait->span.end = previous().span.end;
  return trait;
}

DeclPtr Parser::parseExtension(Visibility visibility) {
  auto extension = std::make_unique<ExtendDecl>();
  extension->visibility = visibility;
  extension->span.begin = peek().span.begin;
  advance();
  extension->target = parseType();
  extension->members = parseMembers();
  extension->span.end = previous().span.end;
  return extension;
}

DeclPtr Parser::parseVariableDeclaration(Visibility visibility) {
  auto variable = std::make_unique<VarDecl>();
  variable->visibility = visibility;
  variable->span.begin = peek().span.begin;
  variable->isConst = check(TokenKind::KwConst);
  advance();
  variable->name = textOf(
      expect(TokenKind::Identifier, "V0012", "expected variable name"));
  if (match(TokenKind::Colon)) {
    variable->type = parseType();
  }
  if (match(TokenKind::Equal)) {
    variable->initializer = parseExpression();
  }
  expect(TokenKind::Semicolon, "V0014",
         "expected ';' after variable declaration");
  variable->span.end = previous().span.end;
  return variable;
}

StmtPtr Parser::parseStatement() {
  switch (peek().kind) {
    case TokenKind::LBrace:
      return parseBlock();
    case TokenKind::KwVar:
    case TokenKind::KwConst:
      return parseVariableStatement();
    case TokenKind::KwIf:
      return parseIfStatement();
    case TokenKind::KwWhile:
      return parseWhileStatement();
    case TokenKind::KwFor:
      return parseForStatement();
    case TokenKind::KwMatch:
      return parseMatchStatement();
    case TokenKind::KwReturn:
      return parseReturnStatement();
    case TokenKind::KwBreak: {
      auto statement = std::make_unique<BreakStmt>();
      statement->span.begin = peek().span.begin;
      advance();
      expect(TokenKind::Semicolon, "V0014", "expected ';' after 'break'");
      statement->span.end = previous().span.end;
      return statement;
    }
    case TokenKind::KwContinue: {
      auto statement = std::make_unique<ContinueStmt>();
      statement->span.begin = peek().span.begin;
      advance();
      expect(TokenKind::Semicolon, "V0014", "expected ';' after 'continue'");
      statement->span.end = previous().span.end;
      return statement;
    }
    default:
      break;
  }

  auto statement = std::make_unique<ExprStmt>();
  statement->span.begin = peek().span.begin;
  statement->expression = parseExpression();
  if (!statement->expression) {
    synchronize();
    return nullptr;
  }
  if (!check(TokenKind::RBrace)) {
    expect(TokenKind::Semicolon, "V0014", "expected ';' after expression");
  }
  statement->span.end = previous().span.end;
  return statement;
}

StmtPtr Parser::parseBlock() {
  auto block = std::make_unique<BlockStmt>();
  block->span.begin = peek().span.begin;
  expect(TokenKind::LBrace, "V0005", "expected '{'");
  while (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
    if (match(TokenKind::Semicolon)) {
      continue;
    }
    StmtPtr statement = parseStatement();
    if (statement) {
      block->statements.push_back(std::move(statement));
    } else {
      synchronize();
      if (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
        advance();
      }
    }
  }
  expect(TokenKind::RBrace, "V0005", "expected '}'");
  block->span.end = previous().span.end;
  return block;
}

StmtPtr Parser::parseVariableStatement() {
  auto statement = std::make_unique<VarStmt>();
  statement->span.begin = peek().span.begin;
  statement->isConst = check(TokenKind::KwConst);
  advance();
  statement->name = textOf(
      expect(TokenKind::Identifier, "V0012", "expected variable name"));
  if (match(TokenKind::Colon)) {
    statement->type = parseType();
  }
  if (match(TokenKind::Equal)) {
    statement->initializer = parseExpression();
  }
  expect(TokenKind::Semicolon, "V0014",
         "expected ';' after variable declaration");
  statement->span.end = previous().span.end;
  return statement;
}

StmtPtr Parser::parseIfStatement() {
  auto statement = std::make_unique<IfStmt>();
  statement->span.begin = peek().span.begin;
  advance();
  statement->condition = parseExpression();
  statement->thenBranch = parseBlock();
  if (match(TokenKind::KwElse)) {
    if (check(TokenKind::KwIf)) {
      statement->elseBranch = parseIfStatement();
    } else {
      statement->elseBranch = parseBlock();
    }
  }
  statement->span.end = previous().span.end;
  return statement;
}

StmtPtr Parser::parseWhileStatement() {
  auto statement = std::make_unique<WhileStmt>();
  statement->span.begin = peek().span.begin;
  advance();
  statement->condition = parseExpression();
  statement->body = parseBlock();
  statement->span.end = previous().span.end;
  return statement;
}

StmtPtr Parser::parseForStatement() {
  auto statement = std::make_unique<ForStmt>();
  statement->span.begin = peek().span.begin;
  advance();
  statement->name =
      textOf(expect(TokenKind::Identifier, "V0012", "expected loop variable"));
  expect(TokenKind::KwIn, "V0005", "expected 'in' after loop variable");
  statement->iterable = parseExpression();
  statement->body = parseBlock();
  statement->span.end = previous().span.end;
  return statement;
}

StmtPtr Parser::parseMatchStatement() {
  auto statement = std::make_unique<MatchStmt>();
  statement->span.begin = peek().span.begin;
  advance();
  statement->subject = parseExpression();
  expect(TokenKind::LBrace, "V0005", "expected '{' after match subject");
  while (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
    MatchArm arm;
    if (match(TokenKind::Dot)) {
      arm.caseName = textOf(
          expect(TokenKind::Identifier, "V0012", "expected case name"));
      if (match(TokenKind::LParen)) {
        if (!check(TokenKind::RParen)) {
          arm.bindings.push_back(textOf(
              expect(TokenKind::Identifier, "V0012", "expected binding name")));
          while (match(TokenKind::Comma)) {
            arm.bindings.push_back(textOf(expect(
                TokenKind::Identifier, "V0012", "expected binding name")));
          }
        }
        expect(TokenKind::RParen, "V0005", "expected ')' after bindings");
      }
    } else if (check(TokenKind::Identifier)) {
      arm.caseName = textOf(advance());
    } else {
      error("V0011", "expected a match case", peek().span);
      synchronize();
      continue;
    }

    expect(TokenKind::FatArrow, "V0005", "expected '=>' after match case");
    if (check(TokenKind::LBrace)) {
      arm.body = parseBlock();
    } else {
      arm.body = parseStatement();
    }
    statement->arms.push_back(std::move(arm));
  }
  expect(TokenKind::RBrace, "V0005", "expected '}' after match cases");
  statement->span.end = previous().span.end;
  return statement;
}

StmtPtr Parser::parseReturnStatement() {
  auto statement = std::make_unique<ReturnStmt>();
  statement->span.begin = peek().span.begin;
  advance();
  if (!check(TokenKind::Semicolon) && !check(TokenKind::RBrace)) {
    statement->value = parseExpression();
  }
  if (!check(TokenKind::RBrace)) {
    expect(TokenKind::Semicolon, "V0014", "expected ';' after return");
  }
  statement->span.end = previous().span.end;
  return statement;
}

ExprPtr Parser::parseExpression() { return parseAssignment(); }

ExprPtr Parser::parseAssignment() {
  ExprPtr target = parseCoalescing();
  if (match(TokenKind::Equal)) {
    auto assignment = std::make_unique<AssignExpr>();
    assignment->span.begin = target ? target->span.begin : previous().span.begin;
    assignment->target = std::move(target);
    assignment->value = parseAssignment();
    assignment->span.end = previous().span.end;
    return assignment;
  }
  return target;
}

ExprPtr Parser::parseCoalescing() {
  ExprPtr left = parseLogicalOr();
  while (match(TokenKind::QuestionQuestion)) {
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = TokenKind::QuestionQuestion;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseLogicalOr();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseLogicalOr() {
  ExprPtr left = parseLogicalAnd();
  while (match(TokenKind::PipePipe)) {
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = TokenKind::PipePipe;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseLogicalAnd();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseLogicalAnd() {
  ExprPtr left = parseEquality();
  while (match(TokenKind::AmpAmp)) {
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = TokenKind::AmpAmp;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseEquality();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseEquality() {
  ExprPtr left = parseComparison();
  while (check(TokenKind::EqualEqual) || check(TokenKind::BangEqual)) {
    const TokenKind op = advance().kind;
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = op;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseComparison();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseComparison() {
  ExprPtr left = parseRange();
  while (check(TokenKind::Less) || check(TokenKind::LessEqual) ||
         check(TokenKind::Greater) || check(TokenKind::GreaterEqual)) {
    const TokenKind op = advance().kind;
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = op;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseRange();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseRange() {
  ExprPtr left = parseAdditive();
  while (check(TokenKind::DotDotLess) || check(TokenKind::DotDotDot)) {
    const TokenKind op = advance().kind;
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = op;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseAdditive();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseAdditive() {
  ExprPtr left = parseMultiplicative();
  while (check(TokenKind::Plus) || check(TokenKind::Minus)) {
    const TokenKind op = advance().kind;
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = op;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseMultiplicative();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseMultiplicative() {
  ExprPtr left = parseUnary();
  while (check(TokenKind::Star) || check(TokenKind::Slash) ||
         check(TokenKind::Percent)) {
    const TokenKind op = advance().kind;
    auto binary = std::make_unique<BinaryExpr>();
    binary->op = op;
    binary->span.begin = left ? left->span.begin : previous().span.begin;
    binary->lhs = std::move(left);
    binary->rhs = parseUnary();
    binary->span.end = previous().span.end;
    left = std::move(binary);
  }
  return left;
}

ExprPtr Parser::parseUnary() {
  if (check(TokenKind::Bang) || check(TokenKind::Minus)) {
    auto unary = std::make_unique<UnaryExpr>();
    unary->op = advance().kind;
    unary->span.begin = previous().span.begin;
    unary->operand = parseUnary();
    unary->span.end = previous().span.end;
    return unary;
  }
  return parsePostfix();
}

ExprPtr Parser::parsePostfix() {
  ExprPtr expression = parsePrimary();
  if (!expression) {
    return nullptr;
  }

  while (true) {
    if (match(TokenKind::LParen)) {
      auto call = std::make_unique<CallExpr>();
      call->span.begin = expression->span.begin;
      call->callee = std::move(expression);
      if (!check(TokenKind::RParen)) {
        while (true) {
          CallArgument argument;
          if (check(TokenKind::Identifier) &&
              peek(1).kind == TokenKind::Colon) {
            argument.label = textOf(advance());
            advance();
          }
          argument.value = parseExpression();
          call->arguments.push_back(std::move(argument));
          if (!match(TokenKind::Comma)) {
            break;
          }
          if (check(TokenKind::RParen)) {
            break;
          }
        }
      }
      expect(TokenKind::RParen, "V0005", "expected ')' after arguments");
      call->span.end = previous().span.end;
      expression = std::move(call);
      continue;
    }

    if (match(TokenKind::Dot)) {
      auto member = std::make_unique<MemberExpr>();
      member->span.begin = expression->span.begin;
      member->base = std::move(expression);
      member->member = textOf(
          expect(TokenKind::Identifier, "V0012", "expected member name"));
      member->span.end = previous().span.end;
      expression = std::move(member);
      continue;
    }

    if (match(TokenKind::LBracket)) {
      auto index = std::make_unique<IndexExpr>();
      index->span.begin = expression->span.begin;
      index->base = std::move(expression);
      index->index = parseExpression();
      expect(TokenKind::RBracket, "V0005", "expected ']' after index");
      index->span.end = previous().span.end;
      expression = std::move(index);
      continue;
    }

    break;
  }

  return expression;
}

ExprPtr Parser::parsePrimary() {
  const Token& token = peek();
  switch (token.kind) {
    case TokenKind::IntegerLiteral: {
      advance();
      auto expression = std::make_unique<IntegerExpr>();
      expression->value = textOf(token);
      expression->span = token.span;
      return expression;
    }
    case TokenKind::FloatLiteral: {
      advance();
      auto expression = std::make_unique<FloatExpr>();
      expression->value = textOf(token);
      expression->span = token.span;
      return expression;
    }
    case TokenKind::StringLiteral: {
      advance();
      auto expression = std::make_unique<StringExpr>();
      expression->value = textOf(token);
      expression->span = token.span;
      return expression;
    }
    case TokenKind::CharLiteral: {
      advance();
      auto expression = std::make_unique<CharExpr>();
      expression->value = textOf(token);
      expression->span = token.span;
      return expression;
    }
    case TokenKind::KwTrue:
    case TokenKind::KwFalse: {
      advance();
      auto expression = std::make_unique<BoolExpr>();
      expression->value = token.kind == TokenKind::KwTrue;
      expression->span = token.span;
      return expression;
    }
    case TokenKind::KwNil: {
      advance();
      auto expression = std::make_unique<NilExpr>();
      expression->span = token.span;
      return expression;
    }
    case TokenKind::Identifier: {
      advance();
      auto expression = std::make_unique<IdentifierExpr>();
      expression->name = textOf(token);
      expression->span = token.span;
      return expression;
    }
    case TokenKind::KwSelf: {
      advance();
      auto expression = std::make_unique<SelfExpr>();
      expression->span = token.span;
      return expression;
    }
    case TokenKind::LParen: {
      advance();
      if (match(TokenKind::RParen)) {
        auto tuple = std::make_unique<TupleExpr>();
        tuple->span = spanBetween(token.span.begin, previous().span.end);
        return tuple;
      }
      ExprPtr first = parseExpression();
      if (!first) {
        return nullptr;
      }
      if (!match(TokenKind::Comma)) {
        expect(TokenKind::RParen, "V0005", "expected ')' after expression");
        return first;
      }
      auto tuple = std::make_unique<TupleExpr>();
      tuple->span.begin = token.span.begin;
      tuple->elements.push_back(std::move(first));
      while (!check(TokenKind::RParen) && !check(TokenKind::Eof)) {
        tuple->elements.push_back(parseExpression());
        if (!match(TokenKind::Comma)) {
          break;
        }
      }
      expect(TokenKind::RParen, "V0005", "expected ')' after tuple");
      tuple->span.end = previous().span.end;
      return tuple;
    }
    case TokenKind::LBracket: {
      advance();
      const Position begin = token.span.begin;
      if (match(TokenKind::RBracket)) {
        auto array = std::make_unique<ArrayExpr>();
        array->span = spanBetween(begin, previous().span.end);
        return array;
      }
      ExprPtr first = parseExpression();
      if (!first) {
        return nullptr;
      }
      if (match(TokenKind::Colon)) {
        auto dictionary = std::make_unique<DictExpr>();
        dictionary->span.begin = begin;
        ExprPtr value = parseExpression();
        dictionary->entries.emplace_back(std::move(first), std::move(value));
        while (match(TokenKind::Comma)) {
          if (check(TokenKind::RBracket)) {
            break;
          }
          ExprPtr key = parseExpression();
          expect(TokenKind::Colon, "V0005", "expected ':' in dictionary entry");
          ExprPtr entryValue = parseExpression();
          dictionary->entries.emplace_back(std::move(key), std::move(entryValue));
        }
        expect(TokenKind::RBracket, "V0005", "expected ']' after dictionary");
        dictionary->span.end = previous().span.end;
        return dictionary;
      }
      auto array = std::make_unique<ArrayExpr>();
      array->span.begin = begin;
      array->elements.push_back(std::move(first));
      while (match(TokenKind::Comma)) {
        if (check(TokenKind::RBracket)) {
          break;
        }
        array->elements.push_back(parseExpression());
      }
      expect(TokenKind::RBracket, "V0005", "expected ']' after array");
      array->span.end = previous().span.end;
      return array;
    }
    case TokenKind::Dot: {
      const Position begin = token.span.begin;
      advance();
      auto member = std::make_unique<MemberExpr>();
      member->span.begin = begin;
      member->base = nullptr;
      member->member = textOf(
          expect(TokenKind::Identifier, "V0012", "expected case name after '.'"));
      member->span.end = previous().span.end;
      return member;
    }
    case TokenKind::LBrace:
      return parseClosure();
    default:
      error("V0011", "expected an expression", token.span);
      return nullptr;
  }
}

ExprPtr Parser::parseClosure() {
  auto closure = std::make_unique<ClosureExpr>();
  closure->span.begin = peek().span.begin;
  expect(TokenKind::LBrace, "V0005", "expected '{'");

  if (check(TokenKind::LParen) &&
      (peek(1).kind == TokenKind::RParen ||
       (peek(1).kind == TokenKind::Identifier &&
        peek(2).kind == TokenKind::Colon))) {
    closure->parameters = parseParameters();
    if (match(TokenKind::FatArrow)) {
      closure->returnType = parseType();
    }
    expect(TokenKind::KwIn, "V0005", "expected 'in' in closure");
  } else if (check(TokenKind::Identifier) &&
             (peek(1).kind == TokenKind::KwIn ||
              peek(1).kind == TokenKind::Comma)) {
    while (true) {
      Param parameter;
      parameter.name =
          textOf(expect(TokenKind::Identifier, "V0012", "expected parameter"));
      parameter.label = parameter.name;
      closure->parameters.push_back(std::move(parameter));
      if (!match(TokenKind::Comma)) {
        break;
      }
    }
    expect(TokenKind::KwIn, "V0005", "expected 'in' in closure");
  } else if (match(TokenKind::KwIn)) {
  }

  auto body = std::make_unique<BlockStmt>();
  body->span.begin = peek().span.begin;
  while (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
    StmtPtr statement = parseStatement();
    if (statement) {
      body->statements.push_back(std::move(statement));
    } else {
      synchronize();
      if (!check(TokenKind::RBrace) && !check(TokenKind::Eof)) {
        advance();
      }
    }
  }
  body->span.end = previous().span.end;
  closure->body = std::move(body);
  expect(TokenKind::RBrace, "V0005", "expected '}' after closure");
  closure->span.end = previous().span.end;
  return closure;
}

}  // namespace velo
