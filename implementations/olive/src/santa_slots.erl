%% Large repetitions, splits and spreads can use a shallow persistent
%% tree. The offset lets uncons share all nodes. Lists of one or two values
%% always have ordinary cons representation for the public step protocol.
-module(santa_slots).
-export([new/2,from_list/1,size/1,get/2,set/3,push/2,concat/2,probe/1,list/1]).
-compile({no_auto_import,[size/1]}).

new(N,Value) -> {slots,array:new(N,{default,Value}),0}.
from_list(L) when length(L)>=1024 -> {slots,array:from_list(L),0};
from_list(L) -> L.
size({slots,A,Off}) -> array:size(A)-Off.

get({slots,A,Off}=S,I) ->
    N=size(S),
    K=if I<0 -> N+I; true -> I end,
    if K<0; K>=N -> nil; true -> array:get(Off+K,A) end.

%% Only called for an in-bounds index. An extension must fill gaps with
%% nil irrespective of the original default.
set({slots,A,Off},K,V) -> {slots,array:set(Off+K,V,A),Off}.

push({slots,A,Off},V) -> {slots,array:set(array:size(A),V,array:relax(A)),Off}.

%% Growing a List by a repeated value should not expand all the implicit
%% cells. Reuse the prefix tree when its default agrees with the suffix.
concat(L,{slots,B,_}=S) when is_list(L) ->
    concat({slots,array:from_list(L,array:default(B)),0},S);
concat({slots,A,Off}=L,{slots,B,Skip}=S) ->
    case array:default(A)=:=array:default(B) of
        true ->
            Base=array:size(A),
            Expanded=array:resize(Base+size(S),A),
            Joined=array:sparse_foldl(fun
                (I,X,Acc) when I>=Skip -> array:set(Base+I-Skip,X,Acc);
                (_,_,Acc) -> Acc
            end,Expanded,B),
            {slots,Joined,Off};
        false -> list(L)++list(S)
    end.

probe({slots,A,I}=S) ->
    Tail=case size(S) of
        3 -> [array:get(I+1,A),array:get(I+2,A)];
        _ -> {slots,A,I+1}
    end,
    {array:get(I,A),Tail}.

list({slots,A,0}) -> array:to_list(A);
list({slots,A,Off}) -> items(A,array:size(A)-1,Off,[]).
items(_,I,Off,Acc) when I<Off -> Acc;
items(A,I,Off,Acc) -> items(A,I-1,Off,[array:get(I,A)|Acc]).
