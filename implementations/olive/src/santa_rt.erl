%% Dynamic application. A compiled expression either returns a Santa value
%% or, in tail position, a dispatch request. drive/5 loops without retaining
%% the calling frame. A memo miss adds a data continuation, not a BEAM frame.
-module(santa_rt).
-export([init/2,modules/1,import/2,service/2,lambda/5,operator/1,compose/3,coalesce/2,call/3,tail/3,
         pipe/4,infix/5,ret/2,break/2,fail/2,forcing/2,site/1,origin/1,diagnostic/3,exhausted/1]).

%% top marks code outside any function, where return has no target.
-record(frame,{name = <<"<top-level>">>, parents = [], library = false, top = false,
               site = {1,1}, consumer = none}).

init(Standard,Host) ->
    put(santa_frame,#frame{top=true}),
    %% Tail-loop shortcuts can apply even without a named library call.
    put(santa_fast,Standard=:=santa_standard andalso os:getenv("SANTA_OLIVE_FAST")=/="off"),
    Services=[{int,1},{type,1},{uncons,1},{unfold,2},{breakable,1},{require,2},
              {split,2},{upper,1},{lower,1},{md5,1},{regex_match,2},{regex_match_all,2}],
    Base=maps:from_list([{atom_to_binary(K),service(K,N)}||{K,N}<-Services]),
    santa_env:init(Base#{<<"memoize">>=>standard}),
    {Install,[],[]}=Standard:plan(),
    Install(),
    {Names,_,_}=santa_env:save(),
    External=case Host of
        true -> externals();
        false -> #{}
    end,
    santa_env:reset({maps:merge(Names,External),#{},#{}}).

externals() -> #{<<"puts">>=>service(puts,{0,infinity}),<<"read">>=>service(read,1)}.

%% Setup runs before any program bindings or forward slots are installed.
%% A private lexical binding keeps the cache reachable by the store tracer
%% and lets ordinary Runner snapshots isolate the effects of first use.
modules(Thunks) ->
    {Names,_,_}=santa_env:save(),
    Standard=maps:without(maps:keys(externals()),Names),
    Ref=santa_store:new(),
    santa_env:store(Ref,#{}),
    santa_env:install(modules,{{cell,Ref,false},Standard,Thunks}).

import(Id,P) ->
    {{cell,Ref,false},Standard,Thunks}=Modules=santa_env:read(modules,P),
    case santa_env:fetch(Ref) of
        #{Id:=Value} -> Value;
        _ ->
            Saved=santa_env:save(),Frame=get(santa_frame),
            santa_env:reset({Standard#{modules=>Modules},#{},#{}}),
            %% The top level of a module has no frame of its own. Its errors
            %% and calls belong to the function that holds the import.
            put(santa_frame,Frame#frame{top=true,consumer=none}),
            try
                V=(element(Id,Thunks))(),
                %% The initializer may have forced other modules.
                santa_env:store(Ref,(santa_env:fetch(Ref))#{Id=>V}),V
            catch
                throw:{break,_,Err} -> throw({language,Err})
            after santa_env:reset(Saved),put(santa_frame,Frame) end
    end.

service(K,N) when is_integer(N) -> service(K,{N,N});
service(K,Shape) -> {fn,K,Shape,{service,K}}.
operator(K) -> {fn,K,{2,2},{operator,K}}.
lambda(Name,Shape,canonical,Code,Capture) ->
    Lib=case get(santa_fast) of true -> canonical;false -> true end,
    {fn,make_ref(),Shape,{user,Name,Lib,Code,Capture}};
lambda(Name,Shape,Lib,Code,Capture) ->
    {fn,make_ref(),Shape,{user,Name,Lib,Code,Capture}}.
compose({fn,_,Shape,_}=F,{fn,_,_,_}=G,_) -> {fn,make_ref(),Shape,{compose,F,G}};
compose(_,_,P) -> fail('Type',P).
coalesce(nil,B) -> B();
coalesce(A,_) -> A.
pipe(A,F,P,true) -> tail(F,[A],P);
pipe(A,F,P,false) -> call(F,[A],P).
infix(A,F,B,P,true) -> tail(F,[A,B],P);
infix(A,F,B,P,false) -> call(F,[A,B],P).
tail(F,Args,P) -> {dispatch,F,Args,site(P)}.

%% These saturated primitives cannot create locations or change lexical
%% scope. Keep partial applications and all user code on the normal driver.
call({fn,_,{1,1},{service,K}},[X]=Args,P)
  when X=/=hole, (K=:=int orelse K=:=type orelse K=:=md5 orelse K=:=upper orelse K=:=lower) ->
    builtin(K,Args,site(P));
call({fn,_,{2,2},{operator,Op}},[A,B],P) when A=/=hole,B=/=hole ->
    santa_value:op(Op,A,B,site(P));
call(F,Args,P) ->
    Saved=santa_env:save(), Frame=get(santa_frame),
    Boundary=santa_store:boundary(),
    try
        V=drive(F,Args,site(P),{none,Boundary},[]),
        santa_store:check(Boundary,V,[]),V
    after santa_env:reset(Saved),put(santa_frame,Frame) end.

drive({fn,_,_,{partial,Original,Stored}},Args,P,Parents,Pending) ->
    drive(Original,fill(Stored,Args),P,Parents,Pending);
drive({fn,_,{1,1},Target}=F,[X]=Args,P,Parents,Pending) when X=/=hole ->
    invoke({Target,F},Args,P,Parents,Pending);
drive({fn,_,{2,2},Target}=F,[X,Y]=Args,P,Parents,Pending) when X=/=hole,Y=/=hole ->
    invoke({Target,F},Args,P,Parents,Pending);
drive({fn,_,{Min,Max},Target}=F,Args,P,Parents,Pending) ->
    N=length(Args),
    if N>Max -> fail('Arity',P); true -> ok end,
    Slots=case N<Min of true -> Args++lists:duplicate(Min-N,hole);false -> Args end,
    case lists:member(hole,Slots) of
        true ->
            H=length([ok||hole<-Slots]),
            Cap=case Max of infinity -> infinity; _ -> H+Max-length(Slots) end,
            finish({fn,make_ref(),{H,Cap},{partial,F,Slots}},Pending);
        false -> invoke({Target,F},Slots,P,Parents,Pending)
    end;
drive(_,_,P,_,_) -> fail('Type',P).

fill([],Actual) -> Actual;
fill(Xs,[]) -> Xs;
fill([hole|T],[X|More]) -> [X|fill(T,More)];
fill([V|T],More) -> [V|fill(T,More)].

invoke({{user,Name,Lib,Code,Capture},Self},Args,P,{Parents,Boundary},Pending) ->
    Here=get(santa_frame),
    Library=Lib=/=false,
    Stack=case {Library,Parents} of
        {true,_} -> Parents;
        {false,none} ->
            Caller=case Here#frame.consumer of none -> P; Consumer -> Consumer end,
            [{Here#frame.name,Caller}|Here#frame.parents];
        {false,_} -> Parents
    end,
    Frame=case Library of
        true -> Here#frame{library=true,site=P};
        false -> #frame{name=Name,parents=Stack,site=P}
    end,
    put(santa_frame,Frame),
    Result=try
        case Lib of
            canonical ->
                case santa_fast:run(Name,Args,P) of
                    fallback -> Code(Capture,Args,Self);
                    Fast -> Fast
                end;
            false when is_tuple(Code) -> santa_numeric:invoke(Code,Capture,Args,Self);
            _ -> Code(Capture,Args,Self)
        end
    catch throw:{return,V} -> V end,
    case Result of
        {dispatch,F,Next,Pos} ->
            New=santa_store:check(Boundary,Result,Pending),
            drive(F,Next,Pos,{Stack,New},Pending);
        _ -> finish(Result,Pending)
    end;
invoke({{operator,Op},_},[A,B],P,_,Pending) ->
    finish(santa_value:op(Op,A,B,P),Pending);
invoke({{compose,F,G},_},Args,P,Parents,Pending) ->
    V=call(F,Args,P),drive(G,[V],P,Parents,Pending);
invoke({{memo,Ref,F},_},Args,P,Parents,Pending) ->
    {K,_}=santa_value:key(Args,P),
    case maps:find(K,santa_env:fetch(Ref)) of
        {ok,V} -> finish(V,Pending);
        error -> drive(F,Args,P,Parents,[{{cell,Ref,false},K}|Pending])
    end;
invoke({{service,K},_},Args,P,_,Pending) ->
    finish(builtin(K,Args,P),Pending).

finish(V,[]) -> V;
finish(V,[{{cell,Ref,false},K}|Rest]) ->
    santa_env:store(Ref,(santa_env:fetch(Ref))#{K=>V}),
    finish(V,Rest).

builtin(type,[X],_) -> santa_value:type(X);
builtin(int,[true],_) -> 1;
builtin(int,[false],_) -> 0;
builtin(int,[N],_) when is_integer(N) -> N;
builtin(int,[F],_) when is_float(F) -> round(F);
builtin(int,[<<C>>],_) when C>=$0,C=<$9 -> C-$0;
builtin(int,[S],P) when is_binary(S) ->
    try binary_to_integer(S)
    catch
        error:system_limit -> fail('Resource',P);
        error:badarg ->
            try binary_to_integer(santa_unicode:trim(S))
            catch error:system_limit -> fail('Resource',P); error:badarg -> nil end
    end;
builtin(uncons,[Xs],P) ->
    case santa_value:probe(Xs,P) of done -> nil; {X,T} -> [X,T] end;
builtin(unfold,[Seed,{fn,_,_,_}=F],P) -> santa_value:lazy(Seed,F,P);
builtin(memoize,[{fn,_,Shape,_}=F],_) ->
    Ref=santa_store:new(),santa_env:store(Ref,#{}),{fn,make_ref(),Shape,{memo,Ref,F}};
builtin(breakable,[{fn,_,_,_}=F],P) ->
    try call(F,[],P) catch throw:{break,Payload,_} -> Payload end;
builtin(require,[Ok,Code],P) when is_boolean(Ok),is_binary(Code) ->
    Valid=[<<"Type">>,<<"Arity">>,<<"Pattern">>,<<"Domain">>,<<"Empty">>,
           <<"Hash">>,<<"Numeric">>,<<"ZeroDivision">>,<<"Regex">>],
    case lists:member(Code,Valid) of
        false -> fail('Domain',P);
        true when Ok -> nil;
        true -> fail(binary_to_existing_atom(Code),P)
    end;
builtin(split,[<<>>,S],_) when is_binary(S) -> santa_slots:from_list(santa_unicode:units(S));
builtin(split,[Sep,S],_) when is_binary(Sep),is_binary(S) -> [santa_unicode:detach(B) || B <- binary:split(S,Sep,[global])];
builtin(upper,[S],_) when is_binary(S) -> santa_unicode:upper(S);
builtin(lower,[S],_) when is_binary(S) -> santa_unicode:lower(S);
builtin(md5,[S],_) when is_binary(S) -> binary:encode_hex(erlang:md5(S),lowercase);
builtin(K,[R,S],P) when is_binary(R),is_binary(S),(K=:=regex_match orelse K=:=regex_match_all) ->
    santa_regex:run(K,R,S,P);
builtin(puts,Xs,_) -> santa_runner:puts(Xs);
builtin(read,[Path],_) when is_binary(Path) -> santa_host:read(Path);
builtin(_,_,P) -> fail('Type',P).

ret(V,P) ->
    case get(santa_frame) of
        #frame{top=true,library=false} ->
            case V of {dispatch,F,Args,Site} -> call(F,Args,Site); _ -> ok end,
            fail('Control',P);
        _ -> throw({return,V})
    end.
break(V,P) -> throw({break,V,runtime_error('Control',site(P))}).
%% A lazy recipe retains its own site for delayed contract errors. Only
%% the outermost pull supplies the caller location for user callbacks.
%% Library frames carry it through nested pulls. A user frame starts fresh.
forcing(P,Pull) ->
    case get(santa_frame) of
        #frame{consumer=none}=Frame ->
            put(santa_frame,Frame#frame{consumer=site(P)}),
            try Pull() after put(santa_frame,Frame) end;
        _ -> Pull()
    end.

site(library) -> (get(santa_frame))#frame.site;
site(P) -> P.
origin(P) ->
    case get(santa_frame) of #frame{library=true,site=Q} -> Q; _ -> P end.
fail(Code,P) -> throw({language,runtime_error(Code,site(P))}).
runtime_error(Code,P) ->
    #frame{name=N,parents=Parents}=get(santa_frame),
    diagnostic(Code,P,[{N,P}|Parents]).
diagnostic(Code,P,Stack) ->
    #{type=>error,code=>Code,location=>point(P),message=>message(Code),
      stack=>[(point(S))#{function=>Name} || {Name,S} <- Stack]}.
%% Blame the innermost call known from outside the failed worker. Millions of
%% frames may be waiting, so keep the innermost ones and the program's.
exhausted(none) -> diagnostic('Resource',{1,1},[{(#frame{})#frame.name,{1,1}}]);
exhausted(#frame{library=false,top=false,parents=[{_,P}|_]=Stack}) -> exhausted(P,Stack);
exhausted(#frame{name=N,site=P,parents=Parents}) -> exhausted(P,[{N,P}|Parents]).
exhausted(P,Stack) ->
    {Inner,Outer}=lists:split(min(100,length(Stack)),Stack),
    diagnostic('Resource',P,Inner++case Outer of [] -> []; _ -> [lists:last(Outer)] end).
point({L,C}) -> #{line=>L,column=>C};
point({L,C,File}) -> #{line=>L,column=>C,file=>File}.
message('Import') -> <<"Cannot resolve imported module">>;
message('Syntax') -> <<"Invalid syntax">>;
message('Section') -> <<"Invalid section declaration">>;
message('Name') -> <<"Unknown or uninitialized binding">>;
message('Numeric') -> <<"Expected a finite decimal">>;
message('Immutable') -> <<"Cannot assign to an immutable binding">>;
message('Control') -> <<"Uncaught return or break">>;
message('Arity') -> <<"Too many arguments">>;
message('Domain') -> <<"Argument outside the accepted domain">>;
message('Hash') -> <<"Value cannot be used as a key">>;
message('Pattern') -> <<"Value does not match the required pattern">>;
message('Type') -> <<"Unexpected value type">>;
message('ZeroDivision') -> <<"Division by zero">>;
message('Regex') -> <<"Invalid regular expression">>;
message('Empty') -> <<"Expected a non-empty collection">>;
message('Resource') -> <<"Implementation limit exceeded">>.
