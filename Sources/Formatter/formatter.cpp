#include "Formatter/formatter.hpp"
#include "Compiler/lexer.hpp"
#include "Compiler/diagnostic.hpp"
#include "Compiler/parser.hpp"
#include <sstream>
#include <cctype>

namespace velo {

// Minimal formatter: normalizes indentation (4 spaces), spaces around binary ops and after commas,
// braces on same line, `} elif`/`} else` on same line, trims trailing spaces, ensures LF and final newline.
// It preserves comments and string/char literals by tokenizing at lexical level.
FormatResult formatSource(const std::string &source) {
    FormatResult r;
    DiagnosticEngine diags;
    Lexer lx("<format>", source, diags);
    lx.setKeepComments(true);
    auto tokens = lx.lexAll();
    // If lexing produced errors (unterminated etc.), report and don't format destructively.
    if (diags.hasErrors()) { r.error = diags.format(diags.all().front()); r.formatted = source; return r; }
    // Validate syntax with the normal token stream before rewriting the file.
    DiagnosticEngine parseDiags;
    Lexer syntaxLexer("<format>", source, parseDiags);
    auto syntaxTokens = syntaxLexer.lexAll();
    Parser parser(std::move(syntaxTokens), parseDiags, "<format>");
    (void)parser.parseSourceFile();
    if (parseDiags.hasErrors()) {
        r.error = parseDiags.format(parseDiags.all().front());
        r.formatted = source;
        return r;
    }

    std::string out;
    int indent = 0;
    auto emitIndent = [&](){ for(int i=0;i<indent*4;i++) out.push_back(' '); };
    bool atLineStart = true;
    bool needSpace = false;
    TokenKind prev = TokenKind::End;

    auto trimTrailingSpaces = [&](){
        while(!out.empty() && (out.back()==' ' || out.back()=='\t')) out.pop_back();
    };
    auto newline = [&](){ trimTrailingSpaces(); out.push_back('\n'); atLineStart=true; needSpace=false; };
    auto space = [&](){ if(!atLineStart && !out.empty() && out.back()!=' ' && out.back()!='\n' && out.back()!='(' && out.back()!='[') out.push_back(' '); needSpace=false; };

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

        if (t.kind == TokenKind::CommentLine) {
            if (atLineStart) emitIndent();
            else if (!out.empty() && out.back() != ' ') out.push_back(' ');
            out += t.text;
            newline();
            prev = t.kind;
            continue;
        }
        if (t.kind == TokenKind::CommentBlock) {
            if (atLineStart) emitIndent();
            else if (!out.empty() && out.back() != ' ') out.push_back(' ');
            out += t.text;
            newline();
            prev = t.kind;
            continue;
        }

        // handle closing brace
        if (t.kind == TokenKind::RBrace) {
            indent = std::max(0, indent-1);
            trimTrailingSpaces();
            if (!atLineStart) { /* keep on same line only if empty block handled */ newline(); }
            emitIndent(); out.push_back('}'); atLineStart=false; needSpace=false;
            prev = t.kind;
            // check for elif/else
            if (i+1 < tokens.size() && (tokens[i+1].kind == TokenKind::KwElif || tokens[i+1].kind == TokenKind::KwElse)) {
                out.push_back(' ');
                // let next iteration print elif/else
                needSpace=false; atLineStart=false;
            } else {
                newline();
            }
            continue;
        }

        if (t.kind == TokenKind::KwElif || t.kind == TokenKind::KwElse) {
            // if previous wasn't a '}' we just emit normally
            if (prev != TokenKind::RBrace) {
                if (atLineStart) emitIndent();
                else space();
                out += t.text;
                atLineStart=false; needSpace=true; prev=t.kind;
            } else {
                // already placed after '} '
                out += t.text;
                atLineStart=false; needSpace=true; prev=t.kind;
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
            atLineStart=false; needSpace=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::Colon) {
            trimTrailingSpaces();
            out.push_back(':');
            out.push_back(' ');
            atLineStart=false; needSpace=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::Dot) {
            trimTrailingSpaces();
            out.push_back('.');
            atLineStart=false; needSpace=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::LParen || t.kind == TokenKind::LBracket) {
            if (atLineStart) emitIndent();
            // no space before ( for calls/index, but space for control keywords handled by needSpace
            if (t.kind == TokenKind::LParen) {
                // space if prev was a keyword like if/while/for or return? no - keep compact: if (cond) but we follow examples: `if Age >= 18 {` (no paren)
                // for calls, no space.
            }
            if (t.kind == TokenKind::LBracket) {
                // space before [ only in some cases; keep simple
            }
            // avoid extra space before ( in calls
            if (t.kind == TokenKind::LParen && !atLineStart && !out.empty() && out.back()==' ') {
                // keep space if previous was a control keyword not used in Velo (none use parens) so remove
                // but don't remove if it's like `return (` unlikely
            }
            out.push_back(t.kind==TokenKind::LParen?'(':'[');
            atLineStart=false; needSpace=false; prev=t.kind;
            continue;
        }

        if (t.kind == TokenKind::RParen || t.kind == TokenKind::RBracket) {
            trimTrailingSpaces();
            out.push_back(t.kind==TokenKind::RParen?')':']');
            atLineStart=false; needSpace=false; prev=t.kind;
            continue;
        }

        if (isBinaryOp(t.kind)) {
            // unary minus: if prev is start or another op or lparen/lbracket/comma/eq etc.
            bool unaryMinus = (t.kind == TokenKind::Minus) && (prev==TokenKind::End || prev==TokenKind::LParen || prev==TokenKind::LBracket || prev==TokenKind::Comma || prev==TokenKind::Eq || prev==TokenKind::EqEq || prev==TokenKind::BangEq || prev==TokenKind::Lt || prev==TokenKind::LtEq || prev==TokenKind::Gt || prev==TokenKind::GtEq || prev==TokenKind::Plus || prev==TokenKind::Minus || prev==TokenKind::Star || prev==TokenKind::Slash || prev==TokenKind::Percent || prev==TokenKind::PlusEq || prev==TokenKind::MinusEq || prev==TokenKind::StarEq || prev==TokenKind::SlashEq || prev==TokenKind::PercentEq || prev==TokenKind::KwReturn || prev==TokenKind::KwAnd || prev==TokenKind::KwOr || prev==TokenKind::KwNot || prev==TokenKind::Colon);
            if (unaryMinus) {
                if (atLineStart) emitIndent();
                else if (needSpace) space();
                out += t.text;
                atLineStart=false; needSpace=false; prev=t.kind;
                continue;
            }
            trimTrailingSpaces();
            if (!out.empty() && out.back()!=' ' && out.back()!='\n') out.push_back(' ');
            out += t.text;
            out.push_back(' ');
            atLineStart=false; needSpace=false; prev=t.kind;
            continue;
        }

        // normal token
        if (atLineStart) emitIndent();
        else {
            // decide spacing
            bool noSpaceBefore = (prev==TokenKind::LParen || prev==TokenKind::LBracket || prev==TokenKind::Dot || prev==TokenKind::KwNot || prev==TokenKind::End);
            bool noSpaceAfterPrev = (prev==TokenKind::Dot);
            if (!noSpaceBefore && !noSpaceAfterPrev) {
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
        needSpace=true;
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
