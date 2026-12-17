cmake_minimum_required(VERSION 3.20)
project(Velo VERSION 0.1 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

option(VELO_BUILD_TESTS "Build Velo tests" ON)

if(MSVC)
  add_compile_options(/W4)
else()
  add_compile_options(-Wall -Wextra -Wpedantic)
endif()

add_subdirectory(compiler)
add_subdirectory(tools/velo)

if(VELO_BUILD_TESTS)
  enable_testing()
  add_subdirectory(compiler/unittest)

  find_package(Python3 COMPONENTS Interpreter)
  if(Python3_Interpreter_FOUND)
    add_test(
      NAME language-tests
      COMMAND ${Python3_EXECUTABLE}
              ${CMAKE_CURRENT_SOURCE_DIR}/utils/run_tests.py
              --velo $<TARGET_FILE:velo>
              --test-dir ${CMAKE_CURRENT_SOURCE_DIR}/test)
  endif()
endif()
