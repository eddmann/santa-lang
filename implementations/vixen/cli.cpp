// Desktop host for Vixen. The firmware links the VM directly, without libcurl.
#include "vixen.hpp"
#include <curl/curl.h>
#include <cerrno>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <memory>
#include <optional>
#include <stdexcept>
#include <unistd.h>

namespace {
namespace fs = std::filesystem;
using std::string;
using SV = std::string_view;
constexpr SV usage =
    "Usage: santa [-t|--test [-s|--slow]] [-o|--output text|json|jsonl]\n"
    "             [-e|--eval SOURCE | [--] FILE]   (default: stdin)\n"
    "       santa -v|--version [-o|--output FORMAT]\n"
    "       santa -h|--help\n"
    "       santa fmt [OPTIONS] [PATH]\n"
    "       santa check [OPTIONS] [PATH]\n";

struct Command {
    std::optional<string> path, eval, format;
    bool help = false, version = false, tests = false, slow = false;

    explicit Command(int argc, char** argv) {
        auto fail = [] { throw std::invalid_argument("Invalid invocation"); };
        auto flag = [&](bool& f) { if (f) fail(); f = true; };
        for (int i = 1; i < argc; ++i) {
            SV a(argv[i]);
            auto value = [&](std::optional<string>& v) {
                if (v || ++i == argc) fail();
                v = argv[i];
            };
            if (path) fail();
            if (a == "-v" || a == "--version") flag(version);
            else if (a == "-h" || a == "--help") flag(help);
            else if (a == "-t" || a == "--test") flag(tests);
            else if (a == "-s" || a == "--slow") flag(slow);
            else if (a == "-e" || a == "--eval") value(eval);
            else if (a == "-o" || a == "--output") value(format);
            else if (a == "--") value(path);
            else if (a.starts_with('-')) fail();
            else path = a;
        }
        if ((help && argc != 2) || (path && eval) || (slow && !tests) ||
            (version && (tests || path || eval)) ||
            (format && *format != "json" && *format != "jsonl" && *format != "text")) fail();
    }
};

bool file(const fs::path& path, string& data) {
    std::error_code ec;
    if (path.native().find('\0') != string::npos || !fs::is_regular_file(path, ec)) return false;
    std::ifstream input(path, std::ios::binary);
    if (!input) return false;
    data.clear();
    char block[8192];
    while (input.read(block, sizeof block) || input.gcount()) data.append(block, input.gcount());
    return !input.bad() && input.eof();
}

bool remote(SV url) {
    string prefix(url.substr(0, 8));
    for (char& c : prefix) if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
    return prefix.starts_with("http://") || prefix.starts_with("https://");
}

size_t receive(char* data, size_t n, size_t size, void* user) noexcept {
    try {
        static_cast<string*>(user)->append(data, n * size);
        return n * size;
    } catch (...) {
        return 0;
    }
}

bool fetch(string url, string& out, const string& cookie = {}) {
    std::unique_ptr<CURL, decltype(&curl_easy_cleanup)> handle(curl_easy_init(), curl_easy_cleanup);
    CURL* client = handle.get();
    if (!client) return false;
    curl_easy_setopt(client, CURLOPT_TIMEOUT, 20L);
    curl_easy_setopt(client, CURLOPT_WRITEFUNCTION, receive);
    curl_easy_setopt(client, CURLOPT_WRITEDATA, &out);
    curl_easy_setopt(client, CURLOPT_PROTOCOLS_STR, "http,https");
    curl_easy_setopt(client, CURLOPT_DISALLOW_USERNAME_IN_URL, 1L);
    if (!cookie.empty()) curl_easy_setopt(client, CURLOPT_COOKIE, cookie.c_str());
    for (int hop = 0; hop <= 5; ++hop) {
        if (!remote(url)) return false;
#ifdef VIXEN_TEST_TRANSPORT
        // This build is only for the conformance suite's loopback probe.
        constexpr SV origin = "https://adventofcode.com";
        if (url.starts_with("https://adventofcode.com/")) {
            const char* mock = std::getenv("SANTA_CONFORMANCE_AOC_ORIGIN");
            if (!mock) return false;
            url.replace(0, origin.size(), mock);
        }
        if (!url.starts_with("http://127.0.0.1:")) return false;
        curl_easy_setopt(client, CURLOPT_NOPROXY, "*");
#endif
        out.clear();
        curl_easy_setopt(client, CURLOPT_URL, url.c_str());
        if (curl_easy_perform(client) != CURLE_OK) return false;
        long code = 0;
        curl_easy_getinfo(client, CURLINFO_RESPONSE_CODE, &code);
        if (code >= 200 && code < 300) return vixen::valid_utf8(out);
        if (!cookie.empty() || (code != 301 && code != 302 && code != 303 &&
                               code != 307 && code != 308)) return false;
        char* next = nullptr;
        if (curl_easy_getinfo(client, CURLINFO_REDIRECT_URL, &next) != CURLE_OK || !next) return false;
        url = next;
    }
    return false;
}

// Publish a complete cache file without replacing a concurrent writer's entry.
void cache(const fs::path& path, SV data) {
    string temp = path.string() + ".XXXXXX";
    int fd = mkstemp(temp.data());
    if (fd < 0) return;
    while (!data.empty()) {
        auto n = write(fd, data.data(), data.size());
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) break;
        data.remove_prefix(n);
    }
    if (close(fd) == 0 && data.empty()) link(temp.c_str(), path.c_str());
    unlink(temp.c_str());
}

bool puzzle(const fs::path& base, SV key, string& out) {
    if (key.size() < 6 || key[4] != '/') return false;
    string year(key.substr(0, 4));
    if (year < "2015" || year.find_first_not_of("0123456789") != string::npos) return false;
    unsigned day = 0;
    for (char c : key.substr(5)) {
        if (c < '0' || c > '9') return false;
        day = day * 10 + (c - '0');
        if (day > 25) return false;
    }
    if (!day) return false;
    string number = std::to_string(day);
    auto path = base / ("aoc" + year + "_day" + number + ".input");
    std::error_code ec;
    auto state = fs::symlink_status(path, ec);
    if (state.type() != fs::file_type::not_found && !fs::is_directory(state))
        return !ec && file(path, out) && vixen::valid_utf8(out);
    const char* token = std::getenv("SANTA_CLI_SESSION_TOKEN");
    if (!token || !*token || SV(token).find_first_of("\r\n;") != SV::npos) return false;
    auto url = "https://adventofcode.com/" + year + "/day/" + number + "/input";
    if (!fetch(url, out, string("session=") + token)) return false;
    cache(path, out);
    return true;
}

int launch(int argc, char** argv) {
    // Dispatch before argument parsing. The -- separator still permits
    // ordinary source files called fmt or check.
    if (argc > 1 && (SV(argv[1]) == "fmt" || SV(argv[1]) == "check")) {
        std::error_code ec;
        auto exe = fs::canonical("/proc/self/exe", ec);
        if (ec) exe = fs::canonical(argv[0], ec);
        char tool[] = "tinsel";
        argv[0] = tool;
        if (!ec) {
            auto sibling = exe.parent_path() / tool;
            if (access(sibling.c_str(), X_OK) == 0) {
                execv(sibling.c_str(), argv);
                std::cerr << "Cannot run " << sibling << '\n';
                return 2;
            }
        }
        execvp(tool, argv);
        std::cerr << "Install tinsel next to santa or on PATH.\n";
        return 2;
    }
    vixen::Options opt;
    Command cmd(argc, argv);
    const auto format = cmd.format.value_or("text");
    if (cmd.help) {
        std::cout << usage;
        return 0;
    }
    if (cmd.version) {
        std::cout << (format == "text" ? "Vixen 2.0.0" : R"({"reindeer":"Vixen","version":"2.0.0"})") << '\n';
        return 0;
    }
    opt.core = fs::path(argv[0]).filename() == "santa-core";
    opt.external = !opt.core;
    opt.test = cmd.tests;
    opt.slow = cmd.slow;
    string library;
    if (const char* path = std::getenv("SANTA_CONFORMANCE_LIBRARY")) {
        if (!file(path, library)) throw std::runtime_error("Cannot load standard library");
        opt.override_library = true;
        opt.library = library;
    }
    fs::path base;
    string source;
    if (cmd.path) {
        if (!file(*cmd.path, source)) throw std::runtime_error("Cannot read program");
        base = fs::path(*cmd.path).parent_path();
        opt.filename = fs::path(*cmd.path).filename();
        opt.display_name = *cmd.path;
        opt.load = [&](const string& name, string& out) { return file(base / name, out); };
    } else if (cmd.eval) {
        source = *cmd.eval;
    } else {
        source.assign(std::istreambuf_iterator<char>(std::cin), {});
        if (std::cin.bad()) throw std::runtime_error("Cannot read stdin");
    }
    opt.read = [&](const string& name, string& out) {
        if (name.find('\0') != string::npos) return false;
        if (name.starts_with("aoc://")) return puzzle(base, SV(name).substr(6), out);
        if (remote(name)) return fetch(name, out);
        return file(base / name, out) && vixen::valid_utf8(out);
    };
    bool streamed = false;
    if (format == "jsonl") {
        opt.progress = [&](const string& line) {
            std::cout << line << std::endl;
            streamed = true;
        };
    } else if (format == "text") {
        opt.text = [&](const string& line, bool diagnostic) {
            (diagnostic ? std::cerr : std::cout) << line << std::endl;
        };
    }
    string result;
    int status = vixen::run(source, opt, result);
    if (format != "text" && !streamed) std::cout << result << '\n';
    return status;
}
} // namespace

int main(int argc, char** argv) {
    try {
        return launch(argc, argv);
    } catch (const std::invalid_argument& e) {
        std::cerr << e.what() << '\n' << usage;
    } catch (const std::exception& e) {
        std::cerr << e.what() << '\n';
    }
    return 1;
}
