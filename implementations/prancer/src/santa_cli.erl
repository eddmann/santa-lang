%% The same entry point serves the CLI, precompiled programs and the
%% conformance bridge. Input and output callbacks keep byte streams exact.
-module(santa_cli).
-export([boot/1,main/1,invoke/2,write/2,json/1,text/1]).

-define(NAME,<<"Prancer">>).
-define(VERSION,<<"2.0.0">>).

%% tools/launch boots in ebin so that no module comes from the user's directory.
%% Drop "." before going back, or later lookups would search there again.
boot([Mode]) ->
    code:del_path("."),
    case os:getenv("SANTA_PRANCER_CWD") of
        false -> ok;
        Cwd ->
            os:unsetenv("SANTA_PRANCER_CWD"),
            case file:set_cwd(Cwd) of
                ok -> ok;
                _ -> fail(<<"santa: cannot use the current directory\n">>)
            end
    end,
    %% Arguments that are not UTF-8 decode to an error tuple.
    lists:all(fun io_lib:char_list/1,init:get_plain_arguments()) orelse
        fail(<<"santa: arguments must be valid UTF-8\n">>),
    case Mode of
        compile -> santa:compile_main();
        inspect -> santa:inspect_main();
        persistent -> santa_persistent:main();
        _ -> main([Mode])
    end.
fail(Message) -> file:write(standard_error,Message),halt(1).

main([Mode]) ->
    Start=erlang:monotonic_time(millisecond),
    logger:set_primary_config(level,emergency),
    io:setopts(standard_io,[binary,{encoding,latin1}]),
    io:setopts(standard_error,[binary,{encoding,latin1}]),
    {ok,Cwd}=file:get_cwd(),
    Args=[unicode:characters_to_binary(A) || A <- init:get_plain_arguments()],
    Stdout=fun(out,B) -> file:write(standard_io,B)=:=ok orelse closed();
              (err,B) -> file:write(standard_error,B) end,
    Context=#{start=>Start,mode=>Mode,cwd=>unicode:characters_to_binary(Cwd),
              token=>os_value("SANTA_CLI_SESSION_TOKEN"),stdin=>fun stdin/0,send=>Stdout},
    Exit=case {Mode,Args} of
        {compiled,[File|Rest]} -> invoke(Rest,Context#{compiled=>File});
        {compiled,[]} -> Stdout(err,<<"Expected a compiled program\n">>),1;
        _ -> invoke(Args,Context)
    end,
    halt(Exit).

%% The reader has gone or the disk is full. Do not compute what nobody sees.
closed() -> fail(<<"santa: cannot write to standard output\n">>).

os_value(Key) -> unicode:characters_to_binary(os:getenv(Key,"")).
%% -noinput leaves descriptor zero untouched by OTP's terminal Unicode
%% conversion. The scanner must see the original bytes, including bad UTF-8.
stdin() ->
    P=open_port({fd,0,1},[binary,eof,in]),
    try stdin(P,[]) after port_close(P) end.
stdin(P,A) ->
    receive
        {P,eof} -> iolist_to_binary(lists:reverse(A));
        {P,{data,B}} -> stdin(P,[B|A])
    end.

invoke(Args,Context) ->
    put(santa_send,maps:get(send,Context)),
    put(santa_start,maps:get(start,Context,erlang:monotonic_time(millisecond))),
    put(santa_token,maps:get(token,Context,<<>>)),
    put(santa_transport,maps:get(transport,Context,fun santa_host:request/2)),
    try
        Opts=parse(Args,#{}),
        dispatch(Opts,maps:get(output,Opts,text),Context)
    catch
        throw:{usage,Reason} -> write(err,[Reason,<<"\nTry santa --help\n">>]),1
    end.

parse([],O) -> O;
parse([<<"--">>,Path],O) -> add(path,Path,O);
parse([Flag,V|T],O) when Flag=:= <<"-e">>;Flag=:= <<"--eval">> ->
    parse(T,add(eval,V,O));
parse([Flag,V|T],O) when Flag=:= <<"-o">>;Flag=:= <<"--output">> ->
    Format=case V of
        <<"text">> -> text;
        <<"json">> -> json;
        <<"jsonl">> -> jsonl;
        _ -> usage(<<"Expected text, json or jsonl">>)
    end,
    parse(T,add(output,Format,O));
parse([<<"-",_/binary>>=Flag|T],O) ->
    Key=case Flag of
        <<"-t">> -> test; <<"--test">> -> test;
        <<"-s">> -> slow; <<"--slow">> -> slow;
        <<"-h">> -> help; <<"--help">> -> help;
        <<"-v">> -> version; <<"--version">> -> version;
        _ -> usage(<<"Unknown option or missing argument">>)
    end,
    parse(T,add(Key,true,O));
parse([Path],O) -> add(path,Path,O);
parse(_,_) -> usage(<<"Expected a single final file path">>).
add(K,V,O) ->
    case is_map_key(K,O) of true -> usage(<<"Repeated option">>);false -> O#{K=>V} end.
usage(Msg) -> throw({usage,Msg}).
invalid() -> usage(<<"Incompatible arguments">>).

dispatch(#{help:=true}=O,_,#{mode:=Mode}) when map_size(O)=:=1 -> help(Mode),0;
dispatch(#{version:=true}=O,Fmt,_) when not is_map_key(help,O) ->
    case map_size(maps:without([version,output],O)) of
        0 ->
            case Fmt of
                text -> write(out,[?NAME," ",?VERSION,"\n"]);
                _ -> json(#{reindeer=>?NAME,version=>?VERSION})
            end,0;
        _ -> invalid()
    end;
dispatch(O,_,_) when is_map_key(help,O);
                     is_map_key(slow,O),not is_map_key(test,O);
                     is_map_key(path,O),is_map_key(eval,O) -> invalid();
dispatch(O,Fmt,C) ->
    try
        {Input,Base}=input(O,C),
        Module=case santa_limit:run(fun() -> load(Input,C) end) of
            {ok,Loaded} -> Loaded;
            {exhausted,_} -> santa_message:static(source(Input),fun() -> throw({static,'Resource',{1,1}}) end)
        end,
        put(santa_base,Base),
        Standard=standard(C),
        Host=maps:get(mode,C)=/=core,
        Result=santa_runner:run(Module,O#{host=>Host,standard=>Standard}),
        output(Result,Fmt,maps:get(path,O,none),Module)
    catch
        throw:{static,Reason,P} ->
            Error=santa_rt:diagnostic(Reason,P,[]),
            case Fmt of
                text ->
                    Name=maps:get(file,maps:get(location,Error),entry),
                    failure(Error,maps:get(path,O,none),#{Name=>element(3,Reason)});
                _ -> json(Error)
            end,2
    end.

%% The warm bridge supplies a preloaded module. The section-free binary
%% loads overrides itself. Never accept this test setting on the public CLI.
standard(#{standard:=Module}) -> Module;
standard(#{mode:=core}) ->
    case os:getenv("SANTA_CONFORMANCE_LIBRARY") of
        false -> santa_standard;
        Path -> santa_compile:load(santa_fixture_library,read_file(Path),library)
    end;
standard(_) -> santa_standard.

%% What to run, and the directory for relative reads.
input(_,#{prepared:=Base}) -> {loaded,Base};
input(O,#{compiled:=File,cwd:=Cwd}) ->
    case is_map_key(eval,O) orelse is_map_key(path,O) of true -> invalid();false -> ok end,
    Path=filename:absname(File,Cwd),
    {{beam,Path},filename:dirname(Path)};
input(O,#{cwd:=Cwd,stdin:=Input}) ->
    case O of
        #{eval:=Source} -> {Source,Cwd};
        #{path:=Path} ->
            %% filename:absname/2 would drop a trailing slash.
            binary:longest_common_suffix([Path,<<"/">>])=:=0 orelse
                usage(<<"Cannot read source file">>),
            Full=filename:absname(Path,Cwd),
            {{file,Full,read_file(Full)},filename:dirname(Full)};
        _ -> {Input(),Cwd}
    end.
source({file,_,S}) -> S;
source(S) when is_binary(S) -> S;
source(_) -> <<>>.

load(loaded,_) -> santa_program;
load({beam,Path},_) ->
    case code:load_binary(santa_program,binary_to_list(Path),read_file(Path)) of
        {module,santa_program} -> santa_program;
        _ -> usage(<<"Cannot load compiled program">>)
    end;
load(Source,#{mode:=Mode}) -> santa_compile:load(santa_program,Source,Mode).
read_file(Path) ->
    case file:read_file(Path) of
        {ok,S} -> S;
        _ -> usage(<<"Cannot read source file">>)
    end.

write(Channel,Bytes) -> (get(santa_send))(Channel,iolist_to_binary(Bytes)).
json(Obj) -> write(out,[json:encode(Obj),$\n]).

output(Result,Fmt,File,Module) ->
    case {Fmt,Result} of
        {jsonl,_} -> ok;
        {json,_} -> json(Result);
        {text,#{type:=error}} -> failure(Result,File,santa_message:sources(Module));
        {text,_} -> text(Result)
    end,
    case Result of
        #{type:=error} -> 2;
        #{type:=test,success:=false} -> 3;
        _ -> 0
    end.

text(#{type:=script,value:=V}) -> write(out,[V,$\n]);
%% The Runner writes each part and test as soon as it is finished.
text({part,K,#{value:=V}}) ->
    write(out,[label(K),<<"  ">>,V,$\n]);
text({test,#{index:=I}=Test}) ->
    Mismatches=[["  ",label(K),"  expected ",E,", got ",A,$\n]
                || K <- [part_one,part_two],
                   #{passed:=false,expected:=E,actual:=A} <- [maps:get(K,Test,none)]],
    Label=case Test of
        #{status:=skipped} -> "skip";
        _ when Mismatches=/=[] -> "fail";
        _ -> "pass"
    end,
    write(out,["Test ",integer_to_binary(I),"  ",Label,$\n,Mismatches]);
text(#{type:=solution}) -> ok;
text(#{type:=test,summary:=Counts}) ->
    write(out,[[[atom_to_binary(K)," ",integer_to_binary(maps:get(K,Counts)),"  "]
                || K <- [total,passed,failed,skipped]],$\n]).
failure(Error,File,Sources) -> write(err,santa_message:report(Error,File,Sources)).
label(part_one) -> "Part one";
label(part_two) -> "Part two".

help(Mode) ->
    Tools=case Mode of
        runner -> "       santa fmt [args...]     Format source with Tinsel\n"
                  "       santa check [args...]   Check source with Tinsel\n";
        _ -> ""
    end,
    write(out,[?NAME," ",?VERSION," (santa-lang 2.0 on BEAM)","\n",
        "Usage  santa [options] [--] [file]\n",
        "       santa [options] -e SOURCE\n",Tools,
        "Without file or -e, source is read from stdin.\n",
        "  -e, --eval SOURCE   Run inline code\n",
        "  -o, --output FORMAT Choose text, json or jsonl\n",
        "  -t, --test          Execute tests\n",
        "  -s, --slow          Include slow tests with -t\n",
        "  -v, --version       Show version\n",
        "  -h, --help          Show usage\n"]).
