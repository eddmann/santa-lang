V VM::binary(int at,SV op,V a,V b) {
    if (op=="==" || op=="!=") return V::boolean(equal(a,b)==(op=="=="));
    if (op==".." || op=="..=") return compareRange(at,a,b,op=="..=");
    if (op==">>" && a.type()==Function && b.type()==Function) return make(Function,Compose,{a,b});
    bool numbers=numeric(a) && numeric(b);
    if (op=="<" || op=="<=" || op==">" || op==">=") {
        if (numbers || (a.type()==String && b.type()==String)) {
            int c=cmp(a,b);
            return V::boolean(op=="<"?c<0:op=="<="?c<=0:op==">"?c>0:c>=0);
        }
    } else if (numbers && (op!="%" || (a.type()==Integer && b.type()==Integer))) {
        if ((op=="/" || op=="%") && !truth(b)) contract(at,"ZeroDivision");
        if (a.type()==Integer && b.type()==Integer) return calc(op[0],a,b);
        auto toDouble=[&](V x) {
            double d=x.type()==Decimal ? x->d : x.small()?double(x.num()):std::strtod(x->s.c_str(),nullptr);
            if (!std::isfinite(d)) contract(at,"Numeric");
            return d;
        };
        double x=toDouble(a),y=toDouble(b);
        double z=op=="+"?x+y:op=="-"?x-y:op=="*"?x*y:x/y;
        if (!std::isfinite(z)) contract(at,"Numeric");
        return decimal(z);
    } else if (op=="+" && a.type()==String) return str(string(bytes(a))+text(b));
    else if (op=="+" && a.type()==List && b.type()==List) {
        int n=length(a),m=length(b);
        if (!n) return b;
        if (!m) return a;
        if (n>0x7fffffff-m) fail(at,"Resource","Collection size limit exceeded.");
        if (!a.packed() && a[0]->tag!=Storage && m<=fanout && a->id<=0x7fffffff-n-m) {
            V v=view(a,0,n);
            for (int i=0;i<m;++i) append(v,element(b,i));
            return v;
        }
        V v;
        if (!a.packed() && a[0]->tag==Storage && a->id+n==int(data(a).size()) &&
            n>=a->id && (b.packed() || a[0]!=b[0])) v=view(a,0,n);
        else v=collection(List,visible(a));
        if (b.packed() || b[0]->tag==Storage) {
            auto it=b.packed()?b.pair()->items:data(b).data()+b->id;
            data(v).insert(data(v).end(),it,it+m);
        } else for (int i=0;i<m;++i) data(v).push_back(element(b,i));
        v->aux+=m;
        debt+=m*sizeof(V);
        return v;
    } else if (op=="+" && a.type()==b.type() && (a.type()==Set || a.type()==Dict)) {
        return merge(a,b);
    } else if (op=="-" && a.type()==Set && b.type()==Set) {
        if (length(a) && length(b)==1) {
            int i=findKey(a,element(b,0));
            if (i<0) return a;
            if (!i || i==length(a)-1) return slice(a,!i,length(a)-1);
        }
        Values out;
        for (int i=0;i<length(a);++i) if (findKey(b,element(a,i))<0) out.push_back(element(a,i));
        return collection(Set,move(out));
    } else if (op=="*" && b.type()==Integer && (a.type()==List || a.type()==String)) {
        if (cmp(b,V::number(0))<0) fail(at,"Domain","`*` got a value out of range.");
        if (!truth(a)) return a;
        size_t width=a.type()==String?bytes(a).size():length(a);
        if (!b.small() || size_t(b.num())>size_t(0x7fffffff)/width) fail(at,"Resource","Collection size limit exceeded.");
        if (a.type()==String) {
            string s;
            s.reserve(b.num()*width);
            for (intptr_t i=0;i<b.num();++i) s+=bytes(a);
            return str(move(s));
        }
        if (width==1 && b.num()>=128) return repeated(element(a,0),int(b.num()));
        Values out;
        out.reserve(width*b.num());
        auto items=visible(a);
        for (intptr_t i=0;i<b.num();++i) out.insert(out.end(),items.begin(),items.end());
        return collection(List,move(out));
    }
    if (state.context && !isOp(names[state.context->id])) contract(at,"Type");
    fail(at,"Type","Cannot use `"+string(op)+"` on "+type(a)+" and "+type(b)+".");
}

V VM::index(int at,V a,V b) {
    Tag t=a.type();
    if (t==Set || t==Dict) {
        hashable(b,at);
        int i=findKey(a,b);
        return i<0?nil:t==Set?b:element(a,i+1);
    }
    if (range(a) && b.type()==Integer) {
        V i=b;
        if (a.type()==Bounded) {
            V n=rangeCount(a);
            if (cmp(i,V::number(0))<0) i=calc('+',n,i);
            if (cmp(i,n)>=0 || cmp(i,V::number(0))<0) return nil;
        }
        if (cmp(i,V::number(0))<0) fail(at,"Resource","An open range has no final position.");
        return calc(a[1] && cmp(a[0],a[1])>0?'-':'+',a[0],i);
    }
    if ((t==String || t==List) && (b.type()==Integer || range(b))) {
        int n=t==String?stringLength(a):length(a);
        auto normalize=[&](V x,bool inclusive=false) {
            if (cmp(x,V::number(0))<0) x=calc('+',x,V::number(n));
            if (inclusive) x=calc('+',x,V::number(1));
            return cmp(x,V::number(0))<0?-1:cmp(x,V::number(n))>=0?n:int(x.num());
        };
        int lo,hi;
        if (range(b)) {
            lo=std::max(0,normalize(b[0]));
            hi=std::max(lo,b[1]?normalize(b[1],b->id):n);
        } else {
            lo=normalize(b);
            if (lo<0 || lo>=n) return nil;
            if (t==List) return element(a,lo);
            hi=lo+1;
        }
        if (t==List) return slice(a,lo,hi-lo);
        return substring(a,lo,hi-lo);
    }
    if (state.context) contract(at,"Type");
    fail(at,"Type","Cannot look up "+type(b)+" in "+type(a)+".");
}
