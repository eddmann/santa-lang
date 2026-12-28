%% Separate executable items and deferred suites. Every expression is
%% visited even if a test will be skipped or an arm is unreachable.
-module(santa_sections).
-export([check/2,plan/1]).
-define(PARTS,[<<"part_one">>,<<"part_two">>]).

%% Report the earliest violation in the file, whichever rule it breaks.
check(Items,Mode) ->
    case violations(Items,Mode,names(Items)) of
        [] -> ok;
        Found -> throw({static,'Section',lists:min(Found)})
    end.

names(Items) -> [N || {section,_,_,N,_} <- Items].

violations(Items,Mode,Solutions) ->
    {Found,_}=lists:mapfoldl(fun
        ({section,P,Attr,N,E},Seen) ->
            {section(P,Attr,N,E,Mode,Solutions,lists:member(N,Seen)),[N|Seen]};
        (E,Seen) -> {nested(E),Seen}
    end,[],Items),
    lists:append(Found).

section(P,Attr,<<"test">>,{block,_,Body},runner,Solutions,_) when Attr=:=none;Attr=:= <<"slow">> ->
    Missing=[P || [N || N <- names(Body),lists:member(N,?PARTS)]=:=[]],
    Missing++violations(Body,test,Solutions);
section(P,none,N,E,Mode,Solutions,Repeated) when Mode=:=runner;Mode=:=test ->
    Known=N=:= <<"input">> orelse
        (lists:member(N,?PARTS) andalso (Mode=:=runner orelse lists:member(N,Solutions))),
    [P || Repeated orelse not Known]++nested(E);
section(P,_,_,_,_,_,_) -> [P].

nested({section,P,_,_,_}) -> [P];
nested(T) when is_tuple(T) -> nested(tuple_to_list(T));
nested(L) when is_list(L) -> lists:flatmap(fun nested/1,L);
nested(_) -> [].

%% Only for checked items.
plan(Items) ->
    {Setup,Parts}=split(Items),
    Tests=[begin
        {Helpers,Assertions}=split(Body),{Attr=/=none,Helpers,Assertions}
    end || {section,_,Attr,<<"test">>,{block,_,Body}} <- Items],
    {Setup,Parts,Tests}.

split(Items) ->
    {[E || E <- Items,element(1,E)=/=section],
     maps:from_list([{binary_to_existing_atom(N),E} || {section,_,_,N,E} <- Items,N=/= <<"test">>])}.
