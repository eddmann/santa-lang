(* Small printer for the walkthrough, linked against Cupid's actual parser. *)
open Santa_lang
open Syntax
let rec print depth e =
  let show s = Printf.printf "%s%s\n" (String.make (2 * depth) ' ') s in
  let child = print (depth + 1) in
  match e.node with
  | Let (_, {pat = Bind name; _}, value) -> show ("Let " ^ name); child value
  | Lambda ([{pat = Bind name; _}], body, _) -> show ("Lambda " ^ name); child body
  | Call (fn, args) -> show "Call"; child fn; List.iter (fun (_, a) -> child a) args
  | Range (lo, Some hi, inclusive) ->
      show (if inclusive then "Range inclusive" else "Range exclusive"); child lo; child hi
  | Binary (a, op, b) -> show ("Binary " ^ op); child a; child b
  | Slot i -> show ("Slot " ^ string_of_int i)
  | Name name -> show ("Name " ^ name)
  | Lit (LInt i) -> show ("Int " ^ Z.to_string i)
  | _ -> failwith "Unrecognised form in double.santa"
let () = In_channel.input_all stdin |> Parser.parse |> List.iter (print 0)
