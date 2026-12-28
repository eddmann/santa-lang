%% Runs work in a process of its own with a bounded heap. A runaway program
%% ends in a Resource error instead of taking the VM or the machine with it.
-module(santa_limit).
-export([run/1,fits/1]).

-define(DEFAULT,(4 bsl 30)).

%% The caller's process dictionary is the worker's initial state. Exceptions
%% pass through. A worker that exhausts its heap cannot report anything, so
%% the result then holds the last call frame seen while it was growing.
run(Work) ->
    Budget=budget(),
    State=[{santa_memory,Budget}|get()],
    Parent=self(),Tag=make_ref(),
    Trap=process_flag(trap_exit,true),
    {Pid,Ref}=spawn_opt(fun() ->
        [put(K,V) || {K,V} <- State],
        Parent ! {Tag,try {ok,Work()} catch Class:Reason:Stack -> {Class,Reason,Stack} end}
    end,[link,monitor,{max_heap_size,#{size=>Budget div 2 div erlang:system_info(wordsize),
        kill=>true,error_logger=>false,include_shared_binaries=>true}}]),
    Outside=erlang:memory(binary),
    Result=watch(#{pid=>Pid,ref=>Ref,tag=>Tag,budget=>Budget,outside=>Outside},Budget div 16,none),
    receive {'EXIT',Pid,_} -> ok end,
    process_flag(trap_exit,Trap),
    case Result of
        {Class,Reason,Stack} -> erlang:raise(Class,Reason,Stack);
        _ -> Result
    end.

%% Shared binaries live outside the heap. The heap limit sees them only at the
%% next collection, which a program that joins long Strings may never reach.
watch(#{pid:=Pid,ref:=Ref,tag:=Tag,budget:=Budget,outside:=Outside}=Worker,Next,Frame) ->
    receive
        {Tag,Result} -> demonitor(Ref,[flush]),Result;
        {'DOWN',Ref,process,Pid,killed} -> {exhausted,Frame};
        {'DOWN',Ref,process,Pid,Reason} -> {error,Reason,[]}
    after 50 ->
        Used=case process_info(Pid,memory) of
            {memory,Heap} -> Heap+max(0,erlang:memory(binary)-Outside);
            undefined -> 0
        end,
        Seen=if Used>Next -> process_info(Pid,{dictionary,santa_frame}); true -> none end,
        if Used>Budget -> exit(Pid,kill); true -> ok end,
        case Seen of
            {_,Last} -> watch(Worker,Used*5 div 4,Last);
            _ -> watch(Worker,Next,Frame)
        end
    end.

%% One large allocation can fail before the heap limit is checked again. An
%% append also reserves room to grow. An unset budget is an atom, which compares
%% greater than any number.
fits(Bytes) -> 4*Bytes=<get(santa_memory).

%% Garbage collection copies the live data, so the heap gets half of this.
%% Stay clear of a smaller limit set on the machine, container or process.
budget() ->
    case string:to_integer(os:getenv("SANTA_OLIVE_MEMORY","")) of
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
