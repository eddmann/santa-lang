%% Recursive descent over the santa-lang 2.0 grammar. Delimiters change newline
%% significance locally. Region boundaries perform placeholder expansion.
-module(santa_parse).
-export([program/1, program/2, ungroup/1, names/1]).

-record(mode, {lines = true, required = false, trailing = false}).
-define(INNER, #mode{lines=false}).
-define(OP(K), (K=:='+' orelse K=:='-' orelse K=:='*' orelse K=:='/' orelse
                K=:='%' orelse K=:='==' orelse K=:='!=' orelse K=:='<' orelse
                K=:='<=' orelse K=:='>' orelse K=:='>=')).
-define(LIT(K), (K=:=int orelse K=:=dec orelse K=:=str orelse
                 K=:=true orelse K=:=false orelse K=:=nil)).
-define(BOOL(K), (K=:=true orelse K=:=false orelse K=:=nil)).

%% Positions are opaque from here on. Those of a dependency carry its file.
program(Source) -> parse(santa_scan:tokens(Source)).
program(Source,File) ->
    Tokens=try santa_scan:tokens(Source)
           catch throw:{static,Code,{L,C}} -> throw({static,Code,{L,C,File}}) end,
    parse([{K,{L,C,File},V} || {K,{L,C},V} <- Tokens]).

parse(Tokens) ->
    put(santa_parsed,#{}),
    {Items,[]}=try body(Tokens,eof,[])
               after erase(santa_parsed),erase(santa_names) end,
    case [P || {dec,P,overflow} <- Tokens] of
        [] -> Items;
        [P|_] -> throw({static,'Numeric',P})
    end.

%% Telling a Set from a block, or a negated group from an argument list,
%% takes a trial parse. Keep the outcome per opening delimiter, because a
%% repeated trial at every level would double the work with each nesting.
once(P,Parse) ->
    Result=case get(santa_parsed) of
        #{P:=Known} -> Known;
        _ ->
            New=try {ok,Parse()} catch throw:{static,'Syntax',At} -> {bad,At} end,
            put(santa_parsed,(get(santa_parsed))#{P=>New}),New
    end,
    case Result of {ok,V} -> V; {bad,Q} -> bad(Q) end.

bad([{_,P,_}|_]) -> bad(P);
bad(P) -> throw({static,'Syntax',P}).
pos(Node) -> element(2,Node).
skip([{nl,_,_}|R]) -> skip(R);
skip(S) -> S.
sep([{K,_,_}|R]) when K=:=nl;K=:=';' -> sep(R);
sep(S) -> S.
need(K,S) ->
    case skip(S) of
        [{K,_,_}|R] -> R;
        T -> bad(T)
    end.
next(S,#mode{lines=false}) -> skip(S);
next(S,_) ->
    case skip(S) of
        [{K,_,_}|_]=T when K=:='|>';K=:='>>';K=:='??' -> T;
        _ -> S
    end.

body(S,Close,A) ->
    case sep(S) of
        [{Close,_,_}|R] -> {lists:reverse(A),R};
        T ->
            {N,R}=item(T),
            case R of
                [{K,_,_}|_] when K=:=nl;K=:=';';K=:=Close -> body(R,Close,[N|A]);
                _ -> bad(R)
            end
    end.
item([{'@',P,_}|T]) ->
    case skip(T) of
        [{name,_,A}|R] ->
            case sep(R) of
                [{name,_,N}|U] -> section(P,A,N,need(':',U));
                V -> bad(V)
            end;
        U -> bad(U)
    end;
item([{name,P,N},{':',_,_}|R]) -> section(P,none,N,R);
item([{K,P,_}|T]) when K=:=return;K=:=break ->
    {E,R}=region(T,#mode{}),
    {{K,P,E},R};
item(T) -> region(T,#mode{}).

section(P,A,N,S) ->
    {E,R}=suite(skip(S),#mode{}),
    {{section,P,A,N,E},R}.
suite([{'{',_,_}|_]=S,_) -> block(S);
suite(S,M) -> region(S,M).

block(S) ->
    case skip(S) of
        [{'{',P,_}|T] ->
            {B,R}=body(T,'}',[]),
            {{block,P,B},R};
        T -> bad(T)
    end.

region(T,M) ->
    {E,R}=expr(skip(T),M),
    {lift(E),R}.
expr([{'let',P,_}|T],M) ->
    {Mut,S}=case skip(T) of [{mut,_,_}|U] -> {true,U}; U -> {false,U} end,
    {Pat,R}=binding(S,bind),
    {V,W}=region(need('=',R),M),
    {{decl,P,Mut,Pat,V},W};
expr([{name,P,N}|T]=S,M) ->
    case next(T,M) of
        [{'=',_,_}|R] ->
            {V,U}=region(R,M),
            {{assign,P,N,V},U};
        _ -> binary_expr(S,M,1)
    end;
expr(S,M) -> binary_expr(S,M,1).

prec('??')->1;
prec('||')->2;
prec('&&')->3;
prec(K) when K=:='==';K=:='!=' ->4;
prec(K) when K=:='<';K=:='<=';K=:='>';K=:='>=' ->5;
prec('|>')->6;
prec('>>')->7;
prec(K) when K=:='..';K=:='..=' ->8;
prec(K) when K=:='+';K=:='-' ->9;
prec(K) when K=:='*';K=:='/';K=:='%';K=:='`' ->10;
prec(_)->0.

binary_expr(S,M,Level) ->
    {A,R}=prefix(skip(S),M),
    infix(A,next(R,M),M,Level).

infix(A,[{K,P,_}|T]=R,M,Level) ->
    L=prec(K),
    case L < Level orelse (K=:='|>' andalso M#mode.trailing) of
        true -> {A,R};
        false ->
            {Op,S}=case K of
                '`' ->
                    case skip(T) of
                        [{name,Q,N}|U] -> {{named,Q,N},need('`',U)};
                        U -> bad(U)
                    end;
                _ -> {K,T}
            end,
            {B,W}=case K=:='..' andalso not range_end(next(S,M),M) of
                true -> {{lit,P,absent},S};
                false -> binary_expr(S,M,case K of '??' -> L; _ -> L+1 end)
            end,
            Left=case K of '>>' -> lift(A); _ -> A end,
            Right=case K of '>>' -> lift(B); '|>' -> lift(B); _ -> B end,
            infix({bin,pos(A),P,Op,Left,Right},next(W,M),M,Level)
    end.

range_end([{K,_,_}|_],_) when K=:='||';K=:='==';K=:='!=';K=:='<';K=:='>';K=:='<=';K=:='>=' -> false;
range_end(S,M) -> operand(S,M).
operand([{'{',_,_}|_],#mode{required=true}) -> false;
operand([{K,_,_}|_],_) ->
    ?LIT(K) orelse ?OP(K) orelse lists:member(K,[name,'_','(','[','{','#{','|','||','if',match,import,'!']).

prefix([{'!',P,_}|T],M) -> unary('!',P,T,M);
prefix([{'-',P,_}|T]=S,M) ->
    R=next(T,M),
    case operand(R,M) andalso not argument_tuple(R) of
        true -> unary('-',P,R,M);
        false -> primary_postfix(S,M)
    end;
prefix(S,M) -> primary_postfix(S,M).

%% Empty or comma-separated parentheses call a subtraction value.
argument_tuple([{'(',P,_}|T]) ->
    case skip(T) of
        [{')',_,_}|_] -> true;
        S ->
            try grouped(P,S) of
                {_,[{',',_,_}|_]} -> true;
                _ -> false
            catch throw:{static,'Syntax',_} -> true end
    end;
argument_tuple(_) -> false.
grouped(P,S) -> once(P,fun() -> expr(S,?INNER) end).
unary(Op,P,T,M) ->
    {A,R}=prefix(skip(T),M),
    {{unary,P,Op,A},R}.
primary_postfix(S,M) ->
    {A,R}=primary(S,M),
    postfix(A,next(R,M),M,false).
postfix(A,[{'(',_,_}|T],M,_) ->
    {Args,R}=comma(T,')',fun(S,_)->member(S,arg,?INNER) end),
    postfix({call,pos(A),A,Args},next(R,M),M,true);
postfix(A,[{'[',P,_}|T],M,_) ->
    {Key,R}=region(T,?INNER),
    postfix({index,pos(A),P,A,Key},next(need(']',R),M),M,false);
postfix(A,[{'|',_,_}|_]=S,M,Append) ->
    {F,R}=lambda(S,M#mode{trailing=true}),
    Call=case Append of
        true -> {call,P,C,Args}=A, {call,P,C,Args++[F]};
        false -> {call,pos(A),A,[F]}
    end,
    postfix(Call,next(R,M),M,false);
postfix(A,R,_,_) -> {A,R}.

primary([{K,P,_}|R],_) when ?BOOL(K) -> {{lit,P,K},R};
primary([{K,P,V}|R],_) when ?LIT(K) -> {{lit,P,V},R};
primary([{K,P,_}|R],_) when ?OP(K) -> {{operator,P,K},R};
primary([{import,P,_}|T],_) ->
    case skip(T) of
        [{str,_,Path}|R] -> {{import,P,Path},R};
        R -> bad(R)
    end;
primary([{name,P,N}|R],_) -> {{var,P,N},R};
primary([{'_',P,_}|R],_) -> {{placeholder,P},R};
primary([{'(',P,_}|T],_) ->
    {E,R}=grouped(P,skip(T)),
    {{group,P,E},need(')',R)};
primary([{'[',P,_}|T],_) ->
    {Items,R}=comma(T,']',fun(S,_)->member(S,list,?INNER) end),
    {{list,P,Items},R};
primary([{'#{',P,_}|T],_) ->
    {Entries,R}=comma(T,'}',fun(S,_)->entry(S) end),
    {{dict,P,Entries},R};
primary([{'{',P,_}|T]=S,_) ->
    %% Keep Body boundaries during the first pass over a possible Set.
    %% If the contents have a statement separator retry as a block.
    once(P,fun() ->
        try comma(T,'}',fun(U,_)->member(U,set,#mode{}) end) of
            {Items,R} -> {{set,P,Items},R}
        catch throw:{static,'Syntax',SetError} ->
            %% When both parses fail, retain the furthest offending token.
            try block(S)
            catch throw:{static,'Syntax',BlockError} -> bad(max(SetError,BlockError)) end
        end
    end);
primary([{'if',P,_}|T],M) ->
    C=M#mode{required=true},
    {Pat,Init,R}=case skip(T) of
        [{'let',_,_}|U] ->
            {Bind,W}=binding(U,bind),
            {V,X}=region(need('=',W),C),
            {Bind,V,X};
        U ->
            {V,X}=region(U,C),
            {none,V,X}
    end,
    {Yes,R1}=block(R),
    {No,R2}=case skip(R1) of
        [{'else',_,_}|Y] ->
            case skip(Y) of
                [{'if',_,_}|_]=Z -> primary(Z,M);
                Z -> block(Z)
            end;
        _ -> {{lit,P,nil},R1}
    end,
    {{branch,P,Pat,Init,Yes,No},R2};
primary([{match,P,_}|T],M) ->
    {Subject,R}=region(T,M#mode{required=true}),
    {Arms,U}=arms(skip(need('{',R)),[]),
    {{match,P,Subject,Arms},U};
primary([{K,_,_}|_]=S,M) when K=:='|';K=:='||' -> lambda(S,M);
primary(S,_) -> bad(S).

lambda([{K,P,_}|T],M) ->
    put(santa_names,#{}),
    {Args,R}=case K of
        '||' -> {[],T};
        '|' -> comma(T,'|',fun(U,Before) -> rest_last(U,Before),param(U,bind) end)
    end,
    {Body,W}=suite(skip(R),M),
    {{lambda,P,Args,Body},W}.

arms([{'}',_,_}|R],A) -> {lists:reverse(A),R};
arms(S,A) ->
    {Pat,R}=binding(S,match),
    {Guard,T}=case skip(R) of
        [{'if',_,_}|G] -> region(G,#mode{lines=false,required=true});
        _ -> {{lit,pos(Pat),true},R}
    end,
    {Body,W}=block(T),
    U=case skip(W) of [{',',_,_}|Z] -> skip(Z); Z -> Z end,
    arms(U,[{Pat,Guard,Body}|A]).

comma(S,Close,F) -> comma(skip(S),Close,F,[]).
comma([{Close,_,_}|R],Close,_,A) -> {lists:reverse(A),R};
comma(S,Close,F,A) ->
    {V,T}=F(S,A),
    case skip(T) of
        [{Close,_,_}|R] -> {lists:reverse([V|A]),R};
        [{',',_,_}|R] -> comma(skip(R),Close,F,[V|A]);
        R -> bad(R)
    end.
member([{'..',P,_}|T],_,M) ->
    {E,R}=expr(skip(T),M),
    case ungroup(E) of
        {placeholder,Q} -> bad(Q);
        _ -> {{spread,P,lift(E)},R}
    end;
member(S,Kind,M) ->
    {E,R}=expr(S,M),
    case {Kind,ungroup(E)} of
        {arg,{placeholder,P}} -> {{lit,P,hole},R};
        _ -> {lift(E),R}
    end.
entry(S) ->
    {Key,R}=region(S,?INNER),
    case R of
        [{':',_,_}|T] ->
            {V,U}=region(T,?INNER),
            {{Key,V},U};
        _ ->
            case Key of
                {var,P,N} -> {{{lit,P,N},Key},R};
                _ -> bad(R)
            end
    end.

ungroup({group,_,E}) -> ungroup(E);
ungroup(E) -> E.
lift(E) ->
    case holes(E,[]) of
        {R,[]} -> R;
        {R,Names} -> {lambda,pos(E),lists:reverse(Names),R}
    end.
holes({placeholder,P},A) ->
    N={fresh,P},
    {{var,P,N},[{bind,P,N}|A]};
holes({group,P,E},A) ->
    {V,R}=holes(E,A), {{group,P,V},R};
holes({unary,P,K,E},A) ->
    {V,R}=holes(E,A), {{unary,P,K,V},R};
holes({bin,P,Q,K,L,H},A) ->
    {X,R}=holes(L,A),{Y,T}=holes(H,R),{{bin,P,Q,K,X,Y},T};
holes({call,P,E,Args},A) ->
    {V,R}=holes(E,A),{{call,P,V,Args},R};
holes({index,P,Q,E,K},A) ->
    {V,R}=holes(E,A),{{index,P,Q,V,K},R};
holes(E,A) -> {E,A}.

binding(S,M) ->
    put(santa_names,#{}),
    pattern(skip(S),M).
%% Validate names, keys and Rest where they occur. A later malformed token
%% must not hide an earlier violation.
unique(N,P) ->
    Seen=get(santa_names),
    case is_map_key(N,Seen) of true -> bad(P); false -> put(santa_names,Seen#{N=>true}) end.
rest_last(S,[{rest,_,_}|_]) -> bad(S);
rest_last(_,_) -> ok.
param([{'..',P,_}|T],_) -> rest(P,skip(T));
param(S,M) -> pattern(S,M).
rest(P,[{name,Q,N}|R]) -> unique(N,Q),{{rest,P,{bind,Q,N}},R};
rest(P,[{'_',Q,_}|R]) -> {{rest,P,{wild,Q}},R};
rest(_,R) -> bad(R).

pattern([{name,P,N}|R],M) ->
    case skip(R) of
        [{'(',_,_}|T] ->
            case lists:member(N,[<<"Nil">>,<<"Boolean">>,<<"Integer">>,<<"Decimal">>,
                                <<"String">>,<<"List">>,<<"Set">>,<<"Dictionary">>,
                                <<"BoundedRange">>,<<"UnboundedRange">>,
                                <<"LazySequence">>,<<"Function">>]) of
                false -> bad(P);
                true ->
                    {V,U}=pattern(skip(T),M),
                    {{tag,P,N,V},need(')',U)}
            end;
        _ -> unique(N,P),{{bind,P,N},R}
    end;
pattern([{'_',P,_}|R],_) -> {{wild,P},R};
pattern([{'[',P,_}|T],M) ->
    {Parts,R}=comma(T,']',fun(S,Previous)->listed(S,Previous,M) end),
    {Before,More}=lists:splitwith(fun(X)->element(1,X)=/=rest end,Parts),
    {Rest,After}=case More of [] -> {none,[]}; [{rest,_,V}|U] -> {V,U} end,
    {{bracket,P,Before,Rest,After},R};
pattern([{'#{',P,_}|T],M) ->
    {Parts,R}=comma(T,'}',fun(S,Previous) ->
        rest_last(S,Previous),field(S,Previous,M)
    end),
    Fields=[{K,V} || {field,_,K,V} <- Parts],
    Rest=case [V || {rest,_,V} <- Parts] of [] -> none; [X] -> X end,
    {{fields,P,Fields,Rest},R};
pattern([{K,P,_}|R],match) when ?BOOL(K) -> {{lit,P,K},R};
pattern([{str,P,V}|R],match) -> {{lit,P,V},R};
pattern([{'-',P,_}|T],match) ->
    case skip(T) of
        [{dec,_,overflow}|U] -> {{lit,P,overflow},U};
        %% OTP 27 exact equality distinguishes the two signs of zero.
        [{dec,_,V}|U] when V==0 -> {{lit,P,0.0},U};
        [{dec,_,V}|U] -> {{lit,P,-V},U};
        [{int,_,V}|U] -> interval(P,-V,U);
        U -> bad(U)
    end;
pattern([{dec,P,V}|T],match) -> {{lit,P,V},T};
pattern([{int,P,V}|T],match) -> interval(P,V,T);
pattern(S,_) -> bad(S).

interval(P,V,T) ->
    case skip(T) of
        [{K,_,_}|S] when K=:='..';K=:='..=' ->
            {End,R}=case skip(S) of
                [{int,_,B}|U] -> {B,U};
                [{'-',_,_}|U] ->
                    case skip(U) of
                        [{int,_,B}|W] -> {-B,W};
                        W -> bad(W)
                    end;
                U when K=:='..' -> {absent,U};
                U -> bad(U)
            end,
            {{interval,P,V,End,K=:='..='},R};
        _ -> {{lit,P,V},T}
    end.
listed([{'..',P,_}|_]=S,Previous,M) ->
    case lists:keymember(rest,1,Previous) of true -> bad(P); false -> param(S,M) end;
listed(S,_,M) -> pattern(S,M).

field([{'..',P,_}|T],_,_) -> rest(P,skip(T));
field([{K,P,N}|T],Previous,M) when K=:=name;K=:=str ->
    case lists:keymember(N,3,Previous) of true -> bad(P); false -> ok end,
    case skip(T) of
        [{':',_,_}|U] ->
            {Pat,R}=pattern(skip(U),M),
            {{field,P,N,Pat},R};
        U when K=:=name -> unique(N,P),{{field,P,N,{bind,P,N}},U};
        U -> bad(U)
    end;
field(S,_,_) -> bad(S).

names({bind,P,N}) -> [{N,P}];
names({rest,_,X}) -> names(X);
names({tag,_,_,X}) -> names(X);
names({fields,_,Pairs,R}) -> names([V || {_,V} <- Pairs])++names(R);
names({bracket,_,A,R,B}) -> names(A)++names(R)++names(B);
names(L) when is_list(L) -> lists:flatmap(fun names/1,L);
names(_) -> [].
