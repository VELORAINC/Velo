add_library(velo_basic STATIC
  Basic/SourceManager.cpp
  Basic/Diagnostic.cpp
)
target_include_directories(velo_basic PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})

add_library(velo_lex STATIC
  Lex/Lexer.cpp
)
target_link_libraries(velo_lex PUBLIC velo_basic)

add_library(velo_parse STATIC
  Parse/AST.cpp
  Parse/Parser.cpp
)
target_link_libraries(velo_parse PUBLIC velo_lex)

add_library(velo_driver STATIC
  Driver/Driver.cpp
)
target_link_libraries(velo_driver PUBLIC velo_parse)
