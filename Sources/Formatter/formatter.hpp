#pragma once
#include <string>
#include <optional>
namespace velo {
struct FormatResult { bool changed=false; std::string formatted; std::string error; };
FormatResult formatSource(const std::string &source, const std::string &path, bool manifest);
}
