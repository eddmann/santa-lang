static bool accepts(SV expected,Tag t) {
    if (expected=="Value") return true;
    if (expected=="Iterable") return t>=String && t<=Lazy;
    if (expected=="Sequence") return t>=String && t<=Lazy && t!=Dict;
    if (expected=="Range") return t==Bounded || t==Open;
    if (expected=="Number") return t==Integer || t==Decimal;
    if (expected=="Lazy") return t==Lazy;
    return expected==tags[t];
}

static string expectedType(SV expected,Tag t) {
    string out;
    size_t start=0;
    for (;;) {
        auto end=expected.find('|',start);
        auto part=expected.substr(start,end-start);
        if (accepts(part,t)) return {};
        string term;
        if (part=="Number") term="a number";
        else if (part=="Iterable") term="a collection or sequence";
        else if (part=="Sequence") term="a sequence";
        else if (part=="Range") term="a range";
        else if (part=="Lazy") term="a lazy sequence";
        else for (int i=0;i<=Function;++i) if (part==tags[i]) term=types[i];
        if (start) {
            out+=end==SV::npos?" or ":", ";
            term=term.substr(term.find(' ')+1);
        }
        out+=term;
        if (end==SV::npos) break;
        start=end+1;
    }
    return out;
}

[[noreturn]] void VM::contract(int at,string code,V ctx) {
    if (!ctx) ctx=state.context;
    string name=ctx?names[ctx->id]:"require";
    if (ctx) at=ctx->at;
    string n="`"+name+"`";
    if (code=="Type") {
        for (auto& row:contracts) if (row.name==name) {
            int i=0;
            for (V tag:ctx->v) {
                if (i>=4 || !row.types[i]) break;
                SV expected=row.types[i];
                if (expected.starts_with("..")) expected.remove_prefix(2);
                else ++i;
                Tag actual=Tag(tag.num());
                auto label=expectedType(expected,actual);
                if (!label.empty()) fail(at,code,n+" needs "+label+", but got "+types[actual]+".");
            }
        }
        fail(at,code,n+" got a value of the wrong type.");
    }
    if (code=="Pattern") fail(at,code,n+" got a value of the wrong shape.");
    if (code=="Domain") fail(at,code,n+" got a value out of range.");
    if (code=="Empty") fail(at,code,n+" needs at least one item.");
    if (code=="Regex") fail(at,code,n+" got an invalid pattern.");
    if (code=="Numeric") fail(at,code,"This number is out of range.");
    if (code=="ZeroDivision") fail(at,code,"Cannot divide by zero.");
    fail(at,code,"A `require` check failed.");
}

static int distance(SV a,SV b) {
    vector<int> d(b.size()+1);
    for (size_t i=0;i<=b.size();++i) d[i]=int(i);
    for (auto x:a) {
        int prev=d[0]++;
        for (size_t j=0;j<b.size();++j) {
            int v=d[j+1];
            d[j+1]=std::min({prev+(x!=b[j]),v+1,d[j]+1});
            prev=v;
        }
    }
    return d.back();
}
V VM::lookup(int at,int name,bool assign) {
    V c=locate(state.env,name);
    if (!c) c=locate(state.forward,name);
    if (!c || c[0]==missing) {
        auto& word=names[name];
        int best=word.size()<3 ? 1 : word.size()<5 ? 2 : 3;
        string suggestion;
        auto consider=[&](SV s) {
            if (s==word || s.size()+2<word.size() || word.size()+2<s.size()) return;
            int d=distance(word,s);
            if (d<best) { best=d; suggestion=s; }
        };
        for (int id:files[tokens[at].file].names) consider(names[id]);
        for (auto& row:contracts) consider(row.name);
        string msg="Unknown name `"+word+"`.";
        if (!suggestion.empty()) msg+=" Did you mean `"+suggestion+"`?";
        fail(at,"Name",msg);
    }
    if (c[0]==uninitialized) fail(at,"Name","`"+names[name]+"` has no value yet.");
    if (assign && !c->aux) fail(at,"Immutable","Cannot change `"+names[name]+"`. Declare it with `let mut` to allow that.");
    return c;
}
