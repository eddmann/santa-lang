struct Shape { int min,max; };
static constexpr int unlimited=0x7fffffff;
static Shape shape(const Program& p,V fn) {
    int occupied=0,holes=-1;
    while (fn->id<0 && fn->id!=Primitive && fn->id!=Service) {
        if (fn->id==Partial) {
            int open=int(std::count(fn->v.begin()+1,fn->v.end(),hole));
            occupied+=int(fn->v.size())-1-open;
            if (holes<0) holes=open;
        }
        fn=fn[0];
    }
    int n=2;
    bool rest=false;
    if (fn->id==Service) {
        n=fn->at;
        rest=n==-1;
        if (rest) n=0;
    } else if (fn->id>0) {
        n=p.code[fn->id].count-1;
        rest=n && p.code[p.child(fn->id,n-1)].op==Rest;
        if (rest) --n;
    }
    return {holes>=0?holes:n,rest?unlimited:n-occupied};
}

void VM::call(V fn,Values args,int at,bool tail) {
    int src=site(at);
    if (tail) {
        int j=int(stack.size())-1;
        while (j>=0 && stack[j].pc!=Apply && stack[j].pc!=LoadModule) --j;
        if (j>=0 && stack[j].pc==Apply) {
            while (int(stack.size())>j+1) pop();
            auto& frame=stack.back();
            frame.phase=0;
            frame.at=src;
            frame.x=fn;
            frame.y=frame.z=frame.w=nil;
            frame.args=move(args);
            return;
        }
    }
    Frame& f=push(Apply,src);
    f.x=fn; f.saved=state;
    f.args=move(args);
}
void VM::complete(Frame& f,V value) {
    for (int i=int(f.caches.size());i>0;i-=2) {
        V memo=f.caches[i-2];
        if (recording && memo->needsSnapshot) {
            memoWrites.emplace_back(memo,memo->v.size()==1?0:length(memo[1]));
            memo->needsSnapshot=false;
        }
        if (memo->v.size()==1) memo->v.push_back(collection(Dict));
        // A recursive invocation may have completed the same key first.
        V key=f.caches[i-1];
        if (findKey(memo[1],key)<0) appendEntry(memo[1],key,value);
    }
    state=f.saved;
    finish(value);
}
void VM::transfer(bool brk,int at) {
    int j=int(stack.size())-1;
    while (j>=0 && stack[j].pc!=LoadModule &&
           (stack[j].pc!=Apply || (brk && !stack[j].handler))) --j;
    if (j<0 || stack[j].pc!=Apply)
        fail(at,"Control",brk?"`break` has nothing to stop.":"`return` has no function to leave.");
    while (int(stack.size())>j+1) pop();
    auto& f=stack.back();
    if (brk) f.caches.resize(f.checkpoint);
    complete(f,last);
}
void VM::apply(Frame& f) {
    V fn=f.x;
    int at=f.at;
    if (f.phase==3) { complete(f,last); return; }
    if (f.phase==4) {
        f.phase=0; f.x=fn[1]; f.args={last};
        return;
    }
    if (f.phase==2) {
        auto n=fn->id;
        int count=code[n].count-1;
        while (f.i<count) {
            int i=f.i++;
            int arg=child(n,i);
            V val;
            if (code[arg].op==Rest) {
                val=collection(List,Values(f.args.begin()+i,f.args.end()));
                arg=child(arg);
            } else val=f.args[i];
            if (code[arg].op==Lookup) state.env=bind(state.env,code[arg].arg,val);
            else if (code[arg].op!=Wild) { bindPattern(arg,val); return; }
        }
        f.phase=3; f.args.clear();
        eval(child(n,count),true);
        return;
    }
    if (fn.type()!=Function) fail(at,"Type","Cannot call "+type(fn)+".");
    auto [least,most]=shape(*this,fn);
    int supplied=int(f.args.size());
    if (supplied>most) {
        string label=fn->aux?"`"+names[fn->aux]+"`":"This function";
        string count=most==0?"no arguments":most==1?"1 argument":to_string(most)+" arguments";
        fail(state.context?state.context->at:at,"Arity",label+" takes "+count+", but got "+to_string(supplied)+".");
    }
    auto supply=[&] {
        Values slots(fn->v.begin()+1,fn->v.end());
        auto x=f.args.begin();
        for (V& v:slots) if (v==hole && x!=f.args.end()) v=*x++;
        slots.insert(slots.end(),x,f.args.end());
        f.args=move(slots);
        f.x=fn[0];
    };
    // Reassemble actuals before attributing a public contract failure.
    // A public partial such as list = into([]) has its own outer boundary.
    if (fn->id==Partial && fn->s!="public") { supply(); return; }
    while (int(f.args.size())<least) f.args.push_back(hole);
    if (std::find(f.args.begin(),f.args.end(),hole)!=f.args.end()) {
        f.args.insert(f.args.begin(),fn);
        V part=make(Function,Partial,move(f.args));
        part->aux=fn->aux;
        complete(f,part);
        return;
    }
    if (!state.context && fn->aux && (fn->id==Service || fn->id==Primitive ||
        (fn->id>0 && !tokens[code[fn->id].at].file) || fn->s=="public")) {
        auto ctx=make(Context,fn->aux);
        ctx->at=at;
        for (V v:f.args) ctx->v.push_back(V::number(v.type()));
        state.context=ctx;
    }
    if (fn->id==Partial) { supply(); return; }
    if (!opt.override_library && opt.library.empty() && fn->s=="public" && fn->id>0) {
        const auto& name=names[fn->aux];
        if (name=="uncons") {
            V input=f.args[0];
            if (!iterable(input)) contract(at,"Type");
            f.phase=3;
            pull(input,at);
            return;
        }
        if (name=="assoc" && f.args[0].small() && f.args[2].type()==List) {
            V xs=f.args[2];
            intptr_t i=f.args[0].num();
            if (i<0) i+=length(xs);
            if (i>=0 && i<length(xs)) {
                complete(f,assocList(xs,int(i),f.args[1]));
                return;
            }
        }
        // A speculative union followed by a push forks the same prefix twice.
        // Membership only needs a validated lookup, including for nil values.
        if (name=="includes?" && (f.args[0].type()==Set || f.args[0].type()==Dict)) {
            hashable(f.args[1],at);
            complete(f,V::boolean(findKey(f.args[0],f.args[1])>=0));
            return;
        }
        if (name=="size") {
            V input=f.args[0];
            if (input.type()==String) { complete(f,V::number(stringLength(input))); return; }
            if (input.type()==List || input.type()==Set || input.type()==Dict) {
                complete(f,V::number(length(input)/step(input)));
                return;
            }
            if (input.type()==Bounded) { complete(f,rangeCount(input)); return; }
        }
    }
    if (fn->id==Primitive) {
        auto op=names[fn->aux];
        if (state.context && names[state.context->id]!=op) state.context=nil;
        complete(f,binary(at,op,f.args[0],f.args[1]));
    } else if (fn->id==Compose) {
        f.phase=4;
        call(fn[0],move(f.args),at);
    } else if (fn->id==Memo) {
        V key=!f.args.empty() && f.args.size()<=2?
            pack(f.args.data(),int(f.args.size())):collection(List,f.args);
        hashable(key,at);
        if (fn->v.size()>1) {
            int i=findKey(fn[1],key);
            if (i>=0) { complete(f,element(fn[1],i+1)); return; }
        }
        f.caches.push_back(fn);
        f.caches.push_back(key);
        f.x=fn[0];
    } else if (fn->id==Service) {
        state.site=at;
        service(f);
    } else {
        bool lib=tokens[code[fn->id].at].file==0;
        if (!lib) {
            if (!f.user) {
#ifdef ESP_PLATFORM
                constexpr int maxDepth=256;
#else
                constexpr int maxDepth=2048;
#endif
                if (userDepth>=maxDepth) fail(at,"Resource","Call nesting limit exceeded.");
                ++userDepth;
                f.caller=at;
            }
            f.user=fn->aux?fn->aux:-1;
            state.context=nil;
        }
        state.site=lib?at:0;
        state.env=fn[0];
        state.forward=state.pending=fn[1];
        f.phase=2; f.i=0;
    }
}

void VM::service(Frame& f) {
    auto& a=f.args;
    auto& name=names[f.x->aux];
    int at=f.at;
    auto done=[&](V v){ complete(f,v); };
    auto require=[&](bool cond) { if (!cond) contract(at,"Type"); };
    if (name=="puts") {
        string msg;
        for (size_t i=0;i<a.size();++i) { if (i) msg+=" "; msg+=text(a[i]); }
        if (!a.empty()) console(msg);
        done(nil);
        return;
    }
    V x=a[0];
    if (name=="int") {
        switch (x.type()) {
        case Integer: done(x); break;
        case Boolean: done(V::number(truth(x))); break;
        case Decimal: done(big(integral(std::round(x->d)))); break;
        case String: done(parseInt(bytes(x))); break;
        default: contract(at,"Type");
        }
    } else if (name=="memoize") {
        require(x.type()==Function);
        done(memoize(x));
    } else if (name=="breakable") {
        require(x.type()==Function);
        f.handler=true;
        f.checkpoint=int(f.caches.size());
        f.x=x; a.clear();
        if (state.context && names[state.context->id]=="breakable") state.context=nil;
    } else if (name=="require") {
        require(x.type()==Boolean && a[1].type()==String);
        SV errors[]={"Type","Arity","Pattern","Domain","Empty","Hash","Numeric","ZeroDivision","Regex"};
        string code(bytes(a[1]));
        if (std::find(std::begin(errors),std::end(errors),code)==std::end(errors)) contract(at,"Domain");
        if (!truth(x)) {
            if (state.context && names[state.context->id]=="require") fail(at,code,"A `require` check failed.");
            contract(at,code);
        }
        done(nil);
    } else if (name=="unfold") {
        require(a[1].type()==Function);
        done(make(Lazy,0,{x,a[1],state.context}));
    } else if (name=="read") {
        require(x.type()==String);
        string result;
        if (opt.read && opt.read(string(bytes(x)),result) && valid(result)) done(str(move(result)));
        else done(nil);
    } else {
        require(x.type()==String);
        const string s(bytes(x));
        if (name=="upper" || name=="lower") done(str(convertCase(s,name=="upper")));
        else if (name=="md5") done(str(md5(s)));
        else {
            require(a[1].type()==String);
            const string subject(bytes(a[1]));
            Values out;
            if (name=="split") {
                if (s.empty()) {
                    auto b=units(subject);
                    for (size_t i=1;i<b.size();++i) out.push_back(str(subject.substr(b[i-1],b[i]-b[i-1])));
                } else {
                    size_t i=0;
                    for (;;) {
                        size_t j=subject.find(s,i);
                        out.push_back(str(subject.substr(i,j-i)));
                        if (j==string::npos) break;
                        i=j+s.size();
                    }
                }
            } else {
                try { out=regex(*this,s,subject,name=="regex_match_all"); }
                catch (const InvalidRegex&) { contract(at,"Regex"); }
            }
            done(collection(List,move(out)));
        }
    }
}
