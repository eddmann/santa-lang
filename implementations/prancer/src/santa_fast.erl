%% Called only for saturated closures compiled from the exact santa-lang 2.0 library.
%% A fallback is selected before any probes, callbacks or mutations.
-module(santa_fast).
-export([run/3,pull/2]).
-import(santa_value,[key/2,add/3,probe/2,truth/1,empty/1]).
-import(santa_rt,[fail/2,call/3]).

run(<<"id">>,[X],_) -> X;
run(<<"uncons">>,[Xs],P) ->
    case probe(Xs,P) of done -> nil; {X,T} -> [X,T] end;
run(<<"min">>,[A,B],_) when is_integer(A),is_integer(B) -> min(A,B);
run(<<"max">>,[A,B],_) when is_integer(A),is_integer(B) -> max(A,B);
run(<<"lines">>,[S],_) when is_binary(S) ->
    Text=binary:replace(S,<<"\r\n">>,<<"\n">>,[global]),
    Fields=case lists:reverse(binary:split(Text,<<"\n">>,[global])) of
        [<<>>|Tail] -> lists:reverse(Tail);
        Rev -> lists:reverse(Rev)
    end,
    [santa_unicode:detach(B) || B <- Fields];
run(<<"replace">>,[Old,New,S],P) when is_binary(Old),Old=/= <<>>,is_binary(New),is_binary(S) ->
    Grown=byte_size(New)-byte_size(Old),
    %% Count the matches only where the most there can be would not fit.
    santa_limit:fits(byte_size(S)+max(0,Grown)*(byte_size(S) div byte_size(Old))) orelse
        santa_limit:fits(byte_size(S)+Grown*length(binary:matches(S,Old))) orelse fail('Resource',P),
    binary:replace(S,Old,New,[global]);
run(<<"includes?">>,[Xs,X],P) -> contains(Xs,X,P);
run(<<"excludes?">>,[Xs,X],P) ->
    case contains(Xs,X,P) of fallback -> fallback; B -> not B end;
run(<<"get">>,[K,Xs],P) -> santa_value:index(Xs,K,P);
run(<<"size">>,[{slots,_,_}=S],_) -> santa_slots:size(S);
run(<<"size">>,[L],_) when is_list(L) -> length(L);
run(<<"size">>,[{Tag,_,M}],_) when Tag=:=set;Tag=:=dict -> map_size(M);
run(<<"size">>,[{range,A,B,Inc}],_) when is_integer(B) -> abs(B-A)+inc(Inc);
run(<<"size">>,[S],_) when is_binary(S) -> santa_unicode:size(S);
run(<<"keys">>,[{dict,_,_}=D],_) -> [K || {K,_} <- santa_value:entries(D)];
run(<<"values">>,[{dict,_,_}=D],_) -> [V || {_,V} <- santa_value:entries(D)];
run(<<"push">>,[X,Xs],_) when is_list(Xs);element(1,Xs)=:=slots -> santa_slots:concat(Xs,[X]);
run(<<"push">>,[X,{set,_,_}=S],P) -> add(S,key(X,P),true);
run(<<"push">>,[[K,X],{dict,_,_}=D],P) -> add(D,key(K,P),X);
run(<<"assoc">>,[K,X,{dict,_,_}=D],P) -> add(D,key(K,P),X);
run(<<"assoc">>,[I,X,L],P) when is_integer(I),is_list(L);is_integer(I),element(1,L)=:=slots ->
    assoc(place(I,L,P),X,L,P);
run(<<"update">>,[K,{fn,_,_,_}=F,{dict,_,_}=D],P) ->
    {H,_}=Pair=key(K,P),
    X=case santa_value:lookup(D,H) of error -> nil; {ok,{_,V}} -> V end,
    add(D,Pair,call(F,[X],P));
run(<<"update">>,[I,{fn,_,_,_}=F,L],P)
  when is_integer(I),is_list(L);is_integer(I),element(1,L)=:=slots ->
    J=place(I,L,P),
    assoc(J,call(F,[santa_value:index(L,J,P)],P),L,P);
run(<<"into">>,[[],S],_) when is_binary(S),byte_size(S)>=1024 ->
    santa_slots:from_list(santa_unicode:units(S));
run(<<"into">>,[L,Xs],P) when is_list(L);element(1,L)=:=slots ->
    santa_slots:concat(L,santa_value:positions(Xs,P));
run(<<"into">>,[B,Xs],P) when is_binary(B) ->
    santa_value:string([B|build(text,Xs,[],P,santa_store:boundary())],P);
run(<<"into">>,[{Tag,_,_}=T,Xs],P) when Tag=:=set; Tag=:=dict ->
    build(Tag,Xs,T,P,santa_store:boundary());
run(<<"join">>,[_,{dict,_,_}],_) -> fallback;
run(<<"join">>,[Sep,Xs],P) when is_binary(Sep) ->
    Items=santa_value:materialize(Xs,P),
    santa_value:string(lists:join(Sep,[santa_value:text(X) || X <- Items]),P);
%% Retain the existing whole-list fast paths after an indexed split
%% or spread. Prefixes use direct indexing without flattening the input.
run(Op,[{slots,_,_}=S],P) when Op=:= <<"sum">>;Op=:= <<"reverse">> ->
    run(Op,[santa_slots:list(S)],P);
run(Op,[N,{slots,_,_}=S],P) when Op=:= <<"chunk">>,is_integer(N),N>0;
                                  Op=:= <<"rotate">>,is_integer(N);
                                  Op=:= <<"sort">>,element(1,N)=:=fn ->
    run(Op,[N,santa_slots:list(S)],P);
run(<<"take">>,[N,{slots,_,_}=S],P) when is_integer(N),N>=0 ->
    santa_value:index(S,{range,0,N,false},P);
run(<<"sum">>,[{range,_,B,_}=Xs],_) when is_integer(B) -> range_sum(Xs);
run(<<"fold">>,[Seed,{fn,_,_,{operator,'+'}},{range,_,B,_}=Xs],_)
  when is_integer(Seed),is_integer(B) -> Seed+range_sum(Xs);
run(<<"sum">>,[L],P) when is_list(L) ->
    Zero=lists:foldl(fun
        (X,Z) when is_integer(X) -> Z;
        (X,_) when is_float(X) -> 0.0;
        (_,_) -> fail('Type',P)
    end,0,L),
    lists:foldl(fun(X,A)->santa_value:op('+',A,X,P) end,Zero,L);
run(<<"chunk">>,[N,L],_) when is_integer(N),N>0,is_list(L) ->
    chunks(L,N,N,[],[]);
run(<<"chunk">>,[N,{set,_,_}=S],P) when is_integer(N),N>0 ->
    chunks(santa_value:materialize(S,P),N,N,[],[]);
run(<<"chunk">>,[N,S],_) when is_integer(N),N>0,is_binary(S) ->
    [iolist_to_binary(C) || C <- chunks(santa_unicode:units(S),N,N,[],[])];
run(<<"take">>,[N,L],_) when is_integer(N),N>=0,is_list(L) -> lists:sublist(L,N);
run(<<"take">>,[N,Xs],P) when is_integer(N),N>=0,
          (element(1,Xs)=:=range orelse element(1,Xs)=:=lazy orelse element(1,Xs)=:=set) ->
    take(N,Xs,P,[],santa_store:boundary());
run(<<"skip">>,[N,L],_) when is_integer(N),N>=0,is_list(L) -> santa_slots:drop(N,L);
run(<<"take">>,[N,S],_) when is_integer(N),N>=0,is_binary(S) ->
    santa_unicode:prefix(S,N);
run(<<"skip">>,[N,S],_) when is_integer(N),N>=0,is_binary(S) ->
    santa_unicode:drop(S,N);
run(<<"rotate">>,[N,L],_) when is_integer(N),is_list(L) ->
    case length(L) of
        0 -> [];
        Size ->
            case N rem Size of
                0 -> L;
                R ->
                    {A,B}=lists:split(if R<0 -> -R;true -> Size-R end,L),
                    B++A
            end
    end;
run(<<"reverse">>,[Xs],_) when is_list(Xs) -> lists:reverse(Xs);
run(<<"reverse">>,[S],_) when is_binary(S) ->
    iolist_to_binary(lists:reverse(santa_unicode:units(S)));
run(<<"sort">>,[{fn,_,_,_}=F,Xs],P) when is_list(Xs) ->
    sort([[X] || X <- Xs],F,P);
%% Both collect their input into a List first. Doing that here keeps the
%% library's indexed steps off a cons list.
run(<<"reverse">>,[Xs],P) ->
    case sequence(Xs) of
        true -> lists:reverse(santa_value:materialize(Xs,P));
        false -> fallback
    end;
run(<<"sort">>=Op,[{fn,_,_,_}=F,Xs],P) ->
    case sequence(Xs) of
        true -> run(Op,[F,santa_value:materialize(Xs,P)],P);
        false -> fallback
    end;
run(<<"scan">>,[Seed,{fn,_,_,_}=F,Xs],P)
  when is_list(Xs);is_binary(Xs);element(1,Xs)=:=slots;element(1,Xs)=:=set;element(1,Xs)=:=dict ->
    try scan(Xs,[Seed],F,P,santa_store:boundary())
    catch throw:{break,V,_} -> V end;
%% A step per skipped value would be wasted on a range.
run(<<"skip">>,[N,{range,A,absent,_}],P) when is_integer(N),N>=0 ->
    cursor({replay,{range,A+N,absent,false}},P);
run(<<"skip">>=Op,[N,{lazy,_,{native,{replay,Range},_}}],P) when is_integer(N),N>=0 ->
    run(Op,[N,Range],P);
run(<<"skip">>,[N,{range,A,B,Inc}=Xs],_) when is_integer(N),N>=0,is_integer(B) ->
    Size=abs(B-A)+inc(Inc),
    if N=:=0 -> Xs;
       N>=Size -> {range,B,B,false};
       A<B -> {range,A+N,B,Inc};
       true -> {range,A-N,B,Inc}
    end;
run(Op,[{fn,_,_,_}=F,Xs],P) when Op=:= <<"map">>;Op=:= <<"filter">>;
                                    Op=:= <<"filter_map">>;Op=:= <<"transform">> ->
    case Xs of
        {Tag,_,_} when Tag=:=dict;Tag=:=set ->
            transform(Op,F,Xs,empty(Tag),P,santa_store:boundary());
        _ when is_list(Xs);is_binary(Xs);element(1,Xs)=:=slots ->
            transform(Op,F,Xs,[],P,santa_store:boundary());
        {range,_,_,_} -> cursor({transform,Op,F,Xs},P);
        {lazy,_,_} -> cursor({transform,Op,F,Xs},P);
        _ -> fallback
    end;
run(<<"zip">>,Columns,P) ->
    case lists:all(fun sequence/1,Columns) of
        false -> fallback;
        true ->
            Stream=cursor({zip,Columns},P),
            case lists:any(fun lazy/1,Columns) of
                true -> Stream;
                false -> santa_value:materialize(Stream,P)
            end
    end;
run(<<"cycle">>,[Xs],P) ->
    case sequence(Xs) of
        false -> fallback;
        true ->
            Items=santa_value:materialize(Xs,P),
            cursor({cycle,Items,Items},P)
    end;
run(<<"flat_map">>,[{fn,_,_,_}=F,Xs],P) ->
    Stream=cursor({flat,F,Xs,[]},P),
    case lazy(Xs) of
        true -> Stream;
        false -> santa_value:materialize(Stream,P)
    end;
run(<<"each">>,[{fn,_,_,_}=F,Xs],P) ->
    case santa_numeric:each(F,Xs) of
        fallback ->
            try search(each,F,Xs,P,nil,santa_store:boundary())
            catch throw:{break,_,_} -> nil end;
        nil -> nil
    end;
run(<<"reduce">>,[{fn,_,_,_}=F,Xs],P) ->
    try
        case probe(Xs,P) of
            done -> fail('Empty',P);
            {X,T} -> fold(T,item(Xs,X),F,P,santa_store:boundary())
        end
    catch throw:{break,V,_} -> V end;
run(Op,[{fn,_,_,_}=F,Xs],P) when Op=:= <<"find">>;Op=:= <<"find_map">>;
                                    Op=:= <<"count">>;Op=:= <<"all?">>;Op=:= <<"any?">> ->
    Initial=case Op of
        <<"count">> -> 0;
        <<"all?">> -> true;
        <<"any?">> -> false;
        _ -> nil
    end,
    search(Op,F,Xs,P,Initial,santa_store:boundary());
run(<<"fold">>,[Seed,{fn,_,_,_}=F,Xs],P) ->
    case santa_numeric:fold(Seed,F,Xs) of
        fallback ->
            try fold(Xs,Seed,F,P,santa_store:boundary())
            catch throw:{break,V,_} -> V end;
        Result -> Result
    end;
run(<<"bit_and">>,[A,B],_) when is_integer(A),is_integer(B) -> A band B;
run(<<"bit_or">>,[A,B],_) when is_integer(A),is_integer(B) -> A bor B;
run(<<"bit_xor">>,[A,B],_) when is_integer(A),is_integer(B) -> A bxor B;
run(<<"bit_not">>,[A],_) when is_integer(A) -> bnot A;
run(<<"bit_shift_left">>,[A,N],P) when is_integer(A),is_integer(N),N>=0 ->
    try A bsl N catch error:system_limit -> fail('Resource',P) end;
run(<<"bit_shift_right">>,[A,N],_) when is_integer(A),is_integer(N),N>=0 -> A bsr N;
run(_,_,_) -> fallback.

range_sum({range,A,B,Inc}) ->
    Count=abs(A-B)+inc(Inc),
    Last=if Inc -> B; A<B -> B-1; true -> B+1 end,
    (A+Last)*Count div 2.

item({dict,_,_},[_,X]) -> X;
item(_,X) -> X.

search(Op,F,Xs,P,A,B) ->
    case probe(Xs,P) of
        done -> A;
        {Pair,T} ->
            X=item(Xs,Pair),Y=call(F,[X],P),
            case {Op,truth(Y)} of
                {<<"find">>,true} -> X;
                {<<"find_map">>,_} when Y=/=nil -> Y;
                {<<"all?">>,false} -> false;
                {<<"any?">>,true} -> true;
                {<<"count">>,true} -> search(Op,F,T,P,A+1,santa_store:check(B,T,[]));
                _ -> search(Op,F,T,P,A,santa_store:check(B,T,[]))
            end
    end.

lazy({range,_,_,_}) -> true;
lazy({lazy,_,_}) -> true;
lazy(_) -> false.
sequence({set,_,_}) -> true;
sequence(X) -> positional(X) orelse is_binary(X).
positional({slots,_,_}) -> true;
positional(X) -> is_list(X) orelse lazy(X).

%% These recipes are persistent data. Repeating a probe repeats all user
%% effects, and the store tracer can see captured functions, inputs and tails.
cursor(State,P) -> {lazy,make_ref(),{native,State,P}}.

pull({cycle,[],[]},_) -> done;
pull({replay,Xs},P) ->
    {X,T}=probe(Xs,P),{X,cursor({replay,T},P)};
pull({cycle,Items,[]},P) -> pull({cycle,Items,Items},P);
pull({cycle,Items,[H|T]},P) -> {H,cursor({cycle,Items,T},P)};
pull({zip,Columns},P) -> zip(Columns,P,[],[]);
pull(State,P) -> pull(State,P,santa_store:boundary()).

zip([],P,Row,Tails) -> {lists:reverse(Row),cursor({zip,lists:reverse(Tails)},P)};
zip([X|Xs],P,Row,Tails) ->
    case probe(X,P) of
        done -> done;
        {V,T} -> zip(Xs,P,[V|Row],[T|Tails])
    end.

pull({transform,Op,F,Xs},P,B) ->
    case probe(Xs,P) of
        done -> done;
        {X,T} ->
            Next={transform,Op,F,T},
            case output(Op,X,call(F,[X],P),P) of
                skip -> pull(Next,P,santa_store:check(B,Next,[]));
                [V] -> {V,cursor(Next,P)}
            end
    end;
pull({flat,F,Xs,Inner},P,B) ->
    case probe(Inner,P) of
        {V,T} -> {V,cursor({flat,F,Xs,T},P)};
        done ->
            case probe(Xs,P) of
                done -> done;
                {X,Rest} ->
                    Group=call(F,[item(Xs,X)],P),
                    case positional(Group) of
                        true ->
                            Next={flat,F,Rest,Group},
                            pull(Next,P,santa_store:check(B,Next,[]));
                        false -> fail('Type',P)
                    end
            end
    end.

contains({Tag,_,M},X,P) when Tag=:=dict;Tag=:=set ->
    {H,_}=key(X,P),maps:is_key(H,M);
contains(L,X,_) when is_list(L) -> lists:any(fun(V)->santa_value:equal(V,X) end,L);
contains(S,X,_) when is_binary(S),is_binary(X) -> X=:= <<>> orelse binary:match(S,X)=/=nomatch;
contains({range,_,_,_},X,_) when not is_integer(X) -> false;
contains({range,A,absent,_},X,_) -> X>=A;
contains({range,A,B,Inc},X,_) when A=<B -> X>=A andalso X<B+inc(Inc);
contains({range,A,B,Inc},X,_) -> X=<A andalso X>B-inc(Inc);
contains(_,_,_) -> fallback.

inc(true) -> 1;
inc(false) -> 0.
chunks(L,N,0,C,A) -> chunks(L,N,N,[],[lists:reverse(C)|A]);
chunks([],_,_,[],A) -> lists:reverse(A);
chunks([],_,_,C,A) -> lists:reverse([lists:reverse(C)|A]);
chunks([X|T],N,K,C,A) -> chunks(T,N,K-1,[X|C],A).

take(0,_,_,A,_) -> lists:reverse(A);
take(N,Xs,P,A,B) ->
    case probe(Xs,P) of
        done -> lists:reverse(A);
        {V,T} ->
            Next=[V|A],
            take(N-1,T,P,Next,santa_store:check(B,T,Next))
    end.

place(I,_,_) when I>=0 -> I;
place(I,L,P) ->
    Size=case L of {slots,_,_} -> santa_slots:size(L); _ -> length(L) end,
    if Size+I<0 -> fail('Domain',P); true -> Size+I end.
%% No List reaches this index, so the edit would fill a gap.
assoc(I,_,_,P) when I>16#7fffffff -> fail('Resource',P);
assoc(I,V,L,_) -> santa_slots:assoc(I,V,L).

build(Tag,Xs,A,P,B) ->
    case probe(Xs,P) of
        done when Tag=:=text -> lists:reverse(A);
        done -> A;
        {X,T} ->
            Next=case Tag of
                text -> [santa_value:text(X)|A];
                set -> add(A,key(X,P),true);
                dict -> case X of
                    [K,V] -> add(A,key(K,P),V);
                    _ -> fail('Pattern',P)
                end
            end,
            build(Tag,T,Next,P,santa_store:check(B,T,Next))
    end.

fold(Xs,A,F,P,B) ->
    case probe(Xs,P) of
        done -> A;
        {X,T} ->
            V=item(Xs,X),
            Next=call(F,[A,V],P),
            fold(T,Next,F,P,santa_store:check(B,T,Next))
    end.

scan(Xs,[Last|_]=A,F,P,B) ->
    case probe(Xs,P) of
        done -> lists:reverse(A);
        {X,T} ->
            Next=[call(F,[Last,item(Xs,X)],P)|A],
            scan(T,Next,F,P,santa_store:check(B,T,Next))
    end.

transform(Op,F,Xs,A,P,B) ->
    case probe(Xs,P) of
        done when is_list(A) -> lists:reverse(A);
        done -> A;
        {Item,T} ->
            {K,X}=case A of {dict,_,_} -> [Key,V]=Item,{Key,V}; _ -> {nil,Item} end,
            Y=call(F,[X],P),
            Next=case output(Op,X,Y,P) of
                skip -> A;
                [Z] when is_list(A) -> [Z|A];
                [Z] when element(1,A)=:=set -> add(A,key(Z,P),true);
                [Z] -> add(A,key(K,P),Z)
            end,
            transform(Op,F,T,Next,P,santa_store:check(B,T,Next))
    end.

output(<<"map">>,_,Y,_) -> [Y];
output(<<"filter">>,X,Y,_) -> case truth(Y) of true -> [X];false -> skip end;
output(_,_,nil,_) -> skip;
output(<<"filter_map">>,_,Y,_) -> [Y];
output(<<"transform">>,_,[_]=Y,_) -> Y;
output(_,_,_,P) -> fail('Pattern',P).

%% The source compares the right head to the left, merging adjacent pairs
%% of runs left-to-right on every pass. Comparator effects are observable.
sort([],_,_) -> [];
sort([L],_,_) -> L;
sort(Runs,F,P) -> sort(pass(Runs,F,P,santa_store:boundary()),F,P).
pass([A,B|T],F,P,Mark) ->
    {Run,Next}=merge(A,B,F,P,[],Mark),
    [Run|pass(T,F,P,Next)];
pass(T,_,_,_) -> T.
merge([],R,_,_,A,Mark) -> {lists:reverse(A,R),Mark};
merge(L,[],_,_,A,Mark) -> {lists:reverse(A,L),Mark};
merge([X|Xs]=L,[Y|Ys]=R,F,P,A,Mark) ->
    Right=case call(F,[Y,X],P) of
        B when is_boolean(B) -> B;
        N when is_integer(N) -> N<0;
        _ -> fail('Type',P)
    end,
    %% Both input runs and the comparator predate the pass. Only older
    %% locations can carry comparator-created handles to the next step.
    Next=santa_store:check(Mark,[],[]),
    case Right of
        true -> merge(L,Ys,F,P,[Y|A],Next);
        false -> merge(Xs,R,F,P,[X|A],Next)
    end.
