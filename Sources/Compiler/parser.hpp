#pragma once
#include "Compiler/ast.hpp"
#include "Compiler/lexer.hpp"
#include <vector>

namespace velo {

class Parser {
public:
    Parser(std::vector<Token> tokens, DiagnosticEngine &diags, std::string file);
    SourceFile parseSourceFile();

private:
    const Token &peek(size_t offset = 0) const;
    const Token &prev() const;
    bool at(TokenKind k) const;
    bool check(TokenKind k, size_t offset = 0) const;
    const Token &advance();
    bool match(TokenKind k);
    bool expect(TokenKind k, const std::string &msg);
    void synchronizeTop();
    void synchronizeStmt();

    TypeNode parseType();
    std::vector<TypeNode> parseTypeArguments();
    std::vector<std::string> parseTypeParameters(std::vector<ProtocolConstraint> *constraints = nullptr);
    size_t typeArgumentsEnd() const;
    BlockPtr parseBlock();
    std::vector<Param> parseParams();
    FunctionDecl parseFunction(bool isExport);
    StructDecl parseStruct(bool isExport);
    EnumDecl parseEnum(bool isExport);
    ProtocolDecl parseProtocol(bool isExport);
    BindingStmt parseBinding();
    TestDecl parseTest();

    StmtPtr parseStatement();
    StmtPtr parseIf();
    StmtPtr parseWhile();
    StmtPtr parseFor();
    StmtPtr parseMatch();
    MatchPattern parseMatchPattern();
    bool startsMatch() const;
    StmtPtr parseReturn();
    StmtPtr parseBindingStmt();
    StmtPtr parseExprOrAssignStmt();

    Pattern parsePattern();

    ExprPtr parseExpression(bool beforeBlock = false);
    ExprPtr parseOr();
    ExprPtr parseAnd();
    ExprPtr parseEquality();
    ExprPtr parseCompare();
    ExprPtr parseAdd();
    ExprPtr parseMultiply();
    ExprPtr parseUnary();
    ExprPtr parsePostfix();
    ExprPtr parsePrimary();
    ExprPtr parseCollectionOrList();
    ExprPtr parseStructInitOrName(std::string name, SourceLocation loc, std::vector<TypeNode> arguments = {});
    std::vector<ExprPtr> parseArguments();

    // disambiguation helpers
    bool looksLikeStructInit() const;

    std::vector<Token> tokens_;
    size_t pos_ = 0;
    bool beforeBlock_ = false;
    DiagnosticEngine &diags_;
    std::string file_;
};

} // namespace velo
