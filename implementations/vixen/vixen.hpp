#pragma once
#include <chrono>
#include <functional>
#include <string>
#include <string_view>

namespace vixen {

struct Options {
#ifndef ESP_PLATFORM
    // Include time spent reading a file or waiting for stdin in CLI events.
    std::chrono::steady_clock::time_point cli_start = std::chrono::steady_clock::now();
#endif
    bool core = false;
    bool test = false;
    bool slow = false;
    bool external = false; // install puts and read
    std::string filename;   // entry basename, empty for anonymous programs
    std::string display_name; // original host path for text diagnostics
    bool override_library = false; // also honor an explicitly empty library
    // Import paths are normalized relative to the entry directory.
    std::function<bool(const std::string&, std::string&)> load;
    std::function<bool(const std::string&, std::string&)> read;
    std::string_view library; // empty selects bundled standard.santa
    // Optional synchronous progress sink. Each event is one JSON line without LF.
    std::function<void(const std::string&)> progress;
    // Optional text sink. Second argument selects diagnostics.
    std::function<void(const std::string&, bool)> text;
};

bool valid_utf8(std::string_view source);

// Evaluate one independent program. Returns 0, 2 (error), or 3 (failed tests).
// On return json contains the batch result, regardless of any active sinks.
int run(std::string_view source, const Options& options, std::string& json);

} // namespace vixen
