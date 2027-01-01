// VM state. Positive PCs select compiler instructions. Negative PCs are
// continuations for application, traversal and binding. Each instruction
// runs to a suspension point, independent of the host thread's stack.
enum Internal { Apply=-1, Pull=-2, Pattern=-3, LoadModule=-4 };
enum Callable { Primitive=-1, Service=-2, Partial=-3, Compose=-4, Memo=-5 };
struct Scope {
    V env, forward, pending, context;
    int site=0;
};
struct Frame {
    int pc, at=0, phase=0, i=0, j=0, k=0;
    int user=0, caller=0; // retained diagnostic frame
    bool tail=false, handler=false;
    V x,y,z,w;
    Scope saved;
    Values args;
    Values caches;
    int checkpoint=0;
    explicit Frame(int code=0):pc(code) {}
};
// Stable addresses even when a continuation pushes its successor.
// Reuse the same frame storage across calls in a traversal.
struct FrameStack {
    static constexpr size_t block=32;
    vector<std::unique_ptr<Frame[]>> slabs;
    size_t used=0;
    size_t size() const { return used; }
    bool empty() const { return !used; }
    Frame& operator[](size_t n) { return slabs[n/block][n%block]; }
    Frame& back() { return (*this)[used-1]; }
    void pop_back() { --used; }
    void emplace_back(int pc) {
        if (used==slabs.size()*block) slabs.push_back(std::make_unique<Frame[]>(block));
        (*this)[used++]=Frame(pc);
    }
};
struct VM : Program, Collections {
    const Options& opt;
    FrameStack stack;
    Scope state;
    V last,standardEnv,hostEnv;
    int userDepth=0;
    Values constants,modules,keep;
    std::map<int,V> operators;
    bool staticPhase=true, recording=false, matched=false;
    Values writes;
    vector<std::pair<V,int>> memoWrites;
    explicit VM(const Options& options):opt(options) {}
    virtual void console(const string&)=0;
    int site(int at) const { return state.site?state.site:at; }
    string nameOf(V f) const {
        return f->aux?names[f->aux]:"<lambda>";
    }
    [[noreturn]] void fail(int at,string code,string message) {
        throw Fault{at,move(code),move(message)};
    }
    [[noreturn]] void contract(int at,string code,V ctx={});
    V literal(int n) {
        if (!n) return nil;
        V& dest=constants[n];
        if (dest) return dest;
        auto& s=names[code[n].arg];
        if (s=="nil") return nil;
        if (s=="true" || s=="false") return dest=V::boolean(s=="true");
        if (s[0]=='"') return dest=str(s.substr(1));
        if (s.find('.')!=string::npos) return dest=decimal(std::strtod(s.c_str(),nullptr));
        return dest=big(s);
    }
    void collect() {
        Values roots=keep;
        auto push=[&](const Values& vs){ roots.insert(roots.end(),vs.begin(),vs.end()); };
        auto scope=[&](Scope s){ push({s.env,s.pending,s.forward,s.context}); };
        scope(state);
        push({last,standardEnv,hostEnv});
        push(modules); push(constants); push(writes);
        for (auto& [v,n]:memoWrites) roots.push_back(v);
        for (auto& [id,v]:operators) roots.push_back(v);
        for (size_t i=0;i<stack.size();++i) {
            auto& f=stack[i];
            push({f.x,f.y,f.z,f.w});
            scope(f.saved);
            push(f.args); push(f.caches);
        }
        sweep(move(roots));
    }
    void hashable(V key,int at) {
        if (key.type()<=Set && key.type()!=List) return;
        Values work{key};
        while (!work.empty()) {
            V v=work.back(); work.pop_back();
            if (v.type()==List) {
                for (int i=length(v)-1;i>=0;--i) work.push_back(element(v,i));
            } else if (v.type()>Set) {
                fail(state.context?state.context->at:at,"Hash","Cannot use "+type(v)+" as a key or a Set member.");
            }
        }
    }
    V binary(int at,SV op,V a,V b);
    V index(int at,V a,V b);
    V compareRange(int at,V a,V b,bool inclusive) {
        if (a.type()!=Integer || (b!=missing && b.type()!=Integer)) {
            fail(at,"Type","Cannot use `"+string(inclusive?"..=":"..")+"` on "+type(a)+
                (b!=missing?" and "+type(b):"")+".");
        }
        return make(b==missing?Open:Bounded,inclusive,{a,b==missing?nil:b});
    }
    V rangeCount(V v) {
        V x=v[0],y=v[1];
        auto d=cmp(x,y)>0 ? calc('-',x,y) : calc('-',y,x);
        return v->id?calc('+',d,V::number(1)):d;
    }
    V reserve(int name,bool mut,V value) {
        V cell=make(Cell,name,{value});
        cell->aux=mut;
        cell->needsSnapshot=mut && !recording;
        return cell;
    }
    V bind(V env,V cell) { return make(Forward,cell->id,{cell,env}); }
    V bind(V env,int key,V v,bool mut=false) { return bind(env,reserve(key,mut,v)); }
    V locate(V list,int name) {
        while (list) {
            if (list->id==name) return list[0];
            list=list[1];
        }
        return nil;
    }
    V lookup(int at,int name,bool assign=false);
    int candidate(int decl) {
        if (code[decl].op!=Declare || code[child(decl)].op!=Lookup) return 0;
        int init=child(decl,1);
        if (code[init].op==Lambda) return init;
        if (code[init].op==Call && code[init].count==2 && code[child(init)].op==Lookup
            && code[child(init)].arg>0 && names[code[child(init)].arg]=="memoize"
            && code[child(init,1)].op==Lambda) return -child(init,1);
        return 0;
    }
    void patternNames(int pat,vector<int>& ids) {
        auto& c=code[pat];
        if (c.op==Lookup) ids.push_back(c.arg);
        else for (int i=0;i<c.count;++i) patternNames(child(pat,i),ids);
    }
    V prepare(int body) {
        V next=state.forward;
        for (int i=code[body].count-1;i>=0;--i) {
            int d=child(body,i);
            if (code[d].op!=Declare) continue;
            vector<int> ids;
            patternNames(child(d),ids);
            for (int key:ids) {
                V cell=reserve(key,code[d].arg,candidate(d)?uninitialized:missing);
                next=bind(next,cell);
                next->at=d;
            }
        }
        return next;
    }
    V memoize(V fn) {
        V memo=make(Function,Memo,{fn});
        memo->aux=fn->aux;
        memo->needsSnapshot=!recording;
        return memo;
    }
    // Parts and assertions fork from setup and never nest. Only the first
    // mutation of a setup object needs an undo entry. A branch-local cell
    // or memo can become unreachable and be collected before rollback.
    void write(V cell,V value) {
        if (recording && cell->needsSnapshot) {
            writes.push_back(cell);
            writes.push_back(cell[0]);
            cell->needsSnapshot=false;
        }
        cell[0]=value;
    }
    void rollback() {
        while (!writes.empty()) {
            V value=writes.back(); writes.pop_back();
            V cell=writes.back(); writes.pop_back();
            cell[0]=value;
            cell->needsSnapshot=true;
        }
        while (!memoWrites.empty()) {
            auto [v,n]=memoWrites.back(); memoWrites.pop_back();
            if (!n) v->v.resize(1);
            else {
                V cache=v[1];
                data(cache).resize(n);
                cache->aux=n;
                cache->v.resize(1);
                buildIndex(cache);
            }
            v->needsSnapshot=true;
        }
        recording=false;
    }
    Frame& push(int pc,int at=0) {
        stack.emplace_back(pc);
        Frame& f=stack.back();
        f.at=at;
        return f;
    }
    void pop() { if (stack.back().user) --userDepth; stack.pop_back(); }
    void finish(V v) { last=v; pop(); }
    void eval(int pc,bool tail=false) {
        auto& f=push(pc,code[pc].at);
        f.tail=tail;
    }
    void bindPattern(int pat,V v,int mode=0,V path={},bool mut=false) {
        auto& f=push(Pattern,code[pat].at);
        f.i=pat; f.x=v; f.j=mode; f.y=path; f.tail=mut;
    }
    void pull(V v,int at) { auto& f=push(Pull,site(at)); f.x=v; }
    void call(V fn,Values args,int at,bool tail=false);
    void apply(Frame& f);
    void service(Frame& f);
    void pullStep(Frame& f);
    void patternStep(Frame& f);
    void stepCode(Frame& f);
    void transfer(bool brk,int at);
    void complete(Frame& f,V result);
    V execute(int pc,Scope& scope,bool body=false) {
        state=scope;
        last=nil;
        eval(pc);
        if (body) stack.back().j=1;
        while (!stack.empty()) {
            if (debt>=threshold) collect();
            Frame& f=stack.back();
            switch (f.pc) {
            case Apply: apply(f); break;
            case Pull: pullStep(f); break;
            case Pattern: patternStep(f); break;
            default: stepCode(f); break;
            }
        }
        scope=state;
        return last;
    }
};
#include "diagnostic.inc"
#include "operator.inc"
#include "call.inc"
#include "pattern.inc"
#include "execute.inc"
