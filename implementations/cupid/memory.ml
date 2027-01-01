(* A budget for the OCaml heap. The runtime aborts the process when a minor
   collection cannot get memory, so a growing program has to stop earlier.
   Work that can grow calls [tick], and a large allocation asks for [room]
   first. Both raise Out_of_memory in the interpreter's own code, never inside
   the collector, and the evaluator reports it as Resource. *)
let word = Sys.word_size/8
let mib = 1 lsl 20

(* The heap may fill 7/8 of the budget, garbage included. Live values may
   take 5/8. The difference is the least that can be allocated between two
   full collections, so a program near the limit still makes progress. The
   last eighth covers the minor heap, a growing buffer and the report. *)
let budget = ref (lazy max_int)
let ceiling () = Lazy.force !budget/word/8*7
let keep () = Lazy.force !budget/word/8*5

(* The major heap cannot reach the ceiling before the runtime's running total
   of words allocated there passes [next]. That total is exact and cheap to
   read. The size of the heap is only known after a minor collection. *)
let next = ref infinity
let allocated () = let _,_,major=Gc.counters () in major

let measure words =
  let size () = Gc.minor (); (Gc.quick_stat ()).heap_words in
  let ceiling=ceiling () in
  let full heap = heap+words>ceiling in
  let heap=size () in
  let heap=
    if not (full (heap+ceiling/16)) then heap
    else (
      Gc.compact ();
      let live=size () in
      if live>keep () || full live then raise Out_of_memory;
      live) in
  next:=allocated () +. float (ceiling-heap)

let check bytes =
  let words=bytes/word in
  if allocated () +. float words> !next then measure words

(* Between two ticks an ordinary step allocates a few kilobytes at most. *)
let interval = 256
let large = 16384
let countdown = ref interval
let tick () =
  decr countdown;
  if !countdown<=0 then (countdown:=interval; check 0)
let room bytes = if bytes>large then check bytes
(* A List made by repetition can claim more items than an Integer of bytes. *)
let room_for items words =
  room (if items>max_int/word/words then max_int else items*words*word)

(* A buffer doubles when it is full and holds both copies while it does. *)
let extend b n =
  let size=Buffer.length b in
  if size lxor (size+n)>size then room (2*(size+n))
let add b s = extend b (String.length s); Buffer.add_string b s
let add_sub b s i n = extend b n; Buffer.add_substring b s i n
let contents b = room (Buffer.length b); Buffer.contents b

let read_all input =
  let b=Buffer.create 65536 and chunk=Bytes.create 65536 in
  let rec loop () =
    let n=In_channel.input input chunk 0 (Bytes.length chunk) in
    if n=0 then contents b
    else (extend b n; Buffer.add_subbytes b chunk 0 n; loop ()) in
  loop ()

(* Small programs finish before the budget matters, so work it out late. *)
let limit bytes = budget:=bytes; next:=float mib

(* The number after [prefix] in a system file, if there is one. *)
let bound path prefix scale =
  match In_channel.with_open_bin path In_channel.input_all with
  | exception Sys_error _ -> max_int
  | text ->
      let number line =
        if String.starts_with ~prefix line then
          let n=String.length prefix in
          Scanf.sscanf_opt (String.sub line n (String.length line-n)) " %d" scale
        else None in
      Option.value ~default:max_int
        (List.find_map number (String.split_on_char '\n' text))

(* Stay clear of a smaller limit set on the machine, container or process.
   The runtime reserves 272 MiB of addresses, and the stack needs some too. *)
let default () =
  match Option.bind (Sys.getenv_opt "SANTA_CUPID_MEMORY") int_of_string_opt with
  | Some n when n>0 -> min n (max_int/mib) * mib
  | _ ->
      List.fold_left min (4096*mib) [
        bound "/proc/meminfo" "MemTotal:" (fun kib -> kib*512);
        bound "/sys/fs/cgroup/memory.max" "" (fun n -> n/4*3);
        bound "/sys/fs/cgroup/memory/memory.limit_in_bytes" "" (fun n -> n/4*3);
        bound "/proc/self/limits" "Max address space" (fun n ->
          max (16*mib) ((n-384*mib)/3*2))]
