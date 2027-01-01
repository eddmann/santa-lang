%% Lower Santa to Erlang abstract forms. All expression trees disappear
%% before execution. The only syntax consumed by the runtime is pattern
%% descriptors. Lambdas are emitted as BEAM funs with a captured environment.
-module(santa_compile).
-export([compile/3, forms/3, load/3, build/2, core_transform/2]).

compile(Module,Source,Mode) ->
    Forms=forms(Module,Source,Mode),
    Compiled=compile:forms(Forms,[binary,deterministic,return_errors,return_warnings,
                               no_spawn_compiler_process,{core_transform,?MODULE}]),
    erase(santa_literals),
    case Compiled of
        {ok,Module,Bin,_} -> Bin;
        %% The BEAM format bounds registers, arities and literals per function.
        _ -> santa_message:static(source(Source),fun() -> throw({static,'Resource',{1,1}}) end)
    end.

source({file,_,S}) -> S;
source({resolved,{_,_,#{entry:=S}}}) -> S;
source(S) -> S.

load(Module,Source,Mode) ->
    Beam=compile(Module,Source,Mode),
    code:purge(Module),
    {module,Module}=code:load_binary(Module,"program.santa",Beam),
    Module.

build(In,Out) ->
    {ok,S}=file:read_file(In),
    Module=case filename:basename(Out) of
        "santa_standard.beam" -> santa_standard;
        "santa_program.beam" -> santa_program
    end,
    Mode=case Module of santa_standard -> library; santa_program -> runner end,
    Input=case Mode of library -> S; runner -> {file,In,S} end,
    file:write_file(Out,compile(Module,Input,Mode)).

forms(Module,Source,Mode) ->
    {Items,Modules,Sources}=santa_imports:resolve(Source,Mode),
    {Setup,Parts,Tests}=santa_sections:plan(Items),
    put(santa_library, Mode=:=library),
    %% A conformance override is ordinary Santa even when byte-identical.
    put(santa_canonical,Mode=:=library andalso Module=:=santa_standard andalso
        canonical_source(Source)),
    put(santa_locals,#{}),put(santa_var,0),put(santa_literals,{0,#{}}),
    Plan=tuple([program(Setup,Modules),suites(Parts),
                pieces([tuple([lit(Slow),setup(Helpers),suites(Assertions)])
                        || {Slow,Helpers,Assertions} <- Tests])]),
    [{attribute,1,module,Module},{attribute,1,export,[{plan,0}]}]++
    %% Report an error of a compiled program with its source line.
    [{attribute,1,santa_sources,Sources} || Mode=/=library]++
    [{function,1,plan,0,[clause([],Plan)]}].

%% Keep an edited library runnable, but flag a stale optimization guard.
canonical_source(Source) ->
    case binary:encode_hex(crypto:hash(sha256,Source),lowercase) of
        <<"ec198da6df9005409fde0ee6adf0aef3b12f9ff3d6d9fc1cd6ca4ba58d55d92e">> -> true;
        Digest ->
            io:format(standard_error,
                      "Prancer: unrecognized standard library (~s). "
                      "Review santa_fast before updating the digest in santa_compile.erl.~n",
                      [Digest]),
            false
    end.

%% Small constructors keep generated syntax local to this module.
lit(X) -> erl_parse:abstract(X).
site(Pos) -> case get(santa_library) of true -> lit(library); false -> lit(Pos) end.
var(X) -> {var,1,X}.
tuple(Es) -> {tuple,1,Es}.
list(Es) -> lists:foldr(fun(E,T)->{cons,1,E,T} end,{nil,1},Es).

%% As abstract forms a long String or table takes a node for each character or
%% value through all passes of the compiler. Leave a call in its place until
%% core_transform/2 can put the finished term there.
constant({group,_,E}) -> constant(E);
constant({lit,_,X}) -> {ok,X};
constant({unary,P,'-',E}) ->
    case constant(E) of
        {ok,N} when is_number(N) -> {ok,santa_value:unary('-',N,P)};
        _ -> none
    end;
constant({list,_,Es}) -> constants(Es,[]);
constant(_) -> none.
constants([],Xs) -> {ok,lists:reverse(Xs)};
constants([E|Es],Xs) ->
    case constant(E) of {ok,X} -> constants(Es,[X|Xs]); none -> none end.
literal(X) ->
    case erlang:external_size(X)<1024 of
        true -> lit(X);
        false ->
            {N,Known}=get(santa_literals),
            put(santa_literals,{N+1,Known#{N=>X}}),call(?MODULE,literal,[lit(N)])
    end.
core_transform(Core,_) ->
    {_,Literals}=get(santa_literals),
    case map_size(Literals) of
        0 -> Core;
        _ -> cerl_trees:map(fun(Node) -> finished(Node,Literals) end,Core)
    end.
finished(Node,Literals) ->
    case cerl:is_c_call(Node) andalso [cerl:call_module(Node),cerl:call_name(Node)|cerl:call_args(Node)] of
        [M,F,N] ->
            case lists:all(fun cerl:is_literal/1,[M,F,N]) andalso
                 {cerl:concrete(M),cerl:concrete(F)} of
                {?MODULE,literal} -> cerl:abstract(maps:get(cerl:concrete(N),Literals));
                _ -> Node
            end;
        _ -> Node
    end.

%% Every element of a list under construction occupies a stack slot until the
%% list is complete, and so do those of the lists inside it. A BEAM function has
%% at most 1,023 of those. Build the pieces of a big one in functions of their
%% own, which also compile faster. An element counts by the size of its code.
-define(LEAST,2).
-define(PIECE,128).
pieces(Codes) -> weighed([{?LEAST,Code} || Code <- Codes]).
weighed(Items) ->
    case chunks(Items,0,[]) of
        [_,_|_]=Pieces -> call(santa_slots,pieces,[pieces([thunk(list(Piece)) || Piece <- Pieces])]);
        _ -> list([Code || {_,Code} <- Items])
    end.
chunks([],_,[]) -> [];
chunks([],_,Piece) -> [lists:reverse(Piece)];
chunks([{W,Code}|Rest],Sum,Piece) when Piece=:=[];Sum+W=< ?PIECE -> chunks(Rest,Sum+W,[Code|Piece]);
chunks(Items,_,Piece) -> [lists:reverse(Piece)|chunks(Items,0,[])].
weight(E) -> max(?LEAST,leaves(E)).
leaves({K,_,_}) when K=:=lit;K=:=var -> 1;
leaves({lambda,_,_,_}) -> 1;
leaves({list,_,Es}=L) -> case constant(L) of none -> leaves(Es); _ -> 1 end;
leaves(T) when is_tuple(T) -> leaves(tuple_to_list(T));
leaves(Es) when is_list(Es) -> lists:sum([leaves(E) || E <- Es]);
leaves(_) -> 0.
clause(V,Body) -> {clause,1,V,[],[Body]}.
fn(V,Body) -> {'fun',1,{clauses,[clause(V,Body)]}}.
thunk(E) -> fn([],E).
call(M,F,Args) -> {call,1,{remote,1,{atom,1,M},{atom,1,F}},Args}.
rt(F,Args) -> call(santa_rt,F,Args).
env(F,Args) -> call(santa_env,F,Args).
value(F,Args) -> call(santa_value,F,Args).
seq([E]) -> E;
seq(Es) -> {block,1,Es}.
choose(Test,A,B) ->
    {'case',1,Test,[clause([lit(true)],A),clause([lit(false)],B)]}.
program(Items,[]) -> setup(Items);
program(Items,Modules) ->
    Thunks=tuple([setup(Module) || Module <- Modules]),
    thunk(seq([rt(modules,[Thunks]),body(Items,false)])).
setup(Items) -> thunk(body(Items,false)).
suites(Parts) ->
    list([tuple([lit(Key),thunk(expr(E,false))]) || {Key,E} <- maps:to_list(Parts)]).

body(Items,Tail) -> body(Items,Tail,false).
body([],_,_) -> lit(nil);
body(Items,Tail,Local) ->
    Saved=get(santa_locals),
    Direct=[santa_parse:ungroup(I) || I <- Items],
    {Rows,_}=lists:mapfoldl(fun(I,Seen) ->
        {{I,slots(I,Seen)},maps:merge(Seen,refs(I))}
    end,#{},Direct),
    Slots=lists:append([S || {_,S} <- Rows]),
    Reserve=case Slots of [] -> []; _ -> [env(reserve,[lit(Slots)])] end,
    Bound=case Local of true -> bindings(Direct); false -> [] end,
    Code=seq(Reserve ++ items(Rows,Tail,Bound)),
    put(santa_locals,Saved),Code.

%% A preceding reference can observe this reservation. A mutable or
%% memoized definition also needs the dynamic path for self-reference.
slots({decl,P,Mut,Pat,Init},Seen) ->
    Kind=candidate(Pat,Init),
    [{N,P,Mut,Kind} || {N,_} <- santa_parse:names(Pat),
        is_map_key(N,Seen) orelse Kind=:=memo orelse (Mut andalso Kind=:=direct)];
slots(_,_) -> [].

items([Last],Tail,Bound) -> [item(Last,Tail,Bound)];
items([I|Rest],Tail,Bound) -> [item(I,false,Bound)|items(Rest,Tail,Bound)].
item({{decl,_,false,{bind,_,Name}=Pat,Init},[]},_,Bound) ->
    V=case candidate(Pat,Init) of
        direct -> lambda(santa_parse:ungroup(Init),Name,true);
        ordinary -> expr(Init,false)
    end,
    case local(Name,Bound) of
        false -> env(bind,[lit(Pat),lit(false),V]);
        Var -> {match,1,Var,V}
    end;
item({{decl,P,Mut,Pat,Init},Slots},_,_) -> declare(P,Mut,Pat,Init,Slots=/=[]);
item({E,_},Tail,_) -> expr(E,Tail).

%% Locals have a single declaration, no conditional shadowing or assignment,
%% and no dynamic eligibility check. Use a bounded pool of variable atoms.
local(<<"memoize">>,_) -> false;
local(N,Bound) ->
    M=get(santa_locals),
    I=get(santa_var),
    %% Each local may need a stack slot of the function or a free variable of
    %% a closure in it. BEAM limits both.
    case I<4096 andalso map_size(M)<128 andalso length([ok || X <- Bound,X=:=N])=:=1 of
        false -> false;
        true ->
            put(santa_var,I+1),
            V=var(list_to_atom("V"++integer_to_list(I))),
            put(santa_locals,M#{N=>V}),V
    end.

bindings({lambda,_,_,_}) -> [];
bindings({bind,_,N}) -> [N];
bindings({assign,_,N,E}) -> [N,N|bindings(E)];
bindings(L) when is_list(L) -> lists:flatmap(fun bindings/1,L);
bindings(T) when is_tuple(T) -> bindings(tuple_to_list(T));
bindings(_) -> [].

%% Include transitive uses in nested closures. Remove definite lexical
%% bindings only. In particular a declaration inside an expression cannot
%% hide an outer name on paths that skip the expression.
refs({import,_,_}) -> #{modules=>true};
refs({var,_,N}) -> #{N=>true};
refs({named,_,N}) -> #{N=>true};
refs({assign,_,N,E}) -> (refs(E))#{N=>true};
refs({lambda,_,Params,E}) -> excluding(Params,refs(E));
refs({block,_,Items}) ->
    lists:foldr(fun(I,Rest) ->
        case santa_parse:ungroup(I) of
            {decl,_,_,Pat,Init} ->
                Need=case candidate(Pat,Init) of
                    direct -> excluding(Pat,refs(Init));
                    _ -> refs(Init)
                end,
                maps:merge(Need,excluding(Pat,Rest));
            E -> maps:merge(refs(E),Rest)
        end
    end,#{},Items);
refs({branch,_,Pat,Init,Yes,No}) ->
    maps:merge(refs([Init,No]),excluding(Pat,refs(Yes)));
refs({match,_,Subject,Arms}) ->
    lists:foldl(fun({Pat,G,B},Acc) ->
        maps:merge(Acc,excluding(Pat,refs([G,B])))
    end,refs(Subject),Arms);
refs(L) when is_list(L) -> lists:foldl(fun(X,M)->maps:merge(M,refs(X)) end,#{},L);
refs(T) when is_tuple(T) -> refs(tuple_to_list(T));
refs(_) -> #{}.
excluding(Pat,M) -> maps:without([N || {N,_} <- santa_parse:names(Pat)],M).

candidate({bind,_,_},E) ->
    case santa_parse:ungroup(E) of
        {lambda,_,_,_} -> direct;
        {call,_,C,[Arg]} ->
            case {santa_parse:ungroup(C),santa_parse:ungroup(Arg)} of
                {{var,_,<<"memoize">>},{lambda,_,_,_}} -> memo;
                _ -> ordinary
            end;
        _ -> ordinary
    end;
candidate(_,_) -> ordinary.

declare(P,Mut,Pat,Init,Direct) ->
    case candidate(Pat,Init) of
        ordinary ->
            Advance=case Direct andalso santa_parse:names(Pat)=/=[] of
                true -> [env(advance,[lit(P)])]; false -> []
            end,
            seq(Advance ++ [env(bind,[lit(Pat),lit(Mut),expr(Init,false)])]);
        Kind ->
            {bind,_,Name}=Pat,
            {Maker,Callee,Loc}=case Kind of
                direct -> {santa_parse:ungroup(Init),lit(none),P};
                memo ->
                    {call,Q,C,[Arg]}=santa_parse:ungroup(Init),
                    {santa_parse:ungroup(Arg),expr(C,false),Q}
            end,
            env(define,[lit(Name),lit(Mut),lit(case Direct of true -> P;false -> none end),
                        Callee,thunk(lambda(Maker,Name)),site(Loc)])
    end.

lambda(L,Name) -> lambda(L,Name,false).
lambda({lambda,_,Params,E}=L,Name,Direct) ->
    %% Generated functions are closed. The descriptor is an explicit term
    %% visible to the store tracer, even after a closure leaves its scope.
    Free=refs(L),
    Recursive=Direct andalso is_map_key(Name,Free),
    Needed=maps:keys(case Direct of true -> maps:remove(Name,Free);false -> Free end),
    Saved=get(santa_locals),
    {Vars,Dynamic}=lists:partition(fun(X)->is_map_key(X,Saved) end,Needed),
    Added={map,1,[{map_field_assoc,1,lit(X),maps:get(X,Saved)} || X <- Vars]},
    Descriptor=env(capture,[lit(Dynamic),Added]),
    put(santa_locals,#{}),
    Capture=var('Capture'),Args=var('Args'),Self=var('Self'),
    Bound=bindings([Params,E]),
    {Arguments,Enter}=parameters(Params,Bound,Capture,Args),
    Init=case Recursive of true -> [env(install,[lit(Name),Self])];false -> [] end,
    Code=fn([Capture,Arguments,Self],seq([Enter]++Init++[expr(E,true)])),
    put(santa_locals,Saved),
    N=length(Params),
    Shape=case lists:reverse(Params) of
        [{rest,_,_}|_] -> {N-1,infinity};
        _ -> {N,N}
    end,
    Lib=case get(santa_canonical) of true -> canonical; false -> get(santa_library) end,
    Executable=case Lib of
        false -> santa_numeric:compile(Code,L,Name,Direct,Free);
        _ -> Code
    end,
    rt(lambda,[lit(Name),lit(Shape),lit(Lib),Executable,Descriptor]).

parameters(Params,Bound,Capture,Args) ->
    Simple=lists:all(fun
        ({bind,_,N}) -> N=/= <<"memoize">> andalso length([ok || X <- Bound,X=:=N])=:=1;
        ({wild,_}) -> true;
        (_) -> false
    end,Params),
    case Simple andalso length(Params)=<128 andalso length(Params)+get(santa_var)=<4096 of
        true ->
            Vs=[case P of {bind,_,N}->local(N,Bound);_->var('_') end || P <- Params],
            {list(Vs),env(enter,[Capture,lit([]),lit([])])};
        false -> {Args,env(enter,[Capture,lit(Params),Args])}
    end.

expr({import,P,Id},_) -> rt(import,[lit(Id),site(P)]);
expr({lit,_,X},_) -> literal(X);
expr({operator,_,K},_) -> rt(operator,[lit(K)]);
expr({var,P,N},_) -> maps:get(N,get(santa_locals),env(read,[lit(N),site(P)]));
expr({lambda,_,_,_}=L,_) -> lambda(L,<<"<lambda>">>);
expr({group,_,E},Tail) -> expr(E,Tail);
expr({decl,P,Mut,Pat,Init},_) -> declare(P,Mut,Pat,Init,false);
expr({assign,P,N,E},_) ->
    env(assign,[env(writable,[lit(N),site(P)]),expr(E,false)]);
expr({block,_,Items},Tail) ->
    env(scope,[thunk(body(Items,Tail,true))]);
expr({return,P,E},_) ->
    rt(ret,[expr(E,true),site(P)]);
expr({break,P,E},_) ->
    rt(break,[expr(E,false),site(P)]);
expr({list,_,Items},_) -> elements(Items,collection);
expr({dict,_,Pairs},_) ->
    lists:foldl(fun({Key,X},Acc) ->
        value(add,[Acc,value(key,[expr(Key,false),site(element(2,Key))]),expr(X,false)])
    end,lit(santa_value:empty(dict)),Pairs);
expr({set,_,Items},_) ->
    lists:foldl(fun
        ({spread,P,E},Acc) -> value(union_items,[Acc,expr(E,false),site(P)]);
        (E,Acc) -> value(add,[Acc,value(key,[expr(E,false),site(element(2,E))]),lit(true)])
    end,lit(santa_value:empty(set)),Items);
expr({index,_,P,A,K},_) ->
    value(index,[expr(A,false),expr(K,false),site(P)]);
expr({unary,P,K,E}=U,_) ->
    case constant(U) of
        {ok,X} -> lit(X);
        none -> value(unary,[lit(K),expr(E,false),site(P)])
    end;
expr({bin,_,_,K,A,B},_) when K=:='&&';K=:='||' ->
    Bool=value(truth,[expr(B,false)]),
    Test=value(truth,[expr(A,false)]),
    case K of
        '&&' -> choose(Test,Bool,lit(false));
        '||' -> choose(Test,lit(true),Bool)
    end;
expr({bin,_,_,'??',A,B},Tail) ->
    rt(coalesce,[expr(A,false),thunk(expr(B,Tail))]);
expr({bin,_,P,'|>',A,B},Tail) ->
    rt(pipe,[expr(A,false),expr(B,false),site(P),lit(Tail)]);
expr({bin,_,P,{named,Q,N},A,B},Tail) ->
    rt(infix,[expr(A,false),expr({var,Q,N},false),expr(B,false),site(P),lit(Tail)]);
expr({bin,_,P,'>>',A,B},_) ->
    rt(compose,[expr(A,false),expr(B,false),site(P)]);
expr({bin,_,P,Op,A,B},_) ->
    value(op,[lit(Op),expr(A,false),expr(B,false),site(P)]);
expr({call,First,Callee,Args},Tail) ->
    P=case santa_parse:ungroup(Callee) of {operator,Q,_} -> Q; _ -> First end,
    rt(case Tail of true -> tail; false -> call end,
       [expr(Callee,false),elements(Args,arguments),site(P)]);
expr({branch,_,none,Cond,Yes,No},Tail) ->
    choose(value(truth,[expr(Cond,false)]),expr(Yes,Tail),expr(No,Tail));
expr({branch,_,Pat,Init,Yes,No},Tail) ->
    env(branch,[lit(Pat),expr(Init,false),thunk(expr(Yes,Tail)),thunk(expr(No,Tail))]);
expr({match,_,Subject,Arms},Tail) ->
    Cases=[tuple([lit(Pat),thunk(expr(Guard,false)),thunk(expr(B,Tail))])
           || {Pat,Guard,B} <- Arms],
    %% Construct the closures of later arms only when a match gets there.
    env(match,[expr(Subject,false),case chunks([{?LEAST,C} || C <- Cases],0,[]) of
        [_,_|_]=Pieces -> pieces([thunk(list(Piece)) || Piece <- Pieces]);
        _ -> list(Cases)
    end]).

elements(Es,Kind) ->
    case constants(Es,[]) of
        {ok,Xs} -> literal(Xs);
        none -> computed(Es,Kind)
    end.
computed(Es,Kind) ->
    case {lists:splitwith(fun(E) -> element(1,E)=/=spread end,Es),Kind} of
        {{_,[]},_} -> weighed([{weight(E),expr(E,false)} || E <- Es]);
        %% Function arguments keep the ordinary cons-list protocol.
        {_,arguments} -> call(lists,append,[weighed([{weight(E),segment(E,materialize)} || E <- Es])]);
        %% Preserve cheap prepending to a trailing spread.
        {{Head,[Last]},_} ->
            call(santa_slots,concat,[weighed([{weight(E),expr(E,false)} || E <- Head]),segment(Last,positions)]);
        _ -> call(santa_slots,join,[weighed([{weight(E),segment(E,positions)} || E <- Es])])
    end.
segment({spread,P,E},Collect) -> value(Collect,[expr(E,false),site(P)]);
segment(E,_) -> list([expr(E,false)]).
