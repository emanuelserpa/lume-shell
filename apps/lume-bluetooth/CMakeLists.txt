cmake_minimum_required(VERSION 3.22)
project(lume-bluetooth VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 REQUIRED COMPONENTS Quick QuickControls2 Svg LinguistTools)
find_package(PkgConfig REQUIRED)
pkg_check_modules(DBUS REQUIRED IMPORTED_TARGET dbus-1)

get_filename_component(LUME_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../.." ABSOLUTE)

set(RUST_STATICLIB_RELEASE "${LUME_REPO_ROOT}/system/lumeshell-session/target/release/liblume_bluetooth_core.a")
set(RUST_STATICLIB_DEBUG "${LUME_REPO_ROOT}/system/lumeshell-session/target/debug/liblume_bluetooth_core.a")
if(DEFINED LUME_BLUETOOTH_CORE_LIB AND EXISTS "${LUME_BLUETOOTH_CORE_LIB}")
    set(CORE_ARCHIVE "${LUME_BLUETOOTH_CORE_LIB}")
elseif(EXISTS "${RUST_STATICLIB_RELEASE}")
    set(CORE_ARCHIVE "${RUST_STATICLIB_RELEASE}")
elseif(EXISTS "${RUST_STATICLIB_DEBUG}")
    set(CORE_ARCHIVE "${RUST_STATICLIB_DEBUG}")
else()
    message(FATAL_ERROR "liblume_bluetooth_core.a not found. Build system/lume-bluetooth-core with Cargo first or pass -DLUME_BLUETOOTH_CORE_LIB=...")
endif()

add_executable(lume-bluetooth
    src/main.cpp
    src/BluetoothController.cpp
    src/BluetoothController.h
    src/LumeThemeBridge.cpp
    src/LumeThemeBridge.h
)

target_compile_definitions(lume-bluetooth PRIVATE
    LUME_SOURCE_DIR="${LUME_REPO_ROOT}"
)

target_link_libraries(lume-bluetooth PRIVATE
    Qt6::Quick
    Qt6::QuickControls2
    Qt6::Svg
    "${CORE_ARCHIVE}"
    PkgConfig::DBUS
    pthread
    dl
    m
)

if(EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/translations/lume-bluetooth_en.ts"
   AND EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/translations/lume-bluetooth_pt_BR.ts")
    qt_add_translations(lume-bluetooth
        TS_FILES
            translations/lume-bluetooth_en.ts
            translations/lume-bluetooth_pt_BR.ts
        RESOURCE_PREFIX "/i18n"
    )
endif()
