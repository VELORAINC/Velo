#include "Compiler/lexer.hpp"
#include <cctype>
#include <sstream>

namespace velo {

static bool isDigit(char c) { return c >= '0' && c <= '9'; }
static bool isHex(char c) { return isDigit(c) || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'); }
static unsigned hexVal(char c) {
    if (c >= '0' && c <= '9') return (unsigned)(c - '0');
    if (c >= 'a' && c <= 'f') return 10 + (unsigned)(c - 'a');
    return 10 + (unsigned)(c - 'A');
}

Lexer::Lexer(std::string file, std::string source, DiagnosticEngine &diags)
    : file_(std::move(file)), src_(std::move(source)), diags_(diags) {}

char Lexer::peek(size_t offset) const {
    size_t i = pos_ + offset;
    if (i >= src_.size()) return '\0';
    return src_[i];
}

char Lexer::get() {
    if (pos_ >= src_.size()) return '\0';
    char c = src_[pos_++];
    if (c == '\n') { line_++; col_ = 1; }
    else { col_++; }
    return c;
}

bool Lexer::eof() const { return pos_ >= src_.size(); }

bool Lexer::isIdentStart(char c) const {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == '_';
}
bool Lexer::isIdentCont(char c) const { return isIdentStart(c) || isDigit(c); }

Token Lexer::make(TokenKind kind, const std::string &text, size_t line, size_t col) {
    Token t;
    t.kind = kind;
    t.text = text;
    t.loc = {file_, line, col};
    return t;
}

std::optional<Token> Lexer::skipWhitespaceAndComments() {
    for (;;) {
        while (!eof()) {
            char c = peek();
            if (c == ' ' || c == '\t' || c == '\r' || c == '\n') { get(); continue; }
            break;
        }
        if (peek() == '/' && peek(1) == '/') {
            size_t sl = line_, sc = col_;
            const size_t start = pos_;
            while (!eof() && peek() != '\n' && peek() != '\r') get();
            if (keepComments_) return make(TokenKind::CommentLine, src_.substr(start, pos_ - start), sl, sc);
            continue;
        }
        if (peek() == '/' && peek(1) == '*') {
            size_t sl = line_, sc = col_;
            const size_t start = pos_;
            get(); get();
            bool closed = false;
            while (!eof()) {
                if (peek() == '*' && peek(1) == '/') {
                    get(); get();
                    closed = true;
                    break;
                }
                if (peek() == '/' && peek(1) == '*') {
                    diags_.error("E0002", "Nested block comments are not allowed", {file_, line_, col_},
                                 "Close the outer comment before starting another '/*'.");
                    get(); get();
                    continue;
                }
                get();
            }
            if (!closed) {
                diags_.error("E0001", "Unterminated block comment", {file_, sl, sc},
                             "Add '*/' to close the block comment.");
            }
            if (keepComments_) return make(TokenKind::CommentBlock, src_.substr(start, pos_ - start), sl, sc);
            continue;
        }
        break;
    }
    return std::nullopt;
}

static TokenKind keywordKind(const std::string &s) {
    if (s == "module") return TokenKind::KwModule;
    if (s == "import") return TokenKind::KwImport;
    if (s == "export") return TokenKind::KwExport;
    if (s == "struct") return TokenKind::KwStruct;
    if (s == "var") return TokenKind::KwVar;
    if (s == "const") return TokenKind::KwConst;
    if (s == "fn") return TokenKind::KwFn;
    if (s == "if") return TokenKind::KwIf;
    if (s == "elif") return TokenKind::KwElif;
    if (s == "else") return TokenKind::KwElse;
    if (s == "let") return TokenKind::KwLet;
    if (s == "for") return TokenKind::KwFor;
    if (s == "in") return TokenKind::KwIn;
    if (s == "while") return TokenKind::KwWhile;
    if (s == "break") return TokenKind::KwBreak;
    if (s == "continue") return TokenKind::KwContinue;
    if (s == "return") return TokenKind::KwReturn;
    if (s == "and") return TokenKind::KwAnd;
    if (s == "or") return TokenKind::KwOr;
    if (s == "not") return TokenKind::KwNot;
    if (s == "test") return TokenKind::KwTest;
    if (s == "True") return TokenKind::KwTrue;
    if (s == "False") return TokenKind::KwFalse;
    if (s == "None") return TokenKind::KwNone;
    return TokenKind::Identifier;
}

Token Lexer::lexIdentifierOrKeyword(size_t line, size_t col) {
    std::string s;
    while (!eof() && isIdentCont(peek())) s += get();
    TokenKind k = keywordKind(s);
    return make(k, s, line, col);
}

Token Lexer::lexNumber(size_t line, size_t col) {
    std::string s;
    while (!eof() && isDigit(peek())) s += get();
    bool isFloat = false;
    bool hadExp = false;
    // float: digits '.' digits or exponent
    if (peek() == '.' && isDigit(peek(1))) {
        isFloat = true;
        s += get(); // .
        while (!eof() && isDigit(peek())) s += get();
    }
    if (peek() == 'e' || peek() == 'E') {
        // exponent makes it float
        // but need to ensure it's not part of something else; exponent: (e|E) [+|-]? digits
        size_t savePos = pos_, saveLine = line_, saveCol = col_;
        std::string exp;
        exp += get();
        if (peek() == '+' || peek() == '-') exp += get();
        if (!eof() && isDigit(peek())) {
            isFloat = true;
            hadExp = true;
            s += exp;
            while (!eof() && isDigit(peek())) s += get();
        } else {
            // rollback - not an exponent
            pos_ = savePos; line_ = saveLine; col_ = saveCol;
        }
    }
    Token t = make(isFloat ? TokenKind::FloatLiteral : TokenKind::IntLiteral, s, line, col);
    t.isFloat = isFloat;
    t.hadExponent = hadExp;
    return t;
}

static void appendUtf8(std::string &out, uint32_t cp) {
    if (cp <= 0x7F) out.push_back((char)cp);
    else if (cp <= 0x7FF) {
        out.push_back((char)(0xC0 | ((cp >> 6) & 0x1F)));
        out.push_back((char)(0x80 | (cp & 0x3F)));
    } else if (cp <= 0xFFFF) {
        out.push_back((char)(0xE0 | ((cp >> 12) & 0x0F)));
        out.push_back((char)(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back((char)(0x80 | (cp & 0x3F)));
    } else {
        out.push_back((char)(0xF0 | ((cp >> 18) & 0x07)));
        out.push_back((char)(0x80 | ((cp >> 12) & 0x3F)));
        out.push_back((char)(0x80 | ((cp >> 6) & 0x3F)));
        out.push_back((char)(0x80 | (cp & 0x3F)));
    }
}

std::string Lexer::decodeEscapes(const std::string &raw, size_t line, size_t col, bool isChar) {
    std::string out;
    for (size_t i = 0; i < raw.size(); i++) {
        char c = raw[i];
        if (c != '\\') { out.push_back(c); continue; }
        if (i + 1 >= raw.size()) {
            diags_.error("E0003", "Invalid escape sequence", {file_, line, col});
            break;
        }
        char n = raw[++i];
        switch (n) {
            case 'n': out.push_back('\n'); break;
            case 'r': out.push_back('\r'); break;
            case 't': out.push_back('\t'); break;
            case '\\': out.push_back('\\'); break;
            case '"': out.push_back('"'); break;
            case '\'': out.push_back('\''); break;
            case 'u': {
                if (i + 1 < raw.size() && raw[i + 1] == '{') {
                    i += 2; // skip u{
                    std::string hex;
                    while (i < raw.size() && raw[i] != '}') {
                        if (!isHex(raw[i])) { diags_.error("E0003", "Invalid unicode escape", {file_, line, col}); return out; }
                        hex += raw[i++];
                    }
                    if (i >= raw.size() || raw[i] != '}') { diags_.error("E0003", "Unterminated unicode escape", {file_, line, col}); return out; }
                    // i is at '}'
                    if (hex.empty() || hex.size() > 6) { diags_.error("E0003", "Invalid unicode escape", {file_, line, col}); return out; }
                    uint32_t cp = 0;
                    for (char h : hex) cp = cp * 16 + hexVal(h);
                    // validate scalar value
                    if (cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) {
                        diags_.error("E0003", "Unicode escape is not a scalar value", {file_, line, col});
                        return out;
                    }
                    appendUtf8(out, cp);
                } else {
                    diags_.error("E0003", "Invalid unicode escape, expected \\u{...}", {file_, line, col});
                }
                break;
            }
            default:
                diags_.error("E0003", std::string("Unknown escape sequence: \\") + n, {file_, line, col});
                out.push_back(n);
                break;
        }
    }
    (void)isChar;
    return out;
}

Token Lexer::lexString(size_t line, size_t col) {
    get(); // opening "
    std::string raw;
    bool closed = false;
    while (!eof()) {
        char c = peek();
        if (c == '"') { get(); closed = true; break; }
        if (c == '\n') { break; }
        if (c == '\\') {
            raw += get();
            if (!eof() && peek() != '\n') raw += get();
            continue;
        }
        raw += get();
    }
    if (!closed) {
        diags_.error("E0004", "Unterminated string literal", {file_, line, col},
                     "Add a closing '\"'.");
    }
    Token t = make(TokenKind::StringLiteral, raw, line, col);
    t.stringValue = decodeEscapes(raw, line, col, false);
    return t;
}

Token Lexer::lexChar(size_t line, size_t col) {
    get(); // opening '
    std::string raw;
    bool closed = false;
    while (!eof()) {
        char c = peek();
        if (c == '\'') { get(); closed = true; break; }
        if (c == '\n') break;
        if (c == '\\') { raw += get(); if (!eof() && peek() != '\n') raw += get(); continue; }
        raw += get();
    }
    if (!closed) {
        diags_.error("E0005", "Unterminated char literal", {file_, line, col});
    }
    Token t = make(TokenKind::CharLiteral, raw, line, col);
    t.stringValue = decodeEscapes(raw, line, col, true);
    // Validate it's a single Unicode scalar value (by counting UTF-8 codepoints)
    // Count codepoints in t.stringValue
    size_t cps = 0;
    for (size_t i = 0; i < t.stringValue.size(); ) {
        unsigned char b = (unsigned char)t.stringValue[i];
        size_t len = 1;
        if ((b & 0x80) == 0) len = 1;
        else if ((b & 0xE0) == 0xC0) len = 2;
        else if ((b & 0xF0) == 0xE0) len = 3;
        else if ((b & 0xF8) == 0xF0) len = 4;
        i += len;
        cps++;
    }
    if (cps != 1) {
        diags_.error("E0006", "Char literal must contain exactly one Unicode scalar value", {file_, line, col});
    }
    return t;
}

Token Lexer::nextToken() {
    if (auto comment = skipWhitespaceAndComments()) return std::move(*comment);
    size_t line = line_, col = col_;
    if (eof()) return make(TokenKind::End, "", line, col);
    char c = peek();
    if (isIdentStart(c)) return lexIdentifierOrKeyword(line, col);
    if (isDigit(c)) return lexNumber(line, col);
    if (c == '"') return lexString(line, col);
    if (c == '\'') return lexChar(line, col);

    // punctuation/operators
    get();
    switch (c) {
        case '(': return make(TokenKind::LParen, "(", line, col);
        case ')': return make(TokenKind::RParen, ")", line, col);
        case '{': return make(TokenKind::LBrace, "{", line, col);
        case '}': return make(TokenKind::RBrace, "}", line, col);
        case '[': return make(TokenKind::LBracket, "[", line, col);
        case ']': return make(TokenKind::RBracket, "]", line, col);
        case ',': return make(TokenKind::Comma, ",", line, col);
        case ';': return make(TokenKind::Semicolon, ";", line, col);
        case ':': return make(TokenKind::Colon, ":", line, col);
        case '.': return make(TokenKind::Dot, ".", line, col);
        case '+':
            if (peek() == '=') { get(); return make(TokenKind::PlusEq, "+=", line, col); }
            return make(TokenKind::Plus, "+", line, col);
        case '-':
            if (peek() == '=') { get(); return make(TokenKind::MinusEq, "-=", line, col); }
            return make(TokenKind::Minus, "-", line, col);
        case '*':
            if (peek() == '=') { get(); return make(TokenKind::StarEq, "*=", line, col); }
            return make(TokenKind::Star, "*", line, col);
        case '/':
            if (peek() == '=') { get(); return make(TokenKind::SlashEq, "/=", line, col); }
            return make(TokenKind::Slash, "/", line, col);
        case '%':
            if (peek() == '=') { get(); return make(TokenKind::PercentEq, "%=", line, col); }
            return make(TokenKind::Percent, "%", line, col);
        case '=':
            if (peek() == '=') { get(); return make(TokenKind::EqEq, "==", line, col); }
            if (peek() == '>') { get(); return make(TokenKind::Arrow, "=>", line, col); }
            return make(TokenKind::Eq, "=", line, col);
        case '!':
            if (peek() == '=') { get(); return make(TokenKind::BangEq, "!=", line, col); }
            diags_.error("E0007", "Unexpected '!'; use 'not' for logical negation", {file_, line, col},
                         "Replace '!' with 'not'.");
            return make(TokenKind::BangEq, "!=", line, col);
        case '<':
            if (peek() == '=') { get(); return make(TokenKind::LtEq, "<=", line, col); }
            return make(TokenKind::Lt, "<", line, col);
        case '>':
            if (peek() == '=') { get(); return make(TokenKind::GtEq, ">=", line, col); }
            return make(TokenKind::Gt, ">", line, col);
        default: {
            std::string msg = "Unexpected character: '";
            msg += c;
            msg += "'";
            diags_.error("E0008", msg, {file_, line, col});
            return nextToken();
        }
    }
}

std::vector<Token> Lexer::lexAll() {
    std::vector<Token> out;
    size_t line = 1, column = 1;
    for (size_t i = 0; i < src_.size();) {
        auto lead = static_cast<unsigned char>(src_[i]);
        size_t width = 0;
        if (lead < 0x80) width = 1;
        else if (lead >= 0xC2 && lead <= 0xDF) width = 2;
        else if (lead >= 0xE0 && lead <= 0xEF) width = 3;
        else if (lead >= 0xF0 && lead <= 0xF4) width = 4;
        bool valid = width != 0 && width <= src_.size() - i;
        for (size_t j = 1; valid && j < width; ++j) {
            auto byte = static_cast<unsigned char>(src_[i + j]);
            valid = byte >= 0x80 && byte <= 0xBF;
            if (j == 1) {
                valid = valid && !(lead == 0xE0 && byte < 0xA0) &&
                    !(lead == 0xED && byte > 0x9F) && !(lead == 0xF0 && byte < 0x90) &&
                    !(lead == 0xF4 && byte > 0x8F);
            }
        }
        if (!valid) {
            diags_.error("E0009", "Source is not valid UTF-8", {file_, line, column});
            return {make(TokenKind::End, "", line, column)};
        }
        i += width;
        if (lead == '\n') { ++line; column = 1; }
        else column += width;
    }
    for (;;) {
        Token t = nextToken();
        out.push_back(t);
        if (t.kind == TokenKind::End) break;
    }
    return out;
}

const char *tokenKindName(TokenKind k) {
    switch (k) {
        case TokenKind::End: return "end";
        case TokenKind::Identifier: return "identifier";
        case TokenKind::IntLiteral: return "int literal";
        case TokenKind::FloatLiteral: return "float literal";
        case TokenKind::StringLiteral: return "string literal";
        case TokenKind::CharLiteral: return "char literal";
        case TokenKind::CommentLine: return "line comment";
        case TokenKind::CommentBlock: return "block comment";
        case TokenKind::KwModule: return "module";
        case TokenKind::KwImport: return "import";
        case TokenKind::KwExport: return "export";
        case TokenKind::KwStruct: return "struct";
        case TokenKind::KwVar: return "var";
        case TokenKind::KwConst: return "const";
        case TokenKind::KwFn: return "fn";
        case TokenKind::KwIf: return "if";
        case TokenKind::KwElif: return "elif";
        case TokenKind::KwElse: return "else";
        case TokenKind::KwLet: return "let";
        case TokenKind::KwFor: return "for";
        case TokenKind::KwIn: return "in";
        case TokenKind::KwWhile: return "while";
        case TokenKind::KwBreak: return "break";
        case TokenKind::KwContinue: return "continue";
        case TokenKind::KwReturn: return "return";
        case TokenKind::KwAnd: return "and";
        case TokenKind::KwOr: return "or";
        case TokenKind::KwNot: return "not";
        case TokenKind::KwTest: return "test";
        case TokenKind::KwTrue: return "True";
        case TokenKind::KwFalse: return "False";
        case TokenKind::KwNone: return "None";
        case TokenKind::LParen: return "(";
        case TokenKind::RParen: return ")";
        case TokenKind::LBrace: return "{";
        case TokenKind::RBrace: return "}";
        case TokenKind::LBracket: return "[";
        case TokenKind::RBracket: return "]";
        case TokenKind::Comma: return ",";
        case TokenKind::Semicolon: return ";";
        case TokenKind::Colon: return ":";
        case TokenKind::Dot: return ".";
        case TokenKind::Arrow: return "=>";
        case TokenKind::Plus: return "+";
        case TokenKind::Minus: return "-";
        case TokenKind::Star: return "*";
        case TokenKind::Slash: return "/";
        case TokenKind::Percent: return "%";
        case TokenKind::Eq: return "=";
        case TokenKind::EqEq: return "==";
        case TokenKind::BangEq: return "!=";
        case TokenKind::Lt: return "<";
        case TokenKind::LtEq: return "<=";
        case TokenKind::Gt: return ">";
        case TokenKind::GtEq: return ">=";
        case TokenKind::PlusEq: return "+=";
        case TokenKind::MinusEq: return "-=";
        case TokenKind::StarEq: return "*=";
        case TokenKind::SlashEq: return "/=";
        case TokenKind::PercentEq: return "%=";
    }
    return "?";
}

} // namespace velo
