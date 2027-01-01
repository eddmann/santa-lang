%% Scanner. The token stream includes physical line boundaries. Numeric
%% overflow is marked here and reported only after parsing has succeeded.
-module(santa_scan).
-export([tokens/1]).

-define(D(C), ((C) >= $0 andalso (C) =< $9)).
-define(ALPHA(C), (((C) >= $A andalso (C) =< $Z) orelse ((C) >= $a andalso (C) =< $z))).

tokens(<<16#feff/utf8,S/binary>>) -> decode(S);
tokens(S) -> decode(S).
decode(S) ->
    case unicode:characters_to_list(S,utf8) of
        L when is_list(L) -> scan(L,1,1,[]);
        {_,Prefix,_} -> bad(position(Prefix,1,1))
    end.

position([],L,C) -> {L,C};
position([$\r,$\n|T],L,_) -> position(T,L+1,1);
position([H|T],L,_) when H=:=$\r;H=:=$\n -> position(T,L+1,1);
position([_|T],L,C) -> position(T,L,C+1).
bad(P) -> throw({static,'Syntax',P}).

scan([],L,C,A) -> lists:reverse([{eof,{L,C},eof}|A]);
scan([X|T],L,C,A) when X=:=$\s;X=:=$\t -> scan(T,L,C+1,A);
scan("//"++T,L,C,A) -> comment(T,L,C+2,A);
scan("\r\n"++T,L,C,A) -> scan(T,L+1,1,[{nl,{L,C},nl}|A]);
scan([X|T],L,C,A) when X=:=$\n;X=:=$\r -> scan(T,L+1,1,[{nl,{L,C},nl}|A]);
scan([$"|T],L,C,A) ->
    {V,R,LL,CC}=string(T,L,C+1,[]),
    scan(R,LL,CC,[{str,{L,C},V}|A]);
scan([X|_]=S,L,C,A) when ?ALPHA(X) ->
    {N,R}=name(S,[]),
    K=case N of
        <<"let">> -> 'let'; <<"mut">> -> mut; <<"return">> -> return;
        <<"if">> -> 'if'; <<"else">> -> 'else'; <<"break">> -> break;
        <<"true">> -> true; <<"false">> -> false; <<"nil">> -> nil;
        <<"match">> -> match; <<"import">> -> import; _ -> name
    end,
    scan(R,L,C+byte_size(N),[{K,{L,C},N}|A]);
scan([$_|R],L,C,A) ->
    delimiter(R,L,C),
    scan(R,L,C+1,[{'_',{L,C},'_'}|A]);
scan([X|_]=S,L,C,A) when ?D(X) ->
    {D,R,I}=digits(S,C,[]),
    {K,V,U,J}=case R of
        [$.,H|Rest] when ?D(H) ->
            {F,Z,B}=digits([H|Rest],I+1,[$.|D]),
            N=try list_to_float(lists:reverse(F)) catch error:badarg -> overflow end,
            {dec,N,Z,B};
        _ ->
            N=try list_to_integer(lists:reverse(D))
              catch error:system_limit -> throw({static,'Resource',{L,C}}) end,
            {int,N,R,I}
    end,
    delimiter(U,L,J),
    scan(U,L,J,[{K,{L,C},V}|A]);
scan(S,L,C,A) ->
    Ops=["..=","..","??","||","&&","==","!=","<=",">=","|>",">>","#[","#{"],
    {Name,R}=case lists:dropwhile(fun(Op)->not lists:prefix(Op,S) end,Ops) of
        [Op|_] -> {Op,lists:nthtail(length(Op),S)};
        [] ->
            [H|T]=S,
            case lists:member(H,"+-*/%<>=!`|(){}[]:;,@") of
                true -> {[H],T};
                false -> bad({L,C})
            end
    end,
    K=list_to_atom(Name),
    scan(R,L,C+length(Name),[{K,{L,C},K}|A]).

comment([],L,C,A) -> scan([],L,C,A);
comment([H|_]=S,L,C,A) when H=:=$\r;H=:=$\n -> scan(S,L,C,A);
comment([_|T],L,C,A) -> comment(T,L,C+1,A).

name("??"++_=R,A) -> {list_to_binary(lists:reverse(A)),R};
name([H|T],A) when ?ALPHA(H);?D(H);H=:=$_;H=:=$? -> name(T,[H|A]);
name(R,A) -> {list_to_binary(lists:reverse(A)),R}.

delimiter("??"++_,_,_) -> ok;
delimiter([H|_],L,C) when ?ALPHA(H);?D(H);H=:=$_;H=:=$? -> bad({L,C});
delimiter(_,_,_) -> ok.
digits([$_,X|T],C,A) when ?D(X) -> digits(T,C+2,[X|A]);
digits([X|T],C,A) when ?D(X) -> digits(T,C+1,[X|A]);
digits(R,C,A) -> {A,R,C}.

string([],L,C,_) -> bad({L,C});
string([$"|R],L,C,A) -> {unicode:characters_to_binary(lists:reverse(A)),R,L,C+1};
string([$\\],L,C,_) -> bad({L,C});
string([$\\,X|R],L,C,A) ->
    Ch=case X of
        $" -> $"; $\\ -> $\\; $n -> $\n; $r -> $\r; $t -> $\t;
        $b -> $\b; $f -> $\f; _ -> bad({L,C})
    end,
    string(R,L,C+2,[Ch|A]);
string("\r\n"++T,L,_,A) -> string(T,L+1,1,[$\n,$\r|A]);
string([H|T],L,_,A) when H=:=$\r;H=:=$\n -> string(T,L+1,1,[H|A]);
string([H|T],L,C,A) -> string(T,L,C+1,[H|A]).
