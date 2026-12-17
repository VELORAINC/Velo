#pragma once

#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace velo {

struct Position {
  std::uint32_t line = 1;
  std::uint32_t column = 1;
  std::size_t offset = 0;
};

struct Span {
  Position begin;
  Position end;
};

class SourceFile {
 public:
  SourceFile(std::string path, std::string contents)
      : path_(std::move(path)), contents_(std::move(contents)) {
    computeLineStarts();
  }

  const std::string& path() const { return path_; }
  const std::string& contents() const { return contents_; }

  std::string_view line(std::uint32_t lineNumber) const;
  std::uint32_t lineCount() const {
    return static_cast<std::uint32_t>(lineStarts_.size());
  }

 private:
  void computeLineStarts();

  std::string path_;
  std::string contents_;
  std::vector<std::size_t> lineStarts_;
};

class SourceManager {
 public:
  SourceFile& addFile(std::string path, std::string contents);
  std::optional<std::string> loadFile(const std::string& path, std::string& error);

 private:
  std::vector<std::unique_ptr<SourceFile>> files_;
};

}  // namespace velo
