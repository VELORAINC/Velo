#include "Basic/SourceManager.h"

#include <fstream>
#include <sstream>

namespace velo {

void SourceFile::computeLineStarts() {
  lineStarts_.clear();
  lineStarts_.push_back(0);
  for (std::size_t i = 0; i < contents_.size(); ++i) {
    if (contents_[i] == '\n') {
      lineStarts_.push_back(i + 1);
    }
  }
}

std::string_view SourceFile::line(std::uint32_t lineNumber) const {
  if (lineNumber == 0 || lineNumber > lineStarts_.size()) {
    return {};
  }
  const std::size_t start = lineStarts_[lineNumber - 1];
  const std::size_t end =
      lineNumber < lineStarts_.size() ? lineStarts_[lineNumber] : contents_.size();
  std::size_t length = end - start;
  while (length > 0 && (contents_[start + length - 1] == '\n' ||
                        contents_[start + length - 1] == '\r')) {
    --length;
  }
  return std::string_view(contents_).substr(start, length);
}

SourceFile& SourceManager::addFile(std::string path, std::string contents) {
  files_.push_back(
      std::make_unique<SourceFile>(std::move(path), std::move(contents)));
  return *files_.back();
}

std::optional<std::string> SourceManager::loadFile(const std::string& path,
                                                   std::string& error) {
  std::ifstream input(path, std::ios::binary);
  if (!input) {
    error = "cannot open file";
    return std::nullopt;
  }
  std::ostringstream buffer;
  buffer << input.rdbuf();
  return buffer.str();
}

}  // namespace velo
