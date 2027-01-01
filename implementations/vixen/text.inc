#include "unicode.inc"

static string quote(SV s, bool json = true) {
    constexpr char hex[] = "0123456789abcdef";
    string out = "\"";
    for (unsigned char c : s) {
        switch (c) {
        case '"': out += "\\\""; break;
        case '\\': out += "\\\\"; break;
        case '\n': out += "\\n"; break;
        case '\r': out += "\\r"; break;
        case '\t': out += "\\t"; break;
        case '\b': out += "\\b"; break;
        case '\f': out += "\\f"; break;
        default:
            if (json && c < 32) {
                out += "\\u00";
                out += hex[c / 16];
                out += hex[c % 16];
            } else out += char(c);
        }
    }
    return out + '"';
}

// Consume exactly one scalar. A negative result leaves i at the invalid start.
static int decode(SV s, size_t& i) {
    unsigned c = (unsigned char)s[i];
    if (c < 128) { ++i; return c; }
    if (c < 194 || c > 244) return -1;
    unsigned n = c < 224 ? 2 : c < 240 ? 3 : 4;
    if (i + n > s.size()) return -1;
    c &= 127 >> n;
    for (unsigned k = 1; k < n; ++k) {
        unsigned d = (unsigned char)s[i+k];
        if ((d & 192) != 128) return -1;
        c = (c << 6) | (d & 63);
    }
    if ((n == 3 && c < 2048) || (n == 4 && c < 65536) ||
        (c >= 0xd800 && c <= 0xdfff) || c > 0x10ffff) return -1;
    i += n;
    return int(c);
}

static bool valid(SV s) {
    for (size_t i = 0; i < s.size();) if (decode(s,i) < 0) return false;
    return true;
}

static void encode(string& s, int c) {
    if (c < 128) { s += char(c); return; }
    int k = c < 2048 ? 6 : c < 65536 ? 12 : 18;
    s += char((k == 6 ? 192 : k == 12 ? 224 : 240) | (c >> k));
    while (k) {
        k -= 6;
        s += char(128 | ((c >> k) & 63));
    }
}

static int prop(int c) {
    if (c < 0) return 0;
    return std::prev(std::upper_bound(std::begin(properties), std::end(properties), uint32_t(c),
        [](uint32_t key, const Prop& p) { return key < p.start; }))->bits;
}

static string convertCase(SV s, bool upper) {
    string result;
    bool cased = false;
    const Mapping* first = upper ? std::begin(upmap) : std::begin(downmap);
    const Mapping* last = upper ? std::end(upmap) : std::end(downmap);
    for (size_t i = 0; i < s.size();) {
        int c = decode(s,i);
        auto it = std::lower_bound(first, last, uint32_t(c),
            [](const Mapping& m, uint32_t key) { return m.from < key; });
        if (!upper && c == 0x3a3 && cased) {
            int p = 0;
            for (size_t j = i; j < s.size();) {
                p = prop(decode(s,j));
                if (!(p & 256)) break;
                p = 0;
            }
            encode(result, p & 128 ? 0x3c3 : 0x3c2);
        } else if (it != last && it->from == uint32_t(c)) {
            for (auto d : it->to) if (d) encode(result,d);
        } else encode(result,c);
        int p = prop(c);
        if (!(p & 256)) cased = p & 128;
    }
    return result;
}

// Byte offsets of UAX #29 boundaries. RI parity, emoji and Indic lookbehind
// state are carried forward, so long combining sequences remain linear.
static vector<int> units(SV s) {
    vector<int> out;
    int prev = Other, ri = 0, indic = 0, emoji = 0;
    for (size_t i = 0; i < s.size();) {
        size_t at = i;
        int p = prop(decode(s,i)), g = p & 15;
        bool boundary = true;
        if (prev == CR && g == LF) boundary = false;
        else if ((prev >= CR && prev <= Control) || (g >= CR && g <= Control)) {}
        else if (prev == L && (g == L || g == HangulV || g == LV || g == LVT)) boundary = false;
        else if ((prev == LV || prev == HangulV) && (g == HangulV || g == T)) boundary = false;
        else if ((prev == LVT || prev == T) && g == T) boundary = false;
        else if (g == Extend || g == ZWJ || g == SpacingMark || prev == Prepend) boundary = false;
        else if (indic == 2 && (p & 1024)) boundary = false;
        else if (emoji == 2 && (p & 16)) boundary = false;
        else if ((ri & 1) && g == Regional_Indicator) boundary = false;
        if (at == 0 || boundary) out.push_back(int(at));
        if (p & 1024) indic = 1;
        else if (indic && (p & 512)) indic = 2;
        else if (!(p & 2048)) indic = 0;
        if (p & 16) emoji = 1;
        else if (emoji == 1 && g == ZWJ) emoji = 2;
        else if (emoji != 1 || g != Extend) emoji = 0;
        ri = g == Regional_Indicator ? ri + 1 : 0;
        prev = g;
    }
    out.push_back(int(s.size()));
    return out;
}

// RFC 1321, for the compatibility digest exposed to Santa programs.
static string md5(string s) {
    uint32_t h[] = {0x67452301,0xefcdab89,0x98badcfe,0x10325476};
    static constexpr int shift[] = {7,12,17,22,5,9,14,20,4,11,16,23,6,10,15,21};
    static const auto constants = [] {
        std::array<uint32_t,64> k{};
        for (int i=0; i<64; ++i) k[i] = uint32_t(std::abs(std::sin(i+1.0))*4294967296.0);
        return k;
    }();
    uint64_t bits = uint64_t(s.size())*8;
    s += char(128);
    while (s.size()%64 != 56) s += char(0);
    for (int i=0; i<8; ++i) s += char(bits >> (8*i));
    for (size_t j=0; j<s.size(); j+=64) {
        auto [a,b,c,d] = h;
        for (unsigned i=0; i<64; ++i) {
            unsigned g = i<16 ? i : i<32 ? 5*i+1 : i<48 ? 3*i+5 : 7*i;
            uint32_t f = i<16 ? (b&c)|(~b&d) : i<32 ? (b&d)|(c&~d) :
                         i<48 ? b^c^d : c^(b|~d);
            uint32_t x = 0;
            for (int n=0; n<4; ++n)
                x |= uint32_t((unsigned char)s[j+(g%16)*4+n]) << (8*n);
            uint32_t next = b + std::rotl(a+f+constants[i]+x,shift[(i/16)*4+i%4]);
            a=d; d=c; c=b; b=next;
        }
        h[0]+=a; h[1]+=b; h[2]+=c; h[3]+=d;
    }
    string out;
    constexpr char hex[]="0123456789abcdef";
    for (auto x:h) for (int i=0;i<4;++i,x>>=8) {
        out += hex[(x>>4)&15];
        out += hex[x&15];
    }
    return out;
}
