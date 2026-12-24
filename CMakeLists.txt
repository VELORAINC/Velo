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
