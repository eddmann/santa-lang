%% Plans contain compiled setup and suite thunks. Snapshots consist only
%% of the persistent environment and store, never the clock or event stream.
-module(santa_runner).
-export([run/2,puts/2]).
-define(PARTS,[part_one,part_two]).
-import(santa_value,[display/1]).

run(Module,Opts) ->
    {Setup,Suites,Tests}=Module:plan(),
    Parts=maps:from_list(Suites),
    put(santa_console,[]),
    put(santa_format,maps:get(output,Opts,text)),
    TestMode=maps:get(test,Opts,false),
    Slow=maps:get(slow,Opts,false),
    Records=[{I,S,Helpers,maps:from_list(Sections),S andalso not Slow}
             || {I,{S,Helpers,Sections}} <- lists:enumerate(Tests)],
    Shape=template(TestMode,Parts,Records),
    line(Shape),patch([replace(<<"/status">>,running)]),
    case santa_limit:run(fun() -> execute(Shape,Setup,Parts,Records,Opts) end) of
        {ok,{failed,Err}} -> abort(santa_message:complete(Err,santa_message:sources(Module)));
        {ok,Result} -> Result;
        {exhausted,Frame} -> abort(santa_rt:exhausted(Frame))
    end.

execute(Shape,Setup,Parts,Records,Opts) ->
    Start=time_ms(),
    try
        santa_rt:init(maps:get(standard,Opts,santa_standard),maps:get(host,Opts,true)),
        Result=case maps:get(type,Shape) of
            script ->
                V=Setup(),
                Value=display(V), D=time_ms()-Start,
                complete([{value,Value},{duration_ms,D}]),
                Shape#{value=>Value,duration_ms=>D};
            solution ->
                Setup(),
                _=add_input(Parts),
                Snap=snapshot([]),
                Outputs=lists:foldl(fun(K,Acc) ->
                    Acc#{K=>part(K,maps:get(K,Parts),Snap)}
                end,Shape,keys(Parts)),
                complete([]),Outputs;
            test ->
                Init=santa_env:snapshot(),
                {Rows,Summary}=lists:mapfoldl(fun(Record,Counts) ->
                    santa_env:restore(Init),
                    test(Record,Counts,Setup,Parts)
                end,maps:get(summary,Shape),Records),
                Success=maps:get(failed,Summary)=:=0,
                complete([{success,Success}]),
                Shape#{tests=>Rows,summary=>Summary,success=>Success}
        end,
        Result#{status=>complete,console=>lists:reverse(get(santa_console))}
    catch
        throw:{language,Err} -> {failed,Err};
        throw:{break,_,Err} -> {failed,Err};
        error:system_limit -> {failed,santa_rt:exhausted(undefined)}
    end.

%% At these boundaries Setup, helper and input thunks have returned.
%% Helpers can shadow program names still needed by the solution.
snapshot(Extra) ->
    case get(santa_budget) of
        infinity -> ok;
        _ -> santa_store:collect(0,[santa_env:save(),Extra])
    end,
    santa_env:snapshot().

keys(Map) -> [K || K <- ?PARTS,maps:is_key(K,Map)].
empty() -> #{status=>pending,value=>null,duration_ms=>null}.
template(true,_,Tests) ->
    Counts=#{total=>length(Tests),passed=>0,failed=>0,skipped=>0},
    #{type=>test,status=>pending,summary=>Counts,tests=>[row(R)||R<-Tests],
      success=>null,console=>[]};
template(false,Parts,_) ->
    case keys(Parts) of
        [] -> (empty())#{type=>script,console=>[]};
        Ks -> maps:merge(#{type=>solution,status=>pending,console=>[]},
                         maps:from_keys(Ks,empty()))
    end.
row({I,Slow,_,Sections,Skip}) ->
    Base=#{index=>I,slow=>Slow,status=>pending},
    case Skip of true -> Base;false -> maps:merge(Base,maps:from_keys(keys(Sections),null)) end.

add_input(Map) ->
    case maps:find(input,Map) of
        error -> none;
        {ok,F} -> V=santa_env:scope(F),santa_env:install(<<"input">>,V),{input,V}
    end.

part(K,F,Snap) ->
    santa_env:restore(Snap),
    Path=path(K),
    patch([replace(<<Path/binary,"/status">>,running)]),
    Start=time_ms(),
    V=santa_env:scope(F), D=time_ms()-Start,
    Child=#{status=>complete,value=>display(V),duration_ms=>D},
    patch([replace(Path,Child)]),
    show({part,K,Child}),
    Child.

test({I,_,Helpers,Sections,Skip}=Record,Counts,Setup,Parts) ->
    Path= <<"/tests/",(integer_to_binary(I-1))/binary>>,
    Base=row(Record),
    {Out,Key}=case Skip of
        true -> {Base#{status=>skipped},skipped};
        false ->
            patch([replace(<<Path/binary,"/status">>,running)]),
            Setup(),Program=santa_env:save(),
            Helpers(),
            Input=add_input(Sections),
            Snapshot=snapshot(Program),
            Assertions=[{K,assertion(K,Program,Input,Snapshot,Sections,Parts)}
                        || K <- keys(Sections)],
            Passed=lists:all(fun({_,R})->maps:get(passed,R) end,Assertions),
            {maps:merge(Base#{status=>complete},maps:from_list(Assertions)),
             case Passed of true -> passed;false -> failed end}
    end,
    N=maps:get(Key,Counts)+1,
    patch([replace(Path,Out),replace(<<"/summary",(path(Key))/binary>>,N)]),
    show({test,Out}),
    {Out,Counts#{Key:=N}}.

assertion(K,Program,Input,Snapshot,Sections,Parts) ->
    santa_env:restore(Snapshot),
    Expected=santa_env:scope(maps:get(K,Sections)),
    santa_env:restore(Snapshot),
    santa_env:reset(Program),
    case Input of none -> ok; {input,V} -> santa_env:install(<<"input">>,V) end,
    Actual=santa_env:scope(maps:get(K,Parts)),
    Passed=santa_value:equal(Expected,Actual),
    #{expected=>display(Expected),actual=>display(Actual),passed=>Passed}.

puts([],_) -> nil;
puts(Xs,P) ->
    Msg=santa_value:string(lists:join(<<" ">>,[santa_value:text(V)||V<-Xs]),P),
    Event=#{message=>Msg,timestamp_ms=>time_ms()},
    put(santa_console,[Event|get(santa_console)]),
    case get(santa_format) of
        text -> santa_cli:write(out,[Msg,$\n]);
        _ -> patch([add(<<"/console/-">>,Event)])
    end,nil.

time_ms() -> erlang:monotonic_time(millisecond)-get(santa_start).
line(X) ->
    case get(santa_format) of jsonl -> santa_cli:json(X); _ -> ok end.
%% Text output keeps what finished before a later failure.
show(Finished) ->
    case get(santa_format) of text -> santa_cli:text(Finished); _ -> ok end.
path(K) -> <<"/",(atom_to_binary(K))/binary>>.
replace(Path,V) -> #{op=>replace,path=>Path,value=>V}.
add(Path,V) -> #{op=>add,path=>Path,value=>V}.
patch(X) -> line(X).
complete(Fields) ->
    patch([replace(path(K),V)||{K,V}<-Fields]++[replace(<<"/status">>,complete)]).
abort(Err) ->
    patch([replace(<<"/status">>,error),add(<<"/error">>,maps:remove(type,Err))]),Err.
