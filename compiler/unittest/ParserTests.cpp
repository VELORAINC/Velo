#include <memory>
#include <string>
#include <utility>

#include "Basic/Diagnostic.h"
#include "Basic/SourceManager.h"
#include "Lex/Lexer.h"
#include "Parse/Parser.h"
#include "TestHarness.h"

using namespace velo;

namespace {

struct ParseFixture {
  SourceManager sourceManager;
  std::unique_ptr<DiagnosticEngine> diagnostics;
  SourceFile* file = nullptr;
  std::unique_ptr<TranslationUnit> unit;

  explicit ParseFixture(std::string source) {
    file = &sourceManager.addFile("test.vl", std::move(source));
    diagnostics = std::make_unique<DiagnosticEngine>(sourceManager);
  }

  void parse() {
    Lexer lexer(*file, *diagnostics);
    Parser parser(lexer.tokenize(), *file, *diagnostics);
    unit = parser.parseTranslationUnit();
  }

  int errorCount() const {
    int count = 0;
    for (const auto& diagnostic : diagnostics->diagnostics()) {
      if (diagnostic.severity == Severity::Error) {
        ++count;
      }
    }
    return count;
  }

  bool hasCode(const std::string& code) const {
    for (const auto& diagnostic : diagnostics->diagnostics()) {
      if (diagnostic.code == code) {
        return true;
      }
    }
    return false;
  }
};

const char* kSampleProgram = R"(
module Hello;

pub trait Greeter {
    fn greet() => Str;
}

pub struct Person {
    pub var name: Str;
    private const age: Int;

    pub fn greet() => Str {
        return "Hi, {name}";
    }
}

pub fn main() => Int {
    var p = Person(name: "Ada", age: 36);
    show(p.greet());
    return 0;
}
)";

}  // namespace

VELO_TEST(ParserAcceptsSampleProgram) {
  ParseFixture fixture(kSampleProgram);
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
  CHECK(fixture.unit != nullptr);
  CHECK(fixture.unit->module != nullptr);
  if (fixture.unit->module) {
    CHECK_EQ(fixture.unit->module->name, std::string("Hello"));
  }
  CHECK_EQ(fixture.unit->declarations.size(), std::size_t(3));
  CHECK_EQ(static_cast<int>(fixture.unit->declarations[0]->kind),
           static_cast<int>(Decl::Kind::Trait));
  CHECK_EQ(static_cast<int>(fixture.unit->declarations[1]->kind),
           static_cast<int>(Decl::Kind::Struct));
  CHECK_EQ(static_cast<int>(fixture.unit->declarations[2]->kind),
           static_cast<int>(Decl::Kind::Function));
}

VELO_TEST(ParserAcceptsImports) {
  ParseFixture fixture("import Core;\nimport Core.Math;\nfn main() {}");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
  CHECK_EQ(fixture.unit->imports.size(), std::size_t(2));
  CHECK_EQ(fixture.unit->imports[0]->path.size(), std::size_t(1));
  CHECK_EQ(fixture.unit->imports[1]->path.size(), std::size_t(2));
  CHECK_EQ(fixture.unit->imports[1]->path[1], std::string("Math"));
}

VELO_TEST(ParserAcceptsEnumsAndMatch) {
  ParseFixture fixture(R"(
pub enum Shape {
    circle(radius: Float);
    rect(w: Float, h: Float);
    empty;
}

fn area(shape: Shape) => Float {
    match shape {
        .circle(r) => return r * r * 3.14;
        .rect(w, h) => return w * h;
        .empty => return 0.0;
    }
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
  const auto* enumeration = static_cast<const EnumDecl*>(fixture.unit->declarations[0].get());
  CHECK_EQ(enumeration->cases.size(), std::size_t(3));
  CHECK_EQ(enumeration->cases[0].name, std::string("circle"));
  CHECK_EQ(enumeration->cases[0].parameters.size(), std::size_t(1));
}

VELO_TEST(ParserAcceptsClassesInheritanceAndModifiers) {
  ParseFixture fixture(R"(
pub class Animal {
    pub var name: Str;
    init(name: Str) {
        self.name = name;
    }
    deinit {
    }
    pub mut fn rename(name: Str) {
        self.name = name;
    }
}

class Dog: Animal {
    override fn speak() => Str {
        return "woof";
    }
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
  CHECK_EQ(fixture.unit->declarations.size(), std::size_t(2));
  CHECK_EQ(static_cast<int>(fixture.unit->declarations[1]->kind),
           static_cast<int>(Decl::Kind::Class));
}

VELO_TEST(ParserAcceptsTraitsAndExtensions) {
  ParseFixture fixture(R"(
pub trait Greeter {
    fn greet() => Str;
}

extend Str {
    pub fn shout() => Str {
        return self;
    }
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
  CHECK_EQ(static_cast<int>(fixture.unit->declarations[1]->kind),
           static_cast<int>(Decl::Kind::Extend));
}

VELO_TEST(ParserAcceptsGenericsWithBrackets) {
  ParseFixture fixture(R"(
pub struct Stack[T] {
    private var items: [T];
    pub fn push(item: T) {
        items = items;
    }
}

fn first[T: Comparable](items: [T]) => T? {
    return nil;
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
  const auto* structure = static_cast<const StructDecl*>(fixture.unit->declarations[0].get());
  CHECK_EQ(structure->typeParameters.size(), std::size_t(1));
  CHECK_EQ(structure->typeParameters[0].name, std::string("T"));
  const auto* function = static_cast<const FunctionDecl*>(fixture.unit->declarations[1].get());
  CHECK_EQ(function->typeParameters.size(), std::size_t(1));
  CHECK(function->typeParameters[0].constraint != nullptr);
}

VELO_TEST(ParserAcceptsClosuresSwiftStyle) {
  ParseFixture fixture(R"(
fn apply(f: fn (Int) => Int, value: Int) => Int {
    return f(value);
}

fn main() {
    const double = { x in x * 2 };
    const typed = { (x: Int) => Int in x + 1 };
    show(apply(double, 21));
    show(apply(typed, 1));
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
}

VELO_TEST(ParserAcceptsClosureWithoutParameters) {
  ParseFixture fixture("fn main() { const f = { 42 }; show(f); }");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
}

VELO_TEST(ParserAcceptsOptionalsAndNilCoalescing) {
  ParseFixture fixture(R"(
fn find(key: Str) => Str? {
    return nil;
}

fn main() {
    const value: Str = find("x") ?? "default";
    show(value);
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
}

VELO_TEST(ParserAcceptsCollectionsAndIndexing) {
  ParseFixture fixture(R"(
fn main() {
    const numbers: [Int] = [1, 2, 3];
    const map: [Str: Int] = ["a": 1, "b": 2];
    show(numbers[0] + map["a"]);
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
}

VELO_TEST(ParserAcceptsControlFlow) {
  ParseFixture fixture(R"(
fn main() {
    var i = 0;
    while i < 10 {
        i = i + 1;
        if i == 5 {
            continue;
        }
        if i == 8 {
            break;
        }
    }
    for x in [1, 2, 3] {
        show(x);
    }
    if i > 3 {
        show(i);
    } else {
        show(0);
    }
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
}

VELO_TEST(ParserOperatorPrecedenceProducesParse) {
  ParseFixture fixture(R"(
fn main() {
    const a = 1 + 2 * 3 - 4 / 2 % 3;
    const b = a == 1 || a != 2 && !false;
    const c = (a > 0) && (a <= 10) && (a >= 0) && (a < 100);
    const d = 0..<10;
    const e = 0...10;
    const f = nil ?? 5;
    var t = (1, true, "x");
    t = (2, false, "y");
}
)");
  fixture.parse();
  CHECK_EQ(fixture.errorCount(), 0);
}

VELO_TEST(ParserReportsMissingSemicolon) {
  ParseFixture fixture("module Hello\n");
  fixture.parse();
  CHECK(fixture.errorCount() >= 1);
  CHECK(fixture.hasCode("V0014"));
}

VELO_TEST(ParserReportsMissingType) {
  ParseFixture fixture("fn main() { const x: = 1; }");
  fixture.parse();
  CHECK(fixture.errorCount() >= 1);
  CHECK(fixture.hasCode("V0010"));
}

VELO_TEST(ParserReportsMissingExpression) {
  ParseFixture fixture("fn main() { const x: Int = ; }");
  fixture.parse();
  CHECK(fixture.errorCount() >= 1);
  CHECK(fixture.hasCode("V0011"));
}

VELO_TEST(ParserReportsExpectedDeclaration) {
  ParseFixture fixture("42;");
  fixture.parse();
  CHECK(fixture.errorCount() >= 1);
  CHECK(fixture.hasCode("V0007"));
}

VELO_TEST(ParserRecoversAfterError) {
  ParseFixture fixture(R"(
fn broken() {
    const x: Int = ;
}

fn fine() => Int {
    return 1;
}
)");
  fixture.parse();
  CHECK(fixture.errorCount() >= 1);
  CHECK_EQ(fixture.unit->declarations.size(), std::size_t(2));
}
