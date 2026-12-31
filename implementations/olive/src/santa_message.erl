%% The words of a diagnostic. santa_rt calls the first half as an error is
%% raised, the hosts call the second half once to report it. Nothing here runs
%% while a program succeeds.
-module(santa_message).
-export([text/3,kind/1,operands/2,lookup/2,spread/1,mismatch/2,excess/3,range/1,
         misplaced/1,static/2,complete/2,sources/1,report/3]).

text('Numeric',_,_) -> <<"This number is out of range.">>;
text('ZeroDivision',_,_) -> <<"Cannot divide by zero.">>;
text('Control',_,_) -> <<"`break` has nothing to stop.">>;
text('Resource',_,_) -> <<"The program needs too much memory or too many nested calls.">>;
text('Type',Name,Given) ->
    case misfit(maps:get(Name,signatures(),[]),Given) of
        none -> join([quoted(Name)," got a value of the wrong type."]);
        {Types,T} -> join([quoted(Name)," needs ",alternatives(Types),", but got ",phrase(T),"."])
    end;
text('Pattern',Name,_) -> join([quoted(Name)," got a value of the wrong shape."]);
text('Domain',Name,_) -> range(Name);
text('Empty',Name,_) -> join([quoted(Name)," needs at least one item."]);
text('Regex',Name,_) -> join([quoted(Name)," got an invalid pattern."]);
text(Code,_,_) -> join([atom_to_binary(Code)," error"]).

join(Parts) -> unicode:characters_to_binary(Parts).
quoted(Name) when is_atom(Name) -> quoted(atom_to_binary(Name));
quoted(Name) -> ["`",Name,"`"].

kind(X) -> phrase(santa_value:type(X)).
phrase(<<"Nil">>) -> <<"nil">>;
phrase(<<"Integer">>) -> <<"an Integer">>;
phrase(T) when T=:= <<"Range">>;T=:= <<"BoundedRange">>;T=:= <<"UnboundedRange">> -> <<"a range">>;
phrase(T) when T=:= <<"Lazy">>;T=:= <<"LazySequence">> -> <<"a lazy sequence">>;
phrase(<<"Function">>) -> <<"a function">>;
phrase(<<"Number">>) -> <<"a number">>;
phrase(<<"Iterable">>) -> <<"a collection or sequence">>;
phrase(<<"Sequence">>) -> <<"a sequence">>;
phrase(T) -> <<"a ",T/binary>>.

operands(Op,Xs) ->
    join(["Cannot use ",quoted(Op)," on ",lists:join(" and ",[kind(X) || X <- Xs,X=/=absent]),"."]).
lookup(Key,Xs) -> join(["Cannot look up ",kind(Key)," in ",kind(Xs),"."]).
spread(X) -> join(["Cannot spread ",kind(X),"."]).
range(Name) -> join([quoted(Name)," got a value out of range."]).
%% Both kinds of range read "a range", which explains nothing here.
mismatch(Wanted,X) ->
    {A,B}=case {bound(Wanted),bound(santa_value:type(X))} of
        {W,G} when W=/=none,G=/=none -> {W,G};
        _ -> {phrase(Wanted),kind(X)}
    end,
    join(["Expected ",A,", but got ",B,"."]).
bound(<<"BoundedRange">>) -> <<"a bounded range">>;
bound(<<"UnboundedRange">>) -> <<"an open range">>;
bound(_) -> none.
excess(Name,Max,Got) ->
    Subject=case Name of none -> "This function"; _ -> quoted(Name) end,
    Limit=case Max of
        0 -> "no arguments";
        1 -> "1 argument";
        _ -> [integer_to_binary(Max)," arguments"]
    end,
    join([Subject," takes ",Limit,", but got ",integer_to_binary(Got),"."]).

%% The CLI supplies puts and read, so the library does not list them.
listed() ->
    {ok,Text}=file:read_file(filename:join(filename:dirname(code:which(?MODULE)),"arguments.txt")),
    [binary:split(Line,<<" ">>,[global]) || Line <- binary:split(Text,<<"\n">>,[global,trim_all])]
        ++[[<<"puts">>,<<"..Value">>],[<<"read">>,<<"String">>]].
signatures() -> #{Name=>[field(F) || F <- Fields] || [Name|Fields] <- listed()}.
field(<<"..",Types/binary>>) -> {rest,field(Types)};
field(Types) -> binary:split(Types,<<"|">>,[global]).

%% The type of the first argument that the signature does not accept.
misfit([{rest,Types}],Given) -> misfit([Types || _ <- Given],Given);
misfit([Types|Fields],[T|Given]) ->
    case lists:any(fun(Wanted) -> accepts(Wanted,T) end,Types) of
        true -> misfit(Fields,Given);
        false -> {Types,T}
    end;
misfit(_,_) -> none.
accepts(<<"Value">>,_) -> true;
accepts(<<"Number">>,T) -> T=:= <<"Integer">> orelse T=:= <<"Decimal">>;
accepts(<<"Iterable">>,T) ->
    not lists:member(T,[<<"Nil">>,<<"Boolean">>,<<"Integer">>,<<"Decimal">>,<<"Function">>]);
accepts(<<"Sequence">>,T) -> accepts(<<"Iterable">>,T) andalso T=/= <<"Dictionary">>;
accepts(Wanted,T) -> phrase(Wanted)=:=phrase(T).
alternatives([T]) -> phrase(T);
alternatives([T|Types]) ->
    {Middle,[Last]}=lists:split(length(Types)-1,Types),
    [phrase(T),[[", ",bare(M)] || M <- Middle]," or ",bare(Last)].
bare(T) -> [_,Name]=binary:split(phrase(T),<<" ">>),Name.

misplaced(Name) -> join([quoted(Name)," cannot go here."]).
%% Complete a static error while the source of the failing file is at hand.
static(Source,Fun) ->
    try Fun()
    catch throw:{static,Reason,P} when is_atom(Reason);tuple_size(Reason)=:=2 ->
        Error=case Reason of
            'Syntax' -> {'Syntax',unexpected(Source,P),Source};
            {'Import',Problem} -> {'Import',import(Problem,imported(Source,P)),Source};
            {Code,Text} -> {Code,Text,Source};
            Code -> {Code,text(Code,none,[]),Source}
        end,
        throw({static,Error,P})
    end.
import(cycle,Path) -> join(["Importing ",Path," leads back to itself."]);
import(missing,Path) -> join(["Cannot import ",Path,"."]).

unexpected(Source,P) ->
    case chars(Source) of
        invalid -> <<"The program is not valid UTF-8.">>;
        Chars ->
            case token(Source,P) of
                [] ->
                    case from(P,Chars) of
                        [] -> <<"The program ends too early.">>;
                        [C|_] -> unexpected([C])
                    end;
                T -> unexpected(first_line(T))
            end
    end.
unexpected(T) -> join(["Did not expect `",T,"` here."]).
first_line(T) -> lists:takewhile(fun(C) -> C=/=$\n andalso C=/=$\r end,T).

chars(Source) ->
    case unicode:characters_to_list(Source) of
        [16#feff|S] -> S;
        S when is_list(S) -> S;
        _ -> invalid
    end.
tokens(Source) ->
    try [T || {K,_,_}=T <- santa_scan:tokens(Source),K=/=nl]
    catch throw:{static,_,_} -> [] end.
%% The token at a position, as written. A source that defeats the scanner has none.
token(Source,P) ->
    {L,C}=point(P),
    case [T || {_,{A,B},_}=T <- tokens(Source),A=:=L,B=:=C] of
        [{K,_,V}] when K=/=eof -> written(K,V,from(P,chars(Source)));
        _ -> []
    end.
point({L,C}) -> {L,C};
point({L,C,_}) -> {L,C};
point(#{line:=L,column:=C}) -> {L,C}.
written(str,_,[$"|S]) -> [$"|string(S)];
written(K,_,S) when K=:=int;K=:=dec -> number(S);
written(K,_,_) when is_atom(K),K=/=name -> atom_to_list(K);
written(_,Name,_) -> binary_to_list(Name).
string([$\\,C|S]) -> [$\\,C|string(S)];
string([$"|_]) -> [$"];
string([C|S]) -> [C|string(S)].
number([C|S]) when C>=$0,C=<$9;C=:=$_ -> [C|number(S)];
number([$.,C|S]) when C>=$0,C=<$9 -> [$.,C|number(S)];
number(_) -> [].
imported(Source,P) ->
    [_,{str,Q,_}|_]=lists:dropwhile(fun({_,At,_}) -> At=/=point(P) end,tokens(Source)),
    token(Source,Q).

from(P,Chars) ->
    {L,C}=point(P),
    lists:nthtail(C-1,lines(L,Chars)).
lines(1,S) -> S;
lines(_,[]) -> [];
lines(L,[$\r,$\n|S]) -> lines(L-1,S);
lines(L,[C|S]) when C=:=$\r;C=:=$\n -> lines(L-1,S);
lines(L,[_|S]) -> lines(L,S).

%% A compiled program carries its sources, each under the name in its positions.
sources(Module) ->
    case proplists:get_value(santa_sources,Module:module_info(attributes)) of
        [Sources] -> Sources;
        _ -> #{}
    end.
source(Location,Sources) -> maps:get(maps:get(file,Location,entry),Sources,<<>>).

%% Look for a name similar to an unknown one.
complete(#{code:='Name',location:=At,message:=Text}=Error,Sources) ->
    Source=source(At,Sources),
    Name=token(Source,At),
    case Name=/=[] andalso unknown(Name)=:=Text of
        true -> Error#{message:=join([Text,suggestion(Name,names(tokens(Source),[])++listed())])};
        false -> Error
    end;
complete(Error,_) -> Error.
unknown(Name) -> join(["Unknown name ",quoted(Name),"."]).

%% A colon follows a section label too, but inside "#{" it follows a key.
names([{'@',_,_},_|T],Open) -> names(T,Open);
names([{name,_,_},{':',_,_}|T],Open) when Open=:=[];hd(Open)=/='#{' -> names(T,Open);
names([{name,_,N}|T],Open) -> [[N]|names(T,Open)];
names([{K,_,_}|T],Open) when K=:='{';K=:='#{';K=:='(';K=:='[';K=:='#[' -> names(T,[K|Open]);
names([{K,_,_}|T],[_|Open]) when K=:='}';K=:=')';K=:=']' -> names(T,Open);
names([_|T],Open) -> names(T,Open);
names([],_) -> [].

suggestion(Name,Names) ->
    Size=length(Name),
    Allowed=if Size<3 -> 0; Size<5 -> 1; true -> 2 end,
    case lists:foldl(fun([Other|_],{Least,_}=Best) ->
        case distance(Name,binary_to_list(Other)) of
            N when N>0,N<Least -> {N,Other};
            _ -> Best
        end
    end,{Allowed+1,none},[N || [Other|_]=N <- Names,abs(byte_size(Other)-Size)=<Allowed]) of
        {_,none} -> [];
        {_,Other} -> [" Did you mean ",quoted(Other),"?"]
    end.
%% Single insertions, deletions and replacements between two names.
distance(A,B) -> lists:last(lists:foldl(fun(X,[N|Row]) -> row(X,B,N,Row,[N+1]) end,lists:seq(0,length(B)),A)).
row(_,[],_,_,Out) -> lists:reverse(Out);
row(X,[Y|Ys],Corner,[Up|Row],[Left|_]=Out) ->
    Change=Corner+case X of Y -> 0; _ -> 1 end,
    row(X,Ys,Up,Row,[min(Change,1+min(Up,Left))|Out]).

%% The text form. File is the entry as given on the command line, or none.
report(#{code:=Code,message:=Text,location:=At,stack:=Stack},File,Sources) ->
    Name=maps:get(file,At,File),
    Where=case Name of none -> " at "; _ -> [" in ",Name,", "] end,
    [atom_to_binary(Code)," error",Where,site(maps:remove(file,At)),"\n\n",
     excerpt(source(At,Sources),At),Text,$\n,
     [["  in ",maps:get(function,S),", ",site(S),$\n] || S <- Stack,length(Stack)>1]].
site(#{line:=L,column:=C}=At) ->
    [case At of #{file:=File} -> [File,", "]; _ -> [] end,
     "line ",integer_to_binary(L),", column ",integer_to_binary(C)].

-define(WIDTH,100).
excerpt(<<>>,_) -> [];
excerpt(Source,#{line:=L,column:=C}=At) ->
    case chars(Source) of
        invalid -> [];
        Chars ->
            Line=[case X of $\t -> $\s; _ -> X end || X <- first_line(lines(L,Chars))],
            Size=length(Line),
            From=max(0,min(C-1-?WIDTH div 2,Size-?WIDTH)),
            Shown=min(?WIDTH,Size-From),
            Marked=max(1,min(length(first_line(token(Source,At))),From+Shown-C+1)),
            Gutter=["  ",integer_to_list(L)," | ",case From of 0 -> ""; _ -> "..." end],
            join([Gutter,lists:sublist(Line,From+1,Shown),
                  case From+Shown<Size of true -> "..."; false -> "" end,$\n,
                  lists:duplicate(iolist_size(Gutter)+C-1-From,$\s),lists:duplicate(Marked,$^),$\n])
    end.
