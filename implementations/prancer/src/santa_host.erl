%% CLI read/1. Test transports are supplied by the separate adapter as a
%% function at the request boundary. The production CLI has no mock switch.
-module(santa_host).
-export([read/1,request/2]).

read(Path) ->
    try
        case Path of
            <<"aoc://",Spec/binary>> -> puzzle(Spec);
            _ ->
                case string:lowercase(hd(binary:split(Path,<<"://">>))) of
                    Scheme when byte_size(Scheme)<byte_size(Path),
                                (Scheme=:= <<"http">> orelse Scheme=:= <<"https">>) -> http(Path,5);
                    _ -> local(Path)
                end
        end
    catch _:_ -> nil end.

base_path(Path) -> filename:absname(Path,get(santa_base)).
local(Path) ->
    case file:read_file(base_path(Path)) of
        {ok,B} -> decode(B);
        _ -> nil
    end.
decode(B) ->
    case unicode:characters_to_binary(B,utf8,utf8) of
        X when is_binary(X) -> X;
        _ -> nil
    end.

puzzle(Spec) ->
    case re:run(Spec,<<"\\A([0-9]{4})/([0-9]+)\\z">>,[{capture,all_but_first,binary}]) of
        {match,[Year,Day]} ->
            D=binary_to_integer(Day),
            if Year>= <<"2015">>,D>=1,D=<25 -> cached(Year,integer_to_binary(D));
               true -> nil
            end;
        _ -> nil
    end.
cached(Y,D) ->
    Path=base_path(<<"aoc",Y/binary,"_day",D/binary,".input">>),
    case file:read_file(Path) of
        {ok,Bytes} -> decode(Bytes);
        {error,E} when E=:=enoent;E=:=eisdir -> authenticated(Y,D,Path,get(santa_token));
        _ -> nil
    end.
authenticated(_,_,_,<<>>) -> nil;
authenticated(Y,D,Path,Token) ->
    URL= <<"https://adventofcode.com/",Y/binary,"/day/",D/binary,"/input">>,
    %% RFC 6265 cookie-octet. Do not admit control characters or another
    %% cookie through the token.
    case re:run(Token,<<"\\A[\\x21\\x23-\\x2b\\x2d-\\x3a\\x3c-\\x5b\\x5d-\\x7e]+\\z">>) of
        nomatch -> nil;
        _ ->
            Headers=[{"cookie","session="++binary_to_list(Token)}],
            case get_response(URL,Headers) of
                {Status,_,Body} when Status>=200,Status<300 ->
                    case decode(Body) of
                        nil -> nil;
                        V ->
                            cache(Path,V),
                            V
                    end;
                _ -> nil
            end
    end.

%% The next run trusts whatever is at Path, so only a complete file may
%% appear there. A failed write leaves the answer uncached.
cache(Path,Text) ->
    Id=integer_to_binary(erlang:unique_integer([positive])),
    Tmp= <<Path/binary,".",(list_to_binary(os:getpid()))/binary,".",Id/binary,".tmp">>,
    case file:open(Tmp,[write,binary,exclusive,raw]) of
        {ok,File} ->
            try
                Written=try file:write(File,Text) catch _:_ -> error end,
                Closed=file:close(File),
                case {Written,Closed} of
                    {ok,ok} -> file:rename(Tmp,Path);
                    _ -> ok
                end
            after
                file:delete(Tmp)
            end;
        {error,_} -> ok
    end.

http(URL,Left) ->
    case get_response(URL,[]) of
        {N,_,Body} when N>=200,N<300 -> decode(Body);
        {N,H,_} when Left>0,(N=:=301 orelse N=:=302 orelse N=:=303 orelse
                              N=:=307 orelse N=:=308) ->
            case proplists:get_value("location",H,[]) of
                [] -> nil;
                Location ->
                    Next=uri_string:resolve(list_to_binary(Location),URL),
                    http(Next,Left-1)
            end;
        _ -> nil
    end.

get_response(URL,Headers) ->
    #{scheme:=Scheme,host:=Host}=Parts=uri_string:parse(URL),
    true=(byte_size(Host)>0 andalso not maps:is_key(userinfo,Parts)),
    Kind=string:lowercase(Scheme),
    true=Kind=:= <<"https">> orelse Kind=:= <<"http">>,
    Clean=uri_string:recompose((maps:remove(fragment,Parts))#{scheme:=Kind}),
    Transport=get(santa_transport),
    Transport(Clean,Headers).

request(URL,Headers) ->
    application:ensure_all_started(inets),
    TLS=case URL of
        <<"https:",_/binary>> ->
            application:ensure_all_started(ssl),
            [{ssl,httpc:ssl_verify_host_options(true)}];
        _ -> []
    end,
    Opts=[{autoredirect,false},{timeout,8000},{connect_timeout,4000}|TLS],
    case httpc:request(get,{binary_to_list(URL),Headers},Opts,[{body_format,binary}]) of
        {ok,{{_,N,_},H,Body}} -> {N,H,Body};
        _ -> nil
    end.
