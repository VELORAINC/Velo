#include <iostream>
#include <string>
#include <vector>

#include "Driver/Driver.h"
#include "Driver/Version.h"

namespace {

void printUsage(std::ostream& out) {
  out << "velo " << velo::kVersion << " - Velo compiler\n\n"
      << "Usage:\n"
      << "  velo version\n"
      << "  velo check [--diagnostics=json|human] <file-or-directory>...\n"
      << "  velo help\n";
}

}  // namespace

int main(int argc, char** argv) {
  std::vector<std::string> arguments(argv + 1, argv + argc);

  if (arguments.empty()) {
    printUsage(std::cerr);
    return 2;
  }

  const std::string command = arguments.front();
  arguments.erase(arguments.begin());

  if (command == "version" || command == "--version") {
    std::cout << "velo " << velo::kVersion << "\n";
    return 0;
  }

  if (command == "help" || command == "--help" || command == "-h") {
    printUsage(std::cout);
    return 0;
  }

  if (command != "check") {
    std::cerr << "velo: error: unknown command '" << command << "'\n";
    printUsage(std::cerr);
    return 2;
  }

  velo::CheckOptions options;
  for (const auto& argument : arguments) {
    if (argument == "--diagnostics=json") {
      options.format = velo::DiagnosticsFormat::JSON;
    } else if (argument == "--diagnostics=human") {
      options.format = velo::DiagnosticsFormat::Human;
    } else if (argument.rfind("--diagnostics=", 0) == 0) {
      std::cerr << "velo: error: unknown diagnostics format '" << argument
                << "'\n";
      return 2;
    } else if (!argument.empty() && argument[0] == '-') {
      std::cerr << "velo: error: unknown option '" << argument << "'\n";
      return 2;
    } else {
      options.inputs.push_back(argument);
    }
  }

  return velo::runCheck(options, std::cout, std::cerr);
}
