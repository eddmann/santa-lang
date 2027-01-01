%% Store handles are monotonically numbered within a worker. The counter
%% never rewinds with a Runner snapshot. Function identities remain refs.
-module(santa_store).
-export([init/0,new/0,boundary/0,check/3,collect/2]).

init() ->
    put(santa_cells,#{}),put(santa_serial,0),
    put(santa_budget,case os:getenv("SANTA_PRANCER_GC") of
        "off" -> infinity;
        "stress" -> 0;
        _ -> 128
    end).

new() ->
    N=get(santa_serial)+1,put(santa_serial,N),N.

%% A non-tail call starts a generation. It cannot see suspended callers'
%% Erlang locals. Instead preserve every older location (including writes
%% made through aliases) and trace from its CURRENT contents. Suspended
%% callers, match buffers, snapshots, etc. cannot otherwise acquire young
%% handles while suspended. A snapshot also owns its own persistent map.
boundary() -> {get(santa_serial),limit()}.
limit() ->
    case get(santa_budget) of
        infinity -> infinity;
        0 -> 0;
        N -> max(N,2*map_size(get(santa_cells)))
    end.

%% Only after a body has unwound, or at an explicit builder loop boundary.
%% Registers in the outgoing frame are dead. A return/dispatch, pending
%% memo writes, and any builder state are passed as explicit roots.
check({Mark,Limit}=Boundary,Result,Pending) ->
    case map_size(get(santa_cells)) >= Limit of
        false -> Boundary;
        true ->
            collect(Mark,[Result,Pending]),
            {Mark,limit()}
    end.

collect(Mark,Roots) ->
    Cells=get(santa_cells),
    Old=maps:filter(fun(Id,_)->Id=<Mark end,Cells),
    Live=trace([Roots|maps:values(Old)],Cells,Old,#{}),
    put(santa_cells,Live),ok.

%% All Santa references are explicit data, including captures of the
%% generated, closed code functions. Memo keys and set elements are
%% hashable and therefore handle-free. Visit each location and identity
%% at most once. This work list does not recurse on the Erlang stack.
trace([],_,Live,_) -> Live;
trace([{cell,Id,_}|T],Cells,Live,Seen) ->
    case Live of
        #{Id:=_} -> trace(T,Cells,Live,Seen);
        _ ->
            case Cells of
                #{Id:=V} -> trace([V|T],Cells,Live#{Id=>V},Seen);
                _ -> trace(T,Cells,Live,Seen) % uninitialized candidate
            end
    end;
trace([{fn,Id,_,Target}|T],Cells,Live,Seen) ->
    visit(Id,Target,T,Cells,Live,Seen);
trace([{lazy,Id,State}|T],Cells,Live,Seen) ->
    visit(Id,State,T,Cells,Live,Seen);
trace([{memo,Id,F}|T],Cells,Live,Seen) ->
    trace([{cell,Id,false},F|T],Cells,Live,Seen);
trace([{set,_,_}|T],Cells,Live,Seen) -> trace(T,Cells,Live,Seen);
trace([{dict,_,D}|T],Cells,Live,Seen) -> trace([D|T],Cells,Live,Seen);
trace([[H|R]|T],Cells,Live,Seen) -> trace([H,R|T],Cells,Live,Seen);
trace([M|T],Cells,Live,Seen) when is_map(M) ->
    trace([maps:values(M)|T],Cells,Live,Seen);
trace([X|T],Cells,Live,Seen) when is_tuple(X) ->
    trace([tuple_to_list(X)|T],Cells,Live,Seen);
trace([_|T],Cells,Live,Seen) -> trace(T,Cells,Live,Seen).

visit(Id,State,T,Cells,Live,Seen) ->
    case Seen of
        #{Id:=_} -> trace(T,Cells,Live,Seen);
        _ -> trace([State|T],Cells,Live,Seen#{Id=>true})
    end.
