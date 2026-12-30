(* Unicode 15.1.0. Look up the greatest interval start <= the scalar. *)
let lookup a x =
  let rec find lo hi =
    if hi - lo = 1 then a.(lo)
    else
      let i = (lo + hi) / 2 in
      if fst a.(i) > x then find lo i else find i hi
  in find 0 (Array.length a)

let props u = snd (lookup Unicode_data.props (Uchar.to_int u))
let has p bit = p land bit <> 0
let word u = has (props u) 32
let space u = has (props u) 64
let digit u = has (props u) 128

let decode s i =
  let d = String.get_utf_8_uchar s i in
  Uchar.utf_decode_uchar d, i + Uchar.utf_decode_length d

(* UAX #29 extended grapheme cluster boundaries. State describes exactly the
   suffix relevant to GB9c (Indic), GB11 (emoji) and GB12/13 (RI parity). *)
let iter_units ?(start=0) ?(first_only=false) s emit =
  let n = String.length s in
  let control x = x >= 1 && x <= 3 in
  let rec loop i first prev indic emoji odd =
    if i = n then (if first <> n then emit first (n-first))
    else
      let u, next = decode s i in
      let p = props u in
      let cur = p land 15 in
      let join =
        if prev = 1 && cur = 2 then true
        else if control prev || control cur then false
        else
          (prev = 9 && (cur = 9 || cur = 10 || cur = 12 || cur = 13))
          || ((prev = 10 || prev = 12) && (cur = 10 || cur = 11))
          || ((prev = 11 || prev = 13) && cur = 11)
          || cur = 4 || cur = 5 || cur = 8 || prev = 7
          || (indic = 2 && has p 1024)
          || (emoji = 2 && has p 16)
          || (odd && cur = 6)
      in
      let indic =
        if has p 1024 then 1 else if has p 2048 && indic <> 0 then 2
        else if has p 4096 then indic else 0
      in
      let emoji =
        if has p 16 then 1 else if emoji = 1 && cur = 4 then 1
        else if emoji = 1 && cur = 5 then 2 else 0
      in
      let first =
        if i = start || join then first
        else (emit first (i-first); i)
      in
      if not first_only || first = start then
        loop next first cur indic emoji (cur = 6 && not odd)
  in loop start start 0 0 0 false

(* The end of the grapheme that starts at byte [start]. *)
let next s start =
  let stop=ref start in
  iter_units ~start ~first_only:true s (fun i n -> stop:=i+n);
  !stop

let units s =
  let acc=ref [] in
  iter_units s (fun i n -> acc:=String.sub s i n :: !acc);
  List.rev !acc

(* SpecialCasing's only locale-independent conditional rule is Final_Sigma. *)
let convert lower table s =
  let n = String.length s in
  Memory.room n;
  let out = Buffer.create n in
  let rec cased_after i =
    if i >= n then false
    else let u, next = decode s i in
      let p = props u in
      if has p 512 then cased_after next else has p 256
  in
  let rec loop i cased_before =
    if i = n then Memory.contents out
    else
      let u, next = decode s i in
      let cp = Uchar.to_int u in
      let p = props u in
      Memory.extend out 4;
      (if lower && cp = 0x3a3 && cased_before && not (cased_after next)
       then Buffer.add_utf_8_uchar out (Uchar.of_int 0x3c2)
       else
         let k,v = lookup table cp in
         if k = cp then Memory.add out v
         else Buffer.add_utf_8_uchar out u);
      loop next (if has p 512 then cased_before else has p 256)
  in loop 0 false

let lower = convert true Unicode_data.lower
let upper = convert false Unicode_data.upper
