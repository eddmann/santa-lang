open Syntax

(* [raw] is the token as written, for messages. *)
type token = { kind:string; data:string; raw:string; pos:pos; newline:bool }

let ended = "The program ends too early."
let first_line text =
  match String.split_on_char '\r' (List.hd (String.split_on_char '\n' text)) with
  | line::_ -> line | [] -> ""
let unexpected text = "Did not expect `"^first_line text^"` here."
let digit = function '0'..'9' -> true | _ -> false
let letter = function 'A'..'Z'|'a'..'z' -> true | _ -> false
let reserved = ["import";"let";"mut";"if";"else";"match";"return";"break";"true";"false";"nil"]

(* Coordinates for each byte at the start of a scalar. Decode the entire
   buffer first so decoding failures take priority over tokenization. *)
let coordinates ?file s start =
  let n = String.length s in
  Memory.room_for n 6;
  let table = Array.make (n+1) origin in
  let rec loop i p =
    table.(i) <- p;
    if i < n then (
      let d = String.get_utf_8_uchar s i in
      if not (Uchar.utf_decode_is_valid d) then raise (Static ("Syntax",p,"The program is not valid UTF-8."));
      let next = match s.[i] with
        | '\n' when i > start && s.[i-1] = '\r' -> p
        | '\r' | '\n' -> {p with line=p.line+1;column=1}
        | _ -> {p with column=p.column+1}
      in loop (i + Uchar.utf_decode_length d) next)
  in loop start {origin with file}; table

let lex ?file s =
  let start = if String.starts_with ~prefix:"\xef\xbb\xbf" s then 3 else 0 in
  let n = String.length s and pos = coordinates ?file s start in
  let fail i =
    let message=if i=n then ended
      else unexpected (String.sub s i (Uchar.utf_decode_length (String.get_utf_8_uchar s i))) in
    raise (Static ("Syntax",pos.(i),message)) in
  let get i = if i<n then s.[i] else '\000' in
  let ident i = match get i with
    | '_' -> true | '?' -> get (i+1) <> '?' | c -> letter c || digit c in
  let rec advance cond i = if cond i then advance cond (i+1) else i in
  let rec digits i =
    if digit (get i) then digits (i+1)
    else if get i = '_' && digit (get (i+1)) then digits (i+2)
    else i in
  let rec string acc i =
    if i=n then fail n;
    match s.[i] with
    | '"' -> i+1, Buffer.contents acc
    | '\\' ->
        let ch = match get (i+1) with
          | ('"'|'\\') as c -> c
          | 'n' -> '\n' | 'r' -> '\r' | 't' -> '\t'
          | 'b' -> '\b' | 'f' -> '\012'
          | _ -> fail i
        in Buffer.add_char acc ch; string acc (i+2)
    | c -> Buffer.add_char acc c; string acc (i+1) in
  let rec scan out newline i =
    let emit ?raw kind data j =
      Memory.tick ();
      scan ({kind;data;raw=Option.value ~default:data raw;pos=pos.(i);newline}::out) false j in
    let punct j = let op = String.sub s i (j-i) in emit op op j in
    if i=n then Array.of_list (List.rev ({kind="eof";data="";raw="";pos=pos.(i);newline}::out))
    else match s.[i], get (i+1) with
    | (' '| '\t'),_ -> scan out newline (i+1)
    | ('\n'|'\r'),_ -> scan out true (i+1)
    | '/','/' -> scan out newline (advance (fun j -> j<n && s.[j]<>'\r' && s.[j]<>'\n') (i+2))
    | '"',_ -> let j,data=string (Buffer.create 24) (i+1) in emit ~raw:(String.sub s i (j-i)) "str" data j
    | '_',_ ->
        if ident (i+1) then fail i;
        punct (i+1)
    | c,_ when letter c ->
        let j=advance ident (i+1) in
        let name=String.sub s i (j-i) in
        emit (if List.mem name reserved then name else "name") name j
    | c,_ when digit c ->
        let j=digits (i+1) in
        let kind,j=if get j='.' && digit (get (j+1)) then "decimal",digits (j+2)
          else "integer",j in
        if ident j then fail j;
        emit kind (String.sub s i (j-i)) j
    | '.','.' when get (i+2)='=' -> punct (i+3)
    | '.','.' | '?','?' | '#',('['|'{') | '|',('|'|'>') | '&','&' | '>','>'
    | ('!'|'='|'<'|'>'),'=' -> punct (i+2)
    | c,_ when String.contains "@:;,+-*/%=<>!()[]{}|\096" c -> punct (i+1)
    | _ -> fail i
  in scan [] false start
