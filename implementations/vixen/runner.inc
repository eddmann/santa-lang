static string normalized(SV parent,SV relative) {
    string path=string(parent.substr(0,parent.rfind('/')+1))+string(relative);
    vector<string> parts;
    for (size_t i=0;i<path.size();) {
        auto end=path.find('/',i);
        string part=path.substr(i,end-i);
        if (part==".." && !parts.empty() && parts.back()!="..") parts.pop_back();
        else if (!part.empty() && part!=".") parts.push_back(part);
        if (end==string::npos) break;
        i=end+1;
    }
    string result;
    for (auto& part:parts) { if (result.size()) result+="/"; result+=part; }
    return result;
}
struct Sections {
    int body=0, input=0, declaration=0;
    int parts[2]={};
    bool slow=false;
};
static const string labels[]={"part_one","part_two"};
static string boolean(bool b) { return b?"true":"false"; }
struct Position {
    int line=1,column=1,begin=0;
    string file;
    string json() const {
        return "\"line\":"+to_string(line)+",\"column\":"+to_string(column)+(file.empty()?"":",\"file\":"+quote(file));
    }
    string text() const {
        return "line "+to_string(line)+", column "+to_string(column);
    }
};
struct Runner : VM {
    using VM::VM;
    using Clock=std::chrono::steady_clock;
#ifdef ESP_PLATFORM
    Clock::time_point start=Clock::now();
#else
    Clock::time_point start=opt.cli_start;
#endif
    string events;
    Sections program;
    vector<Sections> tests;
    std::map<string,int> loaded;
    string ms(Clock::time_point from) {
        return to_string(std::chrono::duration_cast<std::chrono::milliseconds>(Clock::now()-from).count());
    }
    void line(const string& s) { if (opt.progress) opt.progress(s); }
    void print(const string& s) { if (opt.text) opt.text(s,false); }
    static string patch(string path,string value,string op="replace") {
        return "{\"op\":\""+op+"\",\"path\":"+quote(path)+",\"value\":"+value+"}";
    }
    void console(const string& s) override {
        string event="{\"message\":"+quote(s)+",\"timestamp_ms\":"+ms(start)+"}";
        if (!events.empty()) events+=",";
        events+=event;
        print(s);
        line("["+patch("/console/-",event,"add")+"]");
    }
    Position position(int at) const {
        auto t=tokens[at];
        const auto& file=files[t.file];
        Position p;
        if (t.file>1) p.file=file.file;
        SV s=file.text;
        for (size_t i=0;i<size_t(t.begin);) {
            int c=decode(s,i);
            if (c<0) break;
            if (c=='\r' || c=='\n') {
                if (c=='\r' && i<s.size() && s[i]=='\n') ++i;
                ++p.line; p.column=1; p.begin=int(i);
            } else ++p.column;
        }
        return p;
    }
    string error(const Fault& e) {
        auto pos=position(e.at);
        string detail="\"code\":"+quote(e.code)+",\"message\":"+quote(e.message)+
            ",\"location\":{"+pos.json()+"},\"stack\":[";
        vector<std::pair<string,int>> frames;
        if (!staticPhase) {
            int origin=e.at;
            for (size_t i=stack.size();i-->0;) if (auto f=&stack[i]; f->user) {
                if (frames.size()<1024) frames.emplace_back(f->user<0?"<lambda>":names[f->user],origin);
                origin=f->caller;
            }
            frames.emplace_back("<top-level>",origin);
        }
        string trace;
        for (size_t i=0;i<frames.size();++i) {
            auto& [name,at]=frames[i];
            auto p=position(at);
            if (i) detail+=",";
            detail+="{\"function\":"+quote(name)+","+p.json()+"}";
            if (frames.size()>1) trace+="\n  in "+name+", "+(p.file.empty()?"":p.file+", ")+p.text();
        }
        detail+="]";
        if (opt.text) {
            string file=pos.file.empty()?opt.display_name:pos.file;
            string msg=e.code+" error "+(file.empty()?"at ":"in "+file+", ")+pos.text()+"\n\n";
            if (e.message!="The program is not valid UTF-8.") {
                auto& src=files[tokens[e.at].file].text;
                string row=src.substr(pos.begin,src.find_first_of("\r\n",pos.begin)-pos.begin);
                std::replace(row.begin(),row.end(),'\t',' ');
                string prefix="  "+to_string(pos.line)+" | ";
                SV value=token(e.at);
                size_t width=0;
                for (size_t i=0;i<value.size() && value[i]!='\r' && value[i]!='\n';) {
                    if (decode(value,i)<0) break;
                    ++width;
                }
                msg+=prefix+row+"\n"+string(prefix.size()+pos.column-1,' ')+string(width?width:1,'^')+"\n";
            }
            opt.text(msg+e.message+trace,true);
        }
        if (!staticPhase)
            line("["+patch("/status","\"error\"")+","+patch("/error","{"+detail+"}","add")+"]");
        return "{\"type\":\"error\","+detail+"}";
    }
    void validate(int file,Compiler& compiler) {
        if (compiler.sections.empty()) return;
        std::set<int> allowed;
        Fault first{0,"Section",""};
        auto issue=[&](int node,string msg) {
            int at=code[node].at;
            if (!first.at || first.at>at) first={at,"Section",move(msg)};
        };
        auto scan=[&](Sections& section,bool test) {
            int body=section.body;
            for (int i=0;i<code[body].count;++i) {
                int node=child(body,i);
                if (code[node].op!=Section) continue;
                auto& label=names[code[node].arg];
                int attr=child(node,1);
                bool fixture=label=="test" && !test;
                if (!fixture && label!="input" && label!="part_one" && label!="part_two") continue;
                allowed.insert(node);
                if (attr && (!fixture || names[attr]!="slow"))
                    issue(node,"Only `test` can be marked, and only as `@slow`.");
                if (fixture) {
                    if (!child(node,2)) issue(node,"`test` needs a block in braces.");
                    else {
                        Sections s; s.declaration=node; s.body=child(node); s.slow=attr;
                        tests.push_back(s);
                    }
                } else {
                    int& previous=label=="input"?section.input:section.parts[label=="part_two"];
                    if (previous) issue(node,"`"+label+"` appears twice.");
                    else previous=node;
                    if (test && label!="input" && !program.parts[label=="part_two"])
                        issue(node,"There is no `"+label+"` to test.");
                }
            }
            if (test && !section.parts[0] && !section.parts[1])
                issue(section.declaration,"This test has nothing to check.");
        };
        if (file==1 && !opt.core) {
            scan(program,false);
            for (auto& test:tests) scan(test,true);
        }
        for (int n:compiler.sections) if (!allowed.count(n))
            issue(n,"`"+names[code[n].arg]+"` cannot go here.");
        if (first.at) throw first;
    }
    int link(string file,string src,int depth=0) {
        int id=int(files.size());
        if (id) loaded[file]=id;
        files.push_back({file,move(src),{},{}});
        Compiler c(*this,id);
        int root=c.compile();
        if (id==1) program.body=root;
        validate(id,c);
        for (int n:files[id].imports) {
            string name=names[code[n].arg];
            int at=code[n].at;
            string path(token(at+1));
            auto reject=[&]() { fail(at,"Import","Cannot import "+path+"."); };
            if (!opt.load || opt.filename.empty() || (!name.starts_with("./") && !name.starts_with("../")) ||
                !name.ends_with(".santa") || name.find('\\')!=string::npos || name.find('\0')!=string::npos) reject();
            string key=normalized(file,name);
            auto it=loaded.find(key);
            if (it!=loaded.end()) {
                if (files[it->second].active) fail(at,"Import","Importing "+path+" leads back to itself.");
                code[n].arg=it->second;
            } else {
                string target;
                if (!opt.load(key,target)) reject();
#ifdef ESP_PLATFORM
                constexpr int maxImports=24;
#else
                constexpr int maxImports=256;
#endif
                if (depth>=maxImports) fail(at,"Resource","Module nesting limit exceeded.");
                int index=link(key,move(target),depth+1);
                code[n].arg=index;
            }
        }
        files[id].active=false;
        return id;
    }
    void bootstrap() {
        constants.resize(code.size());
        modules.resize(files.size(),missing);
        Scope base;
        for (auto op:ops) {
            int id=intern(op);
            auto v=make(Function,Primitive); v->aux=id;
            operators.emplace(id,v);
        }
        auto service=[&](SV name,int arity) {
            int id=intern(name);
            auto fn=make(Function,Service);
            fn->at=arity; fn->aux=id;
            base.env=bind(base.env,id,fn);
        };
        for (auto name:{"int","memoize","breakable","upper","lower","md5"}) service(name,1);
        for (auto name:{"unfold","require","split","regex_match","regex_match_all"}) service(name,2);
        standardEnv=base.env;
        execute(files[0].root,base,true);
        standardEnv=base.env;
        for (V entry=base.env;entry;entry=entry[1]) {
            V fn=entry[0][0];
            if (fn.type()==Function && fn->id!=Service) {
                fn->aux=entry->id;
                fn->s="public";
            }
        }
        if (opt.external) { service("puts",-1); service("read",1); }
        hostEnv=base.env;
    }
    int run(SV src,string& json) {
        try {
            link("standard.santa",string(opt.override_library || !opt.library.empty()?opt.library:SV(standard)));
            link(opt.filename,string(src));
            bootstrap();
            staticPhase=false;
            return launch(json);
        } catch (const Fault& e) {
            json=error(e);
            return 2;
        }
    }
    int launch(string& json);
};

int Runner::launch(string& json) {
    bool solution=program.parts[0] || program.parts[1];
    string kind=opt.test?"test":solution?"solution":"script";
    int passed=0,failed=0,skipped=0;
    string result,records;
    auto summary=[&]() {
        return ",\"summary\":{\"total\":"+to_string(tests.size())+",\"passed\":"+to_string(passed)+
            ",\"failed\":"+to_string(failed)+",\"skipped\":"+to_string(skipped)+"}";
    };
    auto header=[&](int i,bool slow) {
        return "{\"index\":"+to_string(i+1)+",\"slow\":"+boolean(slow)+",\"status\":";
    };
    auto status=[&](string path,string next) { return patch(path+"/status",quote(next)); };
    if (opt.progress) {
        string pending="{\"type\":"+quote(kind)+",\"status\":\"pending\",\"console\":[]";
        if (opt.test) {
            pending+=summary()+",\"success\":null,\"tests\":[";
            int i=0;
            for (auto& t:tests) {
                if (i) pending+=",";
                pending+=header(i++,t.slow)+"\"pending\"";
                if (!t.slow || opt.slow)
                    for (int k=0;k<2;++k) if (t.parts[k]) pending+=",\""+labels[k]+"\":null";
                pending+="}";
            }
            pending+="]";
        } else if (solution) {
            for (int k=0;k<2;++k) if (program.parts[k])
                pending+=",\""+labels[k]+"\":{\"status\":\"pending\",\"value\":null,\"duration_ms\":null}";
        } else pending+=",\"value\":null,\"duration_ms\":null";
        line(pending+"}");
        line("["+status("","running")+"]");
    }
    auto setup=[&](Sections& section,Scope& pub,Scope& local) {
        pub={}; pub.env=hostEnv;
        std::fill(modules.begin(),modules.end(),missing);
        keep.clear();
        V ordinary=execute(program.body,pub,true);
        if (!opt.test && !solution) return ordinary;
        local=pub;
        keep.push_back(pub.env);
        if (opt.test) execute(section.body,local,true);
        keep.push_back(local.env);
        if (section.input) {
            Scope scope=local;
            V input=execute(child(section.input),scope);
            int key=intern("input");
            local.env=bind(local.env,key,input);
            pub.env=bind(pub.env,key,input);
        }
        keep.push_back(pub.env);
        keep.push_back(local.env);
        keep.insert(keep.end(),modules.begin(),modules.end());
        return nil;
    };
    auto branch=[&](int section,Scope scope) {
        Values saved=modules;
        recording=true;
        V answer=execute(child(section),scope);
        rollback();
        modules=move(saved);
        return answer;
    };
    Scope pub,local;
    string terminal;
    if (opt.test) {
        for (int i=0;i<int(tests.size());++i) {
            auto& test=tests[i];
            string path="/tests/"+to_string(i);
            string number=to_string(i+1);
            if (i) records+=",";
            records+=header(i,test.slow);
            if (test.slow && !opt.slow) {
                records+="\"skipped\"}";
                print("Test "+number+" skip");
                line("["+status(path,"skipped")+","+patch("/summary/skipped",to_string(++skipped))+"]");
                continue;
            }
            line("["+status(path,"running")+"]");
            setup(test,pub,local);
            records+="\"complete\"";
            bool ok=true;
            string changes,mismatches;
            for (int k=0;k<2;++k) if (test.parts[k]) {
                V expected=branch(test.parts[k],local);
                keep.push_back(expected);
                V actual=branch(program.parts[k],pub);
                bool pass=equal(expected,actual);
                ok &= pass;
                string exp=display(expected),got=display(actual);
                if (!pass) mismatches+="\n  "+labels[k]+" expected "+exp+", actual "+got;
                string assertion="{\"passed\":"+boolean(pass)+",\"expected\":"+quote(exp)+",\"actual\":"+quote(got)+"}";
                changes+=patch(path+"/"+labels[k],assertion)+",";
                records+=",\""+labels[k]+"\":"+assertion;
                keep.pop_back();
            }
            records+="}";
            print("Test "+number+(ok?" pass":" fail")+mismatches);
            string count=ok?patch("/summary/passed",to_string(++passed)):patch("/summary/failed",to_string(++failed));
            line("["+changes+status(path,"complete")+","+count+"]");
        }
        print("Total "+to_string(tests.size())+", passed "+to_string(passed)+", failed "+to_string(failed)+", skipped "+to_string(skipped));
        result=summary()+",\"success\":"+boolean(!failed)+",\"tests\":["+records+"]";
        terminal=patch("/success",boolean(!failed))+",";
    } else {
        auto begin=Clock::now();
        V script=setup(program,pub,local);
        if (!solution) {
            auto elapsed=ms(begin);
            string value=display(script);
            print(value);
            result=",\"value\":"+quote(value)+",\"duration_ms\":"+elapsed;
            terminal=patch("/value",quote(value))+","+patch("/duration_ms",elapsed)+",";
        } else for (int k=0;k<2;++k) if (program.parts[k]) {
            string path="/"+labels[k];
            line("["+status(path,"running")+"]");
            begin=Clock::now();
            V actual=branch(program.parts[k],pub);
            auto elapsed=ms(begin);
            string value=display(actual);
            print(labels[k]+" "+value);
            result+=",\""+labels[k]+"\":{\"status\":\"complete\",\"value\":"+quote(value)+",\"duration_ms\":"+elapsed+"}";
            line("["+status(path,"complete")+","+patch(path+"/value",quote(value))+","+patch(path+"/duration_ms",elapsed)+"]");
        }
    }
    line("["+terminal+status("","complete")+"]");
    json="{\"type\":"+quote(kind)+",\"status\":\"complete\""+result+",\"console\":["+events+"]}";
    return failed?3:0;
}
