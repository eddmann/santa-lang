// Immediate nil, Booleans, markers, signed small integers and aligned
// pointers. Heap edges never own their referent. A stop-the-world scan at
// instruction boundaries collects cycles and releases deep trees iteratively.
struct Object;
struct ShortList;
struct V {
    intptr_t bits=0;
    explicit operator bool() const { return bits!=0; }
    Object* operator->() const { return reinterpret_cast<Object*>(bits); }
    bool operator==(V v) const { return bits==v.bits; }
    V& operator[](int i) const;
    bool pointer() const { return bits && (bits&3)==0; }
    // 10 in the low bits denotes a marker or a tagged short-list pointer.
    bool packed() const { return (bits&3)==2 && uintptr_t(bits)>18; }
    ShortList* pair() const { return reinterpret_cast<ShortList*>(bits-2); }
    bool small() const { return bits&1; }
    intptr_t num() const { return bits>>1; }
    static V number(intptr_t n) { return V{intptr_t((uintptr_t(n)<<1)|1)}; }
    static V boolean(bool b) { return V{b?6:2}; }
    Tag type() const;
};
using Values=vector<V>;
constexpr V nil{}, hole{10}, uninitialized{14}, missing{18};
// Completed one- and two-element Lists are immutable. Allocate them in
// pages so a pair takes three words, including its collector metadata.
struct ShortList {
    V items[2];
    uint8_t size=0;
    bool marked=false;
};
static_assert(alignof(ShortList)>=4);
struct Object {
    Object* next;
    Tag tag;
    bool marked=false;
    bool needsSnapshot=false;
    int id=0, aux=0, at=0;
    Values v;
    string s;
    double d=0;
    Object(Object* link,Tag t,int a,Values data):next(link),tag(t),id(a),v(move(data)) {}
};
V& V::operator[](int i) const { return (*this)->v[i]; }
Tag V::type() const {
    if (!bits) return Nil;
    if (small()) return Integer;
    if (packed()) return List;
    if ((bits&3)==2) return bits<=6 ? Boolean : Marker;
    return (*this)->tag;
}
static string type(V v) { return types[v.type()]; }
static bool range(V v) { return v.type()==Bounded || v.type()==Open; }
static bool numeric(V v) { return v.type()==Integer || v.type()==Decimal; }
static bool iterable(V v) { return v.type()>=String && v.type()<=Lazy; }
static bool positional(V v) { return v.type()==List || range(v) || v.type()==Lazy; }
// Substrings retain their root and positions in its grapheme index.
static SV bytes(V v) {
    if (v->v.empty() || !v[0]) return v->s;
    V root=v[0];
    size_t begin=root[v->id+1].num();
    return SV(root->s).substr(begin,root[v->id+1+v->aux].num()-begin);
}
static string integer(V v) { return v.small()?to_string(v.num()):v->s; }
static int cmp(V a,V b) {
    if (a.small() && b.small()) return (a.num()>b.num())-(a.num()<b.num());
    if (a.type()==Integer && b.type()==Integer) return compareInt(integer(a),integer(b));
    if (a.type()==Decimal && b.type()==Decimal) return (a->d>b->d)-(a->d<b->d);
    if (a.type()==Decimal) return -cmp(b,a);
    if (b.type()==Decimal) {
        double d=b->d;
        int c=compareInt(integer(a),integral(std::trunc(d)));
        return c ? c : (d<std::trunc(d))-(d>std::trunc(d));
    }
    return (bytes(a)>bytes(b))-(bytes(a)<bytes(b));
}

struct Heap {
    Object* head=nullptr;
    static constexpr int pageSize=256;
    vector<std::unique_ptr<ShortList[]>> pages;
    ShortList* available=nullptr;
    void release(ShortList& slot) {
        slot.size=0;
        slot.items[0].bits=reinterpret_cast<intptr_t>(available);
        available=&slot;
    }
    V pack(const V* items,int count) {
        if (!available) {
            pages.push_back(std::make_unique<ShortList[]>(pageSize));
            for (int i=0;i<pageSize;++i) release(pages.back()[i]);
        }
        ShortList* slot=available;
        available=reinterpret_cast<ShortList*>(slot->items[0].bits);
        slot->size=count;
        std::copy_n(items,count,slot->items);
        debt+=sizeof(ShortList);
        return V{reinterpret_cast<intptr_t>(slot)+2};
    }
    V pair(V a,V b) {
        V items[]={a,b};
        return pack(items,2);
    }
    size_t debt=0;
    size_t threshold=128*1024;
    ~Heap() { while (head) { Object* old=head; head=head->next; delete old; } }
    V make(Tag t,int id=0,Values data={}) {
        head=new Object(head,t,id,move(data));
        debt+=sizeof(Object)+head->v.capacity()*sizeof(V);
        return V{reinterpret_cast<intptr_t>(head)};
    }
    void sweep(Values roots) {
        while (!roots.empty()) {
            V x=roots.back(); roots.pop_back();
            if (x.packed()) {
                auto* slot=x.pair();
                if (slot->marked) continue;
                slot->marked=true;
                for (int i=0;i<slot->size;++i) {
                    V item=slot->items[i];
                    if (item.pointer() || item.packed()) roots.push_back(item);
                }
                continue;
            }
            if (!x.pointer() || x->marked) continue;
            x->marked=true;
            if (x.type()==Buckets || (x.type()==Leaf && !x->aux)) continue;
            // Do not duplicate a large array of immediates on the mark stack.
            for (V child:x->v)
                if (child.pointer() || child.packed()) roots.push_back(child);
        }
        size_t live=0;
        for (auto& page:pages) {
            for (int i=0;i<pageSize;++i) {
                auto& slot=page[i];
                if (!slot.size) continue;
                if (!slot.marked) release(slot);
                else { slot.marked=false; live+=sizeof(ShortList); }
            }
        }
        Object** link=&head;
        while (*link) {
            Object* obj=*link;
            if (!obj->marked) { *link=obj->next; delete obj; }
            else {
                live+=sizeof(Object)+obj->v.capacity()*sizeof(V)+obj->s.capacity();
                obj->marked=false;
                link=&obj->next;
            }
        }
        threshold=std::max<size_t>(128*1024,live/2);
        debt=0;
    }
    V str(string s,Tag t=String) {
        V v=make(t); v->s=move(s); debt+=v->s.capacity(); return v;
    }
    int stringLength(V v) {
        if (v->v.empty()) {
            auto offsets=units(v->s);
            v->v.reserve(offsets.size()+1);
            debt+=sizeof(V)*(offsets.size()+1);
            v->v.push_back(nil);
            for (int offset:offsets) v->v.push_back(V::number(offset));
            v->aux=int(offsets.size())-1;
        }
        return v->aux;
    }
    V substring(V v,int start,int count) {
        if (!count) return str("");
        V view=make(String,v->id+start,{v[0]?v[0]:v});
        view->aux=count;
        return view;
    }
    V big(string s) {
        s=canonical(s);
        intptr_t n;
        auto r=std::from_chars(s.data(),s.data()+s.size(),n);
        if (r.ec==std::errc{} && V::number(n).num()==n) return V::number(n);
        return str(move(s),Integer);
    }
    V calc(char op,V a,V b) {
        if (a.small() && b.small()) {
            intptr_t x=a.num(),y=b.num(),z;
            bool overflow=false;
            switch(op) {
            case '+': z=x+y; break;
            case '-': z=x-y; break;
            case '*': overflow=__builtin_mul_overflow(x,y,&z); break;
            default:
                z=x/y;
                if ((x<0)!=(y<0) && x%y) --z;
                if (op=='%') z=x-z*y;
            }
            if (!overflow && V::number(z).num()==z) return V::number(z);
        }
        return big(wide(op,integer(a),integer(b)));
    }
    V decimal(double d) {
        V v=make(Decimal);
        v->d=d==0 ? 0 : d;
        return v;
    }
    V parseInt(SV s) {
        size_t start=s.size(),end=0;
        for (size_t i=0;i<s.size();) {
            auto at=i;
            if (!(prop(decode(s,i))&64)) { start=std::min(start,at); end=i; }
        }
        if (start>=end) return nil;
        SV number=s.substr(start,end-start);
        if (s[start]=='+' || s[start]=='-') ++start;
        if (start>=end) return nil;
        for (;start<end;++start) if (!digit(s[start])) return nil;
        return big(string(number));
    }
};

// Collections can share suffixes and prefixes. A List has a fixed visible
// extent into append-only storage. A fork from an old prefix copies its range.
static int length(V v) { return v.packed()?v.pair()->size:v->aux; }
static Values& data(V v) { return v[0]->v; }
// A flat store can be promoted to a persistent radix tree. Each level
// consumes five bits of a non-negative position, so depth is bounded.
static constexpr int pageBits=5, fanout=1<<pageBits, mask=fanout-1;
static V element(V v,int i) {
    if (v.packed()) return v.pair()->items[i];
    V node=v[0];
    i+=v->id;
    if (node->tag==Storage) return node[i];
    while (node->tag==Branch) node=node[(i>>node->id)&mask];
    return node[i&mask];
}
static int step(V v) { return v.type()==Dict ? 2 : 1; }
static Values visible(V v) {
    if (!length(v)) return {};
    if (v.packed()) return Values(v.pair()->items,v.pair()->items+length(v));
    if (v[0]->tag==Storage)
        return Values(data(v).begin()+v->id,data(v).begin()+v->id+length(v));
    Values out;
    out.reserve(length(v));
    for (int i=0;i<length(v);++i) out.push_back(element(v,i));
    return out;
}

// Structural hashing mirrors equality. Sets are independent of insertion
// order, Lists preserve positions, and Strings include only the visible bytes.
// The explicit work stack lets even deeply nested keys run on the device.
static uint32_t mix(uint32_t x) {
    x^=x>>16; x*=0x7feb352dU;
    x^=x>>15; x*=0x846ca68bU;
    return x^(x>>16);
}
static uint32_t keyHash(V x) {
    struct Level { V v; int i; uint32_t h; };
    vector<Level> stack;
    for (;;) {
        uint32_t h;
        if (x.type()==List || x.type()==Set) {
            h=uint32_t(x.type());
            if (length(x)) {
                stack.push_back({x,0,h});
                x=element(x,0);
                continue;
            }
        } else if (x.type()==String || (x.type()==Integer && !x.small())) {
            h=std::hash<SV>{}(x.type()==String?bytes(x):SV(x->s));
        } else {
            uint64_t bits=x.type()==Decimal?std::bit_cast<uint64_t>(x->d):uint64_t(x.bits);
            h=uint32_t(bits)^uint32_t(bits>>32);
        }
        for (;;) {
            h=mix(h);
            if (stack.empty()) return h;
            auto& level=stack.back();
            if (level.v.type()==Set) level.h+=h;
            else level.h=level.h*16777619U+h;
            if (++level.i<length(level.v)) {
                x=element(level.v,level.i);
                break;
            }
            h=level.h;
            stack.pop_back();
        }
    }
}
// A table contains absolute offsets into insertion order. An older prefix
// or a pulled suffix may share a table containing keys outside its view.
static V buckets(V v) { return v->v.size()>1?v[1]:nil; }
static size_t firstOffset(V v,V key) {
    return buckets(v)?keyHash(key)&(buckets(v)->v.size()-1):0;
}
static int nextOffset(V v,size_t& cursor) {
    V table=buckets(v);
    if (!table) {
        int i=int(cursor);
        cursor+=step(v);
        return i<length(v)?i:-1;
    }
    while (V offset=table[int(cursor++ & (table->v.size()-1))]) {
        int i=int(offset.num())-v->id;
        if (i>=0 && i<length(v)) return i;
    }
    return -1;
}
// A failed key comparison advances only the innermost membership
// search. Keeping that cursor here also bounds native stack use for
// arbitrarily nested sets of sets.
static bool equal(V a,V b) {
    if (a==b) return true;
    if (a.type()!=b.type() || (!a.pointer() && !a.packed())) return false;
    if (a.type()==String || a.type()==Decimal || a.type()==Integer) return !cmp(a,b);
    struct Compare { V x,y; int i=0,j=0; size_t cursor=0; bool searching=false; };
    vector<Compare> todo{{a,b}};
    bool ok=true;
    while (!todo.empty()) {
        auto& item=todo.back();
        V x=item.x,y=item.y;
        if (item.searching) {
            item.searching=false;
            if (!ok) ok=true;
            else {
                int i=item.i,j=item.j;
                item.cursor=0; item.i+=step(x);
                if (x.type()==Dict) todo.push_back({element(x,i+1),element(y,j+1)});
                continue;
            }
        }
        if (!ok || x==y) { todo.pop_back(); continue; }
        Tag t=x.type();
        if (t!=y.type()) ok=false;
        else if (t==String || t==Decimal || t==Integer) ok=!cmp(x,y);
        else if (range(x)) ok=x->id==y->id && !cmp(x[0],y[0]) && (!x[1] || !cmp(x[1],y[1]));
        else if (t==List || t==Set || t==Dict) {
            if (length(x)!=length(y)) ok=false;
            else if (item.i<length(x)) {
                if (t==List) {
                    int i=item.i++;
                    // The last child needs no return frame.
                    if (item.i==length(x)) todo.pop_back();
                    todo.push_back({element(x,i),element(y,i)});
                    continue;
                }
                if (!item.cursor) item.cursor=firstOffset(y,element(x,item.i));
                item.j=nextOffset(y,item.cursor);
                if (item.j>=0) {
                    item.searching=true;
                    todo.push_back({element(x,item.i),element(y,item.j)});
                    continue;
                }
                ok=false;
            }
        } else ok=false;
        todo.pop_back();
    }
    return ok;
}
static int findKey(V v,V key) {
    size_t cursor=firstOffset(v,key);
    for (int i;(i=nextOffset(v,cursor))>=0;)
        if (equal(element(v,i),key)) return i;
    return -1;
}
static bool truth(V v) {
    switch (v.type()) {
    case Nil: return false;
    case Boolean: return v==V::boolean(true);
    case Integer: return v!=V::number(0);
    case Decimal: return v->d!=0;
    case String: return !bytes(v).empty();
    case List: case Set: case Dict: return length(v)>0;
    default: return true;
    }
}
static string display(V v) {
    string out;
    vector<std::pair<V,int>> stack{{v,0}};
    while (!stack.empty()) {
        auto [x,i]=stack.back();
        stack.pop_back();
        Tag t=x.type();
        switch (t) {
        case Nil: out+="nil"; break;
        case Boolean: out+=truth(x)?"true":"false"; break;
        case Integer: out+=integer(x); break;
        case Decimal: out+=decimalText(x->d); break;
        case String: out+=quote(bytes(x),false); break;
        case List: case Set: case Dict:
            if (!i) out+=t==List?"[":t==Set?"#[":"#{";
            if (i==length(x)) { out+=t==Dict?"}":"]"; break; }
            if (i) out+=(t==Dict && i%2)?": ":", ";
            stack.emplace_back(x,i+1);
            stack.emplace_back(element(x,i),0);
            break;
        case Bounded: case Open:
            out+=integer(x[0])+(x->id?"..=":"..");
            if (x[1]) out+=integer(x[1]);
            break;
        case Function: out+="<Function>"; break;
        case Lazy: out+="<LazySequence>"; break;
        default: throw std::logic_error("private value escaped");
        }
    }
    return out;
}
static string text(V v) { return v.type()==String ? string(bytes(v)) : display(v); }
