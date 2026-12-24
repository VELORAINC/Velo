#pragma once
#include <cstddef>
#include <string>
#include <vector>

namespace velo {

enum class DiagLevel { Error, Warning };

struct SourceLocation {
    std::string file;
    size_t line = 1;
    size_t column = 1;
    bool valid() const { return !file.empty(); }
};

struct Diagnostic {
    DiagLevel level = DiagLevel::Error;
    std::string code;
    std::string message;
    std::string suggestion;
    SourceLocation loc;
};

class DiagnosticEngine {
public:
    void error(const std::string &code, const std::string &message,
               const SourceLocation &loc = {}, const std::string &suggestion = {});
    void warning(const std::string &code, const std::string &message,
                 const SourceLocation &loc = {}, const std::string &suggestion = {});
    bool hasErrors() const;
    const std::vector<Diagnostic> &all() const { return diags_; }
    std::string format(const Diagnostic &d) const;
    void printAll() const;
    void clear() { diags_.clear(); }

private:
    std::vector<Diagnostic> diags_;
};

} // namespace velo
