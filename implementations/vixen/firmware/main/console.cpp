// UART0 console for trusted programs. The exact same VM runs on the host.
#include <cstdint>
#include <cstdio>
#include <new>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>
#include "driver/uart.h"
#include "esp_heap_caps.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "vixen.hpp"

namespace {
constexpr auto port = UART_NUM_0;
constexpr size_t maximum = 32768;

void write_all(std::string_view text) {
    while (!text.empty()) {
        int n = uart_write_bytes(port, text.data(), text.size());
        if (n <= 0) abort();
        text.remove_prefix(n);
    }
}

void read_all(char* dest, size_t length) {
    while (length) {
        int n = uart_read_bytes(port, dest, length, portMAX_DELAY);
        if (n <= 0) abort();
        length -= n;
        dest += n;
    }
}

uint32_t word(const char* buf) {
    auto p = reinterpret_cast<const uint8_t*>(buf);
    return p[0] | (uint32_t(p[1]) << 8) | (uint32_t(p[2]) << 16) | (uint32_t(p[3]) << 24);
}

// A framed request is NUL, little-endian payload size, then flags,
// a length-prefixed entry source and zero or more (path, contents) fields.
// The file map exists for a single evaluation. No network or flash access.
std::string_view field(std::string_view& bytes) {
    if (bytes.size() < 4) throw std::invalid_argument("short field");
    auto size = word(bytes.data());
    bytes.remove_prefix(4);
    if (size > bytes.size()) throw std::invalid_argument("short data");
    auto value = bytes.substr(0, size);
    bytes.remove_prefix(size);
    return value;
}

void evaluate(std::string_view bytes, bool framed) {
    vixen::Options options;
    std::vector<std::pair<std::string_view, std::string_view>> files;
    if (framed) {
        auto flags = static_cast<uint8_t>(bytes.front());
        if (flags > 7) throw std::invalid_argument("flags");
        options.core = flags & 1;
        options.test = flags & 2;
        options.slow = flags & 4;
        options.external = !options.core;
        options.filename = "case.santa";
        bytes.remove_prefix(1);
        auto entry = field(bytes);
        while (!bytes.empty()) {
            auto path = field(bytes);
            auto contents = field(bytes);
            files.emplace_back(path, contents);
        }
        options.load = options.read = [&](const std::string& path, std::string& out) {
            if (path.starts_with("../") || path.starts_with('/')) return false;
            for (const auto& file : files) {
                if (file.first == path) {
                    out = file.second;
                    return true;
                }
            }
            return false;
        };
        bytes = entry;
    } else {
        options.external = true;
        options.read = [](const std::string&, std::string&) { return false; };
    }
    std::string json;
    int64_t start = esp_timer_get_time();
    int status = vixen::run(bytes, options, json);
    auto elapsed = esp_timer_get_time() - start;
    if (framed) {
        char header[128];
        snprintf(header, sizeof header, "RESULT %d %u %lld %u %u %u\n", status,
                 unsigned(json.size()), static_cast<long long>(elapsed),
                 unsigned(uxTaskGetStackHighWaterMark(nullptr)),
                 unsigned(heap_caps_get_free_size(MALLOC_CAP_8BIT)),
                 unsigned(heap_caps_get_minimum_free_size(MALLOC_CAP_8BIT)));
        write_all(header);
    }
    write_all(json);
    write_all("\r\n");
}

void console(void*) {
    ESP_ERROR_CHECK(uart_driver_install(port, 8192, 0, 0, nullptr, 0));
    write_all("\r\nVixen 2.0 / ESP32-S3\r\n");
    for (;;) {
        write_all("vixen> ");
        char c;
        read_all(&c, 1);
        const bool framed = c == 0;
        try {
            std::string request;
            if (framed) {
                char header[4];
                read_all(header, sizeof header);
                unsigned size = word(header);
                if (size > maximum) {
                    write_all("ERROR frame too large, reset the board\r\n");
                    vTaskSuspend(nullptr);
                }
                request.resize(size);
                read_all(request.data(), size);
                if (size < 5) throw std::invalid_argument("frame");
            } else {
                bool overflow = false;
                for (; c != '\n' && c != '\r'; read_all(&c, 1)) {
                    if (request.size() < maximum) request.push_back(c);
                    else overflow = true;
                }
                if (overflow) throw std::invalid_argument("line");
                if (request.empty()) continue;
            }
            evaluate(request, framed);
        } catch (const std::bad_alloc&) {
            write_all("ERROR out of memory\r\n");
        } catch (const std::exception& ex) {
            write_all("ERROR ");
            write_all(ex.what());
            write_all("\r\n");
        }
    }
}
}  // namespace

extern "C" void app_main() {
    if (xTaskCreatePinnedToCore(console, "vixen", 112 * 1024, nullptr, 2, nullptr, 1) != pdPASS) {
        abort();
    }
}
