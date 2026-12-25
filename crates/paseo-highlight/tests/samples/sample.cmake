# A comment
cmake_minimum_required (VERSION 3.20)
project(Example LANGUAGES CXX VERSION 1.2.3)
set(NAME "value ${OTHER} and \${plain} ;$ENV{HOME}" 'single $x' CACHE STRING "doc")
if(NOT DEFINED FOO AND ${BAR} STREQUAL "x") # why
  message(STATUS "Over
  lines ${A} more")
  add_executable(app main.cpp $<TARGET_FILE:x>) target_link_libraries( app PRIVATE lib-name )
elseif (WIN32)
endif()
function(add_thing name) list(APPEND ARGN ${${name}_X} $ x$y) endfunction()
"open
