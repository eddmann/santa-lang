%% Separate executable items and deferred suites. Every expression is
%% visited even if a test will be skipped or an arm is unreachable.
-module(santa_sections).
-export([plan/2]).

plan(Items,Mode) ->
    Names = [N || {section,_,_,N,_} <- Items],
    collect(Items,Mode,Names,[],#{},[]).

collect([],_,_,Ord,Parts,Tests) ->
    {lists:reverse(Ord),Parts,lists:reverse(Tests)};
collect([{section,P,Attr,N,E}|Rest],Mode,Names,Ord,Parts,Tests) ->
    case {Mode,N,Attr,E} of
        {runner,<<"test">>,A,{block,_,Body}} when A=:=none;A=:=<<"slow">> ->
            {Setup,Assertions,[]}=collect(Body,test,Names,[],#{},[]),
            case maps:without([input],Assertions) of
                X when map_size(X)=:=0 -> bad(P);
                _ -> ok
            end,
            collect(Rest,Mode,Names,Ord,Parts,[{A=/=none,Setup,Assertions}|Tests]);
        {M,Name,none,_} when M=:=runner;M=:=test ->
            Key=case Name of
                <<"part_one">> -> part_one;
                <<"part_two">> -> part_two;
                <<"input">> -> input;
                _ -> bad(P)
            end,
            case maps:is_key(Key,Parts) orelse
                 (M=:=test andalso Key=/=input andalso not lists:member(Name,Names)) of
                true -> bad(P);
                false -> reject_nested(E), collect(Rest,M,Names,Ord,Parts#{Key=>E},Tests)
            end;
        _ -> bad(P)
    end;
collect([E|Rest],Mode,Names,Ord,Parts,Tests) ->
    reject_nested(E),
    collect(Rest,Mode,Names,[E|Ord],Parts,Tests).

reject_nested({section,P,_,_,_}) -> bad(P);
reject_nested(T) when is_tuple(T) -> reject_nested(tuple_to_list(T));
reject_nested(L) when is_list(L) -> lists:foreach(fun reject_nested/1,L);
reject_nested(_) -> ok.

bad(P) -> throw({static,'Section',P}).
