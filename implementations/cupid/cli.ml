open Value
open Runner

type format = Text | Json | Lines
type source = Stdin | Inline of string | File of string
type options = {
  source:source; format:format; tests:bool; slow:bool; version:bool
}

let reindeer="Cupid"
let version="2.0.0"
let usage={|Cupid — santa-lang 2.0 (OCaml)
Usage: santa [options] [--] [file]
       santa [options] -e SOURCE
       santa [-o FORMAT] -v
       santa -h

Read UTF-8 source from a file, an expression, or standard input.
  -e, --eval SOURCE    Evaluate the supplied source text
  -t, --test           Run declared tests
  -s, --slow           Include @slow tests (requires --test)
  -o, --output FORMAT  Choose text (default), json, or streaming jsonl
  -v, --version        Show the implementation version
  -h, --help           Show this help
|}
exception Usage of string
let invalid msg=raise (Usage msg)
let parse_options argv =
  let initial={source=Stdin;format=Text;tests=false;slow=false;version=false} in
  let rec parse opt output = function
    | [] ->
        if opt.slow && not opt.tests then invalid "--slow needs --test";
        if opt.version && (opt.tests || opt.source<>Stdin) then
          invalid "--version only accepts an output format";
        opt
    | ("-t"|"--test")::rest when not opt.tests -> parse {opt with tests=true} output rest
    | ("-s"|"--slow")::rest when not opt.slow -> parse {opt with slow=true} output rest
    | ("-v"|"--version")::rest when not opt.version -> parse {opt with version=true} output rest
    | ("-o"|"--output")::fmt::rest when not output ->
        let format=match fmt with "text" -> Text | "json" -> Json | "jsonl" -> Lines
          | _ -> invalid "Output must be text, json, or jsonl" in
        parse {opt with format} true rest
    | ("-e"|"--eval")::src::rest when opt.source=Stdin ->
        parse {opt with source=Inline src} output rest
    | ["--";f] when opt.source=Stdin -> parse {opt with source=File f} output []
    | [f] when opt.source=Stdin && not (String.starts_with ~prefix:"-" f) ->
        parse {opt with source=File f} output []
    | _ -> invalid "Invalid argument list. Try santa --help"
  in parse initial false argv

let read_file path =
  try In_channel.with_open_bin path In_channel.input_all
  with Sys_error _ -> invalid ("Cannot read "^path)
let load = function
  | Stdin -> Sys.getcwd (),In_channel.input_all stdin
  | Inline source -> Sys.getcwd (),source
  | File path -> Filename.dirname path,read_file path

let clock () =
  let start=Unix.gettimeofday () and last=ref 0 in
  fun () ->
    let delta=int_of_float ((Unix.gettimeofday ()-.start)*.1000.) in
    last:=max !last delta; !last

module J = Yojson.Basic
(* Write in pieces. A copy of the whole line could need more memory than the
   program did. *)
let piece = 65536
let rec write (v:J.t) = match v with
  | `Assoc fields ->
      items '{' '}' (fun (name,x) -> write (`String name); print_char ':'; write x) fields
  | `List xs -> items '[' ']' write xs
  | `String s when String.length s>piece ->
      print_char '"';
      for i=0 to (String.length s-1)/piece do
        let start=i*piece in
        let text=J.to_string (`String (String.sub s start (min piece (String.length s-start)))) in
        output_substring stdout text 1 (String.length text-2)
      done;
      print_char '"'
  | _ -> print_string (J.to_string v)
and items : 'a. char -> char -> ('a -> unit) -> 'a list -> unit = fun first last show xs ->
  print_char first;
  List.iteri (fun i x -> if i>0 then print_char ','; show x) xs;
  print_char last

let output v = write v; print_newline ()
let str x : J.t = `String x
let value x = str (display x)
let obj fields : J.t = `Assoc fields
let operation op path data = obj ["op",str op;"path",str path;"value",data]
let replace = operation "replace"
let add = operation "add"
let status path state = replace (path^"/status") (str state)
let coords (p:Syntax.pos) =
  ["line",`Int p.line;"column",`Int p.column]
  @Option.fold ~none:[] ~some:(fun file -> ["file",str file]) p.file
let site (p:Syntax.pos) =
  Printf.sprintf "%sline %d, column %d"
    (Option.fold ~none:"" ~some:(fun file -> file^", ") p.file) p.line p.column

(* The Core adapter can explicitly request an ordinary source bootstrap.
   Production runs never consult the conformance library override. *)
let bootstrap adapter ctx =
  match adapter with
  | `Core ->
      (match Sys.getenv_opt "SANTA_CONFORMANCE_LIBRARY" with
       | Some path -> Eval.bootstrap ~optimized:false ctx (read_file path)
       | None -> Eval.bootstrap ctx Standard.source)
  | `Main | `Mock -> Eval.bootstrap ctx Standard.source

(* Text diagnostics show this many frames at each end of a deep stack. *)
let shown=20

(* Structured output keeps the innermost frames of a deep stack (§11.3). *)
let kept=4096

(* JSON and JSON Lines share one set of field builders. Flush the latter
   synchronously at each semantic transition, including console writes. *)
let run adapter opt now =
  let base,source=load opt.source in
  let started=ref false and events=ref [] in
  let patch ops=if opt.format=Lines then output (`List ops) in
  let text fmt=
    if opt.format=Text then Printf.kfprintf (fun _ -> print_newline ()) stdout fmt
    else Printf.ifprintf stdout fmt in
  let emit message =
    let event=obj ["message",str message;"timestamp_ms",`Int(now ())] in
    (match opt.format with
     | Json -> events:=event::!events
     | Text -> print_endline message
     | Lines -> patch [add "/console/-" event]) in
  let store={read=Http.read ~mock:(adapter=`Mock) ~base;emit;log=None} in
  let ctx={store;current="<top-level>";callers=[];library=None} in
  let begin_run kind fields =
    if opt.format=Lines then (
      output (obj (["type",str kind;"status",str "pending";"console",`List []]@fields));
      patch [status "" "running"]);
    started:=true in
  let complete kind fields final =
    match opt.format with
    | Json -> output (obj (["type",str kind;"status",str "complete";
                            "console",`List(List.rev !events)]@fields))
    | Lines -> patch (final@[status "" "complete"])
    | Text -> () in
  let sources=Hashtbl.create 4 in
  let failure code (location:Syntax.pos) message stack =
    let source=Option.value ~default:source (Hashtbl.find_opt sources location.file) in
    let message=match Diagnostic.token source location with
      | Some t when code="Name" && message=Eval.unknown t.data ->
          message^Diagnostic.suggest source t.data
      | _ -> message in
    let frame (n,p)=obj (("function",str n)::coords p) in
    let depth=List.length stack in
    let frames=if depth<=kept+1 then stack
      else List.filteri (fun i _ -> i<kept || i=depth-1) stack in
    let fields=["code",str code;"message",str message;
                "location",obj (coords location);"stack",`List(List.map frame frames)] in
    (match opt.format with
     | Text ->
         let file=match location.file,opt.source with
           | Some file,_ | None,File file -> Printf.sprintf "in %s," file
           | _ -> "at" in
         Printf.eprintf "%s error %s line %d, column %d\n\n%s%s\n" code file
           location.line location.column (Diagnostic.excerpt source location) message;
         if depth>1 then List.iteri (fun i (n,p) ->
           if depth<=2*shown || i<shown || i>=depth-shown then
             Printf.eprintf "  in %s, %s\n" n (site p)
           else if i=shown then
             Printf.eprintf "  ... %d more frames\n" (depth-2*shown)) stack
     | Lines when !started -> patch [status "" "error";add "/error" (obj fields)]
     | _ -> output (obj (("type",str "error")::fields)));
    2 in
  let timed f=let t=now () in let x=f () in x,`Int(now ()-t) in
  try
    let core=adapter=`Core in
    let entry = match opt.source with File path -> Some path | _ -> None in
    let program,modules=link ~core ?entry ~keep:(Hashtbl.replace sources) source in
    let std=bootstrap adapter ctx in
    let environment () =
      let scope=modules std in
      if core then scope else Services.externals scope in
    if opt.tests then (
      let total=List.length program.tests in
      let passed=ref 0 and failed=ref 0 and skipped=ref 0 in
      let summary ()=obj ["total",`Int total;"passed",`Int !passed;"failed",`Int !failed;
                         "skipped",`Int !skipped] in
      let skip (t:fixture)=t.slow && not opt.slow in
      let record i (t:fixture) phase parts =
        obj (["index",`Int(i+1);"slow",`Bool t.slow;"status",str phase]@parts) in
      let pending=List.mapi (fun i (t:fixture) ->
        record i t "pending" (if skip t then [] else List.map (fun (n,_) -> n,`Null) t.local.parts))
        program.tests in
      begin_run "test" ["tests",`List pending;"summary",summary ();"success",`Null];
      let tests=List.mapi (fun i t ->
        let path="/tests/"^string_of_int i in
        let outcome,count,phase,results=
          if skip t then "skip",skipped,"skipped",[]
          else (
            patch [status path "running"];
            let results=Runner.test ctx (environment ()) program t in
            let ok=List.for_all (fun (_,r) -> r.passed) results in
            (if ok then "pass" else "fail"),(if ok then passed else failed),"complete",results)
        in
        incr count;
        text "Test %d: %s" (i+1) outcome;
        List.iter (fun (n,r) ->
          if not r.passed then
            text "  %s: expected %s, got %s" n (display r.expected) (display r.actual)) results;
        let assertions=List.map (fun (n,r) ->
          n,obj ["passed",`Bool r.passed;"expected",value r.expected;"actual",value r.actual]) results in
        let child=record i t phase assertions in
        patch [replace path child;replace "/summary" (summary ())];
        child) program.tests in
      let success=`Bool(!failed=0) in
      text "Total %d, passed %d, failed %d, skipped %d" total !passed !failed !skipped;
      complete "test" ["tests",`List tests;"summary",summary ();"success",success]
        [replace "/success" success];
      if !failed=0 then 0 else 3)
    else if program.global.parts=[] then (
      begin_run "script" ["value",`Null;"duration_ms",`Null];
      let (x,_),ms=timed (fun () -> execute ctx (environment ()) program.global) in
      let s=display x in text "%s" s;
      complete "script" ["value",str s;"duration_ms",ms]
        [replace "/value" (str s);replace "/duration_ms" ms]; 0)
    else (
      let part phase data ms=obj ["status",str phase;"value",data;"duration_ms",ms] in
      begin_run "solution" (List.map (fun (n,_) -> n,part "pending" `Null `Null) program.global.parts);
      let _,env=execute ctx (environment ()) program.global in
      let results=List.map (fun (n,run) ->
        patch [status ("/"^n) "running"];
        let x,ms=timed run in
        let s=display x in text "%s: %s" n s;
        let child=part "complete" (str s) ms in
        patch [replace ("/"^n) child]; n,child) (solutions ctx program env) in
      complete "solution" results []; 0)
  with
  | Syntax.Static(code,p,m) -> failure code p m []
  | Error(code,p,m,stack) -> failure code p m stack
  | Out_of_memory | Stack_overflow ->
      failure "Resource" Syntax.origin exhausted
        (if !started then frames ctx Syntax.origin else [])

(* Tinsel handles the subcommand, standard streams and exit status. *)
let tinsel args =
  let tool="tinsel" in
  let local=Filename.concat (Filename.dirname Sys.executable_name) tool in
  let argv=Array.of_list (tool::args) in
  try
    try Unix.execv local argv with
    | Unix.Unix_error(Unix.ENOENT,_,_) -> Unix.execvp tool argv
  with Unix.Unix_error(err,_,_) ->
    Printf.eprintf "Cannot run tinsel (%s). Install tinsel beside santa or on PATH.\n"
      (Unix.error_message err);
    2

(* Eight million words hold about 200,000 nested calls. Each minor collection
   scans the whole stack, so the default of 1 GiB would take many minutes to
   exhaust. *)
let stack_limit = 8*1024*1024

(* The runtime flushes stdout again on exit. Once a write has failed, send
   the rest nowhere instead of raising a second time. *)
let abandon_output () =
  let null=Unix.openfile "/dev/null" [Unix.O_WRONLY] 0 in
  Unix.dup2 null Unix.stdout; Unix.close null

let main adapter =
  let now=clock () in
  Gc.set {(Gc.get ()) with stack_limit};
  try
    let status=match List.tl (Array.to_list Sys.argv) with
    | (("fmt"|"check")::_ as args) when adapter=`Main -> tinsel args
    | ["-h"|"--help"] ->
        print_string usage;
        if adapter=`Main then print_endline {|
Tinsel tools
  santa fmt [args...]    Format Santa source
  santa check [args...]  Analyze source without executing it|};
        0
    | args ->
        let opt=parse_options args in
        Memory.limit (lazy (Memory.default ()));
        if opt.version then (
          (match opt.format with
           | Text -> Printf.printf "%s %s\n" reindeer version
           | _ -> output (obj ["reindeer",str reindeer;"version",str version])); 0)
        else run adapter opt now in
    flush stdout; status
  with
  | Usage message -> prerr_endline message; 1
  | Sys_error message -> prerr_endline message; abandon_output (); 1
