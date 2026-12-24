#pragma once
#include <string>
#include <vector>
namespace velo {
struct TestRunResult { int passed=0; int failed=0; std::vector<std::string> failures; };
}
