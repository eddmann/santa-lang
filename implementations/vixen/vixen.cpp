// Vixen, a heap-stack implementation of Santa 2.0.
#include "vixen.hpp"
#include <algorithm>
#include <array>
#include <bit>
#include <charconv>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <deque>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <set>
#include <stdexcept>
#include <utility>
#include <vector>

namespace vixen {
namespace {
using std::string, std::string_view, std::vector, std::to_string, std::move;
using SV = string_view;
#include "generated.hpp"
#include "text.inc"
#include "integer.inc"
#include "compiler.inc"
#include "values.inc"
#include "collections.inc"
#include "regex.inc"
#include "vm.inc"
#include "runner.inc"
} // namespace

bool valid_utf8(std::string_view source) { return valid(source); }

int run(string_view source, const Options& options, string& json) {
    try {
        return Runner(options).run(source, json);
    } catch (const std::exception&) {
        json = R"({"type":"error","code":"Resource","message":"Storage limit exceeded.","location":{"line":1,"column":1},"stack":[]})";
        if (options.progress) options.progress(json);
        if (options.text) options.text("Storage limit exceeded.", true);
        return 2;
    }
}
} // namespace vixen
