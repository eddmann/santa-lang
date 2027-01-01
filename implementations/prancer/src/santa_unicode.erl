%% Unicode 15.1 scalar properties and UAX #29 extended grapheme boundaries.
-module(santa_unicode).
-export([first/1,units/1,at/2,view/1,slice/4,detach/1,prefix/2,drop/2,size/1,upper/1,lower/1,trim/1,class/2]).

data() ->
    case persistent_term:get(?MODULE,undefined) of
        undefined ->
            Dir=filename:dirname(code:which(?MODULE)),
            {ok,Z}=file:read_file(filename:join([Dir,"..","priv","ucd.dat"])),
            <<Units:16#110000/binary,Flags:16#110000/binary,Json/binary>>=zlib:uncompress(Z),
            [Upper,Lower]=json:decode(Json),
            Data={Units,Flags,Upper,Lower},
            persistent_term:put(?MODULE,Data),Data;
        Table -> Table
    end.

units(S) -> units(S,[]).
units(<<>>,A) -> lists:reverse(A);
units(S,A) ->
    {Head,T}=split(S),
    units(T,[Head|A]).
%% Detach disproportionately small views. A chain of uncons operations
%% copies at geometric thresholds rather than on every probe.
detach(B) ->
    N=binary:referenced_byte_size(B),
    if N>4096,byte_size(B)*8<N -> binary:copy(B);true -> B end.
%% Cache a few immutable views per worker, enough to compare Strings by
%% index. The byte cap also bounds the offset tuples. Never keep a much
%% larger parent through a subbinary.
-define(VIEW_LIMIT,1048576).
-define(VIEWS,4).
-define(STRIDE,64).

%% Short positive lookups can stop before building an index.
at(S,I) when byte_size(S)>=256,byte_size(S)=< ?VIEW_LIMIT,(I<0 orelse I>=?STRIDE) ->
    {N,View}=view(S),
    J=if I<0 -> N+I; true -> I end,
    if J<0;J>=N -> nil;
       true -> slice(S,View,J,J+1)
    end;
at(S,I) ->
    J=if I<0 -> count(S,0)+I; true -> I end,
    case J<0 orelse advance_n(S,J) of
        true -> nil;
        <<>> -> nil;
        T -> element(1,split(T))
    end.

view(S) when byte_size(S)>=256,byte_size(S)=< ?VIEW_LIMIT ->
    case cached(S) of
        {_,View} -> View;
        false ->
            View=checkpoints(S,byte_size(S),0,[]),
            Key=case binary:referenced_byte_size(S)>?VIEW_LIMIT of
                true -> binary:copy(S);
                false -> S
            end,
            put(santa_text_views,lists:sublist([{Key,View}|views()],?VIEWS)),
            View
    end;
view(S) -> {count(S,0),plain}.
views() -> case get(santa_text_views) of undefined -> []; Views -> Views end.
cached(S) -> lists:keyfind(S,1,views()).

%% All checkpoints start at known grapheme boundaries, including a
%% possible one-past-the-end boundary for an exact multiple of STRIDE.
checkpoints(S,Bytes,N,Offsets) ->
    Next=case N rem ?STRIDE of
        0 -> [Bytes-byte_size(S)|Offsets];
        _ -> Offsets
    end,
    case S of
        <<>> when Bytes=:=N -> {N,ascii};
        <<>> -> {N,list_to_tuple(lists:reverse(Next))};
        _ ->
            {_,T}=split(S),
            checkpoints(T,Bytes,N+1,Next)
    end.

%% Lo and Hi have already been normalized and clipped by santa_value.
slice(_,_,Lo,Hi) when Hi=<Lo -> <<>>;
slice(S,ascii,Lo,Hi) -> detach(binary:part(S,Lo,Hi-Lo));
slice(S,Index,Lo,Hi) ->
    Left=tail(S,Index,Lo),
    Right=if Index=:=plain; Hi-Lo=< ?STRIDE -> advance_n(Left,Hi-Lo);
             true -> tail(S,Index,Hi)
          end,
    detach(binary:part(Left,0,byte_size(Left)-byte_size(Right))).

tail(S,plain,N) -> advance_n(S,N);
tail(S,Index,N) ->
    Byte=element(N div ?STRIDE+1,Index),
    <<_:Byte/binary,Rest/binary>>=S,
    advance_n(Rest,N rem ?STRIDE).

size(S) ->
    case cached(S) of
        {_,{N,_}} -> N;
        false -> count(S,0)
    end.
count(<<>>,N) -> N;
count(<<13,10,T/binary>>,N) -> count(T,N+1);
count(<<C,T/binary>>,N) when C<128,byte_size(T)=:=0 -> N+1;
count(<<C,D,_/binary>>=S,N) when C<128,D<128 ->
    <<_,T/binary>>=S,count(T,N+1);
count(S,N) ->
    {_,T}=split(S),count(T,N+1).

prefix(S,N) ->
    Rest=advance_n(S,N),
    detach(binary:part(S,0,byte_size(S)-byte_size(Rest))).
drop(S,N) -> detach(advance_n(S,N)).
advance_n(S,0) -> S;
advance_n(<<>>,_) -> <<>>;
advance_n(S,N) -> {_,T}=split(S),advance_n(T,N-1).

first(S) ->
    {H,T}=split(S),
    {H,detach(T)}.

%% Two adjacent ASCII bytes always break except for CRLF. An ASCII lead
%% followed by non-ASCII still needs UAX #29, e.g. an extending accent.
split(<<13,10,T/binary>>) -> {<<13,10>>,T};
split(<<C>>) when C<128 -> {<<C>>,<<>>};
split(<<C,D,_/binary>>=S) when C<128,D<128 ->
    <<_,T/binary>>=S,{<<C>>,T};
split(<<C/utf8,T/binary>>=S) ->
    Table=element(1,data()),
    Prop=binary:at(Table,C),
    Rest=advance(T,Table,Prop band 15,indic(Prop,0),emoji(Prop,0),Prop band 15=:=6),
    {detach(binary:part(S,0,byte_size(S)-byte_size(Rest))),Rest}.

advance(<<>>,_,_,_,_,_) -> <<>>;
advance(<<C/utf8,Rest/binary>>=S,Table,Prev,I,E,Odd) ->
    Prop=binary:at(Table,C), K=Prop band 15,
    case joins(Prev,K,Prop,I,E,Odd) of
        false -> S;
        true -> advance(Rest,Table,K,indic(Prop,I),emoji(Prop,E),K=:=6 andalso not Odd)
    end.

%% The low nibble is the GCB index in tools/ucd.py. High bits hold
%% Indic_Conjunct_Break and Extended_Pictographic. Retain only the state
%% necessary for a single forward pass, including RI parity.
joins(1,2,_,_,_,_) -> true;                           % GB3
joins(A,B,_,_,_,_) when A>=1,A=<3; B>=1,B=<3 -> false;
joins(9,B,_,_,_,_) when B=:=9;B=:=10;B=:=12;B=:=13 -> true;
joins(A,B,_,_,_,_) when (A=:=12 orelse A=:=10),(B=:=10 orelse B=:=11) -> true;
joins(A,11,_,_,_,_) when A=:=13;A=:=11 -> true;
joins(_,B,_,_,_,_) when B=:=4;B=:=5;B=:=8 -> true;
joins(7,_,_,_,_,_) -> true;
joins(_,_,P,2,_,_) when P band 48=:=16 -> true;       % GB9c
joins(_,_,P,_,2,_) when P band 64=/=0 -> true;        % GB11
joins(6,6,_,_,_,true) -> true;
joins(_,_,_,_,_,_) -> false.

indic(P,Prev) ->
    case P band 48 of
        16 -> 1;
        32 -> Prev;
        48 when Prev>0 -> 2;
        _ -> 0
    end.
emoji(P,_) when P band 64=/=0 -> 1;
emoji(P,1) when P band 15=:=4 -> 1;
emoji(P,1) when P band 15=:=5 -> 2;
emoji(_,_) -> 0.

upper(S) ->
    M=element(3,data()),
    iolist_to_binary([maps:get(<<C/utf8>>,M,<<C/utf8>>) || <<C/utf8>> <= S]).
lower(S) ->
    {_,Flags,_,M}=data(),
    lower(S,Flags,M,false,[]).
lower(<<>>,_,_,_,A) -> iolist_to_binary(lists:reverse(A));
lower(<<C/utf8,T/binary>>,F,M,Prev,A) ->
    Out=case C=:=16#3a3 andalso Prev andalso not followed_by_cased(T,F) of
        true -> <<16#3c2/utf8>>;
        false -> maps:get(<<C/utf8>>,M,<<C/utf8>>)
    end,
    Flags=binary:at(F,C),
    Before=if Flags band 16=/=0 -> Prev;true -> Flags band 8=/=0 end,
    lower(T,F,M,Before,[Out|A]).
followed_by_cased(<<>>,_) -> false;
followed_by_cased(<<C/utf8,T/binary>>,F) ->
    Flags=binary:at(F,C),
    if Flags band 16=/=0 -> followed_by_cased(T,F);true -> Flags band 8=/=0 end.

class(C,Mask) -> binary:at(element(2,data()),C) band Mask=/=0.
trim(S) ->
    Space=fun(C)->class(C,2) end,
    L=lists:dropwhile(Space,unicode:characters_to_list(S)),
    unicode:characters_to_binary(lists:reverse(lists:dropwhile(Space,lists:reverse(L)))).
