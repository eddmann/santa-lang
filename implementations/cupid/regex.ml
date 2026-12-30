(* santa-lang 2.0 §9.10. Backtracking uses explicit success and retry continuations.
   The subject is indexed by scalars, not UTF-8 code units or graphemes. *)
exception Invalid
exception Exhausted

type test = Uchar.t -> bool
type atom =
  | Take of test
  | Begin | End | Boundary of bool
  | Group of int option * term list list
and term = {
  atom:atom; least:int; most:int; greedy:bool;
  first_capture:int; after_capture:int;
}

let scalars s =
  Memory.room_for (String.length s) 4;
  let rec go i acc =
    if i = String.length s then Array.of_list (List.rev acc)
    else let u, next = Unicode.decode s i in go next (u::acc)
  in go 0 []

let compile pattern =
  let p = scalars pattern in
  let n = Array.length p and i = ref 0 and groups = ref 0 in
  let at j = if j < n then Uchar.to_int p.(j) else -1 in
  let accept c =
    if at !i = Char.code c then (incr i; true) else false
  in
  let need c = if not (accept c) then raise Invalid in
  let take () = if !i >= n then raise Invalid;
    let u = p.(!i) in incr i; u
  in
  let escaped () =
    let u = take () in
    if not (Uchar.is_char u) then raise Invalid;
    let c = Uchar.to_char u in
    let predicate f = None, (fun x -> f x = (Char.lowercase_ascii c = c)) in
    let literal c =
      let v = Uchar.of_char c in Some v, Uchar.equal v
    in
    match c with
    | 'w' | 'W' -> predicate Unicode.word
    | 'd' | 'D' -> predicate Unicode.digit
    | 's' | 'S' -> predicate Unicode.space
    | 't' -> literal '\t' | 'n' -> literal '\n'
    | 'f' -> literal '\012' | 'r' -> literal '\r'
    | c when String.contains "\\.^$|?*+()[]{}-/" c -> literal c
    | _ -> raise Invalid
  in
  let class_char () =
    if accept '\\' then escaped ()
    else let u = take () in Some u, Uchar.equal u
  in
  let character_class () =
    let invert = accept '^' in
    let rec members acc =
      if accept ']' then (
        if acc=[] then raise Invalid;
        Take (fun u -> List.exists (fun f -> f u) acc <> invert))
      else begin
        let trailing j = at (j+1) = Char.code ']' in
        if at !i = Char.code '-' && acc<>[] && not (trailing !i) then raise Invalid;
        let a, literal = class_char () in
        if not (trailing !i) && accept '-' then
          let b,_ = class_char () in
          match a,b with
          | Some l,Some h when Uchar.compare l h <= 0 ->
              members ((fun u -> Uchar.compare l u <= 0 && Uchar.compare u h <= 0)::acc)
          | _ -> raise Invalid
        else members (literal::acc)
      end
    in members []
  in
  let count () =
    let b = Buffer.create 8 in
    while 48 <= at !i && at !i <= 57 do
      Buffer.add_char b (Char.chr (at !i)); incr i
    done;
    if Buffer.length b = 0 then raise Invalid;
    Z.of_string (Buffer.contents b)
  in
  let bounds () =
    let a = count () in
    let b = if accept ',' then (if at !i = 125 then None else Some (count ())) else Some a in
    need '}';
    (match b with Some z when Z.lt z a -> raise Invalid | _ -> ());
    let clamp z = if Z.fits_int z then Z.to_int z else max_int in
    clamp a, Option.fold ~none:max_int ~some:clamp b
  in
  let rec alternatives depth =
    if depth > 1024 then raise Exhausted;
    let rec choices acc =
      let seq = sequence [] in
      if accept '|' then choices (seq::acc) else List.rev (seq::acc)
    and sequence acc =
      match at !i with
      | -1 | 41 | 124 -> List.rev acc
      | _ ->
        let first_capture = !groups in
        let atom =
          if accept '(' then (
            let idx =
              if accept '?' then (need ':'; None)
              else (incr groups; Some (!groups-1))
            in
            let alts = alternatives (depth+1) in need ')'; Group(idx,alts))
          else if accept '[' then character_class ()
          else if accept '^' then Begin
          else if accept '$' then End
          else if accept '.' then Take (fun u -> Uchar.to_int u <> 10)
          else if accept '\\' then (
            if accept 'b' then Boundary true
            else if accept 'B' then Boundary false
            else Take (snd (escaped ())))
          else
            let u = take () in
            if Uchar.is_char u && String.contains "?*+]{}" (Uchar.to_char u)
            then raise Invalid;
            Take (Uchar.equal u)
        in
        let quant =
          if accept '?' then Some (0,1)
          else if accept '*' then Some (0,max_int)
          else if accept '+' then Some (1,max_int)
          else if accept '{' then Some (bounds ())
          else None
        in
        let least,most,greedy =
          match quant,atom with
          | None,_ -> 1,1,true
          | Some _, (Boundary _ | Begin | End) -> raise Invalid
          | Some (lo,hi),_ -> lo,hi,not (accept '?')
        in
        sequence ({atom;least;most;greedy;first_capture;after_capture= !groups}::acc)
    in choices []
  in
  let pattern = alternatives 0 in
  if !i <> n then raise Invalid;
  pattern, !groups

module Captures = Map.Make(Int)

let run ~all pattern text =
  let alts, count = compile pattern in
  let chars = scalars text in
  let len = Array.length chars in
  let bytes = Array.make (len+1) 0 in
  Array.iteri (fun i c -> bytes.(i+1) <- bytes.(i) + Uchar.utf_8_byte_length c) chars;
  let slice a b = String.sub text bytes.(a) (bytes.(b)-bytes.(a)) in
  let word i = i >= 0 && i < len && Unicode.word chars.(i) in
  let budget = ref 10_000_000 in
  let rec choices alternatives pos captures ok retry =
    match alternatives with
    | [] -> retry ()
    | seq::rest -> sequence seq pos captures ok
        (fun () -> choices rest pos captures ok retry)
  and sequence terms pos captures ok retry =
    match terms with
    | [] -> ok pos captures retry
    | x::rest ->
      repeat x 0 pos captures
        (fun j m back -> sequence rest j m ok back) retry
  and repeat x times pos captures ok retry =
    decr budget;
    Memory.tick ();
    if !budget < 0 then raise Exhausted;
    let more back =
      let clean = ref captures in
      if not all then
        for k = x.first_capture to x.after_capture-1 do clean := Captures.remove k !clean done;
      consume x.atom pos !clean
        (fun j m next ->
           if j = pos && times+1 >= x.least then ok j m next
           else repeat x (times+1) j m ok next) back
    in
    if times >= x.most then ok pos captures retry
    else if times < x.least then more retry
    else if x.greedy then more (fun () -> ok pos captures retry)
    else ok pos captures (fun () -> more retry)
  and consume atom pos captures ok retry =
    match atom with
    | Take test when pos<len && test chars.(pos) -> ok (pos+1) captures retry
    | Begin when pos=0 -> ok pos captures retry
    | End when pos=len -> ok pos captures retry
    | Boundary yes when (word (pos-1) <> word pos) = yes -> ok pos captures retry
    | Group (idx, seqs) ->
        choices seqs pos captures
          (fun j m back ->
             match idx with
             | Some k when not all -> ok j (Captures.add k (pos,j) m) back
             | _ -> ok j m back) retry
    | _ -> retry ()
  in
  let rec search i acc =
    Memory.tick ();
    if i > len then List.rev acc
    else choices alts i Captures.empty
      (fun j m _ ->
         if all then search (if i=j then i+1 else j) (Some (slice i j)::acc)
         (* Without groups the whole match is the only capture. *)
         else if count=0 then [Some (slice i j)]
         else List.init count (fun k ->
             Option.map (fun (a,b) -> slice a b) (Captures.find_opt k m)))
      (fun () -> search (i+1) acc)
  in search 0 []
