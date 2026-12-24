#pragma once
#include "Compiler/diagnostic.hpp"
#include <cstddef>
#include <string>
#include <vector>

namespace velo {

enum class TokenKind {
    End,
    Identifier,
    IntLiteral,
    FloatLiteral,
    StringLiteral,
    CharLiteral,
    CommentLine,
    CommentBlock,
    // keywords
    KwModule, KwImport, KwExport, KwStruct, KwVar, KwConst, KwFn,
    KwIf, KwElif, KwElse, KwLet, KwFor, KwIn, KwWhile, KwBreak, KwContinue, KwReturn,
    KwAnd, KwOr, KwNot, KwTest, KwTrue, KwFalse, KwNone,
    // punctuation
    LParen, RParen, LBrace, RBrace, LBracket, RBracket,
    Comma, Semicolon, Colon, Dot,
    Arrow, // =>
    // operators
    Plus, Minus, Star, Slash, Percent,
    Eq, EqEq, BangEq,
    Lt, LtEq, Gt, GtEq,
    PlusEq, MinusEq, StarEq, SlashEq, PercentEq,
};

struct Token {
    TokenKind kind = TokenKind::End;
    std::string text;      // raw lexeme / unescaped value for literals
    std::string stringValue; // for string/char literal processed value
    SourceLocation loc;
    bool isFloat = false;
    bool hadExponent = false;
};

class Lexer {
public:
    Lexer(std::string file, std::string source, DiagnosticEngine &diags);
    void setKeepComments(bool keep) { keepComments_ = keep; }
    std::vector<Token> lexAll();

private:
    Token nextToken();
    char peek(size_t offset = 0) const;
    char get();
    bool eof() const;
    void skipWhitespaceAndComments();
    Token make(TokenKind kind, const std::string &text, size_t line, size_t col);
    Token lexIdentifierOrKeyword(size_t line, size_t col);
    Token lexNumber(size_t line, size_t col);
    Token lexString(size_t line, size_t col);
    Token lexChar(size_t line, size_t col);
    bool isIdentStart(char c) const;
    bool isIdentCont(char c) const;
    std::string decodeEscapes(const std::string &raw, size_t line, size_t col, bool isChar);

    std::string file_;
    std::string src_;
    size_t pos_ = 0;
    size_t line_ = 1;
    size_t col_ = 1;
    DiagnosticEngine &diags_;
    bool keepComments_ = false;
    std::vector<Token> pendingComments_;
};

const char *tokenKindName(TokenKind k);

} // namespace velo
