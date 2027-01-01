%% One trusted client, one loaded module. Compile only Santa source. An
%% entire request, including the runner and its store, dies before another
%% request may replace the program. No table of path-derived module atoms.
-module(santa_persistent).
-export([main/0]).

main() ->
    logger:set_primary_config(level,emergency),
    io:setopts(standard_io,[binary,{encoding,latin1}]),
    io:setopts(standard_error,[binary,{encoding,latin1}]),
    reply(#{type=>ready,protocol=>1}),
    loop(1,none,open_port({fd,0,1},[binary,eof,in,{line,65536}])).

reply(X) -> file:write(standard_io,[json:encode(X),$\n]).
output(out,Bytes) -> file:write(standard_io,Bytes);
output(err,Bytes) -> file:write(standard_error,Bytes).

%% A line as bytes. A last one without an end counts too.
line(Port,Read) ->
    receive
        {Port,{data,{noeol,Part}}} -> line(Port,<<Read/binary,Part/binary>>);
        {Port,{data,{eol,Part}}} -> <<Read/binary,Part/binary>>;
        {Port,eof} when Read=:= <<>> -> eof;
        {Port,eof} -> self() ! {Port,eof},Read
    end.

loop(Id,Previous,Port) ->
    case line(Port,<<>>) of
        eof -> halt(0);
        Line ->
            [Command|_]=binary:split(Line,<<"\r">>),
            {Pid,Ref}=spawn_monitor(fun() ->
                exit({result,request(Command,Previous)})
            end),
            {Status,Hit,Next}=receive
                {'DOWN',Ref,process,Pid,{result,Answer}} -> Answer;
                {'DOWN',Ref,process,Pid,_} -> {2,false,none}
            end,
            reply(#{type=>done,id=>Id,exit=>Status,cache_hit=>Hit}),
            loop(Id+1,Next,Port)
    end.

request(<<":prepare ",Path/binary>>,Previous) -> prepare(Path,Previous,true);
request(Path,Previous) -> prepare(Path,Previous,false).

prepare(Path,Previous,Only) ->
    Start=erlang:monotonic_time(millisecond),
    case file:read_file(Path) of
        {ok,Source} ->
            try
                %% A byte-identical entry can link to different dependencies.
                %% Resolve these before reusing any compiled code.
                Input=case binary:match(Source,<<"import">>) of
                    nomatch -> Source;
                    _ -> {resolved,santa_imports:resolve({file,Path,Source},runner)}
                end,
                Hit=Previous=:=Input,
                case Hit of
                    false -> santa_compile:load(santa_program,Input,runner);
                    true -> ok
                end,
                Status=case Only of
                    true -> 0;
                    false ->
                        Context=#{start=>Start,mode=>runner,send=>fun output/2,
                                  prepared=>filename:dirname(filename:absname(Path))},
                        santa_cli:invoke([<<"-o">>,<<"jsonl">>],Context)
                end,
                {Status,Hit,Input}
            catch
                throw:{static,Code,Site} ->
                    reply(santa_rt:diagnostic(Code,Site,[])),{2,false,none}
            end;
        {error,_} -> {1,false,Previous}
    end.
