#pragma once

#include <string_view>

#include "Basic/SourceManager.h"

namespace velo {

enum class TokenKind {
  Eof,

  Identifier,
  IntegerLiteral,
  FloatLiteral,
  StringLiteral,
  CharLiteral,

  KwModule,
  KwImport,
  KwPub,
  KwPrivate,
  KwInternal,
  KwTrait,
  KwStruct,
  KwEnum,
  KwClass,
  KwExtend,
  KwFn,
  KwInit,
  KwDeinit,
  KwVar,
  KwConst,
  KwReturn,
  KwIf,
  KwElse,
  KwWhile,
  KwFor,
  KwIn,
  KwMatch,
  KwBreak,
  KwContinue,
  KwSelf,
  KwNil,
  KwTrue,
  KwFalse,
  KwOverride,
  KwMut,

  LParen,
  RParen,
  LBrace,
  RBrace,
  LBracket,
  RBracket,

  Comma,
  Semicolon,
  Colon,
  Dot,
  Arrow,
  FatArrow,
  Question,

  Plus,
  Minus,
  Star,
  Slash,
  Percent,

  Equal,
  EqualEqual,
  Bang,
  BangEqual,
  Less,
  Greater,
  LessEqual,
  GreaterEqual,

  AmpAmp,
  PipePipe,
  QuestionQuestion,
  DotDotLess,
  DotDotDot,
};

struct Token {
  TokenKind kind = TokenKind::Eof;
  std::string_view lexeme;
  Span span;
};

const char* tokenKindName(TokenKind kind);
bool isKeyword(TokenKind kind);

}  // namespace velo
