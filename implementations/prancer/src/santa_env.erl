%% A worker owns a persistent lexical environment and a separate persistent
%% store. Immutable values live directly in the environment. Mutable cells
%% and forward declarations are indexed by fresh references in the store.
-module(santa_env).
-export([init/1,snapshot/0,restore/1,save/0,reset/1,store/2,fetch/1,
         read/2,writable/2,assign/2,bind/3,install/2,scope/1,
         reserve/1,advance/1,define/6,capture/2,enter/3,branch/4,match/2]).

init(Names) ->
    santa_store:init(),
    reset({Names,#{},#{}}).
snapshot() -> {save(),get(santa_cells)}.
restore({Env,Cells}) -> put(santa_cells,Cells),reset(Env).
save() -> get(santa_env).
reset(Env) -> put(santa_env,Env),ok.
store(Ref,V) -> put(santa_cells,(get(santa_cells))#{Ref=>V}), V.
fetch(Ref) -> maps:get(Ref,get(santa_cells),uninitialized).
scope(F) ->
    {Names,Fwd,_}=Saved=save(),
    reset({Names,Fwd,#{}}),
    V=F(),reset(Saved),V.

location(N,P) ->
    {Names,Fwd,_}=save(),
    case Names of
        #{N:=Value} -> Value;
        _ ->
            case maps:get(N,Fwd,blocked) of
                blocked -> santa_rt:say('Name',P,["Unknown name `",N,"`."]);
                Slot -> Slot
            end
    end.
read(N,P) ->
    case location(N,P) of
        {cell,Ref,_} -> checked(Ref,N,P);
        standard -> santa_rt:service(memoize,1);
        V -> V
    end.
checked(Ref,N,P) ->
    case fetch(Ref) of
        uninitialized -> santa_rt:say('Name',P,["`",N,"` has no value yet."]);
        {numeric_table,_,_}=T -> store(Ref,santa_numeric:freeze(T));
        V -> V
    end.
writable(N,P) ->
    case location(N,P) of
        {cell,Ref,Mut} ->
            checked(Ref,N,P),
            if Mut -> Ref; true -> immutable(N,P) end;
        _ -> immutable(N,P)
    end.
immutable(N,P) ->
    santa_rt:say('Immutable',P,["Cannot change `",N,"`. Declare it with `let mut` to allow that."]).
assign(Ref,X) -> store(Ref,X).

install(N,V) ->
    {Names,Fwd,Slots}=save(),
    reset({Names#{N=>V},Fwd,Slots}).
bind(Pat,Mut,X) ->
    extend(santa_pattern:bind(Pat,X),Mut), X.
extend(Bindings,Mut) ->
    {Names,Fwd,Slots}=save(),
    Added=case Mut of
        false -> Bindings;
        true -> maps:map(fun(_,V)->
            Ref=santa_store:new(),store(Ref,V),{cell,Ref,true}
        end,Bindings)
    end,
    reset({maps:merge(Names,Added),Fwd,Slots}).

%% There are three namespaces: real visible bindings, inherited forward
%% candidates and the remaining declarations of this particular body.
%% A blocked candidate masks a farther-out target but never a visible name.
reserve(Decls) ->
    {Names,Fwd,_}=save(),
    Slots=lists:foldr(fun({N,P,Mut,Kind},M) ->
        Ref=case Kind of ordinary -> blocked; _ -> {cell,santa_store:new(),Mut} end,
        M#{N=>[{P,Ref}|maps:get(N,M,[])]}
    end,#{},Decls),
    reset({Names,Fwd,Slots}).
advance(P) ->
    {Names,Fwd,Slots}=save(),
    Rest=maps:fold(fun
        (N,[{Q,_}],Acc) when Q=:=P -> maps:remove(N,Acc);
        (N,[{Q,_}|T],Acc) when Q=:=P -> Acc#{N:=T};
        (_,_,Acc) -> Acc
    end,Slots,Slots),
    reset({Names,Fwd,Rest}).

define(N,Mut,Pos,Callee,Make,P) ->
    {Names,_,Slots}=save(),
    Slot=case Pos of
        none -> {cell,santa_store:new(),Mut};
        _ -> [{Pos,Cell}|_]=maps:get(N,Slots),advance(Pos),Cell
    end,
    Eligible=Callee=:=none orelse maps:get(<<"memoize">>,Names,none)=:=standard,
    case Eligible of
        true ->
            {cell,Ref,_}=Slot,
            install(N,Slot),
            F=Make(),
            V=case Callee of none -> F; _ -> santa_rt:call(Callee,[F],P) end,
            store(Ref,V);
        false ->
            %% With memoize shadowed this is no function binding, so the
            %% lambda does not take its name.
            {fn,Id,Shape,Target}=Make(),
            Anonymous={fn,Id,Shape,setelement(2,Target,<<"<lambda>">>)},
            V=santa_rt:call(Callee,[Anonymous],P),
            extend(#{N=>V},Mut),V
    end.
capture([],Added) -> {Added,#{}};
capture(Needed,Added) ->
    {Names,Fwd,Slots}=save(),
    Visible=maps:merge(maps:with(Needed,Names),Added),
    Missing=[N || N <- Needed,not is_map_key(N,Visible)],
    Next=maps:map(fun(_,[{_,Slot}|_])->Slot end,maps:with(Missing,Slots)),
    {Visible,maps:merge(maps:with(Missing,Fwd),Next)}.
enter({Names,Fwd},[],[]) -> reset({Names,Fwd,#{}});
enter({Names,Fwd},Params,Args) ->
    reset({Names,Fwd,#{}}),
    extend(params(Params,Args,#{}),false).
params([],[],M) -> M;
params([{rest,_,P}],Xs,M) -> maps:merge(M,santa_pattern:bind(P,Xs));
params([P|Ps],[V|Vs],M) -> params(Ps,Vs,maps:merge(M,santa_pattern:bind(P,V))).

branch(_,nil,_,No) -> No();
branch(Pat,X,Yes,No) ->
    case santa_pattern:test(Pat,X,bind) of
        failed -> No();
        Bindings ->
            Saved=save(),extend(Bindings,false),
            Y=Yes(),reset(Saved),Y
    end.

match(X,Arms) ->
    Cache=make_ref(),put(Cache,#{}),
    try arms(X,Arms,Cache) after erase(Cache) end.
arms(_,[],_) -> nil;
arms(X,[Piece|Rest],Cache) when is_function(Piece) -> arms(X,Piece()++Rest,Cache);
arms(X,[{Pat,Guard,Body}|Rest],Cache) ->
    case santa_pattern:test(Pat,X,{match,Cache}) of
        failed -> arms(X,Rest,Cache);
        Bindings ->
            Saved=save(),extend(Bindings,false),
            case santa_value:truth(Guard()) of
                false -> reset(Saved),arms(X,Rest,Cache);
                true -> V=Body(),reset(Saved),V
            end
    end.
