#include "Formatter/formatter.hpp"
#include "Compiler/lexer.hpp"
#include "Compiler/diagnostic.hpp"
#include "Compiler/parser.hpp"
#include "PackageTool/manifest.hpp"
#include <algorithm>
#include <sstream>
#include <cctype>

namespace velo {

// Minimal formatter: normalizes indentation (4 spaces), spaces around binary ops and after commas,
// braces on same line, `} elif`/`} else` on same line, trims trailing spaces, ensures LF and final newline.
// It preserves comments and string/char literals by tokenizing at lexical level.
FormatResult formatSource(const std::string &source, const std::string &path, bool manifest) {
    FormatResult r;
    DiagnosticEngine diags;
    Lexer lx(path, source, diags);
    lx.setKeepComments(true);
    auto tokens = lx.lexAll();
    // If lexing produced errors (unterminated etc.), report and don't format destructively.
    if (diags.hasErrors()) { r.error = diags.format(diags.all().front()); r.formatted = source; return r; }
    // Validate syntax with the normal token stream before rewriting the file.
    DiagnosticEngine parseDiags;
    if (manifest) {
        ManifestParser parser(source, path, parseDiags);
        (void)parser.parse();
    } else {
        auto syntaxTokens = tokens;
        std::erase_if(syntaxTokens, [](const Token &token) {
            return token.kind == TokenKind::CommentLine || token.kind == TokenKind::CommentBlock;
        });
        Parser parser(std::move(syntaxTokens), parseDiags, path);
        (void)parser.parseSourceFile();
    }
    if (parseDiags.hasErrors()) {
        r.error = parseDiags.format(parseDiags.all().front());
        r.formatted = source;
        return r;
    }

    std::string out;
    int indent = 0;
    auto emitIndent = [&](){ for(int i=0;i<indent*4;i++) out.push_back(' '); };
    bool atLineStart = true;
    bool afterUnaryMinus = false;
    TokenKind prev = TokenKind::End;

    auto trimTrailingSpaces = [&](){
        while(!out.empty() && (out.back()==' ' || out.back()=='\t')) out.pop_back();
    };
    auto newline = [&](){ trimTrailingSpaces(); out.push_back('\n'); atLineStart=true; };
    auto space = [&](){ if(!atLineStart && !out.empty() && out.back()!=' ' && out.back()!='\n' && out.back()!='(' && out.back()!='[') out.push_back(' '); };

    auto isBinaryOp = [&](TokenKind k){
        switch(k){ case TokenKind::Plus: case TokenKind::Minus: case TokenKind::Star: case TokenKind::Slash: case TokenKind::Percent:
            case TokenKind::Eq: case TokenKind::EqEq: case TokenKind::BangEq: case TokenKind::Lt: case TokenKind::LtEq: case TokenKind::Gt: case TokenKind::GtEq:
            case TokenKind::PlusEq: case TokenKind::MinusEq: case TokenKind::StarEq: case TokenKind::SlashEq: case TokenKind::PercentEq:
            case TokenKind::KwAnd: case TokenKind::KwOr: case TokenKind::Arrow:
                return true; default: return false; }
    };

    for (size_t i=0;i<tokens.size();i++) {
        Token &t = tokens[i];
        if (t.kind == TokenKind::End) break;
        const bool followsUnaryMinus = afterUnaryMinus;
        afterUnaryMinus = false;

        if (t.kind == TokenKind::CommentLine || t.kind == TokenKind::CommentBlock) {
            if (atLineStart) emitIndent();
            else if (!out.empty() && out.back() != ' ') out.push_back(' ');
            for (size_t j = 0; j < t.text.size(); ++j) {
                if (t.text[j] == '\r') {
                    if (j + 1 < t.text.size() && t.text[j + 1] == '\n') ++j;
                    trimTrailingSpaces();
                    out.push_back('\n');
                } else {
                    if (t.text[j] == '\n') trimTrailingSpaces();
                    out.push_back(t.text[j]);
                }
            }
            newline();
            prev = t.kind;
            continue;
        }

        // handle closing brace
        if (t.kind == TokenKind::RBrace) {
            indent = std::max(0, indent-1);
            trimTrailingSpaces();
            if (!atLineStart) { /* keep on same line only if empty block handled */ newline(); }
            emitIndent(); out.push_back('}'); atLineStart=false;
            prev = t.kind;
            // Keep delimiters attached to a closing brace.
            auto next = tokens[i+1].kind;
            if (next == TokenKind::KwElif || next == TokenKind::KwElse) {
                space();
            } else if (next != TokenKind::Semicolon && next != TokenKind::Comma &&
                       next != TokenKind::RParen && next != TokenKind::RBracket &&
                       next != TokenKind::Dot && !isBinaryOp(next)) {
                newline();
            }
            continue;
        }

        if (t.kind == TokenKind::KwElif || t.kind == TokenKind::KwElse) {
            // if previous wasn't a '}' we just emit normally
            if (prev != TokenKind::RBrace || atLineStart) {
                if (atLineStart) emitIndent();
                else space();
                out += t.text;
                atLineStart=false; prev=t.kind;
            } else {
                // already placed after '} '
                out += t.text;
                atLineStart=false; prev=t.kind;
            }
            continue;
        }

        if (t.kind == TokenKind::LBrace) {
            // ensure space before {
            trimTrailingSpaces();
            if (!atLineStart && !out.empty() && out.back()!=' ' && out.back()!='\n' && out.back()!='(' && out.back()!='[') out.push_back(' ');
            if (atLineStart) emitIndent();
            out.push_back('{');
            indent++;
            newline();
            prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::Semicolon) {
            trimTrailingSpaces();
            out.push_back(';');
            newline();
            prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::Comma) {
            trimTrailingSpaces();
            out.push_back(',');
            out.push_back(' ');
            atLineStart=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::Colon) {
            trimTrailingSpaces();
            out.push_back(':');
            out.push_back(' ');
            atLineStart=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::Dot) {
            trimTrailingSpaces();
            out.push_back('.');
            atLineStart=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::LParen || t.kind == TokenKind::LBracket) {
            if (atLineStart) emitIndent();
            else if (prev == TokenKind::KwIf || prev == TokenKind::KwElif ||
                     prev == TokenKind::KwWhile || prev == TokenKind::KwReturn ||
                     prev == TokenKind::KwIn || prev == TokenKind::KwNot ||
                     (manifest && prev == TokenKind::Identifier && t.kind == TokenKind::LBracket)) space();
            out.push_back(t.kind==TokenKind::LParen?'(':'[');
            atLineStart=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::RParen || t.kind == TokenKind::RBracket) {
            trimTrailingSpaces();
            out.push_back(t.kind==TokenKind::RParen?')':']');
            atLineStart=false; prev=t.kind;
            continue;
        }

        if (isBinaryOp(t.kind)) {
            // unary minus: if prev is start or another op or lparen/lbracket/comma/eq etc.
            bool unaryMinus = t.kind == TokenKind::Minus &&
                (atLineStart || isBinaryOp(prev) || prev == TokenKind::LParen ||
                 prev == TokenKind::LBracket || prev == TokenKind::Comma ||
                 prev == TokenKind::KwReturn || prev == TokenKind::KwNot ||
                 prev == TokenKind::KwIf || prev == TokenKind::KwElif ||
                 prev == TokenKind::KwWhile || prev == TokenKind::KwIn || prev == TokenKind::Colon);
            if (unaryMinus) {
                if (atLineStart) emitIndent();
                else if (!followsUnaryMinus) space();
                out += t.text;
                atLineStart=false; afterUnaryMinus=true; prev=t.kind;
                continue;
            }
            trimTrailingSpaces();
            if (!out.empty() && out.back()!=' ' && out.back()!='\n') out.push_back(' ');
            out += t.text;
            out.push_back(' ');
            atLineStart=false; prev=t.kind;
            continue;
        }

        // normal token
        if (atLineStart) emitIndent();
        else {
            // decide spacing
            bool noSpaceBefore = followsUnaryMinus || prev == TokenKind::LParen ||
                                 prev == TokenKind::LBracket || prev == TokenKind::Dot;
            if (!noSpaceBefore) {
                if (!out.empty() && out.back()!=' ' && out.back()!='\n' && out.back()!='(' && out.back()!='[') out.push_back(' ');
            }
        }

        // emit token text
        if (t.kind == TokenKind::StringLiteral) {
            out.push_back('"'); out += t.text; out.push_back('"');
        } else if (t.kind == TokenKind::CharLiteral) {
            out.push_back('\''); out += t.text; out.push_back('\'');
        } else {
            out += t.text;
        }
        atLineStart=false;
        prev = t.kind;
    }

    // ensure final newline
    trimTrailingSpaces();
    if (out.empty() || out.back()!='\n') out.push_back('\n');

    r.formatted = out;
    r.changed = (out != source);
    // normalize original for comparison? we compare as-is
    return r;
}

} // namespace velo
