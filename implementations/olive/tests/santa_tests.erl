-module(santa_tests).
-include_lib("eunit/include/eunit.hrl").

value(S) ->
    {ok,V}=santa:eval(unicode:characters_to_binary(S)),
    santa:display(V).

compile_test_() ->
    {timeout,120,fun disassemble/0}.

disassemble() ->
    {ok,B}=santa:compile(<<"let mul=|x| |y| x*y; mul(6)(7)">>,core),
    {beam_file,santa_program,_,_,_,Functions}=beam_disasm:file(B),
    Ops=lists:append([Code||{function,_,_,_,Code}<-Functions]),
    ?assert(lists:any(fun(I)->is_tuple(I) andalso element(1,I)=:=make_fun3 end,Ops)),
    ?assert(lists:any(fun(I)->is_tuple(I) andalso
                         lists:member({extfunc,santa_value,op,4},tuple_to_list(I)) end,Ops)).

syntax_test() ->
    ?assertMatch({error,#{code:='Syntax',location:=#{line:=2,column:=2}}},
                 santa:eval(<<"3\r\n ",255>>)),
    ?assertMatch({error,#{code:='Syntax'}},santa:eval(<<"if false { let [a,a] = [] }">>)),
    ?assertMatch({error,#{code:='Section'}},santa:eval(<<"1/0; part_two: 1">>)),
    ?assertEqual(<<"[-2, #[3]]">>,value("let a={1\n-2}; [a,#[1+\n2]]")).

brackets_test() ->
    ?assertEqual(<<"[1, nil, #[1], #[], #[#[1], 2], 0]">>,
                 value("let x=1; [{x},{},#[x],#[],#[#[x],..[2,2],],-(#[] |> size)]")),
    ?assertEqual(<<"[#[-1], -2]">>,value("[#[1\n-2],{1\n-2}]")),
    [?assertEqual({S,{'Syntax',1,C}},{S,at(S)}) || {S,C} <- [
        {<<"{1, 2}">>,3},{<<"{..[1]}">>,2},{<<"# [1]">>,1},{<<"let #[x] = 1">>,5}]].

binding_errors_test() ->
    ?assertMatch({error,#{code:='Type',location:=#{column:=6}}},
                 santa:eval(<<"let [Integer(x)] = []">>)),
    ?assertMatch({error,#{code:='Pattern',location:=#{column:=11}}},
                 santa:eval(<<"let List([#{x}]) = [false]">>)),
    ?assertEqual(<<"7">>,value("if let [Integer(x)] = [false] { x } else { 7 }")),
    ?assertMatch({error,#{code:='Type'}},
                 santa:eval(<<"let f = |Integer(x), y| x; f(false)(1)">>)),
    ?assertMatch({error,#{code:='Type'}},
                 santa:eval(<<"if let [x] = unfold(0, |_| 1 + []) { 1 } else { 2 }">>)).

%% Position of a static or runtime error.
at(S) ->
    {error,#{code:=Code,location:=#{line:=L,column:=C}}}=santa:eval(S),{Code,L,C}.

earliest_syntax_test() ->
    [?assertEqual({S,{'Syntax',1,C}},{S,at(S)}) || {S,C} <- [
        {<<"let [a,a,1] = 2">>,8},
        {<<"let #{..d,x<=} = #{}">>,11},
        {<<"let #{a: b, a: c, 1} = 3">>,13},
        {<<"let [..a, ..b, 1] = 3">>,11},
        {<<"|a, ..b, c, 1| 3">>,10},
        {<<"|a, [b, a], 1| 3">>,9},
        {<<"\"a\\">>,3}]].

operator_site_test() ->
    ?assertEqual({'Type',1,2},at(<<"(+)([1], 3)">>)),
    ?assertEqual({'Type',1,3},at(<<"((+))([1], 3)">>)),
    ?assertEqual({'Type',1,1},at(<<"(+)(1, 2)(3)">>)).

shadowed_memoize_name_test() ->
    Name=fun(S) ->
        {error,#{stack:=[#{function:=F}|_]}}=santa:eval(S),F
    end,
    ?assertEqual(<<"<lambda>">>,Name(<<"let memoize=|f| f; let m=memoize(|n| 1/n); m(0)">>)),
    ?assertEqual(<<"m">>,Name(<<"let m=memoize(|n| 1/n); m(0)">>)).

%% A trial parse at each brace or negated group must not repeat the trials
%% nested in it. Two passes per level would need 2^60 steps here.
nested_trials_test_() ->
    {timeout,60,fun() ->
        N=60,
        Blocks=iolist_to_binary([lists:duplicate(N,"{ let a = "),"1",lists:duplicate(N,"; a }")]),
        ?assertMatch([_],santa_parse:program(<<"let r = ",Blocks/binary>>)),
        Groups=iolist_to_binary([lists:duplicate(N,"-("),"1",lists:duplicate(N,")")]),
        ?assertMatch([_],santa_parse:program(Groups))
    end}.

%% Native code and the Santa definitions blame the same call and argument.
messages_test() ->
    {ok,Library}=file:read_file("../../stdlib/standard.santa"),
    Reference=santa_compile:load(santa_fixture_library,Library,library),
    [begin
        M=santa_compile:load(santa_test_program,unicode:characters_to_binary(S),core),
        {Run,[],[]}=M:plan(),
        santa_rt:init(Lib,true),
        Error=try Run() catch throw:{language,E} -> santa_message:complete(E,santa_message:sources(M)) end,
        ?assertEqual({S,unicode:characters_to_binary(Text)},{S,maps:get(message,Error)})
    end || {S,Text} <- [
        {"let xs=map(lines,1..); xs[0]","`map` got a value of the wrong type."},
        {"[1] |> map(|x| lines(x))","`lines` needs a String, but got an Integer."},
        {"let all=list(_); all(nil)","`list` needs a collection or sequence, but got nil."},
        {"let all=list(_); all(1,2)","`list` takes 1 argument, but got 2."},
        {"first(5)","`first` needs a sequence, but got an Integer."},
        {"zip([1],[2],nil)","`zip` needs a sequence, but got nil."},
        {"map(require(false),[\"Domain\"])","`map` got a value out of range."},
        {"iterate(_+nil,1) |> take(2)","Cannot use `+` on an Integer and nil."},
        {"[1] |> fold(\"a\",-)","Cannot use `-` on a String and an Integer."},
        {"5[0]","Cannot look up an Integer in an Integer."},
        {"[..5]","Cannot spread an Integer."},
        {"let UnboundedRange(r)=1..2","Expected an open range, but got a bounded range."},
        {"let m=memoize(|x| x); m(1,2)","`m` takes 1 argument, but got 2."},
        {"read(1)","`read` needs a String, but got an Integer."},
        {"putz(1)","Unknown name `putz`. Did you mean `puts`?"},
        {"let f=|| x; let y=[f()]; let x=1","Unknown name `x`."}],
        Lib <- [santa_standard,Reference]],
    [?assertMatch({S,{error,#{message:=Text}}},{S,santa:eval(unicode:characters_to_binary(S))}) || {S,Text} <- [
        {"\"a\n\" 1_0",<<"Did not expect `1_0` here.">>},
        {"let \"é\\\"\nb\"=1",<<"Did not expect `\"é\\\"` here."/utf8>>},
        {"totl; let total=1",<<"Unknown name `totl`. Did you mean `total`?">>},
        {"import \"./a.santa\"",<<"Cannot import \"./a.santa\".">>}]].

section_order_test() ->
    Section=fun(S) ->
        {error,#{code:='Section',location:=#{column:=C}}}=santa:compile(S,runner),C
    end,
    ?assertEqual(14,Section(<<"part_one: 1; test: { input: 1; input: 2 }">>)),
    ?assertEqual(14,Section(<<"part_one: 1; test: { foo: 1 }">>)),
    ?assertEqual(22,Section(<<"part_one: 1; test: { part_two: 1; part_two: 2 }">>)),
    ?assertEqual(1,Section(<<"test: {}; part_one: 1; part_one: 2">>)),
    ?assertEqual(39,Section(<<"import \"./absent.santa\"; part_one: 1; part_one: 2">>)).

signed_zero_test() ->
    ?assertEqual(<<"true">>,value("match 0.0 { -0.0 { true } _ { false } }")).

closures_test() ->
    ?assertEqual(<<"[7, 5]">>,value("let f = || { let h=|| g(); let g=|| 7; h() }; "
                                   "let g=|| 5; [f(),g()]")),
    ?assertEqual(<<"[1, 2, 1]">>,value("let make=|| { let mut n=0; || { n=n+1 } }; "
                                      "let x=make(); [x(),x(),make()()]")),
    ?assertEqual(<<"10">>,value("let f = _ |> filter(_ > 0) |> map(_ * 2) |> sum; f([-1,2,3])")).

tail_test_() ->
    {timeout,120,fun()->
        ?assertEqual(<<"42">>,value("let go=|n,a| if n==0 { a() } else { other(n-1)(|| 42) }; "
                                    "let other=|n,f| go(n,f); go(100000,|| 0)"))
    end}.

probe_test() ->
    ?assertEqual(<<"[3, [2, 3, 4], 4]">>,value(
        "let mut n=0; let xs=map(|x| { n=n+1; x },1..); "
        "match xs { [a,b] { false } [a,..t] { [n,take(3,t),n] } }")),
    ?assertEqual(<<"42">>,value("breakable(|| first(map(|x| { break 42 },1..)))")).

uncons_test_() ->
    {timeout,30,fun() ->
        Size=case os:getenv("SANTA_OLIVE_FAST") of "off" -> "20"; _ -> "20000" end,
        ?assertEqual(iolist_to_binary(["[99, [1, []], [1, 2], ",Size,", ",Size,"]"]),value(
            "let step=uncons; let uncons=|_| 99;"
            "let walk=|n,xs| if let [_,tail]=step(xs) { walk(n+1,tail) } else { n };"
            "[uncons([1]),step([1]),take(2,seq([1,2])),"
            "walk(0,set(0.."++Size++")),walk(0,dict(zip(0.."++Size++",0..)))]"))
    end}.

text_tails_test_() ->
    {timeout,30,fun() ->
        ?assertEqual(<<"[100000, \"\", \"\", \"é\"]"/utf8>>,value(
            "let walk=|n,s| if s { walk(n+1,s[1..]) } else { n };"
            "[walk(0,\"a\"*100000),\"a\"[1..],\"a\"[9..],\"\r\né\"[1..]]"))
    end}.

lazy_diagnostics_test_() ->
    {timeout,120,fun lazy_diagnostics/0}.

lazy_diagnostics() ->
    {ok,Source}=file:read_file("../../stdlib/standard.santa"),
    Reference=santa_compile:load(santa_fixture_library,Source,library),
    Cases=[{<<"size(list(a))">>,21},
           {<<"size(list(filter(|x| true, a)))">>,21},
           {<<"[uncons(a)]">>,17},
           {<<"[a[0]]">>,18},
           {<<"{ let [x] = a; x }">>,22}],
    lists:foreach(fun({Consumer,Column}) ->
        Program= <<"let make = |n| map(|x| 1 / x, n)\nlet a = make(0..)\n"
                   "let force = || ",Consumer/binary,"\nforce()">>,
        M=santa_compile:load(santa_test_program,Program,core),
        {Run,[],[]}=M:plan(),
        lists:foreach(fun(Lib) ->
            santa_rt:init(Lib,false),
            ?assertThrow({language,#{code:='ZeroDivision',
                stack:=[#{function:= <<"<lambda>">>,line:=1,column:=26},
                        #{function:= <<"force">>,line:=3,column:=Column},
                        #{function:= <<"<top-level>">>,line:=4,column:=1}]}},Run())
        end,[santa_standard,Reference])
    end,Cases),
    Delayed= <<"let make = |n| flat_map(|x| 1, n)\nlet a = make(0..)\n"
               "let force = || size(list(a))\nforce()">>,
    Module=santa_compile:load(santa_test_program,Delayed,core),
    {Force,[],[]}=Module:plan(),
    lists:foreach(fun(Lib) ->
        santa_rt:init(Lib,false),
        ?assertThrow({language,#{code:='Type',location:=#{line:=1,column:=16}}},Force())
    end,[santa_standard,Reference]).

unicode_test() ->
    ?assertEqual(<<"[1, 1, 1]">>,value(
        "[size(\"e\x{301}\"),size(\"\x{1f1e8}\x{1f1e6}\"),"
        "size(\"\x{915}\x{94d}\x{915}\")]")),
    ?assertEqual(<<"[\"b\", nil]">>,value("regex_match(\"((a)?b)+\",\"abb\")")),
    ?assertEqual(<<"[[\"b\"], [\"\"], []]">>,value(
        "[regex_match(\"b|x\",\"ab\"),regex_match(\"x*\",\"a\"),regex_match(\"x\",\"a\")]")),
    ?assertEqual(<<"[\"\", \"\", \"\"]">>,value("regex_match_all(\"\",\"e\x{301}\")")).

sequence_test() ->
    ?assertEqual(<<"true">>,value(
        "(\"e\x{301}\x{1f1e8}\x{1f1e6}\" |> join(\"-\")) == \"e\x{301}-\x{1f1e8}\x{1f1e6}\"")),
    ?assertEqual(<<"[[3, 1], [2]]">>,value("#[3, 1, 3, 2] |> chunk(2)")),
    ?assertMatch({error,#{code:='Domain'}},santa:eval(<<"chunk(0,#[])">>)),
    ?assertMatch({error,#{code:='Type'}},santa:eval(<<"chunk(0,#{})">>)),
    ?assertMatch({error,#{code:='Type'}},santa:eval(<<"join(\"-\",#{})">>)).

imports_test() ->
    Root=filename:join(os:getenv("TMPDIR","_build"),
        "olive-imports-"++binary_to_list(binary:encode_hex(crypto:strong_rand_bytes(12)))),
    Entry=filename:join(Root,"main.santa"),
    Counter=filename:join(Root,"counter.santa"),
    Lib=filename:join(Root,"lib/nested.santa"),
    ok=filelib:ensure_dir(Lib),
    try
        ok=file:write_file(Counter,<<"let mut n=0; || { n=n+1 }">>),
        ok=file:write_file(Lib,<<"import \"../counter.santa\"">>),
        Src= <<"let f = || import \"./lib/nested.santa\"; "
               "let first = f()(); part_one: [f()==import \"./x/../counter.santa\",f()()]; "
               "part_two: f()(); test: {part_one: [true,2]; part_two: 2}; "
               "test: {part_two: 2}">>,
        M=santa_compile:load(santa_test_program,{file,Entry,Src},runner),
        ok=file:del_dir_r(Root),
        put(santa_start,erlang:monotonic_time(millisecond)),
        ?assertMatch(#{success:=true},santa_runner:run(M,#{output=>json,test=>true}))
    after file:del_dir_r(Root) end.

%% An error in a module names its file and keeps the function that holds the
%% import, followed by the callers.
module_sites_test() ->
    Files=#{"lib/calls.santa"=> <<"let g = |y|\n  y / 0\ng(3)\n">>,
            "lib/top.santa"=> <<"1\n1/0\n">>,
            "lib/return.santa"=> <<"1\nreturn 4\n">>,
            "lib/fun.santa"=> <<"let k = |x| [x] |> map(|y| y + nil)\nk\n">>,
            "lib/syntax.santa"=> <<"1 +\n">>,
            "lib/bytes.santa"=> <<"\"a\n",255,"\"">>,
            "lib/up.santa"=> <<"import \"../other/section.santa\"">>,
            "other/section.santa"=> <<"part_one: 1">>},
    with_files(Files,fun(Root) ->
        Entry=filename:join(Root,"main.santa"),
        Fail=fun(Source) ->
            case santa_compile_error(Entry,Source) of
                {static,Error} -> Error;
                {module,M} ->
                    put(santa_start,erlang:monotonic_time(millisecond)),
                    santa_runner:run(M,#{output=>json})
            end
        end,
        At=fun(#{line:=L,column:=C}=X) -> {maps:get(file,X,entry),L,C} end,
        Frames=fun(#{location:=Loc,stack:=Stack}) ->
            {At(Loc),[{F,At(S)} || #{function:=F}=S <- Stack]}
        end,
        Import=fun(File) -> Frames(Fail(<<"let f = |x| 1 + import \"./",File/binary,"\"\nf(1)">>)) end,
        Calls= <<"lib/calls.santa">>,Top= <<"lib/top.santa">>,Return= <<"lib/return.santa">>,
        ?assertEqual({{Calls,2,5},[{<<"g">>,{Calls,2,5}},{<<"f">>,{Calls,3,1}},
                                   {<<"<top-level>">>,{entry,2,1}}]},Import(Calls)),
        ?assertEqual({{Top,2,2},[{<<"f">>,{Top,2,2}},{<<"<top-level>">>,{entry,2,1}}]},Import(Top)),
        ?assertMatch({{Return,2,1},[{<<"f">>,_},_]},Import(Return)),
        Fun= <<"lib/fun.santa">>,
        ?assertEqual({{Fun,1,30},[{<<"<lambda>">>,{Fun,1,30}},{<<"k">>,{Fun,1,17}},
                                  {<<"<top-level>">>,{entry,1,26}}]},
                     Frames(Fail(<<"import \"./lib/fun.santa\" |> |k| k(1)">>))),
        [?assertEqual({{File,L,C},[]},Frames(Fail(<<"import \"./",Path/binary,"\"">>))) ||
            {Path,File,L,C} <- [{<<"lib/syntax.santa">>,<<"lib/syntax.santa">>,2,1},
                                {<<"lib/bytes.santa">>,<<"lib/bytes.santa">>,2,1},
                                {<<"lib/up.santa">>,<<"other/section.santa">>,1,1}]],
        ?assertEqual({{<<"../other/section.santa">>,1,1},[]},
            Frames(element(2,santa_compile_error(filename:join(Root,"lib/main.santa"),
                <<"import \"../other/section.santa\"">>))))
    end).

santa_compile_error(Entry,Source) ->
    try {module,santa_compile:load(santa_test_program,{file,Entry,Source},runner)}
    catch throw:{static,Code,P} -> {static,santa_rt:diagnostic(Code,P,[])} end.

with_files(Files,Body) ->
    Root=filename:join(os:getenv("TMPDIR","_build"),
        "olive-files-"++binary_to_list(binary:encode_hex(crypto:strong_rand_bytes(12)))),
    try
        maps:foreach(fun(Name,Bytes) ->
            Path=filename:join(Root,Name),
            ok=filelib:ensure_dir(Path),ok=file:write_file(Path,Bytes)
        end,Files),
        Body(Root)
    after file:del_dir_r(Root) end.

%% Each of these needed more registers or arguments than one BEAM function has.
long_source_test_() ->
    {timeout,120,fun() ->
        N=1100,
        Each=fun(F,Sep) -> lists:join(Sep,[F(integer_to_binary(I)) || I <- lists:seq(0,N-1)]) end,
        Run=fun(Parts) -> run_local(iolist_to_binary(Parts),false) end,
        ?assertEqual(N,Run(["size([",Each(fun(I) -> ["upper(\"",I,"\")"] end,","),"])"])),
        ?assertEqual(N,Run(["let f=|..xs| size(xs); f(",Each(fun(I) -> ["upper(\"",I,"\")"] end,","),")"])),
        ?assertEqual(N+1,Run(["let f=|x,a| match x {",Each(fun(I) -> [I,"{ a+",I," }"] end," "),"};"
                              "f(",integer_to_binary(N-1),",2)"])),
        Table=fun(Rows,Columns,Cell) ->
            Row=["[",lists:join(",",lists:duplicate(Columns,Cell)),"]"],
            ["[",lists:join(",",lists:duplicate(Rows,Row)),"]"]
        end,
        ?assertEqual(lists:duplicate(60,lists:duplicate(60,-1)),Run([Table(60,60,"-1")])),
        ?assertEqual(lists:duplicate(33,lists:duplicate(33,2)),Run(["let x=1; ",Table(33,33,"x+1")])),
        ?assertEqual([1200,1,2],Run(["let x=1; let f=|..a| size(a[0])*size(a[1]); [f(",Table(40,40,"x"),",",
                                     Table(30,1,"[x,-x]"),"),..#{x: ",Table(33,33,"x"),"}[1][0][0..1],2]"])),
        %% A constant costs no more code for being long.
        Text=binary:copy(<<"12 34 \xc3\xa9\\n">>,60000),
        limited("800",fun() ->
            ?assertEqual({ok,[60000,-1.5]},santa:eval(<<"[lines(\"",Text/binary,"\") |> size,-1.5]">>))
        end),
        ?assertEqual([-1,0.0,nil,[[]],<<"a">>],Run(["[-(1),-0.0,nil,[[]],\"a\"]"])),
        ?assertEqual({'Type',1,2},at(<<"[-nil,1]">>)),
        ?assertEqual(N,Run(["let f=|z| {",Each(fun(I) -> ["let a",I,"=z"] end,";"),
                            "; (|| ",Each(fun(I) -> ["a",I] end,"+"),")() }; f(1)"])),
        ?assertEqual(N,Run(["let f=|",Each(fun(I) -> ["a",I] end,","),"| ",
                            Each(fun(I) -> ["a",I] end,"+"),"; f(..[1]*",integer_to_binary(N),")"]))
    end}.

%% Exhaustion must end the program, never the VM, and name a call site.
resource_test_() ->
    {timeout,120,fun() ->
        limited("200",fun() ->
            Site=fun(S) ->
                {error,#{code:='Resource',location:=#{column:=C},stack:=Stack}}=santa:eval(S),
                {C,length(Stack)}
            end,
            ?assertEqual({15,101},Site(<<"let f=|x| 1 + f(x); f(1)">>)),
            ?assertEqual({5,1},Site(<<"1.. |> list">>)),
            ?assertEqual({15,2},Site(<<"let s=|x| s(x + x); s(\"ab\")">>)),
            ?assertEqual({6,1},Site(<<"\"ab\" * 1000000000 |> size">>)),
            ?assertEqual({8,1},Site(<<"[1, 2] * 1000000000 |> size">>)),
            Long= <<"let s=\"a\"*10000000; ">>,
            [?assertEqual({S,{21,1}},{S,Site(<<Long/binary,S/binary>>)}) || S <- [
                <<"join(\"\",[s]*100000)">>,<<"join(s,0..100000)">>,<<"replace(\"a\",s,s)">>,
                <<"into(\"\",[s]*100000)">>]],
            %% The library in Santa would take minutes for these.
            [?assertEqual({ok,N},santa:eval(<<Long/binary,S/binary>>)) || os:getenv("SANTA_OLIVE_FAST")=/="off", {N,S} <- [
                {20000000,<<"replace(\"a\",\"b\"*100,\"a\"*200000) |> size">>},
                {30000004,<<"replace(\"b\",s,s+\"b\"+s+\"cdef\") |> size">>}]],
            ?assertMatch({ok,_},santa:eval(<<"let f=|n| if n==0 { 0 } else { 1+f(n-1) }; f(20000)">>))
        end),
        %% OTP bounds an integer to about four million bits.
        ?assertEqual({'Resource',1,3},at(<<"1+bit_shift_left(1, 4200000)">>)),
        ?assertEqual({'Resource',1,12},at(<<"let f=|p| p*p; f(bit_shift_left(1, 2200000))">>)),
        ?assertEqual({'Resource',1,26},at(<<"1..=40 |> fold(7, |p,n| p*p)">>)),
        ?assertEqual({'Resource',1,1},at(<<"int(\"1\" * 1300000)">>)),
        ?assertEqual({'Resource',1,4},at(<<"0+ ",(binary:copy(<<"9">>,1300000))/binary>>)),
        ?assertEqual(<<"true">>,value("bit_shift_left(1, 4000000) > 0"))
    end}.

limited(MiB,Body) ->
    Old=os:getenv("SANTA_OLIVE_MEMORY"),
    os:putenv("SANTA_OLIVE_MEMORY",MiB),
    try Body()
    after
        case Old of false -> os:unsetenv("SANTA_OLIVE_MEMORY"); _ -> os:putenv("SANTA_OLIVE_MEMORY",Old) end
    end.

%% Values that share a grid are small, and copies of them in another process
%% are not. The watching process must do without, whatever ends the program.
shared_data_test_() ->
    {timeout,120,fun() ->
        Grid= <<"let grid=[list(0..1000)]*20 |> list; let xs=1..=150000 |> map(|_| grid) |> list;">>,
        limited("100",fun() ->
            Run=fun(S) -> santa:eval(<<Grid/binary,S/binary>>) end,
            Code=fun(S) -> {error,#{code:=Code,message:=Text}}=Run(S),{Code,Text} end,
            ?assertEqual({ok,150000},Run(<<"xs |> map(id) |> size">>)),
            ?assertEqual({'Type',<<"`join` needs a String, but got a List.">>},Code(<<"join(xs,xs)">>)),
            ?assertEqual({'Type',<<"Cannot use `+` on a List and an Integer.">>},
                         Code(<<"map(|x| { x+1 },[xs,xs])">>)),
            ?assertEqual({'Control',<<"`break` has nothing to stop.">>},Code(<<"break xs">>)),
            %% A result crosses to the caller, where nothing limits it.
            {Resource,_}=Code(<<"xs">>),
            ?assertEqual('Resource',Resource),
            ?assertEqual({'Resource',1,1},at(<<"1..=80 |> fold([],|a,_| [a,a])">>)),
            ?assertEqual({'Resource',1,1},at(<<"let x=1..=80 |> fold([],|a,_| #{1: a, 2: a}); |_| x">>)),
            ?assertEqual({ok,lists:seq(0,99999)},santa:eval(<<"list(0..100000)">>))
        end)
    end}.

%% Memory that the host itself uses is not the program's.
host_memory_test_() ->
    {timeout,120,fun() ->
        limited("200",fun() ->
            Run=fun() -> santa:eval(<<"let f=|n,t| if n==0 { t } else { f(n-1,t+size([n])) }; f(1000000,0)">>) end,
            {Pid,Ref}=spawn_monitor(fun() ->
                timer:sleep(100),
                Held=binary:copy(<<"x">>,300 bsl 20),
                receive stop -> exit({held,byte_size(Held)}) end
            end),
            ?assertEqual({ok,1000000},Run()),
            Pid ! stop,
            receive {'DOWN',Ref,process,Pid,Reason} -> ?assertEqual({held,300 bsl 20},Reason) end,
            ?assertMatch({'Resource',1,_},at(<<"let s=\"a\"*30000000; 0..20 |> list |> map(|i| s+i) |> size">>))
        end)
    end}.

runner_test() ->
    Src= <<"let mut n=0; let f=memoize(|x| { n=n+1 }); "
           "input: f(1); part_one: f(2); part_two: f(2)">>,
    M=santa_compile:load(santa_test_program,Src,runner),
    put(santa_start,erlang:monotonic_time(millisecond)),
    R=santa_runner:run(M,#{output=>json}),
    ?assertMatch(#{part_one:=#{value:= <<"2">>},part_two:=#{value:= <<"2">>}},R).

%% Exercise compiler/runtime boundaries in one worker so we can inspect
%% post-collection storage without copying values to a second process.
run_local(Source,Stress) ->
    M=santa_compile:load(santa_test_program,Source,core),
    santa_rt:init(santa_standard,false),
    case Stress of true -> put(santa_budget,0); false -> ok end,
    {F,[],[]}=M:plan(),F().

store_test_() ->
    {timeout,120,fun() ->
        Program= <<"let loop=|n| {"
                   "  let mut x=0; let f=memoize(|| x); x=f;"
                   "  if n>0 { loop(n-1) } else { 42 }"
                   "}; loop(3000)">>,
        ?assertEqual(42,run_local(Program,false)),
        ?assert(map_size(get(santa_cells))<128),
        %% Forced collection at each dispatch, return, and builder step.
        %% Include a suspended caller, memo result, composition, partial,
        %% mutable write into an older cell, lazy seed and escaped cycle.
        X=run_local(<<"let mut saved=nil; let mk=|i| {"
            "let mut x=i; let inc=|| { x=x+1 }; let memo=memoize(|k| inc);"
            "let s=unfold(inc,|f| [f(),f]);"
            "saved=[memo,s]; [inc,inc >> id,get(0,[inc])]"
            "}; let run=|| {"
            "let old=mk(8); let p=get(0); let m=saved[0]; let a=m(1);"
            "let b=mk(20); let s=saved[1];"
            "[old[0](),old[1](),p(old)(),a(),m(1)(),first(s),b[0]()]"
            "}; run()">>,true),
        ?assertEqual([9,10,11,12,13,21,22],X),
        Y=run_local(<<"let go=|n| { let mut x=n; let a=|| b();"
            "let b=|| { x=x+1 }; let mut c=nil; c=|| [a(),c];"
            "if n>0 { go(n-1) } else { c } };"
            "let f=go(15); [f()[0],f()[1]==f]">>,true),
        ?assertEqual([1,true],Y)
    end}.

%% Reductions count work without a clock. Four times the input costs a linear
%% program about four times as many and a quadratic one sixteen.
growth_test_() ->
    [{Name,{timeout,60,fun() ->
        Work=fun(N) ->
            Source=binary:replace(Program,<<"N">>,integer_to_binary(N),[global]),
            {_,Before}=process_info(self(),reductions),
            run_local(Source,false),
            {_,After}=process_info(self(),reductions),After-Before
        end,
        Small=Work(3000),Large=Work(12000),
        ?assert(Large<8*Small)
    end}} || os:getenv("SANTA_OLIVE_FAST")=/="off", {Name,Program} <- [
        {"queue",<<"let go=|q,n| if n==0 { q } else { go(q[1..]+[q[0]],n-1) }; go(list(0..N),N)">>},
        {"stack",<<"let go=|s,n| if n==0 { s } else { go(s[0..-1]+[n,n],n-1) }; go([1,2],N)">>},
        {"both ends",<<"let go=|s,n| if n==0 { s } else { go([n,..s,n],n-1) }; go([1,2],N)">>},
        {"destructure",<<"let go=|xs,a| match xs { [] { a } [x,..r] { go(r,a+x) } }; go(list(0..N),0)">>},
        {"append",<<"fold([],|xs,x| xs+[x],0..N)">>},
        {"growing",<<"let mut xs=[0]; 0..N |> each |i| { xs=assoc(i*4,i,xs) }; xs">>},
        {"update",<<"let mut xs=list(0..N); 0..N |> each |i| { xs=update(i,|x| [x],xs) }; xs">>},
        {"reads",<<"let xs=list(0..N); list(0..N) |> map(|i| [xs[i],xs[-1-i]])">>},
        {"reads in turn",<<"let xs=0..12 |> map(|k| list(k..N+k)) |> list; 0..N |> fold(0,|a,i| a+xs[i%12][i]+xs[5][-1-i])">>},
        {"edits of one list",<<"let xs=list(0..N); 0..N |> fold(0,|a,i| a+size(assoc(i,0,xs)))">>},
        {"scan",<<"scan(0,|a,x| [x],list(0..N))">>},
        {"sort",<<"0..N |> map(|x| x*7919%10007) |> sort(<)">>},
        {"reverse",<<"[reverse(0..N),reverse(set(0..N))]">>},
        {"rest",<<"0..N |> fold(1..,|xs,_| rest(xs)) |> first">>},
        {"text",<<"let a=\"xy\"*N; let b=\"xz\"*N; 0..N |> count(|i| a[i]==b[i])">>},
        {"numeric loops",<<"let mut xs=list(0..N); let step=|k| 0..N |> each |i| { xs=assoc(i,xs[i]+k,xs) };"
                           "step(1); step(2); step(3); xs">>},
        {"short loops",<<"let mut xs=list(0..N); 0..N/10 |> each |k| { 0..40 |> each |i| { xs=assoc(i,k,xs) } }; xs">>}]].

indexed_edits_test_() ->
    {timeout,60,fun() ->
        ?assertEqual(<<"[[0, 1, 2], 201, 9, nil, 200, nil]">>,value(
            "let xs=list(0..200); let ys=assoc(200,9,xs); let zs=assoc(300,1,xs);"
            "[xs[0..3],size(ys),ys[-1],zs[299],size(xs),xs[200]]")),
        %% Cells dropped from the end must not reappear in a later gap.
        ?assertEqual(<<"[nil, nil, 7]">>,value(
            "let xs=push(1,list(0..200)); let ys=xs[0..-3]; assoc(200,7,ys)[-3..]")),
        %% Growth after a shrink across a power of the node width.
        ?assertEqual(<<"[176, 1, 175]">>,value(
            "let xs=list(0..176); let ys=xs[0..88]+[1]+xs[89..]; [size(ys*2)/2,ys[88],(ys*2)[-1]]")),
        ?assertEqual(<<"[1, 0, 2, 203]">>,value(
            "let xs=[1,..push(2,list(0..201))]; [xs[0],xs[1],xs[-1],size(xs)]")),
        ?assertMatch({error,#{code:='Resource'}},santa:eval(<<"assoc(4294967296,1,list(0..200))">>)),
        ?assertMatch({error,#{code:='Domain'}},santa:eval(<<"update(-202,id,list(0..200))">>)),
        ?assertEqual(<<"[3, [0, 1, 3, 6]]">>,value(
            "[scan(0,|a,x| if x==2 { break 3 } else { a+x },[1,2]),scan(0,+,#[1,2,3])]"))
    end}.

range_skip_test() ->
    Far=case os:getenv("SANTA_OLIVE_FAST") of "off" -> "1000"; _ -> "1000000000000" end,
    ?assertEqual(<<"[true, true, 5..=9, 9..9, 3..1, 1..1, 4..9]">>,value(
        "let xs=skip("++Far++",5..); let f=|n,xs| skip(n,xs);"
        "[match xs { LazySequence(_) { true } },first(xs)=="++Far++"+5,f(1,4..=9),f(10,4..=9),f(2,5..1),f(4,5..1),f(0,4..9)]")).

builder_test() ->
    ?assertEqual(<<"[[0, 1], [0, [0, 1]], [0, 1, nil, nil, 9], true, [2, 1]]">>,
        value("let xs=[0,1]; let d=assoc(#[2,1],nil,#{}); let has=includes?(d);"
              "[xs,assoc(-1,xs,xs),assoc(4,9,xs),has(#[1,2]),list(keys(d)[0])]")),
    ?assertEqual(<<"[77, true, true]">>,value(
        "let test=excludes?(_,1); let includes?=|x,y| 77;"
        "[includes?(#[],0),test(#[2]),includes?(#[],0)==77]")),
    ?assertEqual(<<"[[1, 2, 3, 4], [[1, 3], [2, 4], [2, 1], [2, 3], [4, 3]]]">>,
        value("let mut log=[]; let cmp=|a,b| { log=push([a,b],log); a<b };"
              "[sort(cmp,[3,1,4,2]),log]")),
    ?assertEqual(<<"[4, 1, 1]">>,value(
        "let mut n=0; let s=unfold(0,|i| { n=n+1; if i==0 { [4,i+1] } });"
        "[fold(0,|a,x| { break x },s),n,size(join(\"\",[\"e\",\"\x{301}\"]))]")).

%% Removing few members and many must leave the same order.
removal_test() ->
    ?assertEqual(<<"[#[0, 2, 5, 1], #[], true, #[99], #[]]">>,value(
        "let s=set(0..100); let t=#[0,1,2,3,[4],5];"
        "[t-#[3,[4],9]-#[1]+#[1],t-set(3..6)-set(0..3)-#[3,[4]],t-#[7]==t,s-set(-9..99),s-s]")),
    %% Members near either end and in the middle, with earlier versions intact.
    ?assertEqual(<<"[[true, true, true, true], 9]">>,value(
        "let s=set(0..9); let t=rest(s)+#[9,10]; let u=t-#[10]+#[0];"
        "[[list(t)==list(1..=10),list(u)==[1,2,3,4,5,6,7,8,9,0],"
        "list(u-#[0]-#[5]-#[1])==[2,3,4,6,7,8,9],list(t-#[6])==[1,2,3,4,5,7,8,9,10]],size(s)]")).

capture_test() ->
    {fn,_,_,{user,_,_,_,{Names,Fwd}}}=run_local(
        <<"let mk=|large,x| { let a=x+1; || || a }; mk([nil]*10000,4)">>,false),
    ?assertEqual(#{<<"a">>=>5},Names),
    ?assertEqual(#{},Fwd),
    B=binary:part(binary:copy(<<1>>,65536),100,120),
    {_,T}=santa_unicode:first(B),
    ?assert(binary:referenced_byte_size(T)=<120).

%% The same library bytes must select different paths. Inspect both the
%% installed closure and the private table before a read would materialize it.
library_modes_test_() ->
    {timeout,120,fun library_modes/0}.

library_modes() ->
    {ok,Source}=file:read_file("../../stdlib/standard.santa"),
    Reference=santa_compile:load(santa_fixture_library,Source,library),
    M=santa_compile:load(santa_test_program,
        <<"let mut xs=[0]; 0..300 |> each |i| { xs=assoc(0,i,xs) }">>,core),
    {Run,[],[]}=M:plan(),
    lists:foreach(fun(Standard) ->
        Fast=Standard=:=santa_standard andalso os:getenv("SANTA_OLIVE_FAST")=/="off",
        santa_rt:init(Standard,false),
        ?assertEqual(Fast,get(santa_fast)),
        {fn,_,_,{user,_,Library,_,_}}=santa_env:read(<<"each">>,{1,1}),
        ?assertEqual(case Fast of true -> canonical; false -> true end,Library),
        Run(),
        {Names,_,_}=santa_env:save(),
        {cell,Id,true}=maps:get(<<"xs">>,Names),
        case Fast of
            true -> ?assertMatch({numeric_table,_,_},santa_env:fetch(Id));
            false -> ?assertEqual([299],santa_env:fetch(Id))
        end,
        ?assertEqual([299],santa_env:read(<<"xs">>,{1,1}))
    end,[santa_standard,Reference,santa_standard]).

numeric_test_() ->
    {timeout,120,fun numeric/0}.

numeric() ->
    %% Keep a snapshot of the sealed table before a normal read forces it.
    _=run_local(<<"let mut xs=[1,2,3]; let old=xs; let getNow=|| xs; "
                  "0..300 |> each |i| { xs=xs |> assoc(0,xs[1]) |> assoc(1,xs[0]) "
                  "|> assoc(-1,i) }; old">>,false),
    Saved=santa_env:snapshot(),
    {Names,_,_}=santa_env:save(),
    {cell,Id,true}=maps:get(<<"xs">>,Names),
    case get(santa_fast) of
        true -> ?assertMatch({numeric_table,_,_},santa_env:fetch(Id));
        false -> ok
    end,
    ?assertEqual([1,2,3],santa_env:read(<<"old">>,{1,1})),
    ?assertEqual([1,2,299],santa_rt:call(santa_env:read(<<"getNow">>,{1,1}),[],{1,1})),
    santa_env:store(Id,[7]),
    santa_env:restore(Saved),
    ?assertEqual([1,2,299],santa_env:read(<<"xs">>,{1,1})),
    %% Ordered dictionary, repeated updates, stored nil and signed values.
    ?assertEqual(<<"[[2, 0, 1], [nil, 0, -1]]">>,value(
        "let mut d=#{2: nil}; 300..=0 |> each |i| {"
        " d=assoc(i%3, if i%3 == 2 { nil } else { -i }, d) };"
        "[keys(d),values(d)]")),
    %% A late overflow retries from the original state, never a partial write.
    ?assertEqual(<<"[300, 9223372036854775808]">>,value(
        "let mut d=[nil]; let mut x=0; 0..300 |> each |i| {"
        " x=x+1; d=assoc(0,if i==299 { 9223372036854775808 } else { i }, d)"
        " }; [x,d[0]]")),
    ?assertEqual(<<"[301]">>,value(
        "let assoc=|k,v,d| [d[0]+1]; let mut d=[1];"
        " 0..300 |> each |i| { d=assoc(0,i,d) }; d")),
    ?assertEqual(<<"[300, [0]]">>,value(
        "let seed=[0]; let loop=|v,n| {"
        " if n==0 { return v[-1] };"
        " let x=v[-1]; let next=if x%2==0 { v+[x,x+1] } else { push(x+1,v) };"
        " loop(next,n-1) }; [loop(seed,300),seed]")).

indexed_ranges_test_() ->
    {timeout,120,fun() ->
        %% A retained source and the destination may start as the same
        %% array tail. Read the source at its original offset throughout.
        F=run_local(<<"let [_,..xs]=assoc(1,7,[0]*2048); let mut ys=xs;"
            "let table=[10,20]; let mut total=0; |i| {"
            " ys=assoc(i,xs[0]+table[-1]+(table[3] ?? 0),ys);"
            " total=total+ys[i] }">>,false),
        case get(santa_fast) of
            true -> ?assertEqual(nil,santa_numeric:each(F,{range,0,64,false}));
            false -> santa_rt:call(santa_env:read(<<"each">>,{1,1}),[F,{range,0,64,false}],{1,1})
        end,
        ?assertEqual(7,santa_value:index(santa_env:read(<<"xs">>,{1,1}),0,{1,1})),
        ?assertEqual(27,santa_value:index(santa_env:read(<<"ys">>,{1,1}),63,{1,1})),
        ?assertEqual(1728,santa_env:read(<<"total">>,{1,1})),
        %% Retry a late non-scalar read without retaining earlier writes.
        ?assertEqual(<<"[64, 63, [9]]">>,value(
            "let xs=assoc(63,[9],[1]*1024); let mut ys=[0]*1024; let mut n=0;"
            "0..64 |> each |i| { n=n+1; ys=assoc(i,if i==63 { xs[i] } else { n },ys) };"
            "[n,ys[62],ys[63]]")),
        %% A shadowed get must not be replaced by an index operation.
        ?assertEqual(<<"320">>,value(
            "let get=|i,x| 5; let xs=[1]; let mut n=0;"
            "0..64 |> each |i| { n=n+get(0,xs) }; n"))
    end}.

scalar_loops_test_() ->
    {timeout,120,fun() ->
        ?assertEqual(<<"[500500, 500500, 500500]">>,value(
            "let recur=|n,s| if n==0 { s } else { recur(n-1,s+n) };"
            "let mut s=0; 1..=1000 |> each |i| { s=s+i };"
            "[recur(1000,0),fold(0,|x,y| x+y,1000..=1),s]")),
        %% A late error during speculation must report the original site.
        ?assertMatch({error,#{code:='Type'}},
            santa:eval(<<"let go=|n,s| if n==0 { s+true } else { go(n-1,s+1) }; go(5,0)">>)),
        ?assertEqual(<<"15.5">>,value(
            "let f=|n,x| if n==0 { x } else { f(n-1,x+n) }; f(5,0.5)")),
        ?assertEqual(<<"[0, 21]">>,value(
            "let mut hits=0; let f=|n| if n==0 { hits } else { hits=hits+n; f(n-1) };"
            "[hits,f(6)]")),
        ?assertEqual(<<"[20, 2, 0]">>,value(
            "let k=2; let gcd=|x,y| if x==0 { y*k } else { gcd(y%x,x) };"
            "[gcd(20,30),gcd(4,9),gcd(0,0)]"))
    end}.

slots_concat_test() ->
    %% Retain both source versions, including offsets and non-default cells.
    P={1,1},
    L=santa_slots:new(1024,0),
    {_,A}=santa_slots:probe(santa_slots:set(L,1,22)),
    {_,B}=santa_slots:probe(santa_slots:set(santa_slots:set(L,0,55),1,33)),
    C=santa_value:op('+',A,B,P),
    ?assertMatch({slots,_,1},C),
    ?assertEqual([22,0,33,0],[santa_slots:get(C,I) || I <- [0,1022,1023,-1]]),
    ?assertEqual(santa_slots:list(A)++santa_slots:list(B),santa_slots:list(C)),
    D=santa_value:op('+',[1,2],B,P),
    ?assertEqual([1,2|santa_slots:list(B)],santa_slots:list(D)),
    ?assertEqual(santa_slots:list(A)++lists:duplicate(1024,1),
                 santa_value:op('+',A,santa_slots:new(1024,1),P)),
    ?assertEqual(1023,santa_slots:size(A)),
    ?assertEqual(1023,santa_slots:size(B)).

packed_lists_test_() ->
    {timeout,120,fun() ->
        ?assertEqual(<<"[true, 1, 8, 7, nil, true, true, 1024]">>,value(
            "let xs=[1]*1024; let ys=assoc(0,8,assoc(-1,7,xs));"
            "let [_,..tail]=ys; let d=#{xs: true};"
            "[match xs { List(_) { true } },xs[0],ys[0],tail[-1],ys[1024],"
            "xs==list(map(|_| 1,0..1024)),d[list(xs)],size(ys)]")),
        ?assertEqual(<<"[0, 9, nil, [0, 0, 9], 2049]">>,value(
            "let xs=[0]*2048; let ys=assoc(2047,9,xs);"
            "[xs[-1],ys[-1],assoc(2049,1,ys)[2048],ys[-3..],size(ys+[0])]")),
        %% Dense range edits can consume the same packed input, preserving
        %% its immutable predecessor and the values in non-default slots.
        ?assertEqual(<<"[nil, 14, 7, 1024]">>,value(
            "let xs=assoc(6,7,[nil]*1024); let mut ys=xs;"
            "0..1024 |> each |i| { ys=assoc(i,(ys[i] ?? 1)+i+1,ys) };"
            "[xs[0],ys[6],xs[6],size(ys)]")),
        ?assertEqual(<<"[1, 2, 3]">>,value(
            "let mut x=0; let f=|| { x=x+1 }; let xs=[f]*1024;"
            "[xs[1](),xs[-1](),xs[2]()]"))
    end}.

native_streams_test_() ->
    {timeout,120,fun() ->
        ?assertEqual(<<"[[[1, 2], [2, 3]], 3]">>,value(
            "let mut n=0; let xs=map(|x| { n=n+1; x },1..);"
            "[list(zip(xs,[2,3])),n]")),
        ?assertEqual(<<"[false, nil, 1, 4, nil]">>,value(
            "let mut n=0; let hit=|x| { n=n+1; true };"
            "[find_map(|_| false,[1,2]),find(hit,[nil,1]),n,"
            "reduce(+,#{1:1,2:3}),each(|x| { break 42 },0..)]")),
        ?assertEqual(<<"[1, 3, 1]">>,value(
            "let xs=cycle([1,2,3]); xs |> flat_map(|x| if x==2 { [] } else { [x] }) |> take(3)")),
        ?assertEqual(<<"[0, 1, 2]">>,value(
            "let xs=map(|i| { let mut n=i; || { n=n+1 } },0..3);"
            "xs |> map(|f| f()-1) |> list")),
        ?assertEqual(<<"true">>,value(
            "let s=\"ae\x{301}\\r\\nb\"; [size(s),take(2,s),skip(3,s),s[-2]]"
            "==[4,\"ae\x{301}\",\"b\",\"\\r\\n\"]"))
    end}.

persistent_test_() ->
    {timeout,120,fun persistent/0}.

persistent() ->
    Root=filename:join(os:getenv("TMPDIR","_build"),
        "olive-worker-"++binary_to_list(binary:encode_hex(crypto:strong_rand_bytes(12)))),
    ok=filelib:ensure_dir(Root),ok=file:make_dir(Root),
    One=filename:join(Root,"one"),
    Two=filename:join(Root,"two"),
    A=filename:join(One,"demo.santa"),
    B=filename:join(Two,"demo.santa"),
    ok=filelib:ensure_dir(A),ok=filelib:ensure_dir(B),
    Port=open_port({spawn_executable,filename:absname("tools/persistent")},
                   [binary,{line,65536},use_stdio,exit_status]),
    try
        ?assertMatch(#{<<"type">>:= <<"ready">>,<<"protocol">>:=1},packet(Port)),
        Source= <<"let mut n=int(read(\"input\")); n=n+1; n">>,
        ok=file:write_file(A,Source),ok=file:write_file(B,Source),
        ok=file:write_file(filename:join(One,"input"),<<"2">>),
        ok=file:write_file(filename:join(Two,"input"),<<"5">>),
        ?assertEqual([],request(Port,1,":prepare "++A,0,false)),
        ?assertEqual([<<"3">>],request(Port,2,A,0,true)),
        ?assertEqual([<<"3">>],request(Port,3,A,0,true)),
        ?assertEqual([<<"6">>],request(Port,4,B,0,true)),
        ok=file:write_file(A,<<"let">>),
        ?assertEqual([],request(Port,5,A,2,false)),
        ok=file:write_file(A,<<"1/0">>),
        ?assertEqual([],request(Port,6,A,2,false)),
        ok=file:write_file(A,<<"42">>),
        ?assertEqual([<<"42">>],request(Port,7,A,0,false)),
        ?assertEqual([],request(Port,8,A++".missing",1,false)),
        ok=file:write_file(A,<<"import \"../two/demo.santa\"">>),
        ok=file:write_file(B,<<"10">>),
        ?assertEqual([<<"10">>],request(Port,9,A,0,false)),
        ?assertEqual([<<"10">>],request(Port,10,A,0,true)),
        ok=file:write_file(B,<<"20">>),
        ?assertEqual([<<"20">>],request(Port,11,A,0,false)),
        ok=file:write_file(B,<<"import \"../one/demo.santa\"">>),
        ?assertEqual([],request(Port,12,A,2,false))
    after
        catch port_close(Port),
        file:del_dir_r(Root)
    end.

packet(Port) ->
    receive
        {Port,{data,{eol,Line}}} -> json:decode(Line);
        {Port,{exit_status,Status}} -> error({early_exit,Status})
    after 30000 -> error(timeout) end.

request(Port,I,Path,Status,Hit) ->
    port_command(Port,[Path,$\n]),
    receive_response(Port,I,Status,Hit,[]).

receive_response(Port,I,Status,Hit,A) ->
    case packet(Port) of
        #{<<"type">>:= <<"done">>}=Done ->
            ?assertMatch(#{<<"id">>:=I,<<"exit">>:=Status,<<"cache_hit">>:=Hit},Done),A;
        Ops when is_list(Ops) ->
            Values=[V || #{<<"path">>:= <<"/value">>,<<"value">>:=V} <- Ops],
            receive_response(Port,I,Status,Hit,Values++A);
        _ -> receive_response(Port,I,Status,Hit,A)
    end.

indexed_graphemes_test() ->
    %% Exercise an exact multiple of the checkpoint stride, including
    %% a trailing CRLF and non-ASCII boundaries adjacent to ASCII.
    Unit=unicode:characters_to_binary("ae\x{301}\x{1f1e8}\x{1f1e6}\r\n"),
    S=binary:copy(Unit,64),
    Units=santa_unicode:units(S),
    ?assertEqual(256,length(Units)),
    T=binary:copy(<<"x">>,256),
    lists:foreach(fun(Text) ->
        L=santa_unicode:units(Text),
        Read=fun(I) -> santa_value:index(Text,I,{1,1}) end,
        ?assertEqual(L,[Read(I) || I <- lists:seq(0,255)]),
        ?assertEqual(lists:last(L),Read(-1)),
        ?assertEqual(nil,Read(256)),
        ?assertEqual(nil,Read(-257)),
        ?assertEqual(Text,Read({range,-999,absent,false})),
        ?assertEqual(<<>>,Read({range,-1,0,false})),
        ?assertEqual(iolist_to_binary(lists:sublist(L,64,130)),
                     Read({range,63,192,true})),
        ?assertEqual(iolist_to_binary(lists:nthtail(64,L)),
                     Read({range,-192,999,true})),
        ?assertEqual(256,santa_unicode:size(Text))
    end,[S,T,S]).

indexed_text_list_test_() ->
    {timeout,120,fun() ->
        ?assertEqual(<<"true">>,value(
            "let s=\"x\"*1023+\"e\x{301}\"; let xs=list(s);"
            "let ys=assoc(-1,\"y\",xs); let [_,..tail]=xs;"
            "xs==list(map(id,s)) && join(\"\",xs)==s && size(xs)==1024 && "
            "ys[-1]==\"y\" && tail[1022]==s[-1] && xs[1024]==nil && "
            "#{xs: 1}[list(map(id,s))]==1 && size(push(0,xs))==1025"))
    end}.

indexed_spread_test_() ->
    {timeout,120,fun() ->
        ?assertMatch({slots,_,_},run_local(<<"split(\"\",\"a\"*1024)">>,false)),
        Grid=run_local(<<"[..0..1023,1023]">>,false),
        ?assertMatch({slots,_,_},Grid),
        P={1,1},
        Tail=santa_value:index(Grid,{range,1,absent,false},P),
        ?assertMatch({slots,_,1},Tail),
        ?assertEqual([1022,1023],santa_value:index(Tail,{range,-2,absent,false},P)),
        ?assertEqual([1,2],santa_fast:run(<<"take">>,[2,Tail],P)),
        ?assertEqual(523776,santa_fast:run(<<"sum">>,[Grid],P)),
        ?assertEqual(1023,hd(santa_fast:run(<<"reverse">>,[Grid],P))),
        ?assertEqual(1023,hd(santa_fast:run(<<"rotate">>,[1,Grid],P))),
        ?assertEqual([[1022,1023]],tl(santa_fast:run(<<"chunk">>,[1022,Grid],P))),
        ?assertEqual(<<"true">>,value(
            "let s=\"a\"*1023+\"e\x{301}\"; let xs=split(\"\",s);"
            "let ys=[..xs,\"z\"]; let [x,..tail]=ys; let zs=assoc(-2,x,ys);"
            "let args=|a,..more| [a,size(more),more[-1]];"
            "xs[-1]==s[-1] && ys[-2]==s[-1] && zs[-2]==x && tail[-1]==\"z\" && "
            "args(..ys)==[x,1024,\"z\"] && #{ys: 5}[list(s)+[\"z\"]]==5"))
    end}.

numeric_extrema_test_() ->
    {timeout,120,fun() ->
        %% The nested closure reads a scalar capture and both library
        %% functions. Mixed operands must still produce a Santa diagnostic.
        F=run_local(<<"let f=|limit| { let go=|n,x| { let y=max(n,x);"
            "if n==0 { [x,y] } else { go(n-1,min(y,limit)) } }; go }; f(9)">>,false),
        ?assertMatch({fn,_,_,{user,_,_,{_,{recursive,_,_,_}},_}},F),
        ?assertEqual([9,9],santa_rt:call(F,[14,0],{1,1})),
        ?assertMatch({error,#{code:='Type'}},santa:eval(
            <<"let f=|n,x| if n==0 { min(x,nil) } else { f(n-1,max(x,n)) }; f(3,0)">>)),
        ?assertEqual(<<"[10, 10, 820]">>,value(
            "let max=|a,b| a+b; let go=|n,x| if n==0 { x } else { go(n-1,max(n,x)) };"
            "let mut total=0; 1..=40 |> each |n| { total=max(total,n) };"
            "[go(4,0),fold(0,|a,b| max(a,b),1..=4),total]"))
    end}.

range_exchange_test_() ->
    {timeout,120,fun() ->
        ?assertEqual(<<"[1896, [1, 0], [62, 63]]">>,value(
            "let mut d=#{1:5}; let mut k=1; let mut total=0;"
            "0..64 |> each |i| { let prev=d[k]; d=assoc(k,i,d);"
            " total=total+(prev ?? 0); k=1-k }; [total,keys(d),values(d)]")),
        ?assertEqual(<<"[1962, [63], [9]]">>,value(
            "let k=-1; let mut xs=[9]; let old=xs; let mut total=0;"
            "0..64 |> each |i| { let prev=xs[k]; xs=assoc(k,i,xs);"
            " total=total+prev }; [total,xs,old]")),
        %% The replacement depends on the load and cannot be hoisted.
        ?assertEqual(<<"[2, 2]">>,value(
            "let k=0; let mut xs=[2,1]; 0..64 |> each |i| {"
            " let v=xs[k]; xs=assoc(k,v,xs); xs=assoc(1,v,xs) }; xs"))
    end}.

compact_table_test_() ->
    {timeout,120,fun() ->
        santa_rt:init(santa_standard,false),
        case get(santa_fast) of
            false -> ok;
            true ->
                %% Dense edits to an odd-sized tail. Update both halves of the
                %% first packed word, the adjacent prefix and the last odd element.
                F=run_local(<<"let [_,..tail]=assoc(131073,7,[nil]*1048578);"
                    "let mut xs=tail; let mut total=0; let k=131072; |i| {"
                    " let before=xs[k]; xs=assoc(k,i,xs); xs=assoc(k+1,268435453,xs);"
                    " xs=assoc(k-1,0,xs); xs=assoc(-1,i,xs);"
                    " total=total+(before ?? 0) }">>,false),
                Range={range,0,131073,false},
                ?assertEqual(nil,santa_numeric:each(F,Range)),
                ?assertEqual(7+131071*131072 div 2,santa_env:read(<<"total">>,{1,1})),
                {Names,_,_}=santa_env:save(),
                {cell,Id,true}=maps:get(<<"xs">>,Names),
                {numeric_table,{pair,_,1048577}=T,_}=santa_env:fetch(Id),
                ?assertEqual([0,131072,268435453,131072,nil],
                    [santa_numeric:indexed(T,K) || K <- [131071,131072,131073,-1,1048577]]),
                ?assertEqual(7,santa_slots:get(santa_env:read(<<"tail">>,{1,1}),131072)),
                Frozen=santa_env:read(<<"xs">>,{1,1}),
                ?assertEqual([131072,268435453],lists:sublist(Frozen,131073,2)),
                ?assertEqual(131072,lists:last(Frozen)),
                %% A late signed write widens the private storage without
                %% publishing any earlier updates to the captured counter.
                G=run_local(<<"let mut xs=[nil]*1048577; let mut n=0; |i| {"
                    " n=n+1; xs=assoc(-1,if i==131072 { -5 } else { i },xs) }">>,false),
                ?assertEqual(nil,santa_numeric:each(G,Range)),
                ?assertEqual(131073,santa_env:read(<<"n">>,{1,1})),
                {NewNames,_,_}=santa_env:save(),
                {cell,NewId,true}=maps:get(<<"xs">>,NewNames),
                {numeric_table,{list,_,_}=Wide,_}=santa_env:fetch(NewId),
                ?assertEqual(-5,santa_numeric:indexed(Wide,-1))
        end
    end}.

cache_ownership_test() ->
    Root=filename:join(os:getenv("TMPDIR","_build"),
        "olive-cache-"++binary_to_list(binary:encode_hex(crypto:strong_rand_bytes(12)))),
    ok=file:make_dir(Root),
    Cached=filename:join(Root,"aoc2024_day2.input"),
    Other=Cached++"."++os:getpid()++".tmp",
    Parent=self(),
    Writer=fun() ->
        put(santa_base,list_to_binary(Root)),
        put(santa_token,<<"test">>),
        put(santa_transport,fun(_,_) ->
            Parent!{ready,self()},
            receive go -> {200,[],<<"data">>} end
        end),
        Parent!{done,santa_host:read(<<"aoc://2024/2">>)}
    end,
    try
        ok=file:write_file(Other,<<"owned">>),
        Workers=[spawn_link(Writer) || _ <- [1,2]],
        [receive {ready,P} -> ok after 1000 -> error(timeout) end || P <- Workers],
        [P!go || P <- Workers],
        [receive {done,V} -> ?assertEqual(<<"data">>,V) after 1000 -> error(timeout) end || _ <- Workers],
        ?assertEqual({ok,<<"owned">>},file:read_file(Other)),
        ?assertEqual({ok,<<"data">>},file:read_file(Cached)),
        ?assertEqual([],filelib:wildcard(Cached++".*.*.tmp"))
    after
        file:del_dir_r(Root)
    end.
