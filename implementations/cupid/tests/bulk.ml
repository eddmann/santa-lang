(* Quick in-process development check using the harness's Core JSON export.
   For release verification use the independent, process-per-case harness. *)
open Santa_lang
open Value
open Yojson.Basic.Util

let () =
  let count = ref 0 and failures = ref 0 in
  let store = {read=(fun _ -> None); emit=ignore; log=None} in
  let ctx = {store; current="<top-level>"; callers=[]; library=None} in
  let env = Eval.bootstrap ctx Standard.source in
  let test line =
    let entry = Yojson.Basic.from_string line in
    let id = entry |> member "id" |> to_string in
    let source = entry |> member "source" |> to_string in
    let expected = entry |> member "expect" in
    let field, result =
      try
        (* Link against only this case's virtual files, never the host. *)
        let files = match member "files" entry with
          | `Null -> []
          | obj -> List.map (fun (path,text) ->
              Runner.normalize path, to_string text) (to_assoc obj) in
        let read_module path = match List.assoc_opt path files with
          | Some source -> source
          | None -> raise (Sys_error "Missing fixture") in
        let program, modules =
          Runner.link ~core:true ~entry:"case.santa" ~read_module source in
        let value, _ = Runner.execute ctx (modules ctx env) program.global in
        "value", display value
      with
      | Syntax.Static (code, _, _) | Error (code, _, _, _) -> "error", code
      | exn -> "exception", Printexc.to_string exn
    in
    incr count;
    if member field expected <> `String result then (
      incr failures;
      Printf.eprintf "%s: %s %s in %s, expected %s\n%!" id field result
        source (Yojson.Basic.to_string expected))
  in
  (try while true do test (read_line ()) done with End_of_file -> ());
  Printf.printf "%d checked, %d failures\n" !count !failures;
  if !count = 0 || !failures > 0 then exit 1
