%% A persistent array serves as an indexed List. The offset lets uncons and
%% suffixes share all nodes, and the cells before it leave room to prepend.
%% Lists of one or two values always have ordinary cons representation for
%% the public step protocol. Cells past the end hold the array's default.
-module(santa_slots).
-export([new/2,from_list/1,indexed/1,size/1,get/2,set/3,assoc/3,concat/2,join/1,pieces/1,
         cut/3,cut_list/3,drop/2,longer/2,probe/1,list/1,nth/2]).
-compile({no_auto_import,[size/1]}).

%% Cons cells are cheaper to build and to traverse. A List of this size gets
%% an index only when an edit would otherwise copy at least as many cells.
-define(WIDE,128).

new(N,Value) -> {slots,array:new(N,{default,Value}),0}.
from_list(L) when length(L)>=1024 -> indexed(L);
from_list(L) -> L.
indexed(L) -> {slots,array:from_list(L,nil),0}.
size({slots,A,Off}) -> array:size(A)-Off.

%% array:relax/1 derives the capacity from the size, which is wrong for an
%% array that has been shrunk. Relax a fixed array once, before that.
extendible(A) -> case array:is_fix(A) of true -> array:relax(A); false -> A end.

get({slots,A,Off}=S,I) ->
    N=size(S),
    K=if I<0 -> N+I; true -> I end,
    if K<0; K>=N -> nil; true -> array:get(Off+K,A) end.

%% Only called for an in-bounds index.
set({slots,A,Off},K,V) -> {slots,array:set(Off+K,V,A),Off}.

%% The index has been normalized and is not negative. Gaps hold nil
%% irrespective of the default. A cons list keeps its tail.
assoc(I,V,{slots,A,Off}=S) ->
    N=size(S),
    if I<N -> set(S,I,V);
       I=:=N -> push(S,V);
       true ->
           case array:default(A) of
               nil -> {slots,array:set(Off+I,V,extendible(A)),Off};
               _ -> assoc(I,V,push(S,nil))
           end
    end;
assoc(I,V,L) when I>=?WIDE -> assoc(I,V,base(L));
assoc(I,V,L) -> replace(I,V,L).
%% Several edits may start from one list. Keep the index of the last one.
base(L) ->
    Known=case get(santa_list_base) of
        {Base,Found} -> erts_debug:same(Base,L) andalso Found;
        undefined -> false
    end,
    case Known of
        false -> S=indexed(L),put(santa_list_base,{L,S}),S;
        _ -> Known
    end.
replace(0,V,[]) -> [V];
replace(0,V,[_|T]) -> [V|T];
replace(I,V,[]) -> [nil|replace(I-1,V,[])];
replace(I,V,[X|T]) -> [X|replace(I-1,V,T)].

%% Work is proportional to the shorter side, apart from occasional rebuilds
%% that a run of edits at one end pays for in advance.
concat(A,[]) -> A;
concat([],B) -> B;
concat(A,B) when is_list(A),is_list(B) ->
    N=length(A),
    case N>=?WIDE andalso not longer(B,N div 8) of
        true -> concat(base(A),B);
        false -> A++B
    end;
concat(A,B) when is_list(B) ->
    case longer(B,size(A) div 8) of
        true -> list(A)++B;
        false -> lists:foldl(fun(V,S) -> push(S,V) end,A,B)
    end;
concat(A,B) when is_list(A) ->
    N=length(A),
    case N>size(B) of true -> A++list(B); false -> prepend(A,N,B) end;
concat({slots,A,Off}=L,{slots,B,Skip}=S) ->
    Default=array:default(B),
    case array:default(A) of
        Default ->
            Base=array:size(A),
            {slots,copy(S,Base-Skip,array:resize(Base+size(S),extendible(A))),Off};
        _ -> concat(L,list(S))
    end.

pieces(Makers) -> lists:append([Make() || Make <- Makers]).
join(Parts) ->
    case lists:all(fun erlang:is_list/1,Parts) of
        true -> from_list(lists:append(Parts));
        false -> lists:foldl(fun(P,Joined) -> concat(Joined,P) end,[],Parts)
    end.

longer([_|_],0) -> true;
longer([_|T],N) -> longer(T,N-1);
longer([],_) -> false.

%% A queue leaves consumed values before its offset. Drop them once they
%% outnumber the live ones.
push(S,V) ->
    N=size(S),
    {slots,A,Off}=case S of
        {slots,_,Used} when Used>2*N+?WIDE -> shift(S,N);
        _ -> S
    end,
    {slots,array:set(Off+N,V,extendible(A)),Off}.

prepend(L,N,{slots,A,Off}) when N=<Off ->
    {Next,_}=lists:foldl(fun(V,{Acc,I}) -> {array:set(I,V,Acc),I+1} end,{A,Off-N},L),
    {slots,Next,Off-N};
prepend(L,N,S) -> prepend(L,N,shift(S,max(N,size(S)))).

shift({slots,A,Off}=S,Room) ->
    Empty=array:new([{size,Room+size(S)},{fixed,false},{default,array:default(A)}]),
    {slots,copy(S,Room-Off,Empty),Room}.
copy({slots,A,Off},Delta,Into) ->
    array:sparse_foldl(fun
        (I,X,Acc) when I>=Off -> array:set(I+Delta,X,Acc);
        (_,_,Acc) -> Acc
    end,Into,A).

%% The values from Lo up to Hi, already clipped. Popping from the end clears
%% the popped cells.
cut(_,Lo,Hi) when Hi=<Lo -> [];
cut({slots,A,Off}=S,Lo,Hi) ->
    N=size(S),Count=Hi-Lo,
    if Count>2,N-Hi=<Count ->
           Cleared=lists:foldl(fun array:reset/2,extendible(A),lists:seq(Off+Hi,Off+N-1)),
           {slots,array:resize(Off+Hi,Cleared),Off+Lo};
       true -> [array:get(Off+I,A) || I <- lists:seq(Lo,Hi-1)]
    end.
cut_list(_,Lo,Hi) when Hi=<Lo -> [];
cut_list(L,Lo,Hi) ->
    {Kept,Rest}=split(Hi-Lo,drop(Lo,L),[]),
    case Rest=/=[] andalso Hi-Lo>=?WIDE andalso not longer(Rest,(Hi-Lo) div 8) of
        true -> indexed(Kept);
        false -> Kept
    end.
drop(0,L) -> L;
drop(_,[]) -> [];
drop(N,[_|T]) -> drop(N-1,T).
split(0,L,A) -> {lists:reverse(A),L};
split(_,[],A) -> {lists:reverse(A),[]};
split(N,[X|T],A) -> split(N-1,T,[X|A]).

probe({slots,A,I}=S) ->
    Tail=case size(S) of
        3 -> [array:get(I+1,A),array:get(I+2,A)];
        _ -> {slots,A,I+1}
    end,
    {array:get(I,A),Tail}.

%% A read far into a cons list walks it. Once such walks have taken more steps
%% than four times the length of the list at hand, a tuple of its values is a
%% small extra. That answers later reads. The cache recognizes a list by identity in constant time
%% and holds the most recent ones: always a few, and more while they are small.
%% It also has the steps so far and the count at which to compare next.
-define(VIEWS,32).
-define(CELLS,(1 bsl 22)).
nth(L,I) when I>=0,I<?WIDE -> walk(L,I);
nth(L,I) ->
    {Views,Steps,Check}=case get(santa_list_views) of
        undefined -> {[],0,16*?WIDE};
        Found -> Found
    end,
    case view(L,Views,[]) of
        {T,first} -> at(T,I);
        {T,Moved} -> put(santa_list_views,{Moved,Steps,Check}),at(T,I);
        none ->
            {K,Cost}=if I<0 -> N=length(L),{N+I,N}; true -> {I,I} end,
            Total=Steps+Cost,
            if Total<Check -> put(santa_list_views,{Views,Total,Check}),walk(L,K);
               true ->
                    case longer(L,min(Total div 4,16#ffffff)) of
                        true -> put(santa_list_views,{Views,Total,2*Total}),walk(L,K);
                        false ->
                            T=list_to_tuple(L),
                            put(santa_list_views,{recent([{L,T}|Views],0,0),0,16*?WIDE}),
                            at(T,I)
                    end
            end
    end.
view(_,[],_) -> none;
view(L,[{Known,T}=V|Rest],Seen) ->
    case erts_debug:same(Known,L) of
        true when Seen=:=[] -> {T,first};
        true -> {T,[V|lists:reverse(Seen,Rest)]};
        false -> view(L,Rest,[V|Seen])
    end.
recent([{_,T}=V|Rest],N,Cells) when N<4;N<?VIEWS,Cells+tuple_size(T)=< ?CELLS ->
    [V|recent(Rest,N+1,Cells+tuple_size(T))];
recent(_,_,_) -> [].
at(T,I) ->
    N=tuple_size(T),K=if I<0 -> N+I; true -> I end,
    if K<0;K>=N -> nil; true -> element(K+1,T) end.
walk([X|_],0) -> X;
walk([_|T],N) when N>0 -> walk(T,N-1);
walk(_,_) -> nil.

list({slots,A,0}) -> array:to_list(A);
list({slots,A,Off}) -> items(A,array:size(A)-1,Off,[]).
items(_,I,Off,Acc) when I<Off -> Acc;
items(A,I,Off,Acc) -> items(A,I-1,Off,[array:get(I,A)|Acc]).
