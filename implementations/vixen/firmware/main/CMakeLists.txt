get_filename_component(VIXEN "${CMAKE_CURRENT_LIST_DIR}/../.." ABSOLUTE)
idf_component_register(SRCS "console.cpp" "${VIXEN}/vixen.cpp"
                       INCLUDE_DIRS "${VIXEN}" "."
                       REQUIRES esp_driver_uart esp_timer esp_psram)
if(NOT CMAKE_BUILD_EARLY_EXPANSION)
    set(LIB "${VIXEN}/../../stdlib")
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS
                 "${VIXEN}/generate.py" "${LIB}/standard.santa" "${LIB}/arguments.txt")
    execute_process(COMMAND "${PYTHON}" "${VIXEN}/generate.py" "${LIB}"
                    OUTPUT_FILE "${CMAKE_CURRENT_BINARY_DIR}/generated.hpp"
                    RESULT_VARIABLE result)
    if(NOT result EQUAL 0)
        message(FATAL_ERROR "Cannot embed the Santa standard library")
    endif()
    target_include_directories(${COMPONENT_LIB} PRIVATE "${CMAKE_CURRENT_BINARY_DIR}")
    target_compile_options(${COMPONENT_LIB} PRIVATE -std=gnu++20 -ffp-contract=off)
endif()
