%% Structural binding is transactional. A mismatch is private to a single
%% test and cannot intercept a language error raised by a producer.
-module(santa_pattern).
-export([bind/2,test/3]).

bind({bind,_,N},V) -> #{N=>V};
bind({wild,_},_) -> #{};
bind(P,V) ->
    try visit(P,V,bind,[],#{})
    catch throw:{mismatch,Code,Pos,Wanted,X} ->
        case santa_rt:origin(Pos) of
            {lib,_,_}=Site -> santa_rt:fail(Code,Site);
            Site -> santa_rt:say(Code,Site,santa_message:mismatch(Wanted,X))
        end
    end.
test(P,V,Mode) ->
    try visit(P,V,Mode,[],#{})
    catch
        throw:mismatch -> failed;
        throw:{mismatch,_,_,_,_} -> failed
    end.
check(true) -> ok;
check(false) -> throw(mismatch).
%% Only these can fail in a required binding, which describes the value.
mismatch(Code,P,Wanted,X) -> throw({mismatch,Code,P,Wanted,X}).

visit(none,_,_,_,B) -> B;
visit({wild,_},_,_,_,B) -> B;
visit({bind,_,N},X,_,_,B) -> B#{N=>X};
visit({lit,_,C},X,_,_,B) -> check(santa_value:equal(X,C)),B;
visit({tag,P,Tag,Pat},X,M,Path,B) ->
    case santa_value:type(X) of
        Tag -> visit(Pat,X,M,Path,B);
        _ -> mismatch('Type',P,Tag,X)
    end;
visit({interval,_,A,End,Incl},X,_,_,B) ->
    Valid=if
        not is_integer(X) -> false;
        End=:=absent -> X>=A;
        End>=A -> X>=A andalso (X<End orelse (Incl andalso X=:=End));
        true -> X=<A andalso (X>End orelse (Incl andalso X=:=End))
    end,
    check(Valid),B;
visit({fields,P,Fields,Rest},X,M,Path,B) ->
    case X of {dict,_,_} -> ok; _ -> mismatch('Pattern',P,<<"Dictionary">>,X) end,
    B1=lists:foldl(fun({K,Pat},Acc) ->
        V=case santa_value:lookup(X,K) of
            {ok,{_,Y}} -> Y;
            error -> check(M=:=bind),nil
        end,
        visit(Pat,V,M,[K|Path],Acc)
    end,B,Fields),
    case Rest of
        {bind,_,N} -> B1#{N=>santa_value:without(X,[K||{K,_}<-Fields])};
        _ -> B1
    end;
visit({bracket,P,Pre,Rest,Post},X,M,Path,B) ->
    case X of
        L when M=/=bind, (is_list(L) orelse element(1,L)=:=slots) ->
            check(fits(L,length(Pre)+length(Post),Rest));
        {slots,_,_} -> ok;
        L when is_list(L) -> ok;
        {range,_,_,_} -> ok;
        {lazy,_,_} -> ok;
        _ -> mismatch('Pattern',P,<<"List">>,X)
    end,
    {T,I,B1}=prefix(Pre,X,0,M,Path,B,P),
    case {Rest,Post} of
        {none,[]} when M=:=bind -> B1;
        {none,[]} -> check(pull(T,I,M,Path,P)=:=done),B1;
        {{wild,_},[]} -> B1;
        {{bind,_,N1},[]} -> B1#{N1=>tail(T,I,M,Path)};
        _ ->
            Values=remaining(T,I,M,Path,[],P),
            Count=length(Values)-length(Post),
            check(Count>=0 orelse M=:=bind),
            {Mid,Last}=lists:split(max(0,Count),Values),
            B2=visit(Rest,Mid,M,Path,B1),
            Pad=lists:duplicate(max(0,-Count),nil),
            {_,_,Out}=prefix(Post,Pad++Last,I+Count,M,Path,B2,P),
            Out
    end.

%% Look no further than the pattern does. Recursion over a List tests every
%% suffix, and measuring each would take quadratic time.
fits({slots,_,_}=S,N,none) -> santa_slots:size(S)=:=N;
fits({slots,_,_}=S,N,_) -> santa_slots:size(S)>=N;
fits(L,N,none) -> not santa_slots:longer(L,N) andalso length(L)=:=N;
fits(L,N,_) -> N=:=0 orelse santa_slots:longer(L,N-1).

prefix([],Xs,I,_,_,B,_) -> {Xs,I,B};
prefix([P|Ps],Xs,I,M,Path,B,At) ->
    {H,T}=case pull(Xs,I,M,Path,At) of
        done ->
            check(M=:=bind),
            {nil,exhausted(Xs)};
        Pair -> Pair
    end,
    Bindings=visit(P,H,M,[I|Path],B),
    prefix(Ps,T,I+1,M,Path,Bindings,At).
exhausted({lazy,_,_}) -> santa_value:replay([],done);
exhausted(Xs) -> Xs.

remaining(Xs,I,M,Path,A,At) ->
    case pull(Xs,I,M,Path,At) of
        done -> lists:reverse(A);
        {X,T} -> remaining(T,I+1,M,Path,[X|A],At)
    end.

%% Lazy observations are keyed by absolute structural path. Only lazy
%% cursors can perform work, so concrete values need no observation table.
pull({lazy,_,_}=Xs,I,{match,Ref},Path,At) ->
    Key=[I|Path],Cache=get(Ref),
    case Cache of
        #{Key:=Pair} -> Pair;
        _ ->
            Pair=santa_value:probe(Xs,santa_rt:origin(At)),
            put(Ref,Cache#{Key=>Pair}),Pair
    end;
pull({lazy,_,_}=Xs,_,_,_,At) -> santa_value:probe(Xs,santa_rt:origin(At));
pull(Xs,_,_,_,At) -> santa_value:probe(Xs,At).

tail({lazy,_,_}=Xs,I,{match,Ref},Path) -> freeze(Xs,I,Path,get(Ref),[]);
tail({lazy,_,_}=Xs,_,_,_) -> santa_value:replay([],Xs);
tail(Xs,_,_,_) -> Xs.
freeze(Xs,I,Path,Cache,A) ->
    case maps:find([I|Path],Cache) of
        error -> santa_value:replay(lists:reverse(A),Xs);
        {ok,done} -> santa_value:replay(lists:reverse(A),done);
        {ok,{V,T}} -> freeze(T,I+1,Path,Cache,[V|A])
    end.
