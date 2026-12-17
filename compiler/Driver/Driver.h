#pragma once

#include <iosfwd>
#include <string>
#include <vector>

namespace velo {

enum class DiagnosticsFormat { Human, JSON };

struct CheckOptions {
  std::vector<std::string> inputs;
  DiagnosticsFormat format = DiagnosticsFormat::Human;
};

int runCheck(const CheckOptions& options, std::ostream& out, std::ostream& err);

}  // namespace velo
