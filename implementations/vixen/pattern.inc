// A step returns nil for End or [item, continuation]. For a lazy source the
// continuation closes over the next state, never over a live iterator.
void VM::pullStep(Frame& f) {
    V x=f.x;
    if (x.type()==Lazy) {
        if (x->id==1) {
            if (f.phase) { finish(last); return; }
            if (x->aux<length(x[0])) {
                V tail=make(Lazy,1,x->v);
                tail->aux=x->aux+1;
                finish(pair(element(x[0],x->aux),tail));
            } else if (x[1]) { f.phase=1; pull(x[1],f.at); }
            else finish(nil);
        } else if (!f.phase) {
            f.saved=state;
            state.context=x[2];
            state.site=f.at;
            f.phase=1;
            call(x[1],{x[0]},f.at);
        } else {
            state=f.saved;
            if (!last) { finish(nil); return; }
            if (last.type()!=List || length(last)!=2) contract(f.at,"Pattern",x[2]);
            V tail=make(Lazy,0,{element(last,1),x[1],x[2]});
            finish(pair(element(last,0),tail));
        }
        return;
    }
    V head,tail;
    if (range(x)) {
        if (x.type()==Bounded && !x->id && equal(x[0],x[1])) { finish(nil); return; }
        head=x[0];
        if (x[1] && equal(head,x[1])) tail=make(Bounded,0,{head,head});
        else {
            V next=calc(x[1] && cmp(head,x[1])>0?'-':'+',head,V::number(1));
            tail=make(x.type(),x->id,{next,x[1]});
        }
    } else if (x.type()==String) {
        if (bytes(x).empty()) { finish(nil); return; }
        int n=stringLength(x);
        head=substring(x,0,1);
        tail=substring(x,1,n-1);
    } else if (iterable(x)) {
        if (!length(x)) { finish(nil); return; }
        head=x.type()==Dict ? pair(element(x,0),element(x,1)) : element(x,0);
        tail=slice(x,step(x),length(x)-step(x));
    } else fail(f.at,"Type","Cannot spread "+type(x)+".");
    finish(pair(head,tail));
}

// Probe paths are shared among successive match arms. Each node stores
// [unobserved tail, seen items, child paths]. A captured replay copies only
// the already observed prefix of the remainder.
void VM::patternStep(Frame& f) {
    int n=f.i, at=f.at, mode=f.j; // 0 mandatory, 1 if-let, 2 match
    auto c=code[n];
    V x=f.x;
    auto done=[&](bool ok){ matched=ok; stack.pop_back(); };
    auto mismatch=[&](Tag expected,bool tag) {
        if (mode) { done(false); return; }
        if (state.context) contract(at,tag?"Type":"Pattern");
        bool specific=range(x) && (expected==Bounded || expected==Open);
        auto label=[&](Tag t)->string {
            return specific?(t==Bounded?"a bounded range":"an open range"):types[t];
        };
        fail(at,tag?"Type":"Pattern","Expected "+label(expected)+", but got "+label(x.type())+".");
    };
    if (c.op==Wild) { done(true); return; }
    if (c.op==Lookup) { state.env=bind(state.env,c.arg,x,f.tail); done(true); return; }
    if (c.op==TagCheck) {
        if (x.type()!=c.arg) mismatch(Tag(c.arg),true);
        else { f.i=child(n); f.at=code[f.i].at; }
        return;
    }
    if (c.op==Literal) { done(equal(x,literal(n))); return; }
    if (c.op==Interval) {
        if (x.type()!=Integer) { done(false); return; }
        V a=literal(child(n)),b=literal(child(n,1));
        int d=b && cmp(a,b)>0?-1:1;
        done(cmp(x,a)*d>=0 && (!b || cmp(x,b)*d<c.arg));
        return;
    }
    if (f.phase==1) {
        if (!matched) { done(false); return; }
        f.phase=0;
    }
    if (c.arg==Dict) {
        if (x.type()!=Dict) { mismatch(Dict,false); return; }
        if (f.k==c.count) { done(true); return; }
        int field=child(n,f.k++);
        if (code[field].op==Rest) {
            V rest=collection(Dict);
            for (int i=0;i<length(x);i+=2) {
                V key=element(x,i);
                bool found=false;
                for (int j=0;j<f.k-1;++j) {
                    if (key.type()==String && bytes(key)==names[code[child(n,j)].arg]) { found=true; break; }
                }
                if (!found) insert(rest,key,element(x,i+1));
            }
            f.phase=1;
            bindPattern(child(field),rest,mode,nil,f.tail);
        } else {
            int i=findKey(x,str(names[code[field].arg]));
            if (i<0 && mode==2) { done(false); return; }
            V item=i<0?nil:element(x,i+1);
            V path;
            if (f.y && i>=0) {
                if (!f.y[2]) f.y[2]=make(Storage);
                Values& children=f.y[2]->v;
                if (i>=int(children.size())) children.resize(i+1);
                if (!children[i]) children[i]=make(Probe,0,{item,nil,nil});
                path=children[i];
            }
            f.phase=1;
            bindPattern(child(field),item,mode,path,f.tail);
        }
        return;
    }
    if (!positional(x)) { mismatch(List,false); return; }
    if (!f.w) {
        // Binding flat list positions has no suspension points.
        if (x.type()==List && mode!=2) {
            bool simple=true;
            for (int i=0;i<c.count;++i) {
                auto op=code[child(n,i)].op;
                if (op!=Lookup && op!=Wild) { simple=false; break; }
            }
            if (simple) {
                for (int i=0;i<c.count;++i) {
                    auto& pat=code[child(n,i)];
                    if (pat.op!=Wild)
                        state.env=bind(state.env,pat.arg,i<length(x)?element(x,i):nil,f.tail);
                }
                done(true); return;
            }
        }
        int rest=-1;
        for (int i=0;i<c.count;++i) if (code[child(n,i)].op==Rest) rest=i;
        f.w=V::number(rest);
        if (mode==2 && x.type()==List && (rest<0 ? length(x)!=c.count : length(x)<c.count-1)) {
            done(false); return;
        }
        if (!f.y) f.y=make(Probe,0,{x,nil,nil});
        if (!f.y[1]) f.y[1]=make(Storage);
        if (!f.y[2]) f.y[2]=make(Storage);
    }
    int rest=int(f.w.num());
    V path=f.y;
    auto& seen=path[1]->v;
    if (f.phase==2) {
        if (!last) path->id=1;
        else { seen.push_back(element(last,0)); path[0]=element(last,1); }
        f.phase=0;
    }
    int i=f.k;
    int count=x.type()==List?length(x):int(seen.size());
    bool suffix=rest>=0 && rest+1<c.count;
    if (i==c.count && (rest>=0 || mode!=2 || x.type()==List)) { done(true); return; }
    bool fill=i==rest && suffix;
    if (x.type()!=List && !path->id && (fill || (i!=rest && i>=count && (rest<0 || i<rest)))) {
        f.phase=2;
        pull(path[0],at);
        return;
    }
    if (i==c.count) { done(i==count); return; }
    int pat=child(n,i);
    int offset=i;
    V value,sub;
    if (i==rest) {
        pat=child(pat);
        if (code[pat].op!=Wild) {
            int end=std::max(i,count-(c.count-i-1));
            if (x.type()==List) value=slice(x,std::min(i,count),end-i);
            else if (suffix) {
                value=i>=end?collection(List):collection(List,Values(seen.begin()+i,seen.begin()+end));
            } else if (range(x)) {
                value=x;
                for (int k=0;k<std::min(i,count);++k) {
                    V a=value[0],b=value[1];
                    if (b && equal(a,b)) value=make(Bounded,0,{a,b});
                    else value=make(value.type(),value->id,{calc(b && cmp(a,b)>0?'-':'+',a,V::number(1)),b});
                }
            } else if (i>=count && !path->id && i>0) value=path[0];
            else {
                auto begin=seen.begin()+std::min(i,count);
                V prefix=collection(List,Values(begin,seen.end()));
                value=make(Lazy,1,{prefix,path->id?nil:path[0]});
            }
        }
    } else {
        if (rest>=0 && i>rest) offset=count-(c.count-i);
        if (offset<0 || offset>=count || (i>rest && rest>=0 && offset<rest)) {
            if (mode==2) { done(false); return; }
        } else {
            value=x.type()==List?element(x,offset):seen[offset];
            if (mode==2) {
                auto& children=path[2]->v;
                if (offset>=int(children.size())) children.resize(offset+1);
                if (!children[offset]) children[offset]=make(Probe,0,{value,nil,nil});
                sub=children[offset];
            }
        }
    }
    ++f.k; f.phase=1;
    bindPattern(pat,value,mode,sub,f.tail);
}
