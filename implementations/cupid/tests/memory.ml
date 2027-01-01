(* Report after a full collection while the result and the Runner snapshot
   remain live. The host allocator can keep free capacity beyond this point. *)
open Santa_lang
open Value

let source retain n =
  let consumer=if retain then "map(make) |> list" else "each(make)" in
  Printf.sprintf {src|{
    let make=|i| {
      let mut state=i
      let cache=memoize(|x| state+x)
      state=state+1
      cache(i)
      [|| state,cache]
    }
    0..%d |> %s
  }|src} n consumer

let measure standard branch retain n =
  let store={read=(fun _ -> None);emit=ignore;log=None} in
  let ctx={store;current="<top-level>";callers=[];library=None} in
  let prefix=if branch then "part_one: " else "" in
  let program=Runner.validate ~core:false (Parser.parse (prefix^source retain n)) in
  let sample run =
    Gc.full_major ();
    let before=Gc.stat () in
    let answer=run () in
    Gc.full_major ();
    let after=Gc.stat () in
    (* Keep the parsed input in both samples, so only result lifetime changes. *)
    let _retained_program=Sys.opaque_identity run in
    let log=match store.log with None -> 0 | Some log -> List.length log.undo in
    Printf.printf "%s,%s,%d,%d,%.0f,%.0f,%d\n%!"
      (if branch then "part" else "script") (if retain then "retain" else "drop")
      n log (after.minor_words-.before.minor_words)
      (after.promoted_words-.before.promoted_words)
      (after.live_words-before.live_words);
    assert (log=0);
    (match Sys.opaque_identity answer with
     | Seq v when retain ->
         assert (V.length v=n);
         V.iter (function
           | Seq pair ->
               let state=Eval.apply ctx Syntax.origin (V.get pair 0) [] in
               let i=match state with Int i -> Z.pred i | _ -> assert false in
               let cached=Eval.apply ctx Syntax.origin (V.get pair 1) [Int i] in
               assert (equal cached (Int(Z.succ (Z.mul i (Z.of_int 2)))))
           | _ -> assert false) v
     | Nil when not retain -> ()
     | _ -> assert false) in
  match program.global.parts with
  | [] -> sample (fun () -> fst (Runner.execute ctx standard program.global))
  | [_,body] -> isolated store (fun () -> sample (fun () -> Eval.suite ctx standard body))
  | _ -> assert false

let () =
  let store={read=(fun _ -> None);emit=ignore;log=None} in
  let standard=Eval.bootstrap {store;current="<top-level>";callers=[];library=None} Standard.source in
  print_endline "mode,policy,n,undo_entries,minor_words,promoted_words,live_words_delta";
  List.iter (fun retain ->
    List.iter (fun n ->
      List.iter (fun branch -> measure standard branch retain n) [false;true])
      [1;10;100;1000]) [false;true]
