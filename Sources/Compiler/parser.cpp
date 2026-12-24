#include "Compiler/parser.hpp"
#include <functional>
#include <map>
#include <sstream>

namespace velo {

Parser::Parser(std::vector<Token> tokens, DiagnosticEngine &diags, std::string file)
    : tokens_(std::move(tokens)), diags_(diags), file_(std::move(file)) {}

const Token &Parser::peek(size_t offset) const {
    size_t i = pos_ + offset;
    if (i >= tokens_.size()) return tokens_.back();
    return tokens_[i];
}
const Token &Parser::prev() const { return tokens_[pos_ - 1]; }
bool Parser::at(TokenKind k) const { return peek().kind == k; }
bool Parser::check(TokenKind k, size_t offset) const { return peek(offset).kind == k; }
const Token &Parser::advance() { if (!at(TokenKind::End)) pos_++; return prev(); }
bool Parser::match(TokenKind k) { if (at(k)) { advance(); return true; } return false; }

bool Parser::expect(TokenKind k, const std::string &msg) {
    if (at(k)) { advance(); return true; }
    diags_.error("E0100", msg + ", found '" + peek().text + "'", peek().loc,
                 std::string("Expected ") + tokenKindName(k) + ".");
    return false;
}

void Parser::synchronizeTop() {
    while (!at(TokenKind::End)) {
        if (peek().kind == TokenKind::Semicolon) { advance(); return; }
        if (at(TokenKind::KwFn) || at(TokenKind::KwStruct) || at(TokenKind::KwImport) ||
            at(TokenKind::KwExport) || at(TokenKind::KwTest) || at(TokenKind::KwVar) || at(TokenKind::KwConst) ||
            at(TokenKind::KwModule)) return;
        advance();
    }
}

void Parser::synchronizeStmt() {
    while (!at(TokenKind::End)) {
        if (peek().kind == TokenKind::Semicolon) { advance(); return; }
        switch (peek().kind) {
            case TokenKind::KwIf: case TokenKind::KwWhile: case TokenKind::KwFor:
            case TokenKind::KwReturn: case TokenKind::KwBreak: case TokenKind::KwContinue:
            case TokenKind::KwVar: case TokenKind::KwConst: case TokenKind::RBrace:
                return;
            default: break;
        }
        advance();
    }
}

SourceFile Parser::parseSourceFile() {
    SourceFile sf;
    sf.path = file_;
    if (!expect(TokenKind::KwModule, "Expected 'module' declaration")) {
        // try to continue
    } else {
        sf.moduleLoc = prev().loc;
        if (expect(TokenKind::Identifier, "Expected module name")) {
            sf.moduleName = prev().text;
        }
        expect(TokenKind::Semicolon, "Expected ';' after module declaration");
    }
    // imports
    while (at(TokenKind::KwImport)) {
        SourceLocation loc = peek().loc;
        advance();
        if (expect(TokenKind::Identifier, "Expected module name in import")) {
            sf.imports.push_back({prev().text, loc});
        }
        expect(TokenKind::Semicolon, "Expected ';' after import");
    }
    // top-level decls
    while (!at(TokenKind::End)) {
        bool isExport = false;
        SourceLocation loc = peek().loc;
        if (at(TokenKind::KwExport)) { isExport = true; advance(); loc = prev().loc; }
        if (at(TokenKind::KwFn)) {
            sf.functions.push_back(parseFunction(isExport));
        } else if (at(TokenKind::Identifier) && peek().text == "protocol") {
            sf.protocols.push_back(parseProtocol(isExport));
        } else if (at(TokenKind::KwStruct)) {
            sf.structs.push_back(parseStruct(isExport));
        } else if (at(TokenKind::Identifier) && peek().text == "enum") {
            sf.enums.push_back(parseEnum(isExport));
        } else if (at(TokenKind::KwVar) || at(TokenKind::KwConst)) {
            BindingStmt b = parseBinding();
            b.isExport = isExport;
            sf.bindings.push_back(std::move(b));
        } else if (at(TokenKind::KwTest)) {
            if (isExport) diags_.error("E0101", "'export' cannot be applied to tests", loc);
            sf.tests.push_back(parseTest());
        } else if (at(TokenKind::End)) {
            break;
        } else {
            diags_.error("E0100", std::string("Unexpected token at top level: '") + peek().text + "'", peek().loc);
            synchronizeTop();
        }
    }
    return sf;
}

TypeNode Parser::parseType() {
    TypeNode t;
    t.loc = peek().loc;
    if (match(TokenKind::LParen)) {
        t.name = "<tuple>";
        t.args.push_back(parseType());
        expect(TokenKind::Comma, "Expected at least two tuple types");
        do { t.args.push_back(parseType()); } while (match(TokenKind::Comma));
        expect(TokenKind::RParen, "Expected ')' after tuple type");
        return t;
    }
    if (!expect(TokenKind::Identifier, "Expected type name")) {
        t.name = "<error>";
        return t;
    }
    t.name = prev().text;
    if (at(TokenKind::LBracket)) t.args = parseTypeArguments();
    return t;
}

std::vector<TypeNode> Parser::parseTypeArguments() {
    expect(TokenKind::LBracket, "Expected '[' before type arguments");
    std::vector<TypeNode> arguments;
    do { arguments.push_back(parseType()); } while (match(TokenKind::Comma));
    expect(TokenKind::RBracket, "Expected ']' after type arguments");
    return arguments;
}

std::vector<std::string> Parser::parseTypeParameters(std::vector<ProtocolConstraint> *constraints) {
    std::vector<std::string> parameters;
    if (match(TokenKind::LBracket)) {
        do {
            if (!expect(TokenKind::Identifier, "Expected type parameter name")) break;
            parameters.push_back(prev().text);
            if (match(TokenKind::Colon)) {
                const auto location = peek().loc;
                if (expect(TokenKind::Identifier, "Expected protocol name after ':'")) {
                    if (constraints) constraints->push_back({parameters.back(), {prev().text, location}});
                    else diags_.error("E0402", "Protocol constraints are only supported on generic functions", location);
                }
            }
        } while (match(TokenKind::Comma));
        expect(TokenKind::RBracket, "Expected ']' after type parameters");
    }
    return parameters;
}

size_t Parser::typeArgumentsEnd() const {
    if (!at(TokenKind::LBracket)) return 0;
    size_t cursor = 0;
    std::function<bool()> type;
    auto list = [&](TokenKind open, TokenKind close, size_t minimum) {
        if (!check(open, cursor++)) return false;
        size_t count = 0;
        do {
            if (!type()) return false;
            ++count;
            if (!check(TokenKind::Comma, cursor)) break;
            ++cursor;
        } while (true);
        return count >= minimum && check(close, cursor++);
    };
    type = [&] {
        if (check(TokenKind::LParen, cursor)) return list(TokenKind::LParen, TokenKind::RParen, 2);
        if (!check(TokenKind::Identifier, cursor++)) return false;
        return !check(TokenKind::LBracket, cursor) || list(TokenKind::LBracket, TokenKind::RBracket, 1);
    };
    return list(TokenKind::LBracket, TokenKind::RBracket, 1) ? cursor : 0;
}

std::vector<Param> Parser::parseParams() {
    std::vector<Param> params;
    if (at(TokenKind::RParen)) return params;
    do {
        Param p;
        p.loc = peek().loc;
        if (!expect(TokenKind::Identifier, "Expected parameter name")) break;
        p.name = prev().text;
        expect(TokenKind::Colon, "Expected ':' after parameter name");
        p.type = parseType();
        params.push_back(std::move(p));
    } while (match(TokenKind::Comma));
    return params;
}

BlockPtr Parser::parseBlock() {
    auto block = std::make_unique<Block>();
    block->loc = peek().loc;
    if (!expect(TokenKind::LBrace, "Expected '{'")) return block;
    while (!at(TokenKind::RBrace) && !at(TokenKind::End)) {
        auto st = parseStatement();
        if (st) block->statements.push_back(std::move(st));
        else synchronizeStmt();
    }
    expect(TokenKind::RBrace, "Expected '}'");
    return block;
}

FunctionDecl Parser::parseFunction(bool isExport) {
    FunctionDecl fn;
    fn.isExport = isExport;
    fn.loc = peek().loc;
    expect(TokenKind::KwFn, "Expected 'fn'");
    if (expect(TokenKind::Identifier, "Expected function name")) fn.name = prev().text;
    fn.typeParameters = parseTypeParameters(&fn.constraints);
    expect(TokenKind::LParen, "Expected '('");
    fn.params = parseParams();
    expect(TokenKind::RParen, "Expected ')'");
    if (match(TokenKind::Arrow)) {
        fn.returnType = parseType();
    }
    fn.body = parseBlock();
    return fn;
}

StructDecl Parser::parseStruct(bool isExport) {
    StructDecl s;
    s.isExport = isExport;
    s.loc = peek().loc;
    expect(TokenKind::KwStruct, "Expected 'struct'");
    if (expect(TokenKind::Identifier, "Expected struct name")) s.name = prev().text;
    s.typeParameters = parseTypeParameters();
    if (match(TokenKind::Colon)) {
        do {
            const auto location = peek().loc;
            if (!expect(TokenKind::Identifier, "Expected protocol name in conformance list")) break;
            s.conformances.push_back({prev().text, location});
        } while (match(TokenKind::Comma));
    }
    expect(TokenKind::LBrace, "Expected '{'");
    while (!at(TokenKind::RBrace) && !at(TokenKind::End)) {
        if (at(TokenKind::KwFn) || (at(TokenKind::KwExport) && check(TokenKind::KwFn, 1))) {
            bool exported = match(TokenKind::KwExport);
            s.methods.push_back(std::make_shared<FunctionDecl>(parseFunction(exported)));
            continue;
        }
        FieldDecl f;
        f.loc = peek().loc;
        if (at(TokenKind::KwVar) || at(TokenKind::KwConst)) {
            f.isConst = at(TokenKind::KwConst);
            advance();
        } else {
            diags_.error("E0102", "Struct field must declare mutability with 'var' or 'const'", peek().loc);
            // try to recover
        }
        if (expect(TokenKind::Identifier, "Expected field name")) f.name = prev().text;
        expect(TokenKind::Colon, "Expected ':' after field name");
        f.type = parseType();
        expect(TokenKind::Semicolon, "Expected ';' after field");
        s.fields.push_back(std::move(f));
    }
    expect(TokenKind::RBrace, "Expected '}'");
    return s;
}

ProtocolDecl Parser::parseProtocol(bool isExport) {
    ProtocolDecl protocol;
    protocol.isExport = isExport;
    protocol.loc = advance().loc;
    if (expect(TokenKind::Identifier, "Expected protocol name")) protocol.name = prev().text;
    if (!expect(TokenKind::LBrace, "Expected '{' before protocol requirements")) return protocol;
    std::map<std::string, SourceLocation> names;
    while (!at(TokenKind::End) && !at(TokenKind::RBrace)) {
        if (!match(TokenKind::KwFn)) {
            diags_.error("E0402", "Only method requirements are allowed in a protocol", peek().loc);
            if (at(TokenKind::LBrace)) parseBlock();
            else advance();
            continue;
        }
        MethodRequirement requirement;
        requirement.loc = peek().loc;
        if (expect(TokenKind::Identifier, "Expected method requirement name")) requirement.name = prev().text;
        if (at(TokenKind::LBracket)) {
            diags_.error("E0402", "Method requirements do not take type parameters", peek().loc);
            parseTypeParameters();
        }
        expect(TokenKind::LParen, "Expected '(' in method requirement");
        requirement.params = parseParams();
        expect(TokenKind::RParen, "Expected ')' after method requirement parameters");
        if (match(TokenKind::Arrow)) requirement.returnType = parseType();
        if (!requirement.params.empty() && requirement.params.front().name == "Self") {
            diags_.error("E0402", "A method requirement must omit the explicit receiver", requirement.params.front().loc);
        }
        if (at(TokenKind::LBrace)) {
            diags_.error("E0402", "A method requirement cannot have a body", peek().loc);
            parseBlock();
            match(TokenKind::Semicolon);
        } else {
            expect(TokenKind::Semicolon, "Expected ';' after method requirement");
        }
        if (auto [first, inserted] = names.emplace(requirement.name, requirement.loc); !inserted) {
            const auto &loc = first->second;
            diags_.error("E0402", "Duplicate method requirement '" + requirement.name + "'", requirement.loc,
                        "First declared at " + loc.file + ":" + std::to_string(loc.line) + ":" + std::to_string(loc.column));
        }
        protocol.requirements.push_back(std::move(requirement));
    }
    if (protocol.requirements.empty()) {
        diags_.error("E0402", "Protocol must declare at least one method requirement", protocol.loc);
    }
    expect(TokenKind::RBrace, "Expected '}' after protocol requirements");
    return protocol;
}

EnumDecl Parser::parseEnum(bool isExport) {
    EnumDecl declaration{isExport, {}, {}, advance().loc};
    if (expect(TokenKind::Identifier, "Expected enumeration name")) declaration.name = prev().text;
    if (!expect(TokenKind::LBrace, "Expected '{' after enumeration name")) return declaration;
    while (!at(TokenKind::RBrace) && !at(TokenKind::End)) {
        EnumCase variant;
        variant.loc = peek().loc;
        if (!expect(TokenKind::Identifier, "Expected variant name")) { advance(); continue; }
        variant.name = prev().text;
        if (match(TokenKind::LParen)) {
            do { variant.parameters.push_back(parseType()); } while (match(TokenKind::Comma));
            expect(TokenKind::RParen, "Expected ')' after variant types");
        }
        expect(TokenKind::Semicolon, "Expected ';' after variant");
        declaration.cases.push_back(std::move(variant));
    }
    if (declaration.cases.empty()) diags_.error("E0106", "Enumeration requires at least one variant", declaration.loc);
    expect(TokenKind::RBrace, "Expected '}' after variants");
    return declaration;
}

BindingStmt Parser::parseBinding() {
    BindingStmt b;
    b.loc = peek().loc;
    b.isConst = at(TokenKind::KwConst);
    advance(); // var/const
    if (expect(TokenKind::Identifier, "Expected binding name")) b.name = prev().text;
    if (match(TokenKind::Colon)) {
        b.type = parseType();
    }
    expect(TokenKind::Eq, "Expected '=' in binding");
    b.init = parseExpression();
    expect(TokenKind::Semicolon, "Expected ';' after binding");
    return b;
}

TestDecl Parser::parseTest() {
    TestDecl t;
    t.loc = peek().loc;
    expect(TokenKind::KwTest, "Expected 'test'");
    if (expect(TokenKind::StringLiteral, "Expected test name string")) {
        t.name = prev().stringValue;
    }
    t.body = parseBlock();
    return t;
}

StmtPtr Parser::parseStatement() {
    if (at(TokenKind::KwVar) || at(TokenKind::KwConst)) return parseBindingStmt();
    if (at(TokenKind::KwIf)) return parseIf();
    if (at(TokenKind::KwWhile)) return parseWhile();
    if (at(TokenKind::KwFor)) return parseFor();
    if (at(TokenKind::KwReturn)) return parseReturn();
    if (at(TokenKind::Identifier) && peek().text == "match" && startsMatch()) return parseMatch();
    if (at(TokenKind::KwBreak)) {
        auto s = std::make_unique<Stmt>(); s->loc = peek().loc; advance(); s->node = BreakStmt{}; expect(TokenKind::Semicolon, "Expected ';' after 'break'"); return s;
    }
    if (at(TokenKind::KwContinue)) {
        auto s = std::make_unique<Stmt>(); s->loc = peek().loc; advance(); s->node = ContinueStmt{}; expect(TokenKind::Semicolon, "Expected ';' after 'continue'"); return s;
    }
    return parseExprOrAssignStmt();
}

bool Parser::startsMatch() const {
    // A brace followed by a case arm cannot be an initializer or expression
    // statement from 0.1. Keep `match(...)`, `match = ...`, etc. as expressions.
    size_t depth = 0;
    for (size_t i = 1; ; ++i) {
        switch (peek(i).kind) {
            case TokenKind::End: case TokenKind::Semicolon: return false;
            case TokenKind::LParen: case TokenKind::LBracket: ++depth; break;
            case TokenKind::RParen: case TokenKind::RBracket:
                if (depth == 0) return false;
                --depth;
                break;
            case TokenKind::LBrace:
                if (depth == 0) {
                    return i > 1 && check(TokenKind::Identifier, i + 1) &&
                           peek(i + 1).text == "case" && !check(TokenKind::Colon, i + 2);
                }
                break;
            case TokenKind::RBrace:
                if (depth == 0) return false;
                break;
            default: break;
        }
    }
}

StmtPtr Parser::parseMatch() {
    auto statement = std::make_unique<Stmt>();
    statement->loc = advance().loc;
    MatchStmt matchStatement;
    matchStatement.value = parseExpression(true);
    expect(TokenKind::LBrace, "Expected '{' before match arms");
    while (at(TokenKind::Identifier) && peek().text == "case") {
        advance();
        auto pattern = parseMatchPattern();
        matchStatement.arms.push_back({std::move(pattern), parseBlock()});
    }
    expect(TokenKind::RBrace, "Expected '}' after match arms");
    statement->node = std::move(matchStatement);
    return statement;
}

MatchPattern Parser::parseMatchPattern() {
    using Kind = MatchPattern::Kind;
    MatchPattern pattern;
    pattern.loc = peek().loc;
    if (match(TokenKind::LParen)) {
        pattern.kind = Kind::Tuple;
        pattern.children.push_back(parseMatchPattern());
        expect(TokenKind::Comma, "Expected at least two tuple patterns");
        do { pattern.children.push_back(parseMatchPattern()); } while (match(TokenKind::Comma));
        expect(TokenKind::RParen, "Expected ')' after tuple pattern");
        return pattern;
    }
    if (match(TokenKind::KwNone)) {
        pattern.kind = Kind::Variant;
        pattern.name = "None";
        return pattern;
    }
    if (!expect(TokenKind::Identifier, "Expected a match pattern")) return pattern;
    pattern.name = prev().text;
    pattern.kind = pattern.name == "_" ? Kind::Wildcard : Kind::Binding;
    if (match(TokenKind::Dot)) {
        pattern.kind = Kind::Variant;
        pattern.qualifier = std::move(pattern.name);
        if (expect(TokenKind::Identifier, "Expected variant name")) pattern.name = prev().text;
    } else if (pattern.name == "Some" || pattern.name == "Ok" || pattern.name == "Err") {
        pattern.kind = Kind::Variant;
        if (!at(TokenKind::LParen)) expect(TokenKind::LParen, "Expected '(' after variant");
    }
    if (pattern.kind == Kind::Variant && match(TokenKind::LParen)) {
        do { pattern.children.push_back(parseMatchPattern()); } while (match(TokenKind::Comma));
        expect(TokenKind::RParen, "Expected ')' after variant pattern");
    }
    return pattern;
}

StmtPtr Parser::parseBindingStmt() {
    auto s = std::make_unique<Stmt>();
    s->loc = peek().loc;
    s->node = parseBinding();
    return s;
}

StmtPtr Parser::parseIf() {
    auto s = std::make_unique<Stmt>();
    s->loc = peek().loc;
    IfStmt ifs;
    // if branch
    expect(TokenKind::KwIf, "Expected 'if'");
    IfBranch br;
    br.block = nullptr;
    if (at(TokenKind::KwLet)) {
        br.isLet = true;
        advance();
        br.pattern = parsePattern();
        expect(TokenKind::Eq, "Expected '=' in 'if let'");
        br.condition = parseExpression(true);
    } else {
        br.condition = parseExpression(true);
    }
    br.block = parseBlock();
    ifs.ifBranch = std::move(br);
    while (at(TokenKind::KwElif)) {
        advance();
        IfBranch eb;
        if (at(TokenKind::KwLet)) {
            eb.isLet = true;
            advance();
            eb.pattern = parsePattern();
            expect(TokenKind::Eq, "Expected '=' in 'elif let'");
            eb.condition = parseExpression(true);
        } else {
            eb.condition = parseExpression(true);
        }
        eb.block = parseBlock();
        ifs.elifs.push_back(std::move(eb));
    }
    if (match(TokenKind::KwElse)) {
        ifs.elseBlock = parseBlock();
    }
    s->node = std::move(ifs);
    return s;
}

StmtPtr Parser::parseWhile() {
    auto s = std::make_unique<Stmt>();
    s->loc = peek().loc;
    expect(TokenKind::KwWhile, "Expected 'while'");
    WhileStmt ws;
    ws.condition = parseExpression(true);
    ws.body = parseBlock();
    s->node = std::move(ws);
    return s;
}

StmtPtr Parser::parseFor() {
    auto s = std::make_unique<Stmt>();
    s->loc = peek().loc;
    expect(TokenKind::KwFor, "Expected 'for'");
    ForStmt fs;
    fs.varLoc = peek().loc;
    if (expect(TokenKind::Identifier, "Expected loop variable name")) fs.varName = prev().text;
    expect(TokenKind::KwIn, "Expected 'in' in for loop");
    fs.iterable = parseExpression(true);
    fs.body = parseBlock();
    s->node = std::move(fs);
    return s;
}

StmtPtr Parser::parseReturn() {
    auto s = std::make_unique<Stmt>();
    s->loc = peek().loc;
    expect(TokenKind::KwReturn, "Expected 'return'");
    ReturnStmt rs;
    if (!at(TokenKind::Semicolon)) {
        rs.value = parseExpression();
    }
    expect(TokenKind::Semicolon, "Expected ';' after return");
    s->node = std::move(rs);
    return s;
}

StmtPtr Parser::parseExprOrAssignStmt() {
    auto s = std::make_unique<Stmt>();
    s->loc = peek().loc;
    ExprStmt es;
    es.expr = parseExpression();
    // assignment ops
    if (at(TokenKind::Eq) || at(TokenKind::PlusEq) || at(TokenKind::MinusEq) ||
        at(TokenKind::StarEq) || at(TokenKind::SlashEq) || at(TokenKind::PercentEq)) {
        es.assignOp = peek().text;
        advance();
        es.rhs = parseExpression();
    }
    expect(TokenKind::Semicolon, "Expected ';' after expression");
    s->node = std::move(es);
    return s;
}

Pattern Parser::parsePattern() {
    Pattern p;
    p.loc = peek().loc;
    if (at(TokenKind::KwNone)) {
        advance();
        p.kind = "None";
        return p;
    }
    if (at(TokenKind::Identifier) && (peek().text == "Some" || peek().text == "Ok" || peek().text == "Err")) {
        p.kind = peek().text;
        advance();
        expect(TokenKind::LParen, "Expected '(' in pattern");
        if (expect(TokenKind::Identifier, "Expected binding name in pattern")) p.bindingName = prev().text;
        expect(TokenKind::RParen, "Expected ')' in pattern");
        return p;
    }
    diags_.error("E0103", "Invalid pattern in 'if let'", peek().loc,
                 "Use Some(name), Ok(name), Err(name), or None.");
    p.kind = "<error>";
    return p;
}

// --- expressions ---

ExprPtr Parser::parseExpression(bool beforeBlock) {
    bool outer = beforeBlock_;
    beforeBlock_ = beforeBlock;
    auto expr = parseOr();
    beforeBlock_ = outer;
    return expr;
}

ExprPtr Parser::parseOr() {
    auto left = parseAnd();
    while (at(TokenKind::KwOr)) {
        std::string op = peek().text; SourceLocation loc = peek().loc; advance();
        auto right = parseAnd();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprBinary{op, std::move(left), std::move(right)};
        left = std::move(e);
    }
    return left;
}

ExprPtr Parser::parseAnd() {
    auto left = parseEquality();
    while (at(TokenKind::KwAnd)) {
        std::string op = peek().text; SourceLocation loc = peek().loc; advance();
        auto right = parseEquality();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprBinary{op, std::move(left), std::move(right)};
        left = std::move(e);
    }
    return left;
}

ExprPtr Parser::parseEquality() {
    auto left = parseCompare();
    if (at(TokenKind::EqEq) || at(TokenKind::BangEq)) {
        std::string op = peek().text; SourceLocation loc = peek().loc; advance();
        auto right = parseCompare();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprBinary{op, std::move(left), std::move(right)};
        return e; // no chaining
    }
    return left;
}

ExprPtr Parser::parseCompare() {
    auto left = parseAdd();
    if (at(TokenKind::Lt) || at(TokenKind::LtEq) || at(TokenKind::Gt) || at(TokenKind::GtEq)) {
        std::string op = peek().text; SourceLocation loc = peek().loc; advance();
        auto right = parseAdd();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprBinary{op, std::move(left), std::move(right)};
        return e; // no chaining
    }
    return left;
}

ExprPtr Parser::parseAdd() {
    auto left = parseMultiply();
    while (at(TokenKind::Plus) || at(TokenKind::Minus)) {
        std::string op = peek().text; SourceLocation loc = peek().loc; advance();
        auto right = parseMultiply();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprBinary{op, std::move(left), std::move(right)};
        left = std::move(e);
    }
    return left;
}

ExprPtr Parser::parseMultiply() {
    auto left = parseUnary();
    while (at(TokenKind::Star) || at(TokenKind::Slash) || at(TokenKind::Percent)) {
        std::string op = peek().text; SourceLocation loc = peek().loc; advance();
        auto right = parseUnary();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprBinary{op, std::move(left), std::move(right)};
        left = std::move(e);
    }
    return left;
}

ExprPtr Parser::parseUnary() {
    if (at(TokenKind::KwNot) || at(TokenKind::Minus)) {
        std::string op = peek().text; SourceLocation loc = peek().loc; advance();
        auto operand = parseUnary();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprUnary{op, std::move(operand)};
        return e;
    }
    return parsePostfix();
}

ExprPtr Parser::parsePostfix() {
    auto expr = parsePrimary();
    for (;;) {
        size_t end = (std::holds_alternative<ExprName>(expr->node) ||
                      std::holds_alternative<ExprMember>(expr->node)) ? typeArgumentsEnd() : 0;
        if (at(TokenKind::LParen) || (end != 0 && check(TokenKind::LParen, end))) {
            auto types = at(TokenKind::LBracket) ? parseTypeArguments() : std::vector<TypeNode>{};
            SourceLocation loc = peek().loc; advance();
            auto args = parseArguments();
            expect(TokenKind::RParen, "Expected ')' after arguments");
            auto e = std::make_unique<Expr>(); e->loc = loc;
            e->node = ExprCall{std::move(expr), std::move(args), std::nullopt, std::move(types)};
            expr = std::move(e);
        } else if (at(TokenKind::LBracket)) {
            SourceLocation loc = peek().loc; advance();
            auto idx = parseExpression();
            expect(TokenKind::RBracket, "Expected ']' after index");
            auto e = std::make_unique<Expr>(); e->loc = loc;
            e->node = ExprIndex{std::move(expr), std::move(idx)};
            expr = std::move(e);
        } else if (at(TokenKind::Dot)) {
            SourceLocation loc = peek().loc; advance();
            if (expect(TokenKind::Identifier, "Expected member name after '.'")) {
                auto e = std::make_unique<Expr>(); e->loc = loc;
                e->node = ExprMember{std::move(expr), prev().text};
                expr = std::move(e);
            } else {
                break;
            }
        } else {
            break;
        }
    }
    return expr;
}

std::vector<ExprPtr> Parser::parseArguments() {
    std::vector<ExprPtr> args;
    if (at(TokenKind::RParen) || at(TokenKind::RBracket)) return args;
    args.push_back(parseExpression());
    while (match(TokenKind::Comma)) {
        if (at(TokenKind::RParen) || at(TokenKind::RBracket)) break;
        args.push_back(parseExpression());
    }
    return args;
}

static void decodeEscapePart(const std::string &in, std::string &out) {
    for (size_t i = 0; i < in.size(); i++) {
        char c = in[i];
        if (c != '\\') { out.push_back(c); continue; }
        if (i + 1 >= in.size()) break;
        char n = in[++i];
        switch (n) {
            case 'n': out.push_back('\n'); break;
            case 'r': out.push_back('\r'); break;
            case 't': out.push_back('\t'); break;
            case '\\': out.push_back('\\'); break;
            case '"': out.push_back('"'); break;
            case '\'': out.push_back('\''); break;
            case 'u': {
                if (i + 1 < in.size() && in[i + 1] == '{') {
                    i += 2;
                    uint32_t cp = 0;
                    while (i < in.size() && in[i] != '}') {
                        char h = in[i++];
                        uint32_t v = (h >= '0' && h <= '9') ? (uint32_t)(h - '0') :
                                     (h >= 'a' && h <= 'f') ? (uint32_t)(10 + h - 'a') :
                                     (h >= 'A' && h <= 'F') ? (uint32_t)(10 + h - 'A') : 0;
                        cp = cp * 16 + v;
                    }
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
                break;
            }
            default: out.push_back(n); break;
        }
    }
}

static void parseStringInterpolations(ExprStringLit &lit, const SourceLocation &loc, DiagnosticEngine &diags) {
    // Scan raw literal, respecting escapes while recognizing {Identifier}, {{ and }}.
    const std::string &r = lit.raw;
    std::string current;
    auto flushPart = [&]() {
        std::string decoded;
        decodeEscapePart(current, decoded);
        lit.parts.push_back(decoded);
        current.clear();
    };
    for (size_t i = 0; i < r.size(); i++) {
        if (r[i] == '\\') {
            if (i + 1 < r.size() && r[i + 1] == 'u' && i + 2 < r.size() && r[i + 2] == '{') {
                size_t j = i + 3;
                while (j < r.size() && r[j] != '}') j++;
                if (j < r.size()) {
                    current.append(r, i, j - i + 1);
                    i = j;
                    continue;
                }
            }
            current += r[i];
            if (i + 1 < r.size()) { current += r[++i]; }
            continue;
        }
        if (r[i] == '{') {
            if (i + 1 < r.size() && r[i + 1] == '{') { current += '{'; i++; continue; }
            size_t j = i + 1;
            std::string name;
            while (j < r.size() && r[j] != '}') { name += r[j++]; }
            bool ok = !name.empty();
            if (ok) {
                if (!((name[0] >= 'A' && name[0] <= 'Z') || (name[0] >= 'a' && name[0] <= 'z') || name[0] == '_')) ok = false;
                for (char c : name) if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_')) ok = false;
            }
            if (j < r.size() && r[j] == '}' && ok) {
                lit.hasInterp = true;
                lit.interpPositions.push_back(lit.parts.size());
                flushPart();
                lit.interpNames.push_back(name);
                i = j;
                continue;
            }
            diags.error("E0105", "Expected {Identifier} or '{{' in string literal",
                        {loc.file, loc.line, loc.column + i + 1});
            current.append(r, i, j - i + (j < r.size()));
            i = j;
        } else if (r[i] == '}') {
            if (i + 1 < r.size() && r[i + 1] == '}') { current += '}'; i++; continue; }
            diags.error("E0105", "Use '}}' for a literal closing brace",
                        {loc.file, loc.line, loc.column + i + 1});
            current += r[i];
        } else {
            current += r[i];
        }
    }
    flushPart();
}

ExprPtr Parser::parsePrimary() {
    SourceLocation loc = peek().loc;
    if (at(TokenKind::IntLiteral)) {
        auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprIntLit{peek().text}; advance(); return e;
    }
    if (at(TokenKind::FloatLiteral)) {
        auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprFloatLit{peek().text}; advance(); return e;
    }
    if (at(TokenKind::StringLiteral)) {
        auto e = std::make_unique<Expr>(); e->loc = loc;
        ExprStringLit lit; lit.raw = peek().text; lit.value = peek().stringValue;
        parseStringInterpolations(lit, loc, diags_);
        e->node = std::move(lit);
        advance(); return e;
    }
    if (at(TokenKind::CharLiteral)) {
        auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprCharLit{peek().stringValue}; advance(); return e;
    }
    if (at(TokenKind::KwTrue)) { auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprBoolLit{true}; advance(); return e; }
    if (at(TokenKind::KwFalse)) { auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprBoolLit{false}; advance(); return e; }
    if (at(TokenKind::KwNone)) { auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprNoneLit{}; advance(); return e; }

    // variant constructors Some/Ok/Err
    if (at(TokenKind::Identifier) && (peek().text == "Some" || peek().text == "Ok" || peek().text == "Err")) {
        std::string vname = peek().text; advance();
        expect(TokenKind::LParen, "Expected '(' after variant constructor");
        auto inner = parseExpression();
        expect(TokenKind::RParen, "Expected ')' after variant value");
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprVariant{vname, std::move(inner)};
        return e;
    }

    if (at(TokenKind::Identifier)) {
        std::string name = peek().text; advance();
        // struct init?
        if (!beforeBlock_ && at(TokenKind::LBrace) && looksLikeStructInit()) {
            return parseStructInitOrName(name, loc);
        }
        if (!beforeBlock_ && at(TokenKind::LBracket)) {
            auto end = typeArgumentsEnd();
            if (end != 0 && check(TokenKind::LBrace, end) &&
                (check(TokenKind::RBrace, end + 1) ||
                 (check(TokenKind::Identifier, end + 1) && check(TokenKind::Colon, end + 2)))) {
                auto arguments = parseTypeArguments();
                return parseStructInitOrName(name, loc, std::move(arguments));
            }
        }
        auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprName{name}; return e;
    }

    if (at(TokenKind::LParen)) {
        advance();
        auto inner = parseExpression();
        if (match(TokenKind::Comma)) {
            ExprTuple tuple;
            tuple.elements.push_back(std::move(inner));
            do { tuple.elements.push_back(parseExpression()); } while (match(TokenKind::Comma));
            expect(TokenKind::RParen, "Expected ')' after tuple");
            auto expression = std::make_unique<Expr>();
            expression->loc = loc;
            expression->node = std::move(tuple);
            return expression;
        }
        expect(TokenKind::RParen, "Expected ')'");
        auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprGroup{std::move(inner)}; return e;
    }

    if (at(TokenKind::LBracket)) {
        return parseCollectionOrList();
    }

    diags_.error("E0104", std::string("Expected expression, found '") + peek().text + "'", loc);
    // recovery: make a dummy
    auto e = std::make_unique<Expr>(); e->loc = loc; e->node = ExprNoneLit{};
    if (!at(TokenKind::End) && !at(TokenKind::Semicolon) && !at(TokenKind::RBrace)) advance();
    return e;
}

bool Parser::looksLikeStructInit() const {
    // current is '{'
    // empty struct init: Ident { }
    if (check(TokenKind::RBrace, 1)) return true;
    // Ident { Identifier : ... }
    if (check(TokenKind::Identifier, 1) && check(TokenKind::Colon, 2)) return true;
    return false;
}

ExprPtr Parser::parseStructInitOrName(std::string name, SourceLocation loc, std::vector<TypeNode> arguments) {
    expect(TokenKind::LBrace, "Expected '{'");
    std::vector<FieldInit> fields;
    if (!at(TokenKind::RBrace)) {
        do {
            if (at(TokenKind::RBrace)) break;
            FieldInit fi;
            fi.loc = peek().loc;
            if (expect(TokenKind::Identifier, "Expected field name in struct initializer")) fi.name = prev().text;
            expect(TokenKind::Colon, "Expected ':' in struct initializer");
            fi.value = parseExpression();
            fields.push_back(std::move(fi));
        } while (match(TokenKind::Comma));
    }
    expect(TokenKind::RBrace, "Expected '}'");
    auto e = std::make_unique<Expr>(); e->loc = loc;
    e->node = ExprStructInit{name, std::move(fields), std::move(arguments)};
    return e;
}

ExprPtr Parser::parseCollectionOrList() {
    SourceLocation loc = peek().loc;
    expect(TokenKind::LBracket, "Expected '['");
    // empty list/map
    if (at(TokenKind::RBracket)) {
        advance();
        auto e = std::make_unique<Expr>(); e->loc = loc;
        e->node = ExprListLit{}; // empty; sema distinguishes list/map by context
        // mark as empty by empty elements - but map also empty. We'll use a special: empty list literal node.
        // To distinguish empty map literal we can't syntactically. But spec says "[] necesita tipo contextual..." 
        // and map literal uses ["k":"v"] syntax. An empty [] is ambiguous; we'll treat as empty list and let sema handle based on context.
        return e;
    }
    // parse first expression
    auto first = parseExpression();
    if (match(TokenKind::Colon)) {
        // map literal
        auto val = parseExpression();
        ExprMapLit ml;
        ml.entries.push_back({std::move(first), std::move(val)});
        while (match(TokenKind::Comma)) {
            if (at(TokenKind::RBracket)) break;
            auto k = parseExpression();
            expect(TokenKind::Colon, "Expected ':' in map entry");
            auto v = parseExpression();
            ml.entries.push_back({std::move(k), std::move(v)});
        }
        expect(TokenKind::RBracket, "Expected ']'");
        auto e = std::make_unique<Expr>(); e->loc = loc; e->node = std::move(ml); return e;
    } else {
        ExprListLit ll;
        ll.elements.push_back(std::move(first));
        while (match(TokenKind::Comma)) {
            if (at(TokenKind::RBracket)) break;
            ll.elements.push_back(parseExpression());
        }
        expect(TokenKind::RBracket, "Expected ']'");
        auto e = std::make_unique<Expr>(); e->loc = loc; e->node = std::move(ll); return e;
    }
}

} // namespace velo
