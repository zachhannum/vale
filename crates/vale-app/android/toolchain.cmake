# CMake settings for the C and C++ libraries of Vale on Android, for example PROJ.
set(ANDROID_ABI $ENV{VALE_ANDROID_ABI})
set(ANDROID_PLATFORM 29)
include($ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake)
# The PROJ build runs the sqlite3 program of the host.
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
