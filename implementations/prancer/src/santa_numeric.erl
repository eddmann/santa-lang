%% Compile a restricted, effect-free subset of Santa to a second BEAM fun.
%% Only private integer tables may be edited. The original fun remains the
%% authority for unexpected types, shadowing, resource guards and diagnostics.
-module(santa_numeric).
-export([compile/5,each/2,fold/3,invoke/4,freeze/1,read/2,indexed/2,write/2,put_slot/3,exchange/3,extend/2]).

-define(LIMIT,33554432).
%% Keep a 1 MiB prefix directly exchangeable. A larger List can use
%% two fields per word beyond that prefix. 56 bits fit a BEAM small
%% integer on a 64-bit VM, even when both fields are full.
-define(FRONT,131072).
-define(BITS,28).
-define(MASK,((1 bsl ?BITS)-1)).
-compile({inline,[decode/1,compact/1]}).
-define(TABLE,{var,1,'NumericTable'}).
-define(INDEX,{var,1,'NumericIndex'}).

decline() -> throw(unsupported).
check(true) -> ok;
check(false) -> decline().
lit(X) -> erl_parse:abstract(X).
tuple(Xs) -> {tuple,1,Xs}.
list(Xs) -> lists:foldr(fun(X,T)->{cons,1,X,T} end,{nil,1},Xs).
call(M,F,Args) -> {call,1,{remote,1,lit(M),lit(F)},Args}.
num(F,Xs) -> call(?MODULE,F,Xs).
truth(X) -> call(santa_value,truth,[X]).
choose(Test,A,B) ->
    {'case',1,truth(Test),[{clause,1,[lit(true)],[],[A]},
                           {clause,1,[lit(false)],[],[B]}]}.
fresh() ->
    I=get(santa_var),check(I<4096),put(santa_var,I+1),
    {var,1,list_to_atom("N"++integer_to_list(I))}.
bind(V,E) -> {match,1,V,E}.

%% Generated funs are closed. Captured values are unpacked once at entry;
%% runtime store tracing sees only the ordinary closure's capture descriptor.
compile(Code,{lambda,_,Params,Body},Name,Direct,Free) ->
    Scope=maps:map(fun(_,_) -> outer end,Free),
    Plans=case {Params,Body} of
        {[P],{block,_,Items}} -> [fun() -> range(P,Items,Scope) end];
        {[{bind,_,Xs}|Ps],{block,_,Items}} when Direct ->
            [fun() -> tail(Xs,Ps,Items,Name,Scope) end];
        _ -> []
    end,
    case Direct andalso is_map_key(Name,Free) of
        true -> plan(Code,Plans++[fun() -> recursive(Params,Body,Name,Scope) end]);
        false when length(Params)=:=2 ->
            plan(Code,Plans++[fun() -> reducer(Params,Body,Scope) end]);
        false -> plan(Code,Plans)
    end.

plan(Code,[]) -> Code;
plan(Code,[Make|Rest]) ->
    Saved=get(santa_var),
    try
        put(numeric_guards,#{}),
        put(numeric_scalars,#{}),
        put(numeric_writes,#{}),
        tuple([Code,Make()])
    catch throw:unsupported -> put(santa_var,Saved),plan(Code,Rest)
    after erase(numeric_guards),erase(numeric_scalars),erase(numeric_writes) end.

arguments(Params,Scope) ->
    lists:mapfoldl(fun
        ({bind,_,N},M) ->
            reserve(N,M),V=fresh(),{V,M#{N=>{local,false,V}}};
        (_,_) -> decline()
    end,Scope,Params).

%% An integer range fold with an expression-only callback has no side
%% effects to replay if a guard fails. Its accumulator stays in BEAM.
reducer(Params,Body,Scope) ->
    {[Acc,I],M}=arguments(Params,Scope),
    Result=expr(Body,M),
    {Names,Start}=fields(),
    F=fun_form([Acc,I,tuple(Start)],[Result]),
    tuple([lit(reducer),lit(Names),lit(guards()),F]).

%% Tail-only recursion becomes a local Erlang named fun. No Santa function
%% may cross this boundary as an argument, an alias or a captured scalar.
recursive(Params,Body,Name,Scope) ->
    check(length(Params)=<32),
    {Args,M}=arguments(Params,Scope#{Name:=self}),
    Result=terminal(Body,M,Name,length(Args)),
    {Names,Start}=fields(),
    Loop={named_fun,1,'Recur',[{clause,1,Args,[],[Result]}]},
    Init=fun_form([list(Args),tuple(Start)],[{call,1,Loop,Args}]),
    tuple([lit(recursive),lit(Names),lit(guards()),Init]).

terminal({branch,_,none,C,Y,N},M,F,K) ->
    choose(expr(C,M),terminal(Y,M,F,K),terminal(N,M,F,K));
terminal({block,_,[E]},M,F,K) -> terminal(E,M,F,K);
terminal({block,P,[{decl,_,false,{bind,_,N},E}|Rest]},M,F,K) ->
    reserve(N,M),V=fresh(),
    {block,1,[bind(V,expr(E,M)),terminal({block,P,Rest},M#{N=>{local,false,V}},F,K)]};
terminal({block,P,[{branch,_,none,C,{block,_,[{return,_,Y}]},{lit,_,nil}}|Rest]},M,F,K) ->
    choose(expr(C,M),terminal(Y,M,F,K),terminal({block,P,Rest},M,F,K));
terminal({return,_,E},M,F,K) -> terminal(E,M,F,K);
terminal({call,_,{var,_,F},Args},M,F,K) when length(Args)=:=K ->
    {call,1,{var,1,'Recur'},[expr(E,M) || E <- Args]};
terminal({list,_,Es},M,_,_) -> list([expr(X,M) || X <- Es]);
terminal(E,M,_,_) -> expr(E,M).

named(N,M) -> maps:get(N,M,unknown).
reserve(N,M) -> check(not is_map_key(N,M)).
library(N,M) ->
    check(named(N,M)=:=outer),
    put(numeric_guards,(get(numeric_guards))#{N=>true}).
scalar(N,M) ->
    case named(N,M) of
        outer -> capture(N);
        {local,_,V} -> V;
        _ -> decline()
    end.
capture(N) ->
    S=get(numeric_scalars),
    case S of
        #{N:=V} -> V;
        _ -> V=fresh(),put(numeric_scalars,S#{N=>V}),V
    end.
fields() -> lists:unzip(maps:to_list(get(numeric_scalars))).
guards() -> maps:keys(get(numeric_guards)).
fun_form(Args,Code) -> {'fun',1,{clauses,[{clause,1,Args,[],Code}]}}.

range(P,Body,Scope) ->
    Tables=lists:usort([N || {assign,_,N,E} <- Body, is_edit(E)]),
    {Xs,M}=case Tables of
        [X] -> check(named(X,Scope)=:=outer),{X,Scope#{X:=table}};
        [] -> {none,Scope};
        _ -> decline()
    end,
    Env=case P of
        {wild,_} -> M;
        {bind,_,K} -> reserve(K,M),M#{K=>{local,false,?INDEX}};
        _ -> decline()
    end,
    {Final,Stmts}=steps(Body,{Env#{range=>true},[]}),
    {Names,Start}=fields(),
    check(Xs=/=none orelse map_size(get(numeric_writes))>0),
    Next=[case N of {indexed,_} -> capture(N); _ -> scalar(N,Final) end || N <- Names],
    Run=range_loop(Start,Next,Stmts),
    tuple([lit(range),lit(Xs),lit(Names),lit(maps:keys(get(numeric_writes))),lit(guards()),Run]).

%% Run the whole range as a BEAM tail call. Unpack the scalar state once
%% on entry, pass it in registers and pack it only on a successful exit.
range_loop(Start,Next,Stmts) ->
    check(length(Start)=<64),
    First=fresh(),Limit=fresh(),Delta=fresh(),
    Initial=[fresh() || _ <- Start],
    Call={call,1,{var,1,'Iterate'},[{op,1,'+',?INDEX,Delta}|Next]},
    Loop={named_fun,1,'Iterate',[
        {clause,1,[?INDEX|Start],[[{op,1,'=:=',?INDEX,Limit}]],[tuple(Start)]},
        {clause,1,[?INDEX|Start],[],lists:reverse([Call|Stmts])}]},
    fun_form([First,Limit,Delta,?TABLE,tuple(Initial)],[{call,1,Loop,[First|Initial]}]).

is_edit({call,_,{var,_,<<"assoc">>},[_,_,_]}) -> true;
is_edit({bin,_,_,'|>',_,{call,_,{var,_,<<"assoc">>},[_,_]}}) -> true;
is_edit(_) -> false.

%% A simple adjacent load and replacement of the same cell can use one
%% read-modify-write. Do not move a read of the old value into its own
%% initializer, or fuse if the key changes binding at the declaration.
steps([{decl,_,Mut,{bind,_,N},{index,_,_,{var,_,T},{var,_,K}}},
       {assign,_,T,{call,_,{var,_,<<"assoc">>},[{var,_,K},{var,_,V},{var,_,T}]}}|Rest],
      {M,Code}) when N=/=K,N=/=V ->
    check(named(T,M)=:=table),library(<<"assoc">>,M),reserve(N,M),
    Old=fresh(),Swap=num(exchange,[?TABLE,scalar(K,M),scalar(V,M)]),
    steps(Rest,{M#{N=>{local,Mut,Old}},[bind(Old,Swap)|Code]});
steps([E|Rest],S) -> steps(Rest,step(E,S));
steps([],S) -> S.

step({decl,_,Mut,{bind,_,N},E},{M,Code}) ->
    reserve(N,M),V=fresh(),
    {M#{N=>{local,Mut,V}},[bind(V,expr(E,M))|Code]};
step({assign,_,N,E},{M,Code}) ->
    case named(N,M) of
        table ->
            Writes=edits(E,N,M,[]),check(Writes=/=[]),
            %% Evaluate every argument against the old table before writing.
            Store=case Writes of
                [K,V] -> num(put_slot,[?TABLE,K,V]);
                _ -> num(write,[?TABLE,list(Writes)])
            end,
            {M,[Store|Code]};
        _ -> update(N,expr(E,M),M,Code)
    end;
step({branch,_,none,Cond,{block,_,[{assign,_,N,E}]},{lit,_,nil}},{M,Code}) ->
    update(N,choose(expr(Cond,M),expr(E,M),scalar(N,M)),M,Code);
step(_,_) -> decline().

update(N,F,M,Code) ->
    case named(N,M) of
        outer ->
            scalar(N,M),put(numeric_writes,(get(numeric_writes))#{N=>true});
        {local,true,_} -> ok;
        _ -> decline()
    end,
    V=fresh(),{M#{N:={local,true,V}},[bind(V,F)|Code]}.

edits({var,_,N},N,_,Acc) -> Acc;
edits({bin,_,_,'|>',L,{call,_,{var,_,<<"assoc">>},[K,V]}},N,M,Acc) ->
    edits({call,0,{var,0,<<"assoc">>},[K,V,L]},N,M,Acc);
edits({call,_,{var,_,<<"assoc">>},[K,V,L]},N,M,Acc) ->
    library(<<"assoc">>,M),edits(L,N,M,[expr(K,M),expr(V,M)|Acc]);
edits(_,_,_,_) -> decline().

expr({group,_,E},M) -> expr(E,M);
expr({block,_,[E]},M) -> expr(E,M);
expr({lit,_,X},_) when is_integer(X);is_boolean(X);X=:=nil -> lit(X);
expr({var,_,N},M) -> scalar(N,M);
expr({branch,_,none,C,Y,N},M) -> choose(expr(C,M),expr(Y,M),expr(N,M));
expr({bin,_,_,'??',A,B},M) ->
    V=fresh(),
    {'case',1,expr(A,M),[{clause,1,[lit(nil)],[],[expr(B,M)]},{clause,1,[V],[],[V]}]};
expr({bin,_,_,Op,A,B},M) when Op=:='||'; Op=:='&&' ->
    Kind=case Op of '||' -> 'orelse'; '&&' -> 'andalso' end,
    {op,1,Kind,truth(expr(A,M)),truth(expr(B,M))};
expr({bin,_,_,Op,A,B},M) when Op=:='+';Op=:='-';Op=:='*';Op=:='==';Op=:='!=' ->
    Native=case Op of '==' -> '=:='; '!=' -> '=/='; _ -> Op end,
    {op,1,Native,expr(A,M),expr(B,M)};
expr({bin,_,_,Op,A,B},M) ->
    check(lists:member(Op,['/','%','>','<','>=','<='])),
    call(santa_value,op,[lit(Op),expr(A,M),expr(B,M),lit({1,1})]);
expr({unary,_,Op,E},M) -> call(santa_value,unary,[lit(Op),expr(E,M),lit({1,1})]);
expr({call,_,{var,_,N},[A,B]},M) when N=:= <<"min">>; N=:= <<"max">> ->
    library(N,M),
    Op=case N of <<"min">> -> min; <<"max">> -> max end,
    %% Erlang orders arbitrary terms. Check both operands first and
    %% replay on failure so Santa reports its original Type error.
    X=fresh(),Y=fresh(),
    {'case',1,tuple([expr(A,M),expr(B,M)]),[
        {clause,1,[tuple([X,Y])],[[call(erlang,is_integer,[X]),call(erlang,is_integer,[Y])]],
            [call(erlang,Op,[X,Y])]},
        {clause,1,[{var,1,'_'}],[],[call(erlang,error,[lit(badarith)])]}]};
expr({call,_,{var,_,<<"get">>},[K,X]},M) ->
    library(<<"get">>,M),expr({index,0,0,X,K},M);
expr({index,_,_,{var,_,N},K},M) ->
    case named(N,M) of
        table -> num(read,[?TABLE,expr(K,M)]);
        outer when is_map_key(range,M) -> num(indexed,[capture({indexed,N}),expr(K,M)]);
        {vector,V} -> num(read,[V,expr(K,M)]);
        _ -> decline()
    end;
expr({call,_,{var,_,<<"size">>},[{var,_,N}]},M) ->
    library(<<"size">>,M),
    case named(N,M) of
        {vector,V} -> call(array,size,[V]);
        _ -> decline()
    end;
expr(_,_) -> decline().

%% A direct self-tail call with a list accumulator can keep the growing
%% list in an indexed array. Old versions are persistent. A complex exit
%% resumes the ordinary body at the final iteration with a normal List.
tail(Xs,Ps,Body,Name,Scope) ->
    check(Xs=/=Name andalso is_map_key(Name,Scope)),
    Env=maps:remove(Name,Scope),
    reserve(Xs,Env),
    {Locals,Init}=lists:mapfoldl(fun
        ({bind,_,N},M) ->
            check(N=/=Name),reserve(N,M),V=fresh(),{V,M#{N=>{local,false,V}}};
        (_,_) -> decline()
    end,Env#{Xs=>{vector,?TABLE}},Ps),
    {Final,Items}=case lists:reverse(Body) of
        [{call,_,{var,_,Name},[Next|Args]}|Rest] when length(Args)=:=length(Ps) ->
            {{Next,Args},lists:reverse(Rest)};
        _ -> decline()
    end,
    {M,Code}=lists:foldl(fun
        ({decl,_,false,{bind,_,N},E},{Map,Acc}) ->
            check(N=/=Name),reserve(N,Map),V=fresh(),
            case append_expr(E,Xs,Map) of
                no -> {Map#{N=>{local,false,V}},[bind(V,expr(E,Map))|Acc]};
                Add -> {Map#{N=>{vector,V}},[bind(V,Add)|Acc]}
            end;
        ({branch,_,none,C,{block,_,[{return,_,_}]},{lit,_,nil}},{Map,Acc}) ->
            {Map,[choose(expr(C,Map),call(erlang,throw,[lit(resume)]),lit(nil))|Acc]};
        (_,_) -> decline()
    end,{Init,[]},Items),
    {Arg,Tail}=Final,
    Out=case Arg of
        {var,_,K} ->
            case named(K,M) of {vector,Z} when K=/=Xs -> Z;_ -> decline() end;
        _ -> case append_expr(Arg,Xs,M) of no -> decline();Add -> Add end
    end,
    Result=tuple([Out,tuple([expr(T,M)|| T <- Tail])]),
    %% Tail argument expressions may themselves introduce captures.
    {All,Inputs}=fields(),
    F=fun_form([?TABLE,tuple(Locals),tuple(Inputs)],lists:reverse([Result|Code])),
    tuple([lit(tail),lit(All),lit(guards()),F]).

append_expr({block,_,[E]},Xs,M) -> append_expr(E,Xs,M);
append_expr({branch,_,none,C,Y,N},Xs,M) ->
    case {append_expr(Y,Xs,M),append_expr(N,Xs,M)} of
        {no,no} -> no;
        {no,_} -> decline();
        {_,no} -> decline();
        {A,B} -> choose(expr(C,M),A,B)
    end;
append_expr({bin,_,_,'+',{var,_,Xs},{list,_,Items}},Xs,M) ->
    num(extend,[?TABLE,list([expr(X,M)||X<-Items])]);
append_expr({call,_,{var,_,<<"push">>},[X,{var,_,Xs}]},Xs,M) ->
    library(<<"push">>,M),num(extend,[?TABLE,list([expr(X,M)])]);
append_expr(_,_,_) -> no.

%% Only closures originating in the unmodified standard library qualify.
guards(Capture,Names) ->
    lists:foreach(fun(N) ->
        case field(Capture,N) of
            {fn,_,_,{user,N,canonical,_,_}} -> ok;
            _ -> decline()
        end
    end,Names).
field({Visible,_},N) ->
    case maps:get(N,Visible,uninitialized) of
        {cell,Id,_} -> santa_env:fetch(Id);
        X -> X
    end.
writable({Visible,_},N) ->
    case maps:get(N,Visible,none) of
        {cell,Id,true} -> Id;
        _ -> decline()
    end.
primitive(X) when is_integer(X);is_boolean(X);X=:=nil -> X;
primitive(_) -> decline().

each({fn,_,_,{user,_,false,{_,{range,Table,Names,Writes,Guards,F}},Capture}},
     {range,A,B,Inclusive}) when is_integer(B),abs(B-A)>=32 ->
    try
        guards(Capture,Guards),
        Location=case Table of none -> none; _ -> writable(Capture,Table) end,
        Refs=[{writable(Capture,N),I} || {I,N} <- lists:enumerate(Names),
                                          lists:member(N,Writes)],
        Start=list_to_tuple([input(N,Capture,abs(B-A)) || N <- Names]),
        Step=if A<B -> 1;true -> -1 end,
        End=if Inclusive -> B+Step;true -> B end,
        {Data,Final}=case Location of
            none -> {none,F(A,End,Step,none,Start)};
            _ -> run_table(field(Capture,Table),abs(End-A),
                           fun(T) -> F(A,End,Step,T,Start) end)
        end,
        %% No allocation reachable through a Santa value was mutated. From
        %% this point the table is read-only and may survive a snapshot.
        case Data of
            none -> ok;
            slots -> santa_env:store(Location,get(numeric_slots));
            _ -> santa_env:store(Location,{numeric_table,Data,get(numeric_order)})
        end,
        [santa_env:store(Ref,element(I,Final)) || {Ref,I} <- Refs],
        nil
    catch
        throw:unsupported -> fallback;
        error:Reason when Reason=:=badarith;Reason=:=system_limit -> fallback;
        throw:{language,_} -> fallback
    after erase(numeric_order),erase(numeric_slots) end;
each(_,_) -> fallback.

%% A captured List is read-only for the entire loop. Convert cons cells
%% once, keeping already indexed representations and their offsets intact.
%% Only observed elements need to be scalar. A mixed use as both scalar
%% and List fails the scalar guard and restarts ordinary execution.
input({indexed,N},Capture,Steps) ->
    case field(Capture,N) of
        {slots,_,_}=S -> S;
        {numeric_table,{Tag,_,_}=T,_} when Tag=:=list;Tag=:=pair -> T;
        L when is_list(L),length(L)=<min(16#ffffff,Steps*64) -> {flat,list_to_tuple(L)};
        _ -> decline()
    end;
input(N,Capture,_) -> primitive(field(Capture,N)).

indexed({flat,T},K) when is_integer(K) ->
    N=tuple_size(T),I=if K<0 -> N+K;true -> K end,
    if I<0;I>=N -> nil;true -> primitive(element(I+1,T)) end;
indexed({slots,_,_}=S,K) when is_integer(K) -> primitive(santa_slots:get(S,K));
indexed({Tag,_,_}=T,K) when Tag=:=list;Tag=:=pair -> read(T,K);
indexed(_,_) -> decline().

fold(Seed,{fn,_,_,{user,_,false,{_,{reducer,Names,Guards,F}},Capture}},
     {range,A,B,Inclusive}) when is_integer(B),abs(B-A)>=8 ->
    try
        guards(Capture,Guards),
        Acc=primitive(Seed),
        Inputs=list_to_tuple([primitive(field(Capture,N)) || N <- Names]),
        Step=if A<B -> 1; true -> -1 end,
        End=if Inclusive -> B+Step; true -> B end,
        reduce(A,End,Step,F,Inputs,Acc)
    catch
        throw:unsupported -> fallback;
        error:Reason when Reason=:=badarith;Reason=:=system_limit -> fallback;
        throw:{language,_} -> fallback
    end;
fold(_,_,_) -> fallback.

reduce(I,I,_,_,_,Acc) -> Acc;
reduce(I,End,Step,F,Inputs,Acc) ->
    reduce(I+Step,End,Step,F,Inputs,F(Acc,I,Inputs)).

invoke({Code,{recursive,Names,Guards,F}},Capture,Args,Self) ->
    try
        check(get(santa_fast)=:=true),
        check(get({numeric_bailout,F})=/=true),
        guards(Capture,Guards),
        lists:foreach(fun primitive/1,Args),
        Inputs=list_to_tuple([primitive(field(Capture,N)) || N <- Names]),
        F(Args,Inputs)
    catch
        throw:unsupported -> Code(Capture,Args,Self);
        %% A late failure would otherwise repeat the failed suffix at each
        %% subsequent tail dispatch. The key holds only closed module code.
        error:Reason when Reason=:=badarith;Reason=:=system_limit ->
            put({numeric_bailout,F},true),Code(Capture,Args,Self);
        throw:{language,_} -> put({numeric_bailout,F},true),Code(Capture,Args,Self)
    end;
invoke({Code,{tail,Names,Guards,F}},Capture,[Seed|Ps]=Args,Self)
  when is_list(Seed),length(Seed)=<32 ->
    Result=try
        check(get(santa_fast)=:=true),
        guards(Capture,Guards),
        Inputs=list_to_tuple([primitive(field(Capture,N)) || N <- Names]),
        Init=list_to_tuple([primitive(X) || X <- Ps]),
        loop(F,array:from_list([primitive(X)||X<-Seed]),Init,Inputs)
    catch
        throw:unsupported -> Args;
        error:Reason when Reason=:=badarith;Reason=:=system_limit -> Args;
        throw:{language,_} -> Args
    end,
    Code(Capture,Result,Self);
invoke({Code,_},Capture,Args,Self) -> Code(Capture,Args,Self).

loop(F,T,Ps,Inputs) ->
    case try F(T,Ps,Inputs) catch throw:resume -> resume end of
        resume -> [array:to_list(T)|tuple_to_list(Ps)];
        {Next,Args} -> loop(F,Next,Args,Inputs)
    end.

extend(V,[]) -> V;
extend(V,[H|T]) -> extend(array:set(array:size(V),H,V),T).

%% Compact storage is speculative, just like the loop itself. No updates
%% have escaped if a field overflows. Retry with full-width entries before
%% giving up on numeric execution for negative or large element values.
run_table(Input,Steps,Run) ->
    try
        T=prepare(Input,Steps),
        {T,Run(T)}
    catch throw:wide ->
        Wide=widen(Input),
        {Wide,Run(Wide)}
    end.
widen({slots,_,_}=S) -> dense(S,list);
widen(Table) -> filled(freeze(Table)).

dense({slots,A,Off}=S,Tag) ->
    Size=santa_slots:size(S),
    Words=case Tag of
        list -> Size;
        pair -> (Size+?FRONT+1) div 2
    end,
    T={Tag,atomics:new(Words,[]),Size},
    array:sparse_foldl(fun
        (I,V,ok) when I>=Off -> put_slot(T,I-Off,V),ok;
        (_,_,ok) -> ok
    end,ok,A),
    T.

%% Slot zero in the encoding represents absence; one represents stored nil.
%% The table has a fixed upper bound. A list edit that would grow its length
%% or an arbitrary integer outside the packed domain restarts ordinary code.
%% A few edits to a large collection must not pay for copying all of it.
prepare({numeric_table,{Tag,Ref,Size},Q},Steps) when Steps*8>=Size ->
    %% The previous loop sealed this table, and a snapshot may hold it.
    #{size:=Words}=atomics:info(Ref),
    Next=case Tag of dict -> max(Size,Steps+1); _ -> Size end,
    check(Next=< ?LIMIT),
    Copy=atomics:new(max(Words,Next-Size+Words),[]),
    copy(Words,Ref,Copy),
    put(numeric_order,Q),
    {Tag,Copy,Next};
prepare({numeric_table,_,_}=T,Steps) -> prepare(freeze(T),Steps);
prepare({slots,A,_}=S,Steps) ->
    Size=santa_slots:size(S),
    %% Keep sparse edits on the persistent tree, publishing only the last
    %% version after every iteration has succeeded. Dense loops use atomics.
    case array:default(A) of
        _ when Size> ?LIMIT; Steps*8<Size -> put(numeric_slots,S),slots;
        nil when Size>=8*?FRONT -> dense(S,pair);
        nil -> dense(S,list);
        %% A large, non-nil default cannot be represented as absent words.
        %% Keep its tree instead of copying and later freezing every cell.
        _ when Size>= ?FRONT -> put(numeric_slots,S),slots;
        _ -> prepare(santa_slots:list(S),Steps)
    end;
prepare(Xs,Steps) when is_list(Xs) ->
    case santa_slots:longer(Xs,Steps*8) of
        true -> put(numeric_slots,santa_slots:indexed(Xs)),slots;
        false -> filled(Xs)
    end;
prepare({dict,Q,M},N) when N*8>=map_size(M) ->
    Size=max(N+1,map_size(M)+1),check(Size=< ?LIMIT),
    Ref=atomics:new(Size,[]),
    queue:fold(fun(K,_) ->
        check(is_integer(K) andalso K>=0 andalso K<Size),
        {K,V}=maps:get(K,M),
        atomics:put(Ref,K+1,encode(V))
    end,ok,Q),
    put(numeric_order,Q),
    {dict,Ref,Size};
prepare(_,_) -> decline().

copy(0,_,_) -> ok;
copy(I,From,To) -> atomics:put(To,I,atomics:get(From,I)),copy(I-1,From,To).

filled(Xs) ->
    Size=length(Xs),check(Size=< ?LIMIT),
    T={list,atomics:new(max(1,Size),[]),Size},
    fill(Xs,T,0),T.
fill([],_,_) -> ok;
fill([nil|T],Data,I) -> fill(T,Data,I+1);
fill([H|T],{_,Ref,_}=Data,I) ->
    atomics:put(Ref,I+1,encode(H)),fill(T,Data,I+1).

encode(nil) -> 1;
encode(I) when is_integer(I),I>=0,I<1 bsl 62 -> I+2;
encode(I) when is_integer(I),I<0,I>=-(1 bsl 62) -> I;
encode(_) -> decline().
decode(0) -> nil;
decode(1) -> nil;
decode(I) when I>1 -> I-2;
decode(I) -> I.

read(slots,K) -> indexed(get(numeric_slots),K);
read({pair,Ref,N},K) when is_integer(K) ->
    I=if K<0 -> N+K;true -> K end,
    if I<0;I>=N -> nil; true -> pair_get(Ref,I) end;
read({Tag,Ref,N},K) when is_integer(K) ->
    I=if Tag=:=list,K<0 -> N+K;true -> K end,
    if I<0;I>=N -> nil; true -> decode(atomics:get(Ref,I+1)) end;
read(T,K) when is_integer(K) ->
    N=array:size(T),I=if K<0 -> N+K;true -> K end,
    if I<0;I>=N -> nil;true -> array:get(I,T) end;
read(_,_) -> decline().

write(_,[]) -> ok;
write(T,[K,V|Rest]) -> put_slot(T,K,V),write(T,Rest).

pair_get(Ref,K) when K< ?FRONT -> decode(atomics:get(Ref,K+1));
pair_get(Ref,K) ->
    D=atomics:get(Ref,((K+?FRONT) bsr 1)+1),
    decode(if K band 1=:=0 -> D band ?MASK;true -> D bsr ?BITS end).

compact(V) when is_integer(V),V>=0,V< ?MASK-1 -> V+2;
compact(nil) -> 1;
compact(V) when is_integer(V) -> throw(wide);
compact(_) -> decline().

exchange({pair,Ref,N},K,V) when is_integer(K),K>=0,K<N ->
    X=compact(V),
    if K< ?FRONT -> decode(atomics:exchange(Ref,K+1,X));
       true -> replace_field(Ref,K,X)
    end;
exchange({pair,_,N}=T,K,V) when is_integer(K),K<0,K>=-N ->
    exchange(T,N+K,V);
exchange({pair,_,_},_,_) -> decline();
exchange({list,Ref,N},K,V) when is_integer(K),K>=0,K<N ->
    decode(atomics:exchange(Ref,K+1,encode(V)));
exchange(T,K,V) ->
    Old=read(T,K),put_slot(T,K,V),Old.

%% Only this worker can see the private table. A get followed by a put
%% can safely replace one field while preserving its neighbour.
replace_field(Ref,K,X) ->
    I=((K+?FRONT) bsr 1)+1,
    D=atomics:get(Ref,I),
    if K band 1=:=0 ->
        atomics:put(Ref,I,(D band bnot ?MASK) bor X),
        decode(D band ?MASK);
       true ->
        atomics:put(Ref,I,(D band ?MASK) bor (X bsl ?BITS)),
        decode(D bsr ?BITS)
    end.

put_slot(slots,K,V) when is_integer(K) ->
    S=get(numeric_slots),N=santa_slots:size(S),
    I=if K<0 -> N+K;true -> K end,
    check(I>=0 andalso I<N),
    put(numeric_slots,santa_slots:set(S,I,primitive(V)));
put_slot({pair,_,_}=T,K,V) -> exchange(T,K,V),ok;
put_slot({Tag,Ref,N},K,V) when is_integer(K) ->
    I=if Tag=:=list,K<0 -> N+K;true -> K end,
    check(I>=0 andalso I<N),
    case Tag=:=dict andalso atomics:get(Ref,I+1)=:=0 of
        true -> put(numeric_order,queue:in(I,get(numeric_order)));
        false -> ok
    end,
    atomics:put(Ref,I+1,encode(V));
put_slot(_,_,_) -> decline().

freeze({numeric_table,{pair,Ref,N},_}) ->
    unpack_pair(Ref,N,[]);
freeze({numeric_table,{list,Ref,N},_}) ->
    unpack(Ref,N,[]);
freeze({numeric_table,{dict,Ref,_},Q}) ->
    M=queue:fold(fun(K,Acc) ->
        Acc#{K=>{K,decode(atomics:get(Ref,K+1))}}
    end,#{},Q),
    {dict,Q,M}.

unpack_pair(_,0,Acc) -> Acc;
unpack_pair(Ref,I,Acc) -> unpack_pair(Ref,I-1,[pair_get(Ref,I-1)|Acc]).

unpack(_,0,Acc) -> Acc;
unpack(Ref,I,Acc) -> unpack(Ref,I-1,[decode(atomics:get(Ref,I))|Acc]).
