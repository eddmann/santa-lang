// Large integers use signed, canonical decimal strings. Small arithmetic
// stays unboxed. The wide path also handles mixed-tag order without a
// lossy conversion of the integer to binary64.
static string canonical(SV s, bool negative=false) {
    if (!s.empty() && (s.front()=='-' || s.front()=='+')) {
        negative ^= s.front()=='-';
        s.remove_prefix(1);
    }
    while (s.size() && s.front()=='0') s.remove_prefix(1);
    if (!s.size()) return "0";
    return (negative ? "-" : "") + string(s);
}

static int compareInt(SV a, SV b) {
    bool m = a[0]=='-', n = b[0]=='-';
    if (m!=n) return m ? -1 : 1;
    int cmp = a.size()!=b.size() ? (a.size()<b.size() ? -1 : 1) : a==b ? 0 : a<b ? -1 : 1;
    return m ? -cmp : cmp;
}

static string addMagnitude(SV a, SV b, int sign=1) {
    string s(std::max(a.size(),b.size())+1,'0');
    int carry=0;
    for (size_t i=0; i<s.size(); ++i) {
        if (i<a.size()) carry += a[a.size()-i-1]-'0';
        if (i<b.size()) carry += sign*(b[b.size()-i-1]-'0');
        s[s.size()-i-1] += (carry+10)%10;
        carry = carry<0 ? -1 : carry/10;
    }
    return canonical(s);
}

static string wide(char op, SV a, SV b) {
    bool m = a[0]=='-', n = b[0]=='-';
    if (m) a.remove_prefix(1);
    if (n) b.remove_prefix(1);
    if (op=='+' || op=='-') {
        n ^= op=='-';
        if (m==n) return canonical(addMagnitude(a,b),m);
        if (compareInt(a,b)<0) return canonical(addMagnitude(b,a,-1),n);
        return canonical(addMagnitude(a,b,-1),m);
    }
    if (op=='*') {
        string out(a.size()+b.size(),'0');
        for (int i=int(a.size())-1; i>=0; --i) {
            int carry=0;
            for (int j=int(b.size())-1; j>=0; --j) {
                carry += (a[i]-'0')*(b[j]-'0')+out[i+j+1]-'0';
                out[i+j+1]='0'+carry%10;
                carry/=10;
            }
            out[i]+=carry;
        }
        return canonical(out,m!=n);
    }
    string q, r="0";
    for (char c:a) {
        r = canonical(r+c);
        char d = '0';
        while (compareInt(r,b)>=0) { r=addMagnitude(r,b,-1); ++d; }
        q+=d;
    }
    if (m!=n && r!="0") { q=addMagnitude(q,"1"); r=addMagnitude(b,r,-1); }
    return op=='/' ? canonical(q,m!=n) : canonical(r,n);
}

static string integral(double value) {
    char out[330];
    auto r = std::to_chars(out,out+sizeof(out),value,std::chars_format::fixed,0);
    return canonical(SV(out,r.ptr));
}
static string decimalText(double value) {
    if (value==0) return "0.0";
    char out[64];
    auto r=std::to_chars(out,out+sizeof(out),std::abs(value),std::chars_format::scientific);
    string s(out,r.ptr);
    auto e=s.find('e');
    int point=std::atoi(s.c_str()+e+1)+1;
    s.resize(e);
    if (s.size()>1) s.erase(1,1);
    if (point<=0) s="0."+string(-point,'0')+s;
    else if (point>=int(s.size())) s+=string(point-s.size(),'0')+".0";
    else s.insert(point,".");
    return value<0 ? "-"+s : s;
}
