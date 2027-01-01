%% Serial Unix socket adapter for running thousands of CLI processes on
%% one warm VM. Each request gets its own monitored process and fresh store.
-module(santa_bridge).
-export([main/0,transport/1]).

main() ->
    logger:set_primary_config(level,emergency),
    [Socket,Library]=init:get_plain_arguments(),
    %% Warm the compiler before the first timed request. Each request still
    %% reads its configured file and reuses code only for identical bytes.
    standard(unicode:characters_to_binary(Library)),
    {ok,L}=gen_tcp:listen(0,[binary,{active,false},{packet,4},{ifaddr,{local,Socket}}]),
    accept(L).

accept(L) ->
    {ok,S}=gen_tcp:accept(L),
    case gen_tcp:recv(S,0,10000) of
        {ok,<<"stop">>} -> gen_tcp:close(S),gen_tcp:close(L),halt();
        {ok,B} ->
            {Pid,M}=spawn_monitor(fun() -> worker(S,B) end),
            receive
                {'DOWN',M,process,Pid,normal} -> ok;
                {'DOWN',M,process,Pid,_} -> gen_tcp:send(S,<<2,70>>)
            after 120000 ->
                exit(Pid,kill),receive {'DOWN',M,process,Pid,_}->ok end
            end;
        _ -> ok
    end,
    gen_tcp:close(S),
    accept(L).

fields(0,B,Acc) -> {lists:reverse(Acc),B};
fields(N,B,Acc) ->
    [H,T]=binary:split(B,<<0>>),
    fields(N-1,T,[H|Acc]).

worker(S,<<Core,Argc:32,B/binary>>) ->
    {[Cwd,Token,Origin,Lib|Args],Stdin}=fields(Argc+4,B,[]),
    Send=fun(Channel,Data) ->
        N=case Channel of out -> 0;err -> 1 end,
        ok=gen_tcp:send(S,<<N,Data/binary>>),
        {ok,<<>>}=gen_tcp:recv(S,0,30000)
    end,
    Mode=case Core of 1 -> core;0 -> runner end,
    Exit=try
        Standard=standard(Lib),
        Context=#{mode=>Mode,standard=>Standard,cwd=>Cwd,send=>Send,
                  token=>Token,stdin=>fun()->Stdin end,
                  transport=>transport(Origin)},
        santa_cli:invoke(Args,Context)
    catch
        throw:library_error -> Send(err,<<"Cannot load source library\n">>),1;
        K:_:Stack ->
            Sites=[{M,F}||{M,F,_,_}<-Stack],
            Send(err,iolist_to_binary(io_lib:format("~p ~p~n",[K,Sites]))),70
    end,
    gen_tcp:send(S,<<2,Exit>>).

standard(<<>>) -> santa_standard;
standard(Path) ->
    case file:read_file(Path) of
        {ok,Source} ->
            case persistent_term:get({?MODULE,library},none) of
                Source -> santa_fixture_library;
                _ ->
                    santa_compile:load(santa_fixture_library,Source,library),
                    persistent_term:put({?MODULE,library},Source),
                    santa_fixture_library
            end;
        _ -> throw(library_error)
    end.

%% This test-only client can route only to IPv4 loopback. Requests are
%% constructed by santa_host before transport translation. Explicitly
%% preserve the logical Host header at the translated origin.
transport(Origin) ->
    fun(URL,H) ->
        case uri_string:parse(URL) of
            #{scheme:= <<"https">>,host:= <<"adventofcode.com">>}=Parts ->
                case maps:get(port,Parts,443)=:=443 andalso loopback(Origin) of
                    true ->
                        Logical=maps:without([scheme,host,port],Parts),
                        Target=uri_string:recompose(maps:merge(uri_string:parse(Origin),Logical)),
                        santa_host:request(Target,[{"host","adventofcode.com"}|H]);
                    false -> nil
                end;
            _ ->
                case loopback(URL) of true -> santa_host:request(URL,H);false -> nil end
        end
    end.

loopback(U) ->
    case uri_string:parse(U) of
        #{scheme:= <<"http">>,host:= <<"127.0.0.1">>,port:=Port} when is_integer(Port) -> true;
        _ -> false
    end.
