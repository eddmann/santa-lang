// §9.10. Compile ordered choices and capture writes. Neither input length
// nor repetition count consumes the native call stack.
struct InvalidRegex {};
struct Regex {
    enum Op { Jump, Split, Consume, Assert, Save, Reset, Repeat, Enter, End, Accept };
    struct Range {
        int lo, hi;
        bool matches(int c) const {
            if (lo >= 0) return lo <= c && c <= hi;
            return bool(prop(c) & -lo) != bool(hi);
        }
    };
    struct Inst {
        Op op;
        int next = -1, other = -1, slot = 0, first = 0, limit = 0;
        size_t min = 0, max = 0;
        bool inverted = false;
        vector<Range> ranges;
        explicit Inst(Op op): op(op) {}
    };
    struct Fragment { int start, end; };
    static constexpr SV meta = R"(\.^$|?*+()[]{})";
    static constexpr size_t absent = size_t(-1);
    SV pattern;
    size_t i = 0;
    int captures = 0, counters = 0, root = 0;
    vector<Inst> code;

    explicit Regex(SV pat): pattern(pat) {
        auto f = expression(0);
        if (i != pattern.size()) throw InvalidRegex{};
        root = f.start;
        code[f.end].next = emit(Accept);
    }
    int emit(Op op) {
        code.emplace_back(op);
        return int(code.size()) - 1;
    }
    bool take(char c) {
        if (i == pattern.size() || pattern[i] != c) return false;
        ++i;
        return true;
    }
    void need(char c) { if (!take(c)) throw InvalidRegex{}; }
    Range literal() {
        if (i == pattern.size()) throw InvalidRegex{};
        if (!take('\\')) {
            int c = decode(pattern, i);
            return {c, c};
        }
        if (i == pattern.size()) throw InvalidRegex{};
        int c = uint8_t(pattern[i++]);
        switch (c) {
        case 'n': c = '\n'; break;
        case 'r': c = '\r'; break;
        case 't': c = '\t'; break;
        case 'f': c = '\f'; break;
        case 'w': case 'W': return {-32, c == 'W'};
        case 's': case 'S': return {-64, c == 'S'};
        case 'd': case 'D': return {-4096, c == 'D'};
        default:
            if (c != '-' && c != '/' && meta.find(char(c)) == SV::npos) throw InvalidRegex{};
        }
        return {c, c};
    }
    void characterClass(Inst& set) {
        set.inverted = take('^');
        while (i < pattern.size() && pattern[i] != ']') {
            if (pattern[i] == '-' && !set.ranges.empty() && pattern.substr(i, 2) != "-]")
                throw InvalidRegex{};
            auto a = literal();
            if (pattern.substr(i, 2) != "-]" && take('-')) {
                auto b = literal();
                if (a.lo < 0 || b.lo < a.lo) throw InvalidRegex{};
                a.hi = b.lo;
            }
            set.ranges.push_back(a);
        }
        if (set.ranges.empty()) throw InvalidRegex{};
        need(']');
    }
    Fragment atom(unsigned depth) {
        if (take('(')) {
            bool capture = !take('?');
            int slot = 2 * captures;
            if (!capture) need(':');
            else ++captures;
            auto f = expression(depth + 1);
            need(')');
            if (!capture) return f;
            int start = emit(Save), end = emit(Save);
            code[start].slot = slot;
            code[end].slot = slot + 1;
            code[start].next = f.start;
            code[f.end].next = end;
            return {start, end};
        }
        int p = emit(Consume);
        Inst& node = code[p];
        SV prefix = pattern.substr(i, 2);
        if (prefix == "\\b" || prefix == "\\B" || pattern[i] == '^' || pattern[i] == '$') {
            take('\\');
            node.op = Assert;
            node.slot = pattern[i++];
        } else if (take('.')) {
            node.inverted = true;
            node.ranges.push_back({'\n','\n'});
        } else if (take('[')) {
            characterClass(node);
        } else {
            if (pattern[i] != '\\' && meta.find(pattern[i]) != SV::npos) throw InvalidRegex{};
            node.ranges.push_back(literal());
        }
        return {p,p};
    }
    size_t number(SV& digits) {
        size_t start = i, n = 0;
        while (i < pattern.size() && digit(pattern[i])) {
            unsigned x = pattern[i++] - '0';
            n = n > (absent - x) / 10 ? absent : 10 * n + x;
        }
        if (start == i) throw InvalidRegex{};
        while (start + 1 < i && pattern[start] == '0') ++start;
        digits = pattern.substr(start, i - start);
        return n;
    }
    Fragment term(unsigned depth) {
        int first = captures;
        auto f = atom(depth);
        size_t low = 0, high = absent;
        if (take('?')) high = 1;
        else if (take('+')) low = 1;
        else if (take('{')) {
            SV a,b;
            low = number(a);
            if (!take(',')) high = low;
            else if (i < pattern.size() && pattern[i] != '}') {
                high = number(b);
                if (a.size() > b.size() || (a.size() == b.size() && a > b)) throw InvalidRegex{};
            }
            need('}');
        } else if (!take('*')) return f;
        if (code[f.start].op == Assert) throw InvalidRegex{};
        int reset = emit(Reset), loop = emit(Repeat), enter = emit(Enter), end = emit(End);
        auto& r = code[loop];
        r.min = low;
        r.max = high;
        r.inverted = take('?'); // reluctant
        r.slot = counters++;
        r.first = first * 2;
        r.limit = captures * 2;
        r.other = enter;
        code[reset].next = loop;
        code[enter].next = f.start;
        code[enter].other = loop;
        code[f.end].next = end;
        code[end].next = loop;
        return {reset,loop};
    }
    Fragment expression(unsigned depth) {
        if (depth > 128) throw std::length_error("regex nesting");
        int exit = emit(Jump);
        vector<int> alternatives;
        do {
            int begin = emit(Jump), last = begin;
            alternatives.push_back(begin);
            while (i < pattern.size() && pattern[i] != ')' && pattern[i] != '|') {
                auto f = term(depth);
                code[last].next = f.start;
                last = f.end;
            }
            code[last].next = exit;
        } while (take('|'));
        int next = alternatives.back();
        for (size_t k = alternatives.size() - 1; k; --k) {
            int split = emit(Split);
            code[split].next = alternatives[k-1];
            code[split].other = next;
            next = split;
        }
        return {next,exit};
    }

    // A choice records the input position and a checkpoint in an undo log.
    // A failed path restores both captures and per-quantifier counters.
    struct Choice { int pc; size_t pos, checkpoint; };
    struct Change { int slot; size_t old; };
    vector<Choice> choices;
    vector<Change> trail;
    vector<size_t> slots;
    void write(int slot, size_t value) {
        if (slots[slot] == value) return;
        if (!choices.empty()) trail.push_back({slot,slots[slot]});
        slots[slot] = value;
    }
    int counter(const Inst& r) const { return 2 * (captures + r.slot); }

    bool search(const vector<int>& chars, size_t start, size_t& pos) {
        slots.assign(2 * (captures + counters), absent);
        choices.clear();
        trail.clear();
        pos = start;
        int pc = root;
        for (;;) {
            const Inst& op = code[pc];
            pc = op.next;
            switch (op.op) {
            case Jump: continue;
            case Accept: return true;
            case Save: write(op.slot, pos); continue;
            case Split: choices.push_back({op.other,pos,trail.size()}); continue;
            case Assert: {
                if (op.slot == '^') { if (pos == 0) continue; }
                else if (op.slot == '$') { if (pos == chars.size()) continue; }
                else {
                    bool before = pos > 0 && (prop(chars[pos-1]) & 32);
                    bool after = pos < chars.size() && (prop(chars[pos]) & 32);
                    if ((before != after) == (op.slot == 'b')) continue;
                }
                break;
            }
            case Consume:
                if (pos < chars.size() && op.inverted != std::any_of(
                        op.ranges.begin(), op.ranges.end(),
                        [&](Range r) { return r.matches(chars[pos]); })) {
                    ++pos;
                    continue;
                }
                break;
            case Reset: write(counter(code[pc]), 0); continue;
            case Repeat: {
                size_t count = slots[counter(op)];
                if (count < op.min) pc = op.other;
                else if (count < op.max) {
                    choices.push_back({op.inverted ? op.other : op.next,pos,trail.size()});
                    if (!op.inverted) pc = op.other;
                }
                continue;
            }
            case Enter: {
                const Inst& r = code[op.other];
                write(counter(r)+1, pos);
                for (int k = r.first; k < r.limit; ++k) write(k, absent);
                continue;
            }
            case End: {
                const Inst& r = code[pc];
                int k = counter(r);
                size_t n = slots[k] + 1;
                write(k, n);
                if (slots[k+1] == pos && n >= r.min) pc = r.next;
                continue;
            }
            }
            if (choices.empty()) return false;
            auto state = choices.back();
            choices.pop_back();
            pos = state.pos;
            pc = state.pc;
            while (trail.size() > state.checkpoint) {
                auto change = trail.back();
                trail.pop_back();
                slots[change.slot] = change.old;
            }
        }
    }
};

static Values regex(Heap& heap, SV pattern, SV input, bool all) {
    Regex compiled(pattern);
    vector<int> chars;
    vector<size_t> byte;
    for (size_t i = 0; i < input.size();) {
        byte.push_back(i);
        chars.push_back(decode(input,i));
    }
    byte.push_back(input.size());
    auto capture = [&](size_t a, size_t b) {
        return a == Regex::absent ? nil : heap.str(string(input.substr(byte[a],byte[b]-byte[a])));
    };
    Values result;
    for (size_t start = 0; start <= chars.size();) {
        size_t end;
        if (!compiled.search(chars,start,end)) {
            ++start;
            continue;
        }
        if (!all && compiled.captures) {
            for (int k = 0; k < 2 * compiled.captures; k += 2)
                result.push_back(capture(compiled.slots[k],compiled.slots[k+1]));
        } else result.push_back(capture(start,end));
        if (!all) break;
        start = start == end ? end+1 : end;
    }
    return result;
}
