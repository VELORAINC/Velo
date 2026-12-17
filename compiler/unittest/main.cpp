#include <iostream>

#include "TestHarness.h"

int main() {
  for (const auto& test : velo::test::registry()) {
    test.function();
  }

  const int failures = velo::test::failureCount();
  const std::size_t total = velo::test::registry().size();
  if (failures == 0) {
    std::cout << "All " << total << " test cases passed\n";
    return 0;
  }

  std::cerr << failures << " failure(s) in " << total << " test cases\n";
  return 1;
}
