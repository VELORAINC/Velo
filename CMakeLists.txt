cmake_minimum_required(VERSION 3.20)
project(Velo LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

if (CMAKE_CXX_COMPILER_ID MATCHES "Clang|GNU")
  add_compile_options(-Wall -Wextra -Wpedantic -Wno-unused-parameter)
endif()

add_library(velo_runtime STATIC
  Sources/Runtime/runtime.c
)

target_include_directories(velo_runtime PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/Sources/Runtime)

add_library(velo_compiler STATIC
  Sources/Compiler/lexer.cpp
  Sources/Compiler/parser.cpp
  Sources/Compiler/sema.cpp
  Sources/Compiler/generics.cpp
  Sources/Compiler/global_init.cpp
  Sources/Compiler/protocols.cpp
  Sources/Compiler/generics_codegen.cpp
  Sources/Compiler/match.cpp
  Sources/Compiler/match_codegen.cpp
  Sources/Compiler/codegen.cpp
  Sources/Compiler/diagnostic.cpp
  Sources/PackageTool/manifest.cpp
  Sources/PackageTool/resolver.cpp
  Sources/PackageTool/project_modules.cpp
  Sources/PackageTool/compiled_module.cpp
  Sources/Formatter/formatter.cpp
  Sources/Linter/linter.cpp
  Sources/Testing/testrunner.cpp
)

target_include_directories(velo_compiler PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/Sources)

add_executable(velo Sources/CLI/main.cpp)
target_link_libraries(velo PRIVATE velo_compiler)

install(TARGETS velo RUNTIME DESTINATION bin)
install(TARGETS velo_runtime ARCHIVE DESTINATION lib)
install(FILES Sources/Runtime/runtime.h DESTINATION include/velo)
install(FILES Sources/Runtime/runtime.c Sources/Runtime/runtime.h DESTINATION share/velo/runtime)

include(CTest)
if(BUILD_TESTING)
  find_package(Python3 REQUIRED COMPONENTS Interpreter)

  set(velo_test_install "${CMAKE_CURRENT_BINARY_DIR}/test-install")
  set(velo_test_binary "${velo_test_install}/bin/velo")
  add_test(NAME velo.install_test_sdk
    COMMAND "${CMAKE_COMMAND}" --install "${CMAKE_BINARY_DIR}"
            --prefix "${velo_test_install}" --config "$<CONFIG>")
  set_tests_properties(velo.install_test_sdk PROPERTIES FIXTURES_SETUP velo_test_sdk)

  # The 0.4 suite already runs the full 0.1–0.3 acceptance regression.
  add_test(NAME velo.acceptance
    COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/Tests/acceptance_04.py"
            "${velo_test_binary}")
  add_test(NAME velo.stress
    COMMAND "${Python3_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/Tests/stress_02.py"
            "${velo_test_binary}")

  set(velo_example_dir "${CMAKE_CURRENT_BINARY_DIR}/test-projects/Diagnostics")
  foreach(example_file Package.vl Sources/Main.vl Sources/Reading.vl Tests/ReadingTests.vl)
    configure_file("examples/Diagnostics/${example_file}" "${velo_example_dir}/${example_file}" COPYONLY)
  endforeach()
  add_test(NAME velo.example_diagnostics COMMAND "${velo_test_binary}" Test)
  set_tests_properties(velo.example_diagnostics PROPERTIES WORKING_DIRECTORY "${velo_example_dir}")

  set_tests_properties(velo.acceptance velo.stress velo.example_diagnostics PROPERTIES
    FIXTURES_REQUIRED velo_test_sdk
    ENVIRONMENT "PYTHONDONTWRITEBYTECODE=1")
endif()
