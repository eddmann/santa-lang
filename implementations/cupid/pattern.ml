open Syntax
open Value
open Traversal

(* One observation tree per match, indexed by structural path. Traversal
   effects on one path must neither repeat nor leak to an alias elsewhere. *)
type path = Slot of int | Field of string
type view = {
  original:value;
  mutable rest:value;
  mutable items:value V.t;
  mutable ended:bool;
  mutable children:(path * view) list
}
let view x = {original=x;rest=x;items=V.empty;ended=false;children=[]}
let child v k x = match List.assoc_opt k v.children with
  | Some c -> c
  | None -> let c=view x in v.children<-(k,c)::v.children; c

let remainder apply ctx p v count =
  let n=V.length v.items in
  match v.original,v.rest with
  | Stream _,Stream cursor ->
      let saved=V.append (V.slice v.items count n) cursor.saved in
      Stream {cursor with ended=v.ended || cursor.ended;saved}
  | _ when count=n -> v.rest
  | Seq values,_ -> Seq(V.slice values count (V.length values))
  | _ ->
      let rec drop n xs=if n=0 then xs else
        match probe apply ctx p xs with None -> xs | Some(_,tail) -> drop (n-1) tail in
      drop count v.original

(* Keep the exact node that failed. Conditional matches simply discard it,
   while mandatory bindings use its kind and location for diagnostics. *)
exception Mismatch of pattern * value
let decompose apply ctx matching pat root =
  let pairs=ref [] in
  let add name x=pairs:=(name,x)::!pairs in
  let rec visit pat subject =
    let x=subject.original in
    let fail ()=raise (Mismatch(pat,x)) in
    match pat.pat with
    | Bind n -> add n x
    | Wild -> ()
    | Literal l -> if not (equal (literal l) x) then fail ()
    | Rest _ -> assert false
    | Tag(name,inner) -> if tag x<>name then fail (); visit inner subject
    | PRange(a,b,c) ->
        (match x with
         | Int i ->
             let ok=match b with
               | None -> Z.geq i a
               | Some b when Z.lt b a -> Z.leq i a && (if c then Z.geq i b else Z.gt i b)
               | Some b -> Z.geq i a && (if c then Z.leq i b else Z.lt i b) in
             if not ok then fail ()
         | _ -> fail ())
    | Fields(fields,residual) ->
        let table=match x with Dictionary t -> t | _ -> fail () in
        let rest=ref table in
        List.iter (fun (name,p) ->
          let key=KStr name in
          let value=match lookup table key with
            | Some v -> v | None when matching -> fail () | None -> Nil in
          visit p (child subject (Field name) value);
          if residual<>None then rest:=remove !rest key) fields;
        Option.iter (fun n -> add n (Dictionary !rest)) residual
    | Array patterns ->
        let rec split acc = function
          | [] -> List.rev acc,None,[]
          | {pat=Rest n;_}::suffix -> List.rev acc,Some n,suffix
          | x::xs -> split (x::acc) xs in
        let prefix,rest,suffix=split [] patterns in
        let p=List.length prefix and q=List.length suffix in
        (match x with
         | Seq vs ->
             if matching && (if rest=None then V.length vs<>p else V.length vs<p+q)
             then fail ();
             (* A concrete vector already contains its observation cache.
                Keep structural child views for nested lazy subjects. *)
             subject.items<-vs; subject.ended<-true; subject.rest<-Seq V.empty
         | Interval _ | Stream _ -> ()
         | _ -> fail ());
        let pull () =
          if not subject.ended then
            match probe apply ctx pat.at subject.rest with
            | None -> subject.ended<-true
            | Some(value,tail) ->
                Memory.tick ();
                subject.items<-V.push subject.items value; subject.rest<-tail in
        let count ()=V.length subject.items in
        let test i pat value = match pat.pat with
          | Wild -> () | Bind n -> add n value
          | _ -> visit pat (child subject (Slot i) value) in
        List.iteri (fun i pat ->
          if count ()<=i then pull ();
          if count ()>i then test i pat (V.get subject.items i)
          else if matching then fail () else test i pat Nil) prefix;
        match rest with
        | None ->
            if matching then (
              if count ()=p then pull ();
              if count ()>p then fail ())
        | Some name when q=0 ->
            Option.iter (fun n ->
              add n (remainder apply ctx pat.at subject (min p (count ())))) name
        | Some name ->
            let array_suffix values =
              let n=V.length values in
              if matching && n<p+q then fail ();
              Option.iter (fun name -> add name (Seq(V.slice values p (n-q)))) name;
              List.iteri (fun j pat ->
                let i=n-q+j in
                (* Missing suffix slots are fresh nil subjects. Their
                   conceptual indices can overlap a real prefix slot. *)
                if i<p then visit pat (view Nil)
                else test i pat (V.get values i)) suffix in
            (match x with
             | Seq values -> array_suffix values
             | Interval(a,Some b,c) ->
                 (* A syntax range has neither effects nor nested cursors.
                    Locate a suffix even beyond the machine index range. *)
                 let n=length a b c in
                 let start=Z.of_int p and stop=Z.sub n (Z.of_int q) in
                 if matching && Z.lt stop start then fail ();
                 let item i=Int(range_item a (Some b) i) in
                 Option.iter (fun name ->
                   let size=Z.max Z.zero (Z.sub stop start) in
                   if not (Z.fits_int size) then resource ctx pat.at;
                   let values=V.Builder.create V.empty in
                   within ctx pat.at (fun () ->
                     for j=0 to Z.to_int size-1 do
                       V.Builder.add values (weigh (item (Z.add start (Z.of_int j))))
                     done);
                   add name (Seq (V.Builder.finish values))) name;
                 List.iteri (fun j pat ->
                   let i=Z.add stop (Z.of_int j) in
                   visit pat (view (if Z.lt i start then Nil else item i))) suffix
             | _ ->
                 within ctx pat.at (fun () -> while not subject.ended do pull () done);
                 array_suffix subject.items)
  in
  try visit pat root; Ok !pairs with Mismatch(p,x) -> Result.Error(p,x)

let binding apply ctx pat x =
  match decompose apply ctx false pat (view x) with
  | Ok pairs -> pairs
  | Error({pat;at},x) ->
      let code,wanted=match pat with
        | Tag(name,_) -> "Type",name
        | Fields _ -> "Pattern","Dictionary" | _ -> "Pattern","List" in
      if ctx.library<>None then error ctx at code else
      (* Both kinds of range read "a range", which explains nothing here. *)
      let wanted,got=match wanted,x with
        | "UnboundedRange",Interval(_,Some _,_) -> "an open range","a bounded range"
        | "BoundedRange",Interval(_,None,_) -> "a bounded range","an open range"
        | _ -> phrase wanted,kind x in
      error ctx at code ~message:(Printf.sprintf "Expected %s, but got %s." wanted got)
