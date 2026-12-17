add_executable(velo_unittests
  main.cpp
  LexerTests.cpp
  ParserTests.cpp
  DiagnosticTests.cpp
)
target_include_directories(velo_unittests PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(velo_unittests PRIVATE velo_driver)

add_test(NAME unit-tests COMMAND velo_unittests)
