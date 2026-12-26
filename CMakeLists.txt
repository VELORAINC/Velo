cmake_minimum_required(VERSION 3.20)
project(Velo LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_executable(velo
  Compiler/Source/Main.cpp
)

target_include_directories(velo PRIVATE Compiler/Include)
