(* The parts of a message that need the source text (§11.5). They run once,
   when an error is reported. A source that defeats the lexer has no tokens. *)
open Syntax
open Lexer

let tokens source = try lex source with Static _ | Out_of_memory -> [||]
let same (p:pos) (t:token) = t.pos.line=p.line && t.pos.column=p.column
let token source p = Array.find_opt (same p) (tokens source)

(* Single insertions, deletions and replacements between two names. *)
let distance a b =
  let row=Array.init (String.length b+1) Fun.id in
  String.iteri (fun i x ->
    let corner=ref row.(0) in
    row.(0)<-i+1;
    String.iteri (fun j y ->
      let change= !corner+(if x=y then 0 else 1) in
      corner:=row.(j+1);
      row.(j+1)<-min change (1+min row.(j) row.(j+1))) b) a;
  row.(String.length b)

(* The names in a file, in order. A colon follows a section label too, but
   inside "#{" it follows a key. An attribute is not a name to suggest. *)
let names source =
  let found=ref [] and open_=ref [] and mark=ref false in
  let all=tokens source in
  Array.iteri (fun i t ->
    (match t.kind with
     | "{"|"#{"|"("|"["|"#[" -> open_:=t.kind:: !open_
     | "}"|")"|"]" -> open_:=(match !open_ with [] -> [] | _::rest -> rest)
     | "name" when not !mark && (all.(i+1).kind<>":" || List.nth_opt !open_ 0=Some "#{") ->
         found:=t.data:: !found
     | _ -> ());
    mark:=t.kind="@") all;
  List.rev !found
let library = lazy (List.filter_map (fun line ->
  match String.split_on_char ' ' line with "" ::_ -> None | name::_ -> Some name | [] -> None)
  (String.split_on_char '\n' Arguments.source))
let suggest source name =
  let allowed=match String.length name with 0|1|2 -> 0 | 3|4 -> 1 | _ -> 2 in
  let closer best other=
    let n=if abs (String.length other-String.length name)>allowed then max_int else distance name other in
    match best with
    | Some (least,_) when least<=n -> best
    | _ -> if n>0 && n<=allowed then Some (n,other) else best in
  if allowed=0 then "" else
  match List.fold_left closer None (names source @ Lazy.force library) with
  | Some (_,other) -> Printf.sprintf " Did you mean `%s`?" other
  | None -> ""

let scalars s =
  let rec split i = if i>=String.length s then [] else
    let n=Uchar.utf_decode_length (String.get_utf_8_uchar s i) in
    String.sub s i n::split (i+n) in
  Array.of_list (split 0)
let line source n =
  let size=String.length source in
  let rec stop i = if i<size && source.[i]<>'\n' && source.[i]<>'\r' then stop (i+1) else i in
  let rec start n i = if n=1 then i else
    let j=stop i in
    start (n-1) (if j+1<size && source.[j]='\r' && source.[j+1]='\n' then j+2 else j+1) in
  let first=start n (if String.starts_with ~prefix:"\xef\xbb\xbf" source then 3 else 0) in
  if first>=size then "" else String.sub source first (stop first-first)

(* Show at most this much of a line, around the error. *)
let width = 100
let excerpt source (p:pos) =
  let text=line source p.line in
  if not (String.is_valid_utf_8 text) then "" else
  let all=scalars (String.map (function '\t' -> ' ' | c -> c) text) in
  let count=Array.length all in
  let from=max 0 (min (p.column-1-width/2) (count-width)) in
  let shown=min width (count-from) in
  let before=if from>0 then "..." else "" and after=if from+shown<count then "..." else "" in
  let marked=match token source p with
    | Some t when t.raw<>"" ->
        let first=List.hd (String.split_on_char '\n' t.raw) in
        max 1 (min (Array.length (scalars first)) (from+shown-p.column+1))
    | _ -> 1 in
  let gutter=Printf.sprintf "  %d | %s" p.line before in
  Printf.sprintf "%s%s%s\n%s%s\n" gutter
    (String.concat "" (Array.to_list (Array.sub all from shown))) after
    (String.make (String.length gutter+p.column-1-from) ' ') (String.make marked '^')
