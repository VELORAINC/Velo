#include "Lex/Lexer.h"

#include <cctype>
#include <string>
#include <unordered_map>

namespace velo {
namespace {

const std::unordered_map<std::string_view, TokenKind> kKeywords = {
    {"module", TokenKind::KwModule},       {"import", TokenKind::KwImport},
    {"pub", TokenKind::KwPub},             {"private", TokenKind::KwPrivate},
    {"internal", TokenKind::KwInternal},   {"trait", TokenKind::KwTrait},
    {"struct", TokenKind::KwStruct},       {"enum", TokenKind::KwEnum},
    {"class", TokenKind::KwClass},         {"extend", TokenKind::KwExtend},
    {"fn", TokenKind::KwFn},               {"init", TokenKind::KwInit},
    {"deinit", TokenKind::KwDeinit},       {"var", TokenKind::KwVar},
    {"const", TokenKind::KwConst},         {"return", TokenKind::KwReturn},
    {"if", TokenKind::KwIf},               {"else", TokenKind::KwElse},
    {"while", TokenKind::KwWhile},         {"for", TokenKind::KwFor},
    {"in", TokenKind::KwIn},               {"match", TokenKind::KwMatch},
    {"break", TokenKind::KwBreak},         {"continue", TokenKind::KwContinue},
    {"self", TokenKind::KwSelf},           {"nil", TokenKind::KwNil},
    {"true", TokenKind::KwTrue},           {"false", TokenKind::KwFalse},
    {"override", TokenKind::KwOverride},   {"mut", TokenKind::KwMut},
};

bool isIdentifierStart(char c) {
  return std::isalpha(static_cast<unsigned char>(c)) || c == '_';
}

bool isIdentifierContinue(char c) {
  return std::isalnum(static_cast<unsigned char>(c)) || c == '_';
}

bool isDigit(char c) { return std::isdigit(static_cast<unsigned char>(c)); }

bool isHexDigit(char c) {
  return std::isxdigit(static_cast<unsigned char>(c)) || c == '_';
}

bool isBinaryDigit(char c) { return c == '0' || c == '1' || c == '_'; }

bool isOctalDigit(char c) { return (c >= '0' && c <= '7') || c == '_'; }

}  // namespace

const char* tokenKindName(TokenKind kind) {
  switch (kind) {
    case TokenKind::Eof: return "eof";
    case TokenKind::Identifier: return "identifier";
    case TokenKind::IntegerLiteral: return "integer literal";
    case TokenKind::FloatLiteral: return "float literal";
    case TokenKind::StringLiteral: return "string literal";
    case TokenKind::CharLiteral: return "char literal";
    case TokenKind::KwModule: return "'module'";
    case TokenKind::KwImport: return "'import'";
    case TokenKind::KwPub: return "'pub'";
    case TokenKind::KwPrivate: return "'private'";
    case TokenKind::KwInternal: return "'internal'";
    case TokenKind::KwTrait: return "'trait'";
    case TokenKind::KwStruct: return "'struct'";
    case TokenKind::KwEnum: return "'enum'";
    case TokenKind::KwClass: return "'class'";
    case TokenKind::KwExtend: return "'extend'";
    case TokenKind::KwFn: return "'fn'";
    case TokenKind::KwInit: return "'init'";
    case TokenKind::KwDeinit: return "'deinit'";
    case TokenKind::KwVar: return "'var'";
    case TokenKind::KwConst: return "'const'";
    case TokenKind::KwReturn: return "'return'";
    case TokenKind::KwIf: return "'if'";
    case TokenKind::KwElse: return "'else'";
    case TokenKind::KwWhile: return "'while'";
    case TokenKind::KwFor: return "'for'";
    case TokenKind::KwIn: return "'in'";
    case TokenKind::KwMatch: return "'match'";
    case TokenKind::KwBreak: return "'break'";
    case TokenKind::KwContinue: return "'continue'";
    case TokenKind::KwSelf: return "'self'";
    case TokenKind::KwNil: return "'nil'";
    case TokenKind::KwTrue: return "'true'";
    case TokenKind::KwFalse: return "'false'";
    case TokenKind::KwOverride: return "'override'";
    case TokenKind::KwMut: return "'mut'";
    case TokenKind::LParen: return "'('";
    case TokenKind::RParen: return "')'";
    case TokenKind::LBrace: return "'{'";
    case TokenKind::RBrace: return "'}'";
    case TokenKind::LBracket: return "'['";
    case TokenKind::RBracket: return "']'";
    case TokenKind::Comma: return "','";
    case TokenKind::Semicolon: return "';'";
    case TokenKind::Colon: return "':'";
    case TokenKind::Dot: return "'.'";
    case TokenKind::Arrow: return "'->'";
    case TokenKind::FatArrow: return "'=>'";
    case TokenKind::Question: return "'?'";
    case TokenKind::Plus: return "'+'";
    case TokenKind::Minus: return "'-'";
    case TokenKind::Star: return "'*'";
    case TokenKind::Slash: return "'/'";
    case TokenKind::Percent: return "'%'";
    case TokenKind::Equal: return "'='";
    case TokenKind::EqualEqual: return "'=='";
    case TokenKind::Bang: return "'!'";
    case TokenKind::BangEqual: return "'!='";
    case TokenKind::Less: return "'<'";
    case TokenKind::Greater: return "'>'";
    case TokenKind::LessEqual: return "'<='";
    case TokenKind::GreaterEqual: return "'>='";
    case TokenKind::AmpAmp: return "'&&'";
    case TokenKind::PipePipe: return "'||'";
    case TokenKind::QuestionQuestion: return "'?\?'";
    case TokenKind::DotDotLess: return "'..<'";
    case TokenKind::DotDotDot: return "'...'";
  }
  return "token";
}

bool isKeyword(TokenKind kind) {
  return kind >= TokenKind::KwModule && kind <= TokenKind::KwMut;
}

Lexer::Lexer(SourceFile& file, DiagnosticEngine& diagnostics)
    : file_(file), diagnostics_(diagnostics) {}

char Lexer::peek(std::size_t offset) const {
  const std::size_t position = index_ + offset;
  return position < file_.contents().size() ? file_.contents()[position] : '\0';
}

bool Lexer::atEnd() const { return index_ >= file_.contents().size(); }

char Lexer::advance() {
  const char c = file_.contents()[index_++];
  if (c == '\n') {
    ++line_;
    column_ = 1;
  } else {
    ++column_;
  }
  return c;
}

Token Lexer::makeToken(TokenKind kind, Position start) {
  const Position end{line_, column_, index_};
  const std::string_view lexeme =
      std::string_view(file_.contents()).substr(start.offset, index_ - start.offset);
  return Token{kind, lexeme, Span{start, end}};
}

void Lexer::error(std::string code, std::string message, Position start) {
  diagnostics_.report(
      Diagnostic{std::move(code), Severity::Error, std::move(message), &file_,
                 Span{start, Position{line_, column_, index_}}});
}

void Lexer::skipTrivia() {
  while (!atEnd()) {
    const char c = peek();
    if (c == ' ' || c == '\t' || c == '\r' || c == '\n') {
      advance();
      continue;
    }
    if (c == '/' && peek(1) == '/') {
      while (!atEnd() && peek() != '\n') {
        advance();
      }
      continue;
    }
    if (c == '/' && peek(1) == '*') {
      const Position start{line_, column_, index_};
      advance();
      advance();
      int depth = 1;
      while (!atEnd() && depth > 0) {
        if (peek() == '/' && peek(1) == '*') {
          advance();
          advance();
          ++depth;
        } else if (peek() == '*' && peek(1) == '/') {
          advance();
          advance();
          --depth;
        } else {
          advance();
        }
      }
      if (depth > 0) {
        error("V0002", "unterminated block comment", start);
      }
      continue;
    }
    break;
  }
}

void Lexer::lexIdentifier(std::vector<Token>& tokens, Position start) {
  while (isIdentifierContinue(peek())) {
    advance();
  }
  const std::string_view text =
      std::string_view(file_.contents()).substr(start.offset, index_ - start.offset);
  const auto it = kKeywords.find(text);
  const TokenKind kind = it != kKeywords.end() ? it->second : TokenKind::Identifier;
  tokens.push_back(makeToken(kind, start));
}

void Lexer::lexNumber(std::vector<Token>& tokens, Position start) {
  bool isFloat = false;

  if (peek() == '0' && (peek(1) == 'x' || peek(1) == 'X')) {
    advance();
    advance();
    if (!isHexDigit(peek())) {
      error("V0004", "malformed hexadecimal literal", start);
    }
    while (isHexDigit(peek())) {
      advance();
    }
    tokens.push_back(makeToken(TokenKind::IntegerLiteral, start));
    return;
  }

  if (peek() == '0' && (peek(1) == 'b' || peek(1) == 'B')) {
    advance();
    advance();
    if (!isBinaryDigit(peek())) {
      error("V0004", "malformed binary literal", start);
    }
    while (isBinaryDigit(peek())) {
      advance();
    }
    tokens.push_back(makeToken(TokenKind::IntegerLiteral, start));
    return;
  }

  if (peek() == '0' && (peek(1) == 'o' || peek(1) == 'O')) {
    advance();
    advance();
    if (!isOctalDigit(peek())) {
      error("V0004", "malformed octal literal", start);
    }
    while (isOctalDigit(peek())) {
      advance();
    }
    tokens.push_back(makeToken(TokenKind::IntegerLiteral, start));
    return;
  }

  while (isDigit(peek()) || peek() == '_') {
    advance();
  }

  if (peek() == '.' && isDigit(peek(1))) {
    isFloat = true;
    advance();
    while (isDigit(peek()) || peek() == '_') {
      advance();
    }
  }

  if (peek() == 'e' || peek() == 'E') {
    isFloat = true;
    advance();
    if (peek() == '+' || peek() == '-') {
      advance();
    }
    if (!isDigit(peek())) {
      error("V0004", "malformed exponent in floating-point literal", start);
    }
    while (isDigit(peek()) || peek() == '_') {
      advance();
    }
  }

  tokens.push_back(
      makeToken(isFloat ? TokenKind::FloatLiteral : TokenKind::IntegerLiteral, start));
}

void Lexer::lexString(std::vector<Token>& tokens, Position start) {
  const bool multiline = peek(1) == '"' && peek(2) == '"';
  if (multiline) {
    advance();
    advance();
    advance();
  } else {
    advance();
  }

  bool terminated = false;
  while (!atEnd()) {
    if (multiline) {
      if (peek() == '"' && peek(1) == '"' && peek(2) == '"') {
        advance();
        advance();
        advance();
        terminated = true;
        break;
      }
      advance();
      continue;
    }

    const char c = peek();
    if (c == '"') {
      advance();
      terminated = true;
      break;
    }
    if (c == '\n') {
      break;
    }
    if (c == '\\') {
      advance();
      if (!atEnd()) {
        advance();
      }
      continue;
    }
    advance();
  }

  if (!terminated) {
    error("V0001", "unterminated string literal", start);
  }
  tokens.push_back(makeToken(TokenKind::StringLiteral, start));
}

void Lexer::lexChar(std::vector<Token>& tokens, Position start) {
  advance();
  bool terminated = false;
  while (!atEnd()) {
    const char c = peek();
    if (c == '\'') {
      advance();
      terminated = true;
      break;
    }
    if (c == '\n') {
      break;
    }
    if (c == '\\') {
      advance();
      if (!atEnd()) {
        advance();
      }
      continue;
    }
    advance();
  }
  if (!terminated) {
    error("V0006", "unterminated character literal", start);
  }
  tokens.push_back(makeToken(TokenKind::CharLiteral, start));
}

std::vector<Token> Lexer::tokenize() {
  std::vector<Token> tokens;
  while (true) {
    skipTrivia();
    const Position start{line_, column_, index_};
    if (atEnd()) {
      tokens.push_back(makeToken(TokenKind::Eof, start));
      break;
    }

    const char c = peek();
    if (isIdentifierStart(c)) {
      lexIdentifier(tokens, start);
      continue;
    }
    if (isDigit(c)) {
      lexNumber(tokens, start);
      continue;
    }
    if (c == '"') {
      lexString(tokens, start);
      continue;
    }
    if (c == '\'') {
      lexChar(tokens, start);
      continue;
    }

    switch (c) {
      case '(':
        advance();
        tokens.push_back(makeToken(TokenKind::LParen, start));
        continue;
      case ')':
        advance();
        tokens.push_back(makeToken(TokenKind::RParen, start));
        continue;
      case '{':
        advance();
        tokens.push_back(makeToken(TokenKind::LBrace, start));
        continue;
      case '}':
        advance();
        tokens.push_back(makeToken(TokenKind::RBrace, start));
        continue;
      case '[':
        advance();
        tokens.push_back(makeToken(TokenKind::LBracket, start));
        continue;
      case ']':
        advance();
        tokens.push_back(makeToken(TokenKind::RBracket, start));
        continue;
      case ',':
        advance();
        tokens.push_back(makeToken(TokenKind::Comma, start));
        continue;
      case ';':
        advance();
        tokens.push_back(makeToken(TokenKind::Semicolon, start));
        continue;
      case ':':
        advance();
        tokens.push_back(makeToken(TokenKind::Colon, start));
        continue;
      case '+':
        advance();
        tokens.push_back(makeToken(TokenKind::Plus, start));
        continue;
      case '-':
        advance();
        if (peek() == '>') {
          advance();
          tokens.push_back(makeToken(TokenKind::Arrow, start));
        } else {
          tokens.push_back(makeToken(TokenKind::Minus, start));
        }
        continue;
      case '*':
        advance();
        tokens.push_back(makeToken(TokenKind::Star, start));
        continue;
      case '/':
        advance();
        tokens.push_back(makeToken(TokenKind::Slash, start));
        continue;
      case '%':
        advance();
        tokens.push_back(makeToken(TokenKind::Percent, start));
        continue;
      case '?':
        advance();
        if (peek() == '?') {
          advance();
          tokens.push_back(makeToken(TokenKind::QuestionQuestion, start));
        } else {
          tokens.push_back(makeToken(TokenKind::Question, start));
        }
        continue;
      case '=':
        advance();
        if (peek() == '=') {
          advance();
          tokens.push_back(makeToken(TokenKind::EqualEqual, start));
        } else if (peek() == '>') {
          advance();
          tokens.push_back(makeToken(TokenKind::FatArrow, start));
        } else {
          tokens.push_back(makeToken(TokenKind::Equal, start));
        }
        continue;
      case '!':
        advance();
        if (peek() == '=') {
          advance();
          tokens.push_back(makeToken(TokenKind::BangEqual, start));
        } else {
          tokens.push_back(makeToken(TokenKind::Bang, start));
        }
        continue;
      case '<':
        advance();
        if (peek() == '=') {
          advance();
          tokens.push_back(makeToken(TokenKind::LessEqual, start));
        } else {
          tokens.push_back(makeToken(TokenKind::Less, start));
        }
        continue;
      case '>':
        advance();
        if (peek() == '=') {
          advance();
          tokens.push_back(makeToken(TokenKind::GreaterEqual, start));
        } else {
          tokens.push_back(makeToken(TokenKind::Greater, start));
        }
        continue;
      case '&':
        advance();
        if (peek() == '&') {
          advance();
          tokens.push_back(makeToken(TokenKind::AmpAmp, start));
        } else {
          error("V0003", "unexpected character '&'", start);
        }
        continue;
      case '|':
        advance();
        if (peek() == '|') {
          advance();
          tokens.push_back(makeToken(TokenKind::PipePipe, start));
        } else {
          error("V0003", "unexpected character '|'", start);
        }
        continue;
      case '.':
        advance();
        if (peek() == '.' && peek(1) == '.') {
          advance();
          advance();
          tokens.push_back(makeToken(TokenKind::DotDotDot, start));
        } else if (peek() == '.' && peek(1) == '<') {
          advance();
          advance();
          tokens.push_back(makeToken(TokenKind::DotDotLess, start));
        } else {
          tokens.push_back(makeToken(TokenKind::Dot, start));
        }
        continue;
      default:
        break;
    }

    error("V0003", std::string("unexpected character '") + c + "'", start);
    advance();
  }

  return tokens;
}

}  // namespace velo
