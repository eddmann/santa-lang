%% The santa-lang 2.0 grammar has different word properties, zero-width repetition
%% and capture reset rules from PCRE. Parse only its specified subset and
%% perform ordered backtracking over scalar positions with immutable captures.
-module(santa_regex).
-export([run/4]).

run(Kind,Pattern,Input,P) ->
    try alternatives(unicode:characters_to_list(Pattern),0,[]) of
        {Alts,N,[]} ->
            S=list_to_tuple(unicode:characters_to_list(Input)),
            search(Kind,Alts,N,S,0,[]);
        _ -> santa_rt:fail('Regex',P)
    catch throw:invalid -> santa_rt:fail('Regex',P) end.

invalid() -> throw(invalid).
alternatives(S,N,A) ->
    {Parts,J,R}=sequence(S,N,[]),
    case R of
        [$||T] -> alternatives(T,J,[Parts|A]);
        _ -> {lists:reverse([Parts|A]),J,R}
    end.
sequence([],N,A) -> {lists:reverse(A),N,[]};
sequence([C|_]=S,N,A) when C=:=$);C=:=$| -> {lists:reverse(A),N,S};
sequence(S,N,A) ->
    {Atom,J,R}=atom(S,N),
    {Min,Max,Lazy,T}=quantifier(Atom,R),
    Item={Atom,Min,Max,Lazy,lists:seq(N+1,J)},
    sequence(T,J,[Item|A]).

atom("(?:"++R,N) -> group(R,N,none);
atom([$(|R],N) -> group(R,N+1,N+1);
atom([$[,$^|R],N) -> class(R,N,true,[]);
atom([$[|R],N) -> class(R,N,false,[]);
atom([$.|R],N) -> {dot,N,R};
atom([$^|R],N) -> {{assert,start},N,R};
atom([$$|R],N) -> {{assert,finish},N,R};
atom([$\\,$b|R],N) -> {{assert,boundary},N,R};
atom([$\\,$B|R],N) -> {{assert,nonboundary},N,R};
atom([$\\,C|R],N) -> {escape(C),N,R};
atom([C|R],N) ->
    case meta(C) of true -> invalid();false -> {C,N,R} end.
meta(C) -> lists:member(C,"\\.^$|?*+()[]{}").

group(R,N,Index) ->
    case alternatives(R,N,[]) of
        {Alts,J,[$)|T]} -> {{group,Index,Alts},J,T};
        _ -> invalid()
    end.

escape($n) -> $\n;
escape($r) -> $\r;
escape($t) -> $\t;
escape($f) -> $\f;
escape($w) -> {prop,1,true};
escape($W) -> {prop,1,false};
escape($s) -> {prop,2,true};
escape($S) -> {prop,2,false};
escape($d) -> {prop,4,true};
escape($D) -> {prop,4,false};
escape(C) ->
    case meta(C) orelse C=:=$- orelse C=:=$/ of
        true -> C;
        false -> invalid()
    end.

class([],_,_,_) -> invalid();
class([$]|_],_,_,[]) -> invalid();
class([$]|R],N,Inv,A) -> {{class,Inv,A},N,R};
class([$-,C|_],_,_,[_|_]) when C=/=$] -> invalid();
class(S,N,Inv,A) ->
    {First,T}=member(S),
    case T of
        [$-,C|U] when C=/=$] ->
            {Last,Rest}=member([C|U]),
            if is_integer(First),is_integer(Last),First=<Last ->
                    class(Rest,N,Inv,[{span,First,Last}|A]);
               true -> invalid()
            end;
        _ -> class(T,N,Inv,[First|A])
    end.
member([$\\,C|T]) -> {escape(C),T};
member([C|T]) -> {C,T}.

quantifier({assert,_},R) -> {1,1,false,R};
quantifier(_,[$?|R]) -> reluctant(0,1,R);
quantifier(_,[$*|R]) -> reluctant(0,infinity,R);
quantifier(_,[$+|R]) -> reluctant(1,infinity,R);
quantifier(_,"{"++R) ->
    {Min,T}=count(R),
    case T of
        [$}|U] -> reluctant(Min,Min,U);
        [$,,$}|U] -> reluctant(Min,infinity,U);
        [$,|U] ->
            case count(U) of
                {Max,[$}|V]} when Max>=Min -> reluctant(Min,Max,V);
                _ -> invalid()
            end;
        _ -> invalid()
    end;
quantifier(_,R) -> {1,1,false,R}.
count(S) ->
    case lists:splitwith(fun(C)->C>=$0 andalso C=<$9 end,S) of
        {[],_} -> invalid();
        {Digits,T} -> {list_to_integer(Digits),T}
    end.
reluctant(L,H,[$?|T]) -> {L,H,true,T};
reluctant(L,H,T) -> {L,H,false,T}.

search(_,_,_,S,I,A) when I>tuple_size(S) -> lists:reverse(A);
search(Kind,Alts,N,S,I,A) ->
    case alternatives(Alts,S,I,#{},fun(J,C)->{J,C} end) of
        miss -> search(Kind,Alts,N,S,I+1,A);
        {J,_} when Kind=:=regex_match,N=:=0 -> [slice(S,I,J)];
        {_,C} when Kind=:=regex_match ->
            [case maps:find(K,C) of
                error -> nil;
                {ok,{L,H}} -> slice(S,L,H)
            end || K <- lists:seq(1,N)];
        {J,_} -> search(Kind,Alts,N,S,max(I+1,J),[slice(S,I,J)|A])
    end.
slice(S,L,H) -> unicode:characters_to_binary([element(K,S)||K<-lists:seq(L+1,H)]).

alternatives([],_,_,_,_) -> miss;
alternatives([Seq|Rest],S,I,C,K) ->
    case sequence(Seq,S,I,C,K) of
        miss -> alternatives(Rest,S,I,C,K);
        V -> V
    end.
sequence([],_,I,C,K) -> K(I,C);
sequence([Item|T],S,I,C,K) ->
    repeat(Item,0,S,I,C,fun(J,D)->sequence(T,S,J,D,K) end).

repeat({Atom,Min,Max,Lazy,Clear}=Item,N,S,I,C,K) ->
    Stop=fun() -> if N>=Min -> K(I,C);true -> miss end end,
    More=fun() ->
        if N>=Max -> miss;
           true ->
            consume(Atom,S,I,maps:without(Clear,C),fun(J,D) ->
                if J=:=I,N+1>=Min -> K(J,D);
                   true -> repeat(Item,N+1,S,J,D,K)
                end
            end)
        end
    end,
    case Lazy of true -> choice(Stop,More); false -> choice(More,Stop) end.
choice(F,G) ->
    case F() of miss -> G(); V -> V end.

consume({group,none,Alts},S,I,C,K) -> alternatives(Alts,S,I,C,K);
consume({group,N,Alts},S,I,C,K) ->
    alternatives(Alts,S,I,C,fun(J,D) -> K(J,D#{N=>{I,J}}) end);
consume({assert,Test},S,I,C,K) ->
    OK=case Test of
        start -> I=:=0;
        finish -> I=:=tuple_size(S);
        _ -> (word(S,I)=/=word(S,I+1))=:=(Test=:=boundary)
    end,
    if OK -> K(I,C); true -> miss end;
consume(Atom,S,I,C,K) ->
    case I<tuple_size(S) andalso accepts(Atom,element(I+1,S)) of
        true -> K(I+1,C);
        false -> miss
    end.
word(S,I) -> I>0 andalso I=<tuple_size(S) andalso santa_unicode:class(element(I,S),1).
accepts(dot,C) -> C=/=$\n;
accepts({prop,Mask,Want},C) -> santa_unicode:class(C,Mask)=:=Want;
accepts({class,Inv,Items},C) -> lists:any(fun(X)->accepts(X,C) end,Items)=/=Inv;
accepts({span,A,B},C) -> C>=A andalso C=<B;
accepts(X,C) -> X=:=C.
