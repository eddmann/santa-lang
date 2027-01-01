// Compact expression instructions. Each operand is either an interned
// symbol or another program counter. Child PCs are contiguous in edges.
// The compiler resolves holes and validates patterns before any execution.
enum Tag {
    Nil, Boolean, Integer, Decimal, String, List, Set, Dict, Bounded, Open, Lazy, Function,
    Cell, Forward, Context, Probe, Storage, Buckets, Branch, Leaf, Marker
};
static constexpr SV tags[] = {
    "Nil","Boolean","Integer","Decimal","String","List","Set","Dictionary",
    "BoundedRange","UnboundedRange","LazySequence","Function"
};
static const string types[] = {
    "nil","a Boolean","an Integer","a Decimal","a String","a List","a Set","a Dictionary",
    "a range","a range","a lazy sequence","a function"
};
static constexpr SV ops[] = {"+","-","*","/","%","==","!=","<","<=",">",">="};
static bool isOp(SV s) { return std::find(std::begin(ops),std::end(ops),s)!=std::end(ops); }
static bool digit(char c) { return c>='0' && c<='9'; }
static bool alpha(char c) { return (c>='a' && c<='z') || (c>='A' && c<='Z'); }
static bool reserved(SV s) {
    return s=="let" || s=="mut" || s=="if" || s=="else" || s=="match" || s=="return"
        || s=="break" || s=="true" || s=="false" || s=="nil" || s=="import";
}
struct Fault {
    int at;
    string code, message;
};
struct Source {
    string file, text;
    vector<int> names, imports;
    int root=0;
    bool active=true;
};
struct Token {
    int file, begin, end;
    bool line;
};
enum Op {
    Literal, Lookup, Hole, Operator, Unary, Binary, Index, Call, Spread, Collection,
    Lambda, Block, Declare, Assign, If, Match, Arm, Return, Break, Section, Import,
    Wild, Rest, TagCheck, Field, Interval
};
struct Code {
    Op op;
    int at, arg, edge, count, start=0;
};
struct Program {
    std::deque<Source> files;
    vector<Token> tokens{{0,0,0,false}};
    vector<Code> code{{Literal,0,0,0,0}};
    vector<int> edges;
    vector<string> names{""};
    std::map<string,int,std::less<>> symbols;
    int intern(SV s) {
        auto it=symbols.find(s);
        if (it!=symbols.end()) return it->second;
        int id=int(names.size());
        names.emplace_back(s);
        symbols.emplace(names.back(),id);
        return id;
    }
    int child(int id,int i=0) const { return edges[code[id].edge+i]; }
    SV token(int i) const {
        const auto& t=tokens[i];
        return SV(files[t.file].text).substr(t.begin,t.end-t.begin);
    }
    string decoded(int at) const {
        auto s=token(at);
        string out;
        for (size_t i=1;i+1<s.size();++i) {
            if (s[i]!='\\') out+=s[i];
            else out+=SV("\"\\\n\r\t\b\f")[SV("\"\\nrtbf").find(s[++i])];
        }
        return out;
    }
    [[noreturn]] void syntax(int at) const {
        auto s=token(at);
        if (s.empty()) throw Fault{at,"Syntax","The program ends too early."};
        throw Fault{at,"Syntax","Did not expect `"+string(s.substr(0,s.find_first_of("\r\n")))+"` here."};
    }
    int add(Op op,int at,int arg=0,const vector<int>& kids={}) {
        int id=int(code.size());
        code.push_back({op,at,arg,int(edges.size()),int(kids.size())});
        edges.insert(edges.end(),kids.begin(),kids.end());
        return id;
    }
    void scan(int file) {
        auto& source=files[file].text;
        if (source.starts_with("\xef\xbb\xbf")) source.erase(0,3);
        SV s=source;
        bool line=false;
        auto push=[&](size_t first,size_t end) {
            tokens.push_back({file,int(first),int(end),line});
            line=false;
            return int(tokens.size())-1;
        };
        for (size_t i=0;i<s.size();) if (decode(s,i)<0)
            throw Fault{push(i,i),"Syntax","The program is not valid UTF-8."};
        auto ch=[&](size_t i) { return i<s.size()?s[i]:'\0'; };
        auto cont=[&](size_t i) {
            char c=ch(i);
            return alpha(c) || digit(c) || c=='_' || (c=='?' && ch(i+1)!='?');
        };
        for (size_t i=0;i<s.size();) {
            size_t start=i;
            char c=s[i++];
            if (c==' ' || c=='\t') continue;
            if (c=='\r' || c=='\n') { line=true; continue; }
            if (c=='/' && ch(i)=='/') {
                while (i<s.size() && s[i]!='\r' && s[i]!='\n') ++i;
                continue;
            }
            if (alpha(c)) while (cont(i)) ++i;
            else if (c=='_') {
                if (cont(i)) syntax(push(start,i));
            } else if (digit(c)) {
                auto digits=[&]() {
                    while (digit(ch(i)) || (ch(i)=='_' && digit(ch(i+1)))) ++i;
                };
                digits();
                if (ch(i)=='.' && digit(ch(i+1))) { ++i; digits(); }
                if (cont(i)) syntax(push(i,i+1));
            } else if (c=='"') {
                while (i<s.size() && s[i]!='"') {
                    if (s[i]=='\\') {
                        if (SV("\"\\nrtbf").find(ch(i+1))==SV::npos) syntax(push(i,i+1));
                        ++i;
                    }
                    ++i;
                }
                if (i==s.size()) syntax(push(i,i));
                ++i;
            } else {
                auto pair=s.substr(start,2);
                if (pair==".." || pair=="#[" || pair=="#{" || pair=="==" || pair=="!=" ||
                    pair=="<=" || pair==">=" || pair=="||" || pair=="&&" || pair=="??" ||
                    pair=="|>" || pair==">>") {
                    ++i;
                    if (pair==".." && ch(i)=='=') ++i;
                } else if (SV("+-*/%<>=!|()[]{}:;,`@").find(c)==SV::npos) {
                    i=start;
                    decode(s,i);
                    syntax(push(start,i));
                }
            }
            push(start,i);
        }
        push(s.size(),s.size());
    }
};

struct Compiler {
    Program& p;
    int file, pos;
    int overflow=0, depth=0;
    vector<int> sections;
    std::set<int> bound;
    struct Mode { bool delimited=false, trailing=false, subject=false; };
    Compiler(Program& program,int f):p(program),file(f),pos(p.tokens.size()) { p.scan(f); }
    SV now(int d=0) const { return pos+d<int(p.tokens.size())?p.token(pos+d):SV{}; }
    bool name(int d=0) const { SV s=now(d); return !s.empty() && alpha(s[0]) && !reserved(s); }
    bool take(SV s) { if (s!=now()) return false; ++pos; return true; }
    void need(SV s) { if (!take(s)) p.syntax(pos); }
    int add(Op op,int at,int arg=0,const vector<int>& children={}) { return p.add(op,at,arg,children); }
    int sym(bool label=false) {
        if (!name()) p.syntax(pos);
        int id=p.intern(now());
        if (!label) p.files[file].names.push_back(id);
        ++pos;
        return id;
    }
    struct Guard {
        Compiler& c;
        Guard(Compiler& c):c(c) {
#ifdef ESP_PLATFORM
            constexpr int limit=72;
#else
            constexpr int limit=512;
#endif
            if (++c.depth>limit) throw Fault{c.pos,"Resource","Source nesting limit exceeded."};
        }
        ~Guard() { --c.depth; }
    };
    int literal(bool negative=false) {
        int at=pos;
        SV s=now();
        if (!s.empty() && digit(s[0])) {
            string num;
            for (char c:s) if (c!='_') num+=c;
            bool decimal=num.find('.')!=string::npos;
            if (decimal && !std::isfinite(std::strtod(num.c_str(),nullptr)) && !overflow) overflow=at;
            ++pos;
            return add(Literal,at,p.intern((negative?"-":"")+num));
        }
        if (negative || s.empty() || (s[0]!='"' && s!="nil" && s!="true" && s!="false")) p.syntax(at);
        ++pos;
        return add(Literal,at,p.intern(s[0]=='"' ? "\""+p.decoded(at) : string(s)));
    }
    int binder() {
        int at=pos;
        if (take("_")) return add(Wild,at);
        int k=sym();
        if (!bound.insert(k).second) p.syntax(at);
        return add(Lookup,at,k);
    }
    vector<int> patterns(SV end,bool matching,bool dictionary=false) {
        vector<int> out;
        bool rest=false;
        std::set<int> keys;
        while (!take(end)) {
            int at=pos;
            if (rest && (dictionary || end=="|")) p.syntax(at);
            if (take("..")) {
                if (rest) p.syntax(at);
                rest=true;
                out.push_back(add(Rest,at,0,{binder()}));
            } else if (dictionary) {
                bool quoted=now().starts_with("\"");
                int key;
                if (quoted) { key=p.intern(p.decoded(pos)); ++pos; }
                else key=sym();
                if (!keys.insert(key).second) p.syntax(at);
                int inner;
                if (take(":")) inner=pattern(matching);
                else {
                    if (quoted) p.syntax(pos);
                    if (!bound.insert(key).second) p.syntax(at);
                    inner=add(Lookup,at,key);
                }
                out.push_back(add(Field,at,key,{inner}));
            } else out.push_back(pattern(matching));
            if (take(end)) break;
            need(",");
        }
        return out;
    }
    int pattern(bool match) {
        Guard guard(*this);
        int at=pos;
        if (take("[")) return add(Collection,at,List,patterns("]",match));
        if (take("#{")) return add(Collection,at,Dict,patterns("}",match,true));
        if (name() && now(1)=="(") {
            auto it=std::find(std::begin(tags),std::end(tags),now());
            if (it==std::end(tags)) p.syntax(at);
            sym(); ++pos;
            int inner=pattern(match);
            need(")");
            return add(TagCheck,at,it-std::begin(tags),{inner});
        }
        if (name() || now()=="_") return binder();
        if (!match) p.syntax(at);
        bool neg=take("-");
        if (neg && (now().empty() || !digit(now()[0]))) p.syntax(pos);
        bool integral=!now().empty() && digit(now()[0]) && now().find('.')==SV::npos;
        int v=literal(neg);
        if (!integral || (now()!=".." && now()!="..=")) return v;
        bool inclusive=now()=="..=";
        ++pos;
        int finish=0;
        if (inclusive || now()=="-" || (!now().empty() && digit(now()[0]))) {
            bool minus=take("-");
            if (now().empty() || !digit(now()[0]) || now().find('.')!=SV::npos) p.syntax(pos);
            finish=literal(minus);
        }
        return add(Interval,at,inclusive,{v,finish});
    }
    void holes(int n,vector<int>& args) {
        vector<int> work{n};
        while (!work.empty()) {
            int pc=work.back(); work.pop_back();
            Code c=p.code[pc];
            if (c.op==Hole) {
                int id=-pc;
                p.code[pc].op=Lookup;
                p.code[pc].arg=id;
                args.push_back(add(Lookup,c.at,id));
            } else if (c.op==Call || c.op==Index || c.op==Unary) work.push_back(p.child(pc));
            else if (c.op==Binary && p.names[c.arg]!=">>") {
                if (p.names[c.arg]!="|>" && p.child(pc,1)) work.push_back(p.child(pc,1));
                work.push_back(p.child(pc));
            }
        }
    }
    int lift(int n) {
        vector<int> args;
        holes(n,args);
        if (args.empty()) return n;
        args.push_back(n);
        return add(Lambda,p.code[n].at,0,args);
    }
    int region(Mode mode) { return lift(expr(mode)); }
    int block() { need("{"); int n=body(); need("}"); return n; }
    int suite(Mode mode) { return now()=="{" ? block() : region(mode); }
    int lambda(Mode mode,bool trailing) {
        int at=pos;
        vector<int> args;
        if (!take("||")) {
            need("|"); bound.clear();
            args=patterns("|",false);
        }
        mode.trailing |= trailing;
        args.push_back(suite(mode));
        return add(Lambda,at,0,args);
    }
    int body() {
        Guard guard(*this);
        int start=pos;
        vector<int> items;
        while (true) {
            while (take(";")) {}
            if (now().empty() || now()=="}") break;
            int at=pos;
            if (now()=="@" || (name() && now(1)==":" && !p.tokens[pos+1].line)) {
                int attr=0;
                if (take("@")) { attr=sym(true); while (take(";")) {} }
                int label=sym(true);
                need(":");
                bool direct=now()=="{";
                int n=add(Section,at,label,{suite({}),attr,int(direct)});
                items.push_back(n);
                sections.push_back(n);
            } else if (take("return")) items.push_back(add(Return,at,0,{region({})}));
            else if (take("break")) items.push_back(add(Break,at,0,{region({})}));
            else items.push_back(region({}));
            if (!now().empty() && now()!="}" && now()!=";" && !p.tokens[pos].line) p.syntax(pos);
        }
        return add(Block,start,0,items);
    }
    bool operand(Mode m) const {
        SV s=now();
        if (s.empty() || (!m.delimited && p.tokens[pos].line)) return false;
        if (s=="{" && m.subject) return false;
        if (s=="==" || s=="!=" || s=="<" || s==">" || s=="<=" || s==">=" || s=="||") return false;
        return name() || digit(s[0]) || s[0]=='"' || isOp(s) || s=="!" || s=="(" || s=="["
            || s=="#[" || s=="#{" || s=="{" || s=="_" || s=="true" || s=="false" || s=="nil"
            || s=="if" || s=="match" || s=="import" || s=="|";
    }
    bool minusCall() const {
        if (now()!="(") return false;
        if (now(1)==")" || now(1)=="..") return true;
        int level=0;
        bool params=false;
        for (int i=1;!now(i).empty();++i) {
            auto s=now(i);
            if (!level && s=="|") params=!params;
            if (!level && !params && s==",") return true;
            if (s=="[" || s=="#[" || s=="{" || s=="#{" || s=="(") ++level;
            if (s=="]" || s=="}" || s==")") if (--level<0) break;
        }
        return false;
    }
    void items(vector<int>& out,SV end,bool dict=false) {
        while (!take(end)) {
            int at=pos;
            if (dict) {
                if (name() && (now(1)=="," || now(1)=="}")) {
                    int id=sym();
                    out.push_back(add(Literal,at,p.intern("\""+p.names[id])));
                    out.push_back(add(Lookup,at,id));
                } else {
                    out.push_back(region({true}));
                    p.code[out.back()].start=at;
                    need(":");
                    out.push_back(region({true}));
                }
            } else {
                bool spread=take("..");
                int item=expr({true});
                if (spread && p.code[item].op==Hole) p.syntax(p.code[item].at);
                if (end!=")" || p.code[item].op!=Hole) item=lift(item);
                out.push_back(spread ? add(Spread,at,0,{item}) : item);
                p.code[out.back()].start=at;
            }
            if (take(end)) break;
            need(",");
        }
    }
    int primary(Mode m) {
        int at=pos;
        SV s=now();
        if (s=="|" || s=="||") return lambda(m,false);
        if (s=="{") return block();
        if (take("(")) { int n=expr({true}); need(")"); return n; }
        if (take("[" ) || take("#[") || take("#{")) {
            vector<int> kids;
            items(kids,s=="#{"?"}":"]",s=="#{");
            return add(Collection,at,s=="#{"?Dict:s=="#["?Set:List,kids);
        }
        if (take("if")) {
            int pat=0;
            if (take("let")) { bound.clear(); pat=pattern(false); need("="); }
            m.subject=true;
            int test=region(m);
            int yes=block();
            int no=0;
            if (take("else")) { Guard guard(*this); no=now()=="if" ? primary(m) : block(); }
            return add(If,at,0,{test,yes,no,pat});
        }
        if (take("match")) {
            m.subject=true;
            vector<int> arms{region(m)};
            need("{");
            while (!take("}")) {
                bound.clear();
                int pat=pattern(true);
                int guard=take("if") ? region({true,false,true}) : 0;
                arms.push_back(add(Arm,p.code[pat].at,0,{pat,guard,block()}));
                take(",");
            }
            return add(Match,at,0,arms);
        }
        if (take("import")) {
            if (!now().starts_with("\"")) p.syntax(pos);
            int id=add(Import,at,p.intern(p.decoded(pos++)));
            p.files[file].imports.push_back(id);
            return id;
        }
        if (take("_")) return add(Hole,at);
        if (name()) return add(Lookup,at,sym());
        if (isOp(s)) { ++pos; return add(Operator,at,p.intern(s)); }
        return literal();
    }
    static int prec(SV op) {
        if (op=="??") return 1;
        if (op=="||") return 2;
        if (op=="&&") return 3;
        if (op=="==" || op=="!=") return 4;
        if (op=="<" || op=="<=" || op==">" || op==">=") return 5;
        if (op=="|>") return 6;
        if (op==">>") return 7;
        if (op==".." || op=="..=") return 8;
        if (op=="+" || op=="-") return 9;
        if (op=="*" || op=="/" || op=="%" || op=="`") return 10;
        return 0;
    }
    int expr(Mode m,int min=0) {
        Guard guard(*this);
        int at=pos;
        if (!min && take("let")) {
            bool mut=take("mut");
            bound.clear();
            int pat=pattern(false);
            need("=");
            return add(Declare,at,mut,{pat,region(m)});
        }
        if (!min && name() && now(1)=="=" && (m.delimited || !p.tokens[pos+1].line)) {
            int key=sym(); ++pos;
            return add(Assign,at,key,{region(m)});
        }
        int n;
        if (take("!")) n=add(Unary,at,p.intern("!"),{expr(m,11)});
        else if (take("-") && operand(m) && !minusCall())
            n=add(Unary,at,p.intern("-"),{expr(m,11)});
        else {
            pos=at;
            n=primary(m);
            while (m.delimited || !p.tokens[pos].line) {
                int bracket=pos;
                if (take("[")) {
                    n=add(Index,bracket,0,{n,region({true})});
                    need("]");
                } else if (now()=="(" || now()=="|") {
                    int site=p.code[n].op==Operator ? p.code[n].at : at;
                    vector<int> kids{n};
                    if (take("(")) items(kids,")");
                    if (now()=="|" && (m.delimited || !p.tokens[pos].line))
                        kids.push_back(lambda(m,true));
                    n=add(Call,site,0,kids);
                } else break;
            }
        }
        for (;;) {
            SV s=now();
            int priority=prec(s);
            if (!priority || priority<min || (m.trailing && s=="|>")) break;
            if (!m.delimited && p.tokens[pos].line && s!="|>" && s!=">>" && s!="??") break;
            int op=pos++;
            int id;
            if (s=="`") { id=sym(); need("`"); }
            else id=p.intern(s);
            int right=0;
            if (s!=".." || operand(m)) right=expr(m,priority+(s!="??"));
            if (s==">>") n=lift(n);
            if (s==">>" || s=="|>") right=lift(right);
            n=add(Binary,op,id,{n,right});
        }
        return n;
    }
    int compile() {
        int root=body();
        if (!now().empty()) p.syntax(pos);
        if (overflow) throw Fault{overflow,"Numeric","This number is out of range."};
        p.files[file].root=root;
        return root;
    }
};
