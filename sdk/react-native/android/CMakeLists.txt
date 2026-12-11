# The C++ TurboModule, built into the app's libappmodules.so by React
# Native's autolinking (react-native.config.js names this file), linked
# against the engine's libbiolang.so, which build.gradle puts in
# build/biolang/jniLibs/<abi>/ and packs into the app.
cmake_minimum_required(VERSION 3.13)
project(BioLangReactNative)

add_library(react-native-biolang STATIC ../cpp/BioLangModule.cpp)

set_target_properties(
    react-native-biolang PROPERTIES
    CXX_STANDARD 20
    CXX_STANDARD_REQUIRED ON
    CXX_EXTENSIONS OFF
)

target_include_directories(react-native-biolang PUBLIC ../cpp)

set(BIOLANG_LIBRARY "${CMAKE_CURRENT_LIST_DIR}/build/biolang/jniLibs/${ANDROID_ABI}/libbiolang.so")
if(EXISTS "${BIOLANG_LIBRARY}")
  add_library(biolang SHARED IMPORTED)
  # Linked as -lbiolang, so the app needs "libbiolang.so" from its own
  # lib folder, whether or not the library names itself (DT_SONAME).
  set_target_properties(biolang PROPERTIES IMPORTED_LOCATION "${BIOLANG_LIBRARY}" IMPORTED_NO_SONAME TRUE)
  target_link_libraries(react-native-biolang biolang)
else()
  # No engine for this ABI (x86): the module answers every call with an error.
  message(WARNING "BioLang: no libbiolang.so for ${ANDROID_ABI}; calls will fail on it")
  target_compile_definitions(react-native-biolang PRIVATE BIOLANG_UNAVAILABLE=1)
endif()

target_link_libraries(
    react-native-biolang
    jsi
    reactnative
    react_codegen_BioLangSpec
)
