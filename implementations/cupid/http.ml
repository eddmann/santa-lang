(* §11.2 read. Only the explicitly selected test adapter gets a mock origin.
   The curl subprocess uses an argument vector, no config file, no automatic
   redirects, and reads authentication exclusively through its stdin. *)
let ( let* ) = Option.bind
let valid s = if String.is_valid_utf_8 s then Some s else None
let starts prefix s = String.starts_with ~prefix s
let strip prefix s =
  String.sub s (String.length prefix) (String.length s - String.length prefix)
let digits s = s <> "" && String.for_all (function '0'..'9' -> true | _ -> false) s
let get_file path = In_channel.with_open_bin path In_channel.input_all |> valid

let parse_puzzle s =
  match String.split_on_char '/' s with
  | [year; day] when String.length year = 4 && digits year && digits day ->
      let y = int_of_string year in
      let d = String.fold_left (fun n c -> min 26 (10*n+Char.code c-48)) 0 day in
      if y >= 2015 && d >= 1 && d <= 25 then Some (y,d) else None
  | _ -> None

let mock_url url =
  let prefix = "https://adventofcode.com/" and local = "http://127.0.0.1:" in
  if starts prefix url then
    let* origin = Sys.getenv_opt "SANTA_CONFORMANCE_AOC_ORIGIN" in
    if starts local origin && digits (strip local origin) then
      Some (origin ^ "/" ^ strip prefix url)
    else None
  else if starts local url then
    match String.split_on_char '/' (strip local url) with
    | port::_ when digits port -> Some url
    | _ -> None
  else None

let http ~mock ~session url =
  let env = Unix.environment () |> Array.to_list
    |> List.filter (fun s -> not (starts "SANTA_CLI_SESSION_TOKEN=" s))
    |> Array.of_list in
  let rec request remaining url =
    let* url = if mock then mock_url url else Some url in
    let argv = ["curl"; "-q"; "--silent"; "--globoff"; "--proto"; "=http,https";
                "--max-time"; "30"; "--write-out"; "\n%{response_code}%{redirect_url}"]
               @ (if mock then ["--noproxy"; "*"] else [])
               @ (if Option.is_some session then ["--header"; "@-"] else [])
               @ ["--url"; url] |> Array.of_list in
    let ((ic,oc,_) as proc) = Unix.open_process_args_full "curl" argv env in
    let result =
      try
        Option.iter (fun token -> Printf.fprintf oc "Cookie: session=%s\n" token) session;
        close_out oc;
        let body = In_channel.input_all ic in
        let status = Unix.close_process_full proc in
        if status = Unix.WEXITED 0 then Some body else None
      with ex -> (try ignore (Unix.close_process_full proc) with _ -> ()); raise ex
    in
    let* body = result in
    let* i = String.rindex_opt body '\n' in
    if i+4 > String.length body then None else
    match int_of_string_opt (String.sub body (i+1) 3) with
    | Some code when code>=200 && code<=299 -> valid (String.sub body 0 i)
    | Some (301|302|303|307|308) when remaining>0 && String.length body > i+4 ->
        request (remaining-1) (String.sub body (i+4) (String.length body-i-4))
    | _ -> None
  in request (if Option.is_some session then 0 else 5) url

let cache path contents =
  try
    let tmp, ch = Filename.open_temp_file ~temp_dir:(Filename.dirname path)
      ~mode:[Open_binary] "aoc-" ".tmp" in
    Fun.protect ~finally:(fun () -> close_out_noerr ch; Sys.remove tmp)
      (fun () -> output_string ch contents; close_out ch; Unix.link tmp path)
  with Sys_error _ | Unix.Unix_error _ -> ()

let puzzle ~mock ~base s =
  let* year,day = parse_puzzle s in
  let path = Filename.concat base (Printf.sprintf "aoc%d_day%d.input" year day) in
  let miss =
    try (Unix.lstat path).st_kind = Unix.S_DIR
    with Unix.Unix_error(Unix.ENOENT,_,_) -> true
  in
  if not miss then get_file path else
  let* token = Sys.getenv_opt "SANTA_CLI_SESSION_TOKEN" in
  if token="" || String.exists (fun c -> Char.code c<=32 || Char.code c=127 || c=';') token then None
  else
    let url = Printf.sprintf "https://adventofcode.com/%d/day/%d/input" year day in
    let* text = http ~mock ~session:(Some token) url in
    cache path text;
    Some text

let read ~mock ~base path =
  try
    if starts "aoc://" path then puzzle ~mock ~base (strip "aoc://" path)
    else
      let low = String.lowercase_ascii path in
      if starts "https://" low || starts "http://" low then http ~mock ~session:None path
      else get_file (if Filename.is_relative path then Filename.concat base path else path)
  with Sys_error _ | Unix.Unix_error _ | Invalid_argument _ -> None
