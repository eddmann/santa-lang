%% Section-free API. The dynamic module name is bounded, so no atom is
%% allocated from a Santa identifier. Serializing load + execution avoids
%% replacing active code if several callers share a BEAM node.
-module(santa).
-export([eval/1,display/1,type/1,compile/2,compile_main/0,inspect_main/0]).

-spec eval(binary()) -> {ok,term()} | {error,map()}.
eval(Source) when is_binary(Source) ->
    global:trans({?MODULE,self()},fun() ->
        {Pid,Ref}=spawn_monitor(fun() ->
            exit({result,case santa_limit:run(fun() -> evaluate(Source) end) of
                {ok,Result} -> Result;
                {exhausted,Frame} -> {error,santa_rt:exhausted(Frame)}
            end})
        end),
        receive
            {'DOWN',Ref,process,Pid,{result,Result}} -> Result;
            {'DOWN',Ref,process,Pid,Reason} -> error(Reason)
        end
    end,[node()]).

evaluate(Source) ->
    try
        Module=santa_compile:load(santa_core_program,Source,core),
        santa_rt:init(santa_standard,false),
        {Script,[],[]}=Module:plan(),
        {ok,Script()}
    catch
        throw:{static,Code,P} -> {error,santa_rt:diagnostic(Code,P,[])};
        throw:{language,Err} -> {error,santa_message:complete(Err,#{entry=>Source})};
        throw:{break,_,Err} -> {error,Err};
        error:system_limit -> {error,santa_rt:exhausted(undefined)}
    end.

display(Value) -> santa_value:display(Value).
type(Value) -> santa_value:type(Value).

-spec compile(binary(),core | runner) -> {ok,binary()} | {error,map()}.
compile(Source,Mode) when Mode=:=core;Mode=:=runner ->
    compile_input(Source,Mode).

compile_input(Source,Mode) ->
    try {ok,santa_compile:compile(santa_program,Source,Mode)}
    catch throw:{static,Code,P} -> {error,santa_rt:diagnostic(Code,P,[])} end.

compile_main() ->
    case init:get_plain_arguments() of
        [In,Out] ->
            case file:read_file(In) of
                {ok,S} ->
                    case compile_input({file,In,S},runner) of
                        {ok,Bin} ->
                            case file:write_file(Out,Bin,[exclusive]) of
                                ok -> halt(0);
                                {error,eexist} -> problem("Output file exists",1);
                                _ -> problem("Cannot write BEAM file",1)
                            end;
                        {error,Err} -> problem(json:encode(Err),2)
                    end;
                _ -> problem("Cannot read Santa source",1)
            end;
        _ -> problem("Usage  santac SOURCE.santa OUTPUT.beam",1)
    end.

inspect_main() ->
    case init:get_plain_arguments() of
        [File] ->
            case beam_disasm:file(File) of
                {beam_file,_,_,_,_,Functions} ->
                    [io:format("~p.~n",[F])||F<-Functions],halt(0);
                _ -> problem("Cannot disassemble BEAM file",1)
            end;
        _ -> problem("Usage  santa-disasm OUTPUT.beam",1)
    end.

problem(Message,Status) ->
    io:put_chars(standard_error,[Message,"\n"]),
    halt(Status).
