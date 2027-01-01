void VM::stepCode(Frame& f) {
    if (f.pc==LoadModule) {
        state=f.saved;
        modules[f.i]=last;
        finish(last);
        return;
    }
    int n=f.pc;
    auto c=code[n];
    int at=c.at;
    auto sub=[&](int i){ return child(n,i); };
    switch(c.op) {
    case Literal: finish(literal(n)); return;
    case Hole: finish(hole); return;
    case Operator: finish(operators.at(c.arg)); return;
    case Lookup: finish(lookup(at,c.arg)[0]); return;
    case Lambda: {
        // A direct getter only needs the referenced cell. Keeping the cell
        // (rather than its value) preserves mutation and deferred lookup.
        V env=state.env, pending=state.pending;
        auto& body=code[sub(c.count-1)];
        if (c.count==1 && body.op==Lookup) {
            V cell=locate(env,body.arg);
            env=cell?bind(nil,cell):nil;
            if (cell) pending=nil;
        }
        finish(make(Function,n,{env,pending}));
        return;
    }
    case Import:
        if (modules[c.arg]!=missing) { finish(modules[c.arg]); return; }
        f.saved=state; f.pc=LoadModule; f.i=c.arg;
        state={}; state.env=standardEnv;
        eval(files[c.arg].root);
        return;
    case Block:
        if (!f.phase) {
            f.saved=state; f.phase=1;
            state.pending=prepare(n);
            last=nil;
        }
        while (f.i<c.count && code[sub(f.i)].op==Section) ++f.i;
        if (f.i==c.count) {
            V env=state.env;
            state=f.saved;
            if (f.j) state.env=env;
            finish(last);
            return;
        }
        {
            int pc=sub(f.i++);
            V cell;
            while (state.pending && state.pending->at==pc) {
                cell=state.pending[0]; state.pending=state.pending[1];
            }
            eval(pc,f.tail && f.i==c.count);
            stack.back().w=cell;
        }
        return;
    case Declare:
        if (!f.phase) {
            int target=candidate(n);
            if (target<0) {
                int key=code[child(sub(1))].arg;
                V b=locate(state.env,key);
                if (!b || b!=locate(standardEnv,key)) {
                    if (f.w) f.w[0]=missing;
                    target=0;
                }
            }
            if (target) {
                int name=code[sub(0)].arg;
                V cell=f.w?f.w:reserve(name,c.arg,uninitialized);
                V ref=bind(state.env,cell);
                V fn=make(Function,std::abs(target),{ref,state.pending});
                fn->aux=name;
                if (target<0) fn=memoize(fn);
                cell[0]=fn;
                state.env=ref;
                finish(fn);
                return;
            }
            f.phase=1;
            eval(sub(1));
        } else if (f.phase==1) {
            f.x=last;
            f.phase=2;
            bindPattern(sub(0),last,0,nil,c.arg);
        } else finish(f.x);
        return;
    case Assign:
        if (!f.phase) {
            f.x=lookup(at,c.arg,true);
            f.phase=1;
            eval(sub(0));
        } else { write(f.x,last); finish(last); }
        return;
    case Return: case Break:
        if (!f.phase) { f.phase=1; eval(sub(0),c.op==Return); }
        else transfer(c.op==Break,at);
        return;
    case Unary:
        if (!f.phase) { f.phase=1; eval(sub(0)); }
        else if (names[c.arg]=="!") finish(V::boolean(!truth(last)));
        else if (last.type()==Integer) finish(calc('-',V::number(0),last));
        else if (last.type()==Decimal) finish(decimal(-last->d));
        else if (state.context) contract(at,"Type");
        else fail(at,"Type","Cannot use `-` on "+type(last)+".");
        return;
    case Binary: {
        SV op=names[c.arg];
        if (!f.phase) { f.phase=1; eval(sub(0)); return; }
        if (f.phase==1) {
            f.x=last;
            if (op=="??" && last) { finish(last); return; }
            if ((op=="&&" && !truth(last)) || (op=="||" && truth(last))) {
                finish(V::boolean(truth(last))); return;
            }
            if (!sub(1)) { finish(binary(at,op,last,missing)); return; }
            if (token(at)=="`") f.y=lookup(at+1,c.arg)[0];
            f.phase=2;
            eval(sub(1),op=="??" && f.tail);
        } else if (f.phase==3 || op=="??") finish(last);
        else if (op=="||" || op=="&&") finish(V::boolean(truth(last)));
        else if (op=="|>") { f.phase=3; call(last,{f.x},at,f.tail); }
        else if (token(at)=="`") { f.phase=3; call(f.y,{f.x,last},at,f.tail); }
        else finish(binary(at,op,f.x,last));
        return;
    }
    case Index:
        if (!f.phase) { f.phase=1; eval(sub(0)); }
        else if (f.phase==1) { f.x=last; f.phase=2; eval(sub(1)); }
        else if (f.phase==2) {
            f.y=last;
            if (f.x.type()!=Lazy || last.type()!=Integer) { finish(index(at,f.x,last)); return; }
            f.phase=3; pull(f.x,at);
        } else {
            bool neg=cmp(f.y,V::number(0))<0;
            if (!last) { finish(neg?index(at,collection(List,move(f.args)),f.y):nil); return; }
            if (neg) f.args.push_back(element(last,0));
            else if (equal(f.y,V::number(f.i++))) { finish(element(last,0)); return; }
            f.x=element(last,1);
            pull(f.x,at);
        }
        return;
    case If:
        if (!f.phase) { f.phase=1; eval(sub(0)); return; }
        if (f.phase==1) {
            f.saved=state;
            if (sub(3) && last) { f.phase=2; bindPattern(sub(3),last,1); return; }
            matched=truth(last);
        }
        if (f.phase==3) { state=f.saved; finish(last); return; }
        if (!matched) state=f.saved;
        f.phase=3;
        eval(sub(matched?1:2),f.tail);
        return;
    case Match:
        if (!f.phase) { f.phase=1; eval(sub(0)); return; }
        if (f.phase==1) {
            f.x=last;
            f.y=make(Probe,0,{last,nil,nil});
            f.saved=state;
            f.i=0;
        }
        if (f.phase==4) { state=f.saved; finish(last); return; }
        if ((f.phase==2 && matched) || (f.phase==3 && truth(last))) {
            int arm=sub(f.i);
            if (f.phase==2 && child(arm,1)) { f.phase=3; eval(child(arm,1)); }
            else { f.phase=4; eval(child(arm,2),f.tail); }
            return;
        }
        state=f.saved;
        if (++f.i==c.count) { finish(nil); return; }
        f.phase=2;
        bindPattern(child(sub(f.i)),f.x,2,f.y);
        return;
    case Collection: case Call: {
        bool invoking=c.op==Call;
        bool list=!invoking && c.arg==List;
        auto anchor=[&] { auto& item=code[sub(f.i-1)]; return item.start ? item.start : item.at; };
        auto append=[&](V value) {
            if (invoking || list) f.args.push_back(value);
            else {
                if (c.arg==Set) hashable(value,anchor());
                insert(f.x,value);
            }
        };
        if (f.phase==5) { finish(last); return; }
        if (!f.phase && !invoking && !list) f.x=collection(Tag(c.arg));
        if (f.phase==1) {
            if (invoking && f.i==1) f.x=last;
            else if (c.arg==Dict) {
                if (f.i&1) { hashable(last,anchor()); f.y=last; }
                else insert(f.x,f.y,last);
            } else append(last);
        } else if (f.phase==2 || f.phase==3) {
            if (f.phase==2 || last) {
                if (f.phase==2) f.y=last;
                else { append(element(last,0)); f.y=element(last,1); }
                f.phase=3;
                pull(f.y,code[sub(f.i-1)].at);
                return;
            }
        }
        if (f.i==c.count) {
            if (invoking) { f.phase=5; call(f.x,move(f.args),at,f.tail); }
            else if (list && !f.args.empty() && f.args.size()<=2) finish(pack(f.args.data(),int(f.args.size())));
            else if (list) finish(collection(List,move(f.args)));
            else finish(f.x);
            return;
        }
        int node=sub(f.i++);
        f.phase=code[node].op==Spread?2:1;
        eval(f.phase==2?child(node):node);
        return;
    }
    default: throw std::logic_error("unexpected compiler instruction");
    }
}
