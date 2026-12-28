%% Resolve the complete graph before code generation. Only numeric indices
%% survive in the compiled module, never paths or path-derived atoms.
-module(santa_imports).
-export([resolve/2]).

resolve({resolved,Program},_) -> Program;
resolve({file,Path,Source},Mode) ->
    File=normalize(filename:absname(unicode:characters_to_binary(Path))),
    resolve(File,Source,Mode);
resolve(Source,Mode) -> resolve(none,Source,Mode).

resolve(File,Source,Mode) ->
    Items=santa_parse:program(Source),
    santa_sections:check(Items,Mode),
    case binary:match(Source,<<"import">>) of
        nomatch -> {Items,[]};
        _ ->
            Root=case File of none -> none; _ -> filename:dirname(File) end,
            {Program,{_,Modules,_}}=visit(Items,File,{#{File=>visiting},#{},Root}),
            {Program,[Body || {_,Body} <- lists:sort(maps:to_list(Modules))]}
    end.

visit({import,P,Path},File,State) ->
    {Id,Next}=dependency(target(File,Path,P),P,State),
    {{import,P,Id},Next};
visit(Items,File,State) when is_list(Items) ->
    lists:mapfoldl(fun(E,S) -> visit(E,File,S) end,State,Items);
visit(Node,File,State) when is_tuple(Node) ->
    {Children,Next}=visit(tuple_to_list(Node),File,State),
    {list_to_tuple(Children),Next};
visit(Value,_,State) -> {Value,State}.

dependency(File,P,{Seen,Modules,Root}=State) ->
    case Seen of
        #{File:=visiting} -> bad(P);
        #{File:=Id} -> {Id,State};
        _ ->
            Source=case file:read_file(File) of
                {ok,S} -> S;
                _ -> bad(P)
            end,
            Items=santa_parse:program(Source,relative(filename:split(File),filename:split(Root))),
            santa_sections:check(Items,core),
            {Body,{Visited,Deps,_}}=visit(Items,File,{Seen#{File=>visiting},Modules,Root}),
            Id=map_size(Seen),
            {Id,{Visited#{File:=Id},Deps#{Id=>Body},Root}}
    end.

target(none,_,P) -> bad(P);
target(File,Path,P) ->
    Relative=case Path of
        <<"./",_/binary>> -> true;
        <<"../",_/binary>> -> true;
        _ -> false
    end,
    case Relative andalso byte_size(Path)>=6 andalso
         binary:part(Path,{byte_size(Path),-6})=:= <<".santa">> andalso
         binary:match(Path,[<<0>>,<<"\\">>])=:=nomatch of
        true -> normalize(filename:join(filename:dirname(File),Path));
        false -> bad(P)
    end.

%% Diagnostics name a dependency by its path from the entry's directory.
relative([Name|File],[Name|Root]) -> relative(File,Root);
relative(File,Root) -> filename:join([<<"..">> || _ <- Root]++File).

%% Lexical normalization also handles a/../b when a does not exist.
normalize(Path) ->
    [Root|Rest]=filename:split(Path),
    Components=lists:foldl(fun
        (<<".">>,Acc) -> Acc;
        (<<"..">>,[]) -> [];
        (<<"..">>,[_|Acc]) -> Acc;
        (Name,Acc) -> [Name|Acc]
    end,[],Rest),
    filename:join([Root|lists:reverse(Components)]).

bad(P) -> throw({static,'Import',P}).
