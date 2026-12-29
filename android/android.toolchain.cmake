# cargo-ndk links the Rust library. SDL is linked separately by CMake.
include_guard(GLOBAL)
include("$ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake")
if(ANDROID_NDK_MAJOR LESS 28)
    string(APPEND CMAKE_SHARED_LINKER_FLAGS " -Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384")
endif()
