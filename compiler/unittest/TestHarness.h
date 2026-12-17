#pragma once

#include <iostream>
#include <sstream>
#include <string>
#include <vector>

namespace velo::test {

using TestFunction = void (*)();

struct TestCase {
  const char* name;
  TestFunction function;
};

inline std::vector<TestCase>& registry() {
  static std::vector<TestCase> tests;
  return tests;
}

inline int& failureCount() {
  static int failures = 0;
  return failures;
}

struct Registrar {
  Registrar(const char* name, TestFunction function) {
    registry().push_back({name, function});
  }
};

inline void reportFailure(const char* file, int line, const std::string& message) {
  ++failureCount();
  std::ostringstream out;
  out << file << ":" << line << ": " << message << "\n";
  std::cerr << out.str();
}

template <typename T>
std::string describe(const T& value) {
  std::ostringstream out;
  out << value;
  return out.str();
}

}  // namespace velo::test

#define VELO_TEST(name)                                              \
  static void name();                                                \
  static ::velo::test::Registrar velo_test_registrar_##name(#name, name); \
  static void name()

#define CHECK(condition)                                                  \
  do {                                                                    \
    if (!(condition)) {                                                   \
      ::velo::test::reportFailure(__FILE__, __LINE__,                     \
                                  "CHECK failed: " #condition);           \
    }                                                                     \
  } while (false)

#define CHECK_EQ(actual, expected)                                        \
  do {                                                                    \
    const auto& velo_actual = (actual);                                   \
    const auto& velo_expected = (expected);                               \
    if (!(velo_actual == velo_expected)) {                                \
      ::velo::test::reportFailure(                                        \
          __FILE__, __LINE__,                                             \
          std::string("CHECK_EQ failed: " #actual " == " #expected) +     \
              " (actual=" + ::velo::test::describe(velo_actual) +         \
              ", expected=" + ::velo::test::describe(velo_expected) + ")"); \
    }                                                                     \
  } while (false)
