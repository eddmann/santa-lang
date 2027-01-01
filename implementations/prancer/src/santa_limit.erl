%% Runs work in a process of its own with a bounded heap. A runaway program
%% ends in a Resource error instead of taking the VM or the machine with it.
-module(santa_limit).
-export([run/1,fits/1]).

-define(DEFAULT,(4 bsl 30)).

%% The caller's process dictionary is the worker's initial state. Exceptions
%% pass through. A worker that exhausts its heap cannot report anything, so
%% the result then holds the last call frame seen while it was growing.
%% Only this result, that frame and sizes ever leave the worker. A copy
%% repeats shared data wherever it occurs, and neither a limit nor a signal
%% interrupts it, so no other program data may cross.
run(Work) ->
    Budget=budget(),
    State=[{santa_memory,Budget}|get()],
    Parent=self(),Tag=make_ref(),
    Trap=process_flag(trap_exit,true),
    {Pid,Ref}=spawn_opt(fun() ->
        [put(K,V) || {K,V} <- State],
        Result=try {ok,Work()} catch Class:Reason:Stack -> {Class,Reason,Stack} end,
        Parent ! {Tag,case room(Result,words(Budget)) of
            N when N<0 -> {exhausted,get(santa_frame)};
            _ -> Result
        end}
    end,[link,monitor,{max_heap_size,#{size=>words(Budget),
        kill=>true,error_logger=>false,include_shared_binaries=>true}}]),
    Result=watch(#{pid=>Pid,ref=>Ref,tag=>Tag,budget=>Budget},erlang:memory(binary),Budget div 16,undefined),
    receive {'EXIT',Pid,_} -> ok end,
    process_flag(trap_exit,Trap),
    case Result of
        {Class,Reason,Stack} -> erlang:raise(Class,Reason,Stack);
        _ -> Result
    end.

words(Budget) -> Budget div 2 div erlang:system_info(wordsize).

%% The words left of a number after a copy of a term. Stops below zero, since
%% a small term with much sharing can have a copy of any size.
room(_,N) when N<0 -> N;
room([H|T],N) -> room(T,room(H,N-2));
room(T,N) when is_tuple(T) -> lists:foldl(fun room/2,N-1-tuple_size(T),tuple_to_list(T));
room(M,N) when is_map(M) -> room(maps:to_list(M),N);
room(F,N) when is_function(F) -> {env,Env}=erlang:fun_info(F,env),room(Env,N);
room(X,N) -> N-erts_debug:flat_size(X).

%% Shared binaries live outside the heap. The heap limit sees them only at the
%% next collection, which a program that joins long Strings may never reach.
%% Outside is what the rest of the node holds, as last measured.
watch(#{pid:=Pid,ref:=Ref,tag:=Tag,budget:=Budget}=Worker,Outside,Next,Frame) ->
    receive
        {Tag,Result} -> demonitor(Ref,[flush]),Result;
        {'DOWN',Ref,process,Pid,killed} -> {exhausted,Frame};
        {'DOWN',Ref,process,Pid,Reason} -> {error,Reason,[]}
    after 50 ->
        Heap=case process_info(Pid,memory) of {memory,M} -> M; undefined -> 0 end,
        Used=Heap+max(0,erlang:memory(binary)-Outside),
        Seen=if Used>Next -> process_info(Pid,{dictionary,santa_frame}); true -> none end,
        Others=if Used>Budget -> others(Pid,Budget-Heap); true -> Outside end,
        case Seen of
            {_,Last} -> watch(Worker,Others,Used*5 div 4,Last);
            _ -> watch(Worker,Others,Next,Frame)
        end
    end.

%% The node seems to have grown by too much. End the worker if the binaries are
%% its own. Listing them takes too long to do every time.
others(Pid,Allowed) ->
    Own=case process_info(Pid,binary) of
        {binary,Bins} -> lists:sum(maps:values(#{Id=>Size || {Id,Size,_} <- Bins}));
        undefined -> 0
    end,
    if Own>Allowed -> exit(Pid,kill); true -> ok end,
    erlang:memory(binary)-Own.

%% One large allocation can fail before the heap limit is checked again. An
%% append also reserves room to grow. Small ones always pass. An unset budget is
%% an atom, which compares greater than any number.
fits(Bytes) -> Bytes<1 bsl 24 orelse 4*Bytes=<get(santa_memory).

%% Garbage collection copies the live data, so the heap gets half of this.
%% Stay clear of a smaller limit set on the machine, container or process.
budget() ->
    case string:to_integer(os:getenv("SANTA_PRANCER_MEMORY","")) of
        {MiB,[]} when MiB>0 -> MiB bsl 20;
        _ ->
            lists:min([?DEFAULT|
                bound("/proc/meminfo","MemTotal: +(\\d+)",fun(Kb) -> Kb*512 end)++
                bound("/sys/fs/cgroup/memory.max","^(\\d+)",fun(B) -> B*3 div 4 end)++
                bound("/proc/self/limits","Max address space +(\\d+)",
                      fun(B) -> max(1 bsl 26,(B-(3 bsl 29))*2 div 3) end)])
    end.
bound(File,Pattern,Scale) ->
    case file:read_file(File) of
        {ok,Text} ->
            case re:run(Text,Pattern,[{capture,all_but_first,binary}]) of
                {match,[N]} -> [Scale(binary_to_integer(N))];
                nomatch -> []
            end;
        _ -> []
    end.
