%% Values, operators and the probe protocol. Integers, floats, binaries
%% and cons lists have their native BEAM representations. Ordered maps keep
%% first representatives separately from typed, order-independent keys.
-module(santa_value).
-export([type/1,truth/1,display/1,text/1,string/2,equal/2,op/4,unary/3,
         empty/1,key/2,add/3,entries/1,lookup/2,without/2,union_items/3,
         index/3,probe/2,materialize/2,positions/2,replay/2,lazy/3]).
-import(santa_rt,[fail/2,say/3,misuse/3]).

type(nil) -> <<"Nil">>;
type(B) when is_boolean(B) -> <<"Boolean">>;
type(I) when is_integer(I) -> <<"Integer">>;
type(F) when is_float(F) -> <<"Decimal">>;
type(S) when is_binary(S) -> <<"String">>;
type({slots,_,_}) -> <<"List">>;
type(L) when is_list(L) -> <<"List">>;
type({set,_,_}) -> <<"Set">>;
type({dict,_,_}) -> <<"Dictionary">>;
type({range,_,absent,_}) -> <<"UnboundedRange">>;
type({range,_,_,_}) -> <<"BoundedRange">>;
type({lazy,_,_}) -> <<"LazySequence">>;
type({fn,_,_,_}) -> <<"Function">>.

truth(nil) -> false;
truth(false) -> false;
truth(0) -> false;
truth(X) when X==0.0 -> false;
truth(<<>>) -> false;
truth([]) -> false;
truth({K,_,M}) when K=:=dict;K=:=set -> map_size(M)>0;
truth(_) -> true.

empty(Tag) -> {Tag,queue:new(),#{}}.
key(K,P) -> {hash(K,P),K}.
hash({set,_,M},_) -> {set,maps:map(fun(_,_) -> true end,M)};
hash({slots,_,_}=S,P) -> hash(santa_slots:list(S),P);
hash(L,P) when is_list(L) -> [hash(X,P) || X <- L];
hash(X,P) when is_tuple(X) ->
    say('Hash',P,["Cannot use ",santa_message:kind(X)," as a key or a Set member."]);
hash(X,_) when X==0.0,is_float(X) -> 0.0;
hash(X,_) -> X.

add({Tag,Q,M},{H,K},V) ->
    case M of
        #{H:={Original,_}} -> {Tag,Q,M#{H:={Original,V}}};
        _ -> {Tag,queue:in(H,Q),M#{H=>{K,V}}}
    end.
entries({_,Q,M}) -> [maps:get(H,M) || H <- queue:to_list(Q)].
lookup({_,_,M},Hash) -> maps:find(Hash,M).

%% Search from the nearer end. A program often takes back what it added last.
unqueue(H,{Rear,Front}=Q) ->
    case nearer(H,Rear,Front) of
        rear -> queue:delete_r(H,Q);
        front -> queue:delete(H,Q)
    end.
nearer(H,[H|_],_) -> rear;
nearer(H,_,[H|_]) -> front;
nearer(H,[_|Rear],[_|Front]) -> nearer(H,Rear,Front);
nearer(_,[],_) -> front;
nearer(_,_,[]) -> rear.

without({dict,Q,M},Keys) ->
    Rest=maps:without(Keys,M),
    {dict,queue:filter(fun(H)->maps:is_key(H,Rest) end,Q),Rest}.

union_items(Acc,Xs,P) ->
    case probe(Xs,P) of
        done -> Acc;
        {X,T} -> union_items(add(Acc,key(X,P),true),T,P)
    end.

equal({K,_,A},{K,_,B}) when K=:=dict;K=:=set ->
    map_size(A)=:=map_size(B) andalso subset(maps:iterator(A),B);
equal({slots,_,_}=S,{slots,_,_}=T) ->
    S=:=T orelse (santa_slots:size(S)=:=santa_slots:size(T) andalso
                 equal(santa_slots:list(S),santa_slots:list(T)));
equal({slots,_,_}=S,L) when is_list(L) ->
    santa_slots:size(S)=:=length(L) andalso equal(santa_slots:list(S),L);
equal(L,{slots,_,_}=S) when is_list(L) -> equal(S,L);
equal([X|Xs],[Y|Ys]) -> equal(X,Y) andalso equal(Xs,Ys);
equal({fn,I,_,_},{fn,J,_,_}) -> I=:=J;
equal({lazy,I,_},{lazy,J,_}) -> I=:=J;
equal(A,B) -> A=:=B.
subset(It,B) ->
    case maps:next(It) of
        none -> true;
        {H,{_,X},Next} ->
            case B of
                #{H:={_,Y}} -> equal(X,Y) andalso subset(Next,B);
                _ -> false
            end
    end.

unary('!',X,_) -> not truth(X);
unary('-',X,_) when is_number(X) -> normalize(-X);
unary(K,X,P) -> misuse(K,[X],P).

op('==',A,B,_) -> equal(A,B);
op('!=',A,B,_) -> not equal(A,B);
op(K,A,B,_) when (K=:='<') orelse (K=:='<=') orelse (K=:='>') orelse (K=:='>='),
                 is_number(A) andalso is_number(B) orelse is_binary(A) andalso is_binary(B) ->
    case K of '<' -> A<B; '<=' -> A=<B; '>' -> A>B; '>=' -> A>=B end;
op('..',A,B,_) when is_integer(A), (is_integer(B) orelse B=:=absent) -> {range,A,B,false};
op('..=',A,B,_) when is_integer(A),is_integer(B) -> {range,A,B,true};
op('+',S,B,P) when is_binary(S) ->
    T=text(B),
    N=byte_size(S)+byte_size(T),
    %% Appending in place gives every result at least 256 bytes. That pays off
    %% for a String that keeps growing, not for a million short ones.
    if N=<64 -> iolist_to_binary([S,T]);
       true ->
           santa_limit:fits(N) orelse fail('Resource',P),
           <<S/binary,T/binary>>
    end;
op('+',A,B,_) when (is_list(A) orelse element(1,A)=:=slots) andalso
                   (is_list(B) orelse element(1,B)=:=slots) -> santa_slots:concat(A,B);
op('+',{K,_,_}=A,{K,Q,M},_) when K=:=set;K=:=dict ->
    queue:fold(fun(H,Acc) ->
        {Key,V}=maps:get(H,M), add(Acc,{H,Key},V)
    end,A,Q);
op('-',{set,Q,M}=A,{set,_,B},_) ->
    Gone=if map_size(B)<map_size(M) -> [H || H <- maps:keys(B),is_map_key(H,M)];
            true -> [H || H <- maps:keys(M),is_map_key(H,B)]
         end,
    case length(Gone) of
        0 -> A;
        %% Finding a few in the queue is cheaper than looking up every member.
        N when N=<8 -> {set,lists:foldl(fun unqueue/2,Q,Gone),maps:without(Gone,M)};
        _ -> {set,queue:filter(fun(H)->not is_map_key(H,B) end,Q),maps:without(Gone,M)}
    end;
op('*',{slots,_,_}=A,N,P) when is_integer(N) ->
    if N<0 -> negative(P);
       N>16#7fffffff -> fail('Resource',P);
       N=:=0 -> [];
       N=:=1 -> A;
       true -> op('*',santa_slots:list(A),N,P)
    end;
op('*',A,N,P) when (is_binary(A) orelse is_list(A)),is_integer(N) ->
    Fits=if is_binary(A) -> santa_limit:fits(byte_size(A)*N);
            tl(A)=:=[] -> true;
            true -> santa_limit:fits(length(A)*N*16)
         end,
    if
        N<0 -> negative(P);
        A=:=[] orelse A=:=<<>> -> A;
        N>16#7fffffff; not Fits -> fail('Resource',P);
        is_binary(A) -> binary:copy(A,N);
        is_list(A),tl(A)=:=[],N>=1024 -> santa_slots:new(N,hd(A));
        is_list(A),tl(A)=:=[] -> lists:duplicate(N,hd(A));
        true -> lists:append(lists:duplicate(N,A))
    end;
op(K,A,B,P) when is_integer(A),is_integer(B) ->
    case K of
        '+' -> try A+B catch error:system_limit -> fail('Resource',P) end;
        '-' -> try A-B catch error:system_limit -> fail('Resource',P) end;
        '*' -> try A*B catch error:system_limit -> fail('Resource',P) end;
        _ when B=:=0 -> fail('ZeroDivision',P);
        '/' -> floor_div(A,B);
        '%' -> A-B*floor_div(A,B)
    end;
op(K,A,B,P) when is_number(A),is_number(B),
                 (K=:='+' orelse K=:='-' orelse K=:='*' orelse K=:='/') ->
    if K=:='/',B==0 -> fail('ZeroDivision',P); true -> ok end,
    try
        X=decimal(A), Y=decimal(B),
        normalize(case K of '+' -> X+Y; '-' -> X-Y; '*' -> X*Y; '/' -> X/Y end)
    catch
        error:badarith -> fail('Numeric',P);
        error:badarg -> fail('Numeric',P)
    end;
op(K,A,B,P) -> misuse(K,[A,B],P).
negative(P) ->
    case santa_rt:site(P) of
        {lib,_,_}=Q -> fail('Domain',Q);
        Q -> say('Domain',Q,santa_message:range('*'))
    end.
floor_div(A,B) ->
    Q=A div B,
    case A rem B of
        0 -> Q;
        _ when (A<0) =/= (B<0) -> Q-1;
        _ -> Q
    end.
decimal(X) when is_float(X) -> X;
decimal(I) when abs(I)<9007199254740992 -> float(I);
decimal(I) -> binary_to_float(<<(integer_to_binary(I))/binary,".0">>).
normalize(F) when is_float(F), F==0 -> 0.0;
normalize(X) -> X.

%% A lazy cursor is a pure recipe. Replaying a previously inspected prefix
%% never calls the original producer for those observations.
lazy(Seed,F,P) -> {lazy,make_ref(),{step,Seed,F,santa_rt:site(P)}}.
replay(Prefix,Tail) -> {lazy,make_ref(),{replay,Prefix,Tail}}.

probe({slots,_,_}=S,_) -> santa_slots:probe(S);
probe([],_) -> done;
probe([H|T],_) -> {H,T};
probe(<<>>,_) -> done;
probe(S,_) when is_binary(S) -> santa_unicode:first(S);
probe({Tag,Q,M},_) when Tag=:=dict; Tag=:=set ->
    case queue:out(Q) of
        {empty,_} -> done;
        {{value,H},R} ->
            {{K,V},Rest}=maps:take(H,M),
            X=case Tag of dict -> [K,V]; set -> K end,
            {X,{Tag,R,Rest}}
    end;
probe({range,A,absent,_},_) -> {A,{range,A+1,absent,false}};
probe({range,A,A,false},_) -> done;
probe({range,A,A,true},_) -> {A,{range,A,A,false}};
probe({range,A,B,I},_) -> {A,{range,A+step(A,B),B,I}};
probe({lazy,_,{replay,[X|Xs],T}},_) -> {X,replay(Xs,T)};
probe({lazy,_,{replay,[],done}},_) -> done;
probe({lazy,_,{replay,[],T}},P) -> probe(T,P);
probe({lazy,_,{native,State,Site}},P) ->
    santa_rt:forcing(P,fun() -> santa_fast:pull(State,Site) end);
probe({lazy,_,{step,Seed,F,Site}},P) ->
    case santa_rt:forcing(P,fun() -> santa_rt:call(F,[Seed],Site) end) of
        nil -> done;
        [X,Next] -> {X,lazy(Next,F,Site)};
        _ -> fail('Pattern',Site)
    end;
probe(X,P) ->
    case santa_rt:site(P) of
        {lib,_,_}=Q -> fail('Type',Q);
        Q -> say('Type',Q,santa_message:spread(X))
    end.

step(A,B) when A>B -> -1;
step(_,_) -> 1.

%% A List in either representation. Only materialize promises cons cells.
positions({slots,_,_}=S,_) -> S;
positions(Xs,P) -> materialize(Xs,P).
materialize({slots,_,_}=S,_) -> santa_slots:list(S);
materialize(L,_) when is_list(L) -> L;
materialize(S,_) when is_binary(S) -> santa_unicode:units(S);
materialize({set,_,_}=S,_) -> [K || {K,_} <- entries(S)];
materialize({dict,_,_}=D,_) -> [[K,V] || {K,V} <- entries(D)];
materialize(Xs,P) -> collect(Xs,P,[],santa_store:boundary()).
collect(Xs,P,A,B) ->
    case probe(Xs,P) of
        done -> lists:reverse(A);
        {V,T} -> Next=[V|A],collect(T,P,Next,santa_store:check(B,T,Next))
    end.

index({K,_,_}=Map,X,P) when K=:=set;K=:=dict ->
    case lookup(Map,hash(X,P)) of
        error -> nil;
        {ok,_} when K=:=set -> X;
        {ok,{_,V}} -> V
    end;
index({slots,_,_}=S,I,_) when is_integer(I) -> santa_slots:get(S,I);
index({slots,_,_}=S,{range,A,B,C},_) ->
    N=santa_slots:size(S),Lo=clip(norm(A,N),N),
    Hi=case B of absent -> N; _ -> clip(norm(B,N)+inc(C),N) end,
    santa_slots:cut(S,Lo,Hi);
%% Dropping a short prefix needs neither the length nor an index.
index(S,{range,A,absent,_},_) when is_binary(S),A>=0,A<64 -> santa_unicode:drop(S,A);
index(S,{range,A,B,C},_) when is_binary(S) ->
    {N,View}=santa_unicode:view(S),
    Lo=clip(norm(A,N),N),
    Hi=case B of absent -> N; _ -> clip(norm(B,N)+inc(C),N) end,
    santa_unicode:slice(S,View,Lo,Hi);
%% Do not measure the List when both bounds count from the start.
index(L,{range,A,absent,_},_) when is_list(L),A>=0 -> santa_slots:drop(A,L);
index(L,{range,A,B,C},_) when is_list(L),A>=0,is_integer(B),B>=0 ->
    santa_slots:cut_list(L,A,B+inc(C));
index(L,{range,A,B,C},_) when is_list(L) ->
    N=length(L),
    Lo=clip(norm(A,N),N),
    case B of
        absent -> lists:nthtail(Lo,L);
        _ -> santa_slots:cut_list(L,Lo,clip(norm(B,N)+inc(C),N))
    end;
index(Xs,I,P) when not is_integer(I) -> missing(Xs,I,P);
index({range,A,absent,_},I,_) when I>=0 -> A+I;
index({range,A,B,C},I,_) when is_integer(B) ->
    N=abs(B-A)+inc(C), J=norm(I,N),
    if J<0;J>=N -> nil; true -> A+step(A,B)*J end;
index(L,I,_) when is_list(L) -> santa_slots:nth(L,I);
index(S,I,_) when is_binary(S) -> santa_unicode:at(S,I);
index({Tag,_,_}=Xs,I,P) when Tag=/=lazy -> missing(Xs,I,P);
index(Xs,I,P) when not is_tuple(Xs);element(1,Xs)=:=fn -> missing(Xs,I,P);
index(Xs,I,P) when I<0 ->
    L=materialize(Xs,P),
    case length(L)+I of J when J<0 -> nil; J -> lists:nth(J+1,L) end;
index(Xs,I,P) ->
    case probe(Xs,P) of
        done -> nil;
        {X,_} when I=:=0 -> X;
        {_,T} -> index(T,I-1,P)
    end.
missing(Xs,I,P) ->
    case santa_rt:site(P) of
        {lib,_,_}=Q -> fail('Type',Q);
        Q -> say('Type',Q,santa_message:lookup(I,Xs))
    end.
norm(I,N) when I<0 -> I+N;
norm(I,_) -> I.
clip(X,N) -> max(0,min(X,N)).
inc(true) -> 1;
inc(false) -> 0.

%% A String from parts, which may repeat a long one many times.
string(Parts,P) ->
    santa_limit:fits(iolist_size(Parts)) orelse fail('Resource',P),
    iolist_to_binary(Parts).
text(B) when is_binary(B) -> B;
text(X) -> display(X).
display(X) -> iolist_to_binary(show(X)).
show(X) when is_atom(X) -> atom_to_binary(X);
show(I) when is_integer(I) -> integer_to_binary(I);
show(F) when is_float(F), F==0 -> "0.0";
show(F) when is_float(F), F<0 -> [$-,show(-F)];
show(F) when is_float(F) -> fixed(float_to_binary(F,[short]));
show(S) when is_binary(S) -> [$",escape(S),$"];
show({slots,_,_}=S) -> show(santa_slots:list(S));
show(L) when is_list(L) -> ["[",join([show(X)||X<-L]),"]"];
show({set,_,_}=S) -> ["#[",join([show(K)||{K,_}<-entries(S)]),"]"];
show({dict,_,_}=D) -> ["#{",join([[show(K),": ",show(V)]||{K,V}<-entries(D)]),"}"];
show({range,A,absent,_}) -> [show(A),".."];
show({range,A,B,I}) -> [show(A),case I of true -> "..=";false -> ".." end,show(B)];
show({lazy,_,_}) -> "<LazySequence>";
show({fn,_,_,_}) -> "<Function>".
join(Xs) -> lists:join(", ",Xs).

escape(S) -> [case C of
    $" -> "\\\""; $\\ -> "\\\\"; $\n -> "\\n"; $\r -> "\\r"; $\t -> "\\t";
    $\b -> "\\b"; $\f -> "\\f"; _ -> C
end || <<C>> <= S].

fixed(Bin) ->
    case binary:split(Bin,<<"e">>) of
        [X] -> X;
        [M,E] ->
            [A,B]=binary:split(M,<<".">>),
            Digits=string:trim(<<A/binary,B/binary>>,trailing,"0"),
            Point=byte_size(A)+binary_to_integer(E),
            N=byte_size(Digits),
            if
                Point=<0 -> ["0.",binary:copy(<<"0">>,-Point),Digits];
                Point>=N -> [Digits,binary:copy(<<"0">>,Point-N),".0"];
                true -> <<L:Point/binary,R/binary>>=Digits,[L,$.,R]
            end
    end.
