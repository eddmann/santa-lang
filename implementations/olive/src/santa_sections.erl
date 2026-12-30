%% Separate executable items and deferred suites. Every expression is
%% visited even if a test will be skipped or an arm is unreachable.
-module(santa_sections).
-export([check/2,plan/1]).
-define(PARTS,[<<"part_one">>,<<"part_two">>]).

%% Report the earliest violation in the file, whichever rule it breaks.
check(Items,Mode) ->
    case violations(Items,Mode,names(Items)) of
        [] -> ok;
        Found -> {P,Text}=hd(lists:keysort(1,Found)),throw({static,{'Section',Text},P})
    end.

names(Items) -> [N || {section,_,_,N,_} <- Items].

violations(Items,Mode,Solutions) ->
    {Found,_}=lists:mapfoldl(fun
        ({section,P,Attr,N,E},Seen) ->
            {section(P,Attr,N,E,Mode,Solutions,lists:member(N,Seen)),[N|Seen]};
        (E,Seen) -> {nested(E),Seen}
    end,[],Items),
    lists:append(Found).

%% The first rule that a section breaks describes it.
section(P,Attr,<<"test">>,E,runner,Solutions,_) ->
    [{P,marked()} || Attr=/=none,Attr=/= <<"slow">>]++case E of
        {block,_,Body} ->
            Empty=[N || N <- names(Body),lists:member(N,?PARTS)]=:=[],
            [{P,<<"This test has nothing to check.">>} || Empty]++violations(Body,test,Solutions);
        _ -> [{P,<<"`test` needs a block in braces.">>}]
    end;
section(P,Attr,N,E,Mode,Solutions,Repeated)
  when Mode=/=core,(N=:= <<"input">> orelse N=:= <<"part_one">> orelse N=:= <<"part_two">>) ->
    Unsolved=Mode=:=test andalso N=/= <<"input">> andalso not lists:member(N,Solutions),
    [{P,marked()} || Attr=/=none]++
        [{P,<<"`",N/binary,"` appears twice.">>} || Repeated]++
        [{P,<<"There is no `",N/binary,"` to test.">>} || Unsolved]++nested(E);
section(P,_,N,_,_,_,_) -> [{P,santa_message:misplaced(N)}].
marked() -> <<"Only `test` can be marked, and only as `@slow`.">>.

nested({section,P,_,N,_}) -> [{P,santa_message:misplaced(N)}];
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
