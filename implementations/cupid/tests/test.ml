open Santa_lang

let eval = Runner.core ~standard:Standard.source

let check source expected =
  let result = Value.display (eval source) in
  if result <> expected then
    failwith (Printf.sprintf "%S should give %s, got %s" source expected result)

let reject source code =
  match eval source with
  | exception Syntax.Static (actual, _, _) | exception Value.Error (actual, _, _, _)
    when actual = code -> ()
  | _ -> failwith (Printf.sprintf "%S should fail with %s" source code)

(* Quadratic work costs sixteen times as much at four times the size. The
   allowance hides noise, while each workload takes seconds if it regresses. *)
let cpu f =
  let start=Sys.time () in
  ignore (Sys.opaque_identity (f ()));
  Sys.time () -. start
let growth name source n =
  let cost n=cpu (fun () -> eval (source n)) in
  let small=cost n in
  let large=cost (4*n) in
  if large>10. *. small +. 0.5 then
    failwith (Printf.sprintf "%s took %.2fs, then %.2fs for four times the size" name small large)

let static_at ?(core=true) src code line column =
  match Runner.validate ~core (Parser.parse src) with
  | exception Syntax.Static (actual,p,_)
    when actual=code && (p.line,p.column)=(line,column) -> ()
  | exception Syntax.Static (actual,p,_) ->
      failwith (Printf.sprintf "%S should fail with %s at %d:%d, got %s at %d:%d"
        src code line column actual p.line p.column)
  | _ -> failwith (Printf.sprintf "%S should fail with %s" src code)

let boundaries () =
  check "1.. || true" "true";
  check "1.. && 0" "false";
  static_at "map |x| if x |> _ > 1 { x }" "Syntax" 1 14;
  static_at "if 1\n(2) { 3 }" "Syntax" 2 1;
  (* The match braces enclose a guard, so it continues across a line break. *)
  check "match 1 { x if x == 1\n&& true { 2 } }" "2";
  check "(if size\n([1]) { 3 })" "3";
  static_at ~core:false "part_one\n: 42" "Syntax" 2 1;
  static_at {|"a\|} "Syntax" 1 3;
  (* A brace always opens a block. Commas belong in a Set. *)
  check "let x=1; [{x}, {}, #[x], #[], #[#[x], ..[2, 2],]]" "[1, nil, #[1], #[], #[#[1], 2]]";
  check "[#[1\n-2], {1\n-2}, -(#[1, 2] |> size)]" "[#[-1], -2, -2]";
  check "match #[1] { Set(s) if s == #[1] { size(1..#[3][3]) } }" "2";
  static_at "{1, 2}" "Syntax" 1 3;
  static_at "# [1]" "Syntax" 1 1;
  static_at "let f = |#[x]| x" "Syntax" 1 10

let section_errors () =
  let at src line column = static_at ~core:false src "Section" line column in
  at "part_one: 1; test: { @slow part_one: 1 }" 1 22;
  at "part_one: 1; test: { foo: 2 }" 1 14;
  at "part_one: 1; test: { input: 1; input: 2 }" 1 14;
  at "part_one: 1; test: { test: { part_one: 1 } }" 1 14;
  at "test: { part_one: 1; part_one: 2 }" 1 9;
  at "part_one: 1; test: { part_one: 1; foo: 2 }\nbad: 3" 1 35;
  at "let f = || { part_one: 1 }\nbad: 1" 1 14;
  at "part_one: 1\npart_one: 2\ntest: 3" 2 1

(* Files exist only in this table. The entry is /work/a/main.santa. *)
let imports () =
  let modules=[
    "/work/a/lib/fail.santa", "let f = |x| x / 0\nf(1)";
    "/work/a/lib/syntax.santa", "1 +";
    "/work/b/deep.santa", {|import "./absent.santa"|};
    "/work/a/lib/export.santa", "|x| 1 / x"] in
  let read_module path=match List.assoc_opt path modules with
    | Some text -> text | None -> raise (Sys_error path) in
  let run source =
    let store={Value.read=(fun _ -> None);emit=ignore;log=None} in
    let ctx={Value.store;current="<top-level>";callers=[];library=None} in
    let program,modules=Runner.link ~core:true ~entry:"/work/a/main.santa" ~read_module source in
    let env=modules (Eval.bootstrap ctx Standard.source) in
    fst (Runner.execute ctx env program.global) in
  let show (p:Syntax.pos) =
    Printf.sprintf "%s:%d:%d" (Option.value ~default:"" p.file) p.line p.column in
  let expect source want =
    let got=match run source with
      | value -> Value.display value
      | exception Syntax.Static(code,p,_) -> code^" "^show p
      | exception Value.Error(code,p,_,stack) ->
          String.concat " " (code::show p::List.map (fun (n,p) -> n^"="^show p) stack) in
    if got<>want then failwith (Printf.sprintf "%S should give %s, got %s" source want got) in
  expect "let g = || import \"./lib/fail.santa\"\nlet h = || { g(); 1 }\nh()"
    "ZeroDivision lib/fail.santa:1:15 f=lib/fail.santa:1:15 g=lib/fail.santa:2:1 h=:2:14 <top-level>=:3:1";
  expect "let f = import \"./lib/export.santa\"\nf(0)"
    "ZeroDivision lib/export.santa:1:7 <lambda>=lib/export.santa:1:7 <top-level>=:2:1";
  expect "import \"./lib/syntax.santa\"" "Syntax lib/syntax.santa:1:4";
  expect "import \"../b/deep.santa\"" "Import ../b/deep.santa:1:1";
  expect "import \"./absent.santa\"" "Import :1:1"

let binding_errors () =
  (* The inner pattern selects both the error class and its position. *)
  let reject_at src code column =
    match eval src with
    | exception Value.Error (actual,p,_,_)
      when actual=code && p.line=1 && p.column=column -> ()
    | _ -> failwith (Printf.sprintf "%S should fail with %s at 1:%d" src code column) in
  reject_at "let List([Integer(x)]) = []" "Type" 11;
  reject_at "let Integer([x]) = 1" "Pattern" 13;
  reject "let [Integer(x), .._, Integer(y), z] = [4,5]" "Type";
  reject "let #{x: String(s)} = #{}" "Type";
  reject "let f = |[x], Integer(y)| y; f(0, false)" "Pattern";
  check "let f = |Integer(x), y| x + y; match f(false) { Function(_) { true } }" "true";
  reject "let f = |Integer(x), y| x + y; f(false)(1)" "Type";
  check "if let [Integer(x)] = [] { x } else { 3 }" "3";
  check "match [false] { [Integer(x)] { x } _ { 4 } }" "4";
  reject "if let [Integer(x)] = unfold(0, |_| 1/0) { x }" "ZeroDivision"

(* Exercise the same operations on both sides of a persistent vector split.
   The original must survive subsequent path rebuilding unchanged. *)
let vectors () =
  let module V = Vector in
  let values = List.init 8192 Fun.id in
  let base = List.fold_left V.push V.empty values in
  let shifted = V.append (V.slice base 4096 8192) (V.slice base 0 4096) in
  List.iteri (fun i v ->
    assert (V.get base i = v);
    assert (V.get shifted i = (v+4096) mod 8192)) values;
  assert (V.length base = 8192 && V.height base < 24);
  let b=V.Builder.create V.empty in
  List.iteri (fun i x ->
    V.Builder.add b x;
    if i mod 31=0 then (
      let snapshot=V.Builder.finish b in
      assert (V.equal Int.equal snapshot (V.slice base 0 (i+1))))) values;
  let built=V.Builder.finish b in
  assert (V.equal Int.equal built base);
  let arr=V.to_array built in
  let v=V.of_array arr in
  arr.(0)<-42;
  assert (V.get built 0=0 && V.get v 0=0);
  let random=Random.State.make [|4;5|] in
  let current=ref v and model=ref (Array.of_list values) in
  for step=0 to 1000 do
    let i=Random.State.int random 8192 in
    let old= !current in
    current:=V.set old i step;
    assert (V.get old i=(!model).(i));
    (!model).(i)<-step;
    let k=Random.State.int random 8192 in
    current:=V.append (V.slice !current k 8192) (V.slice !current 0 k);
    model:=Array.init 8192 (fun i -> (!model).((i+k) mod 8192));
    if step mod 25=0 then (
      assert (V.height !current < 24);
      assert (V.to_array !current= !model);
      assert (V.to_list (V.reverse !current)=List.rev (Array.to_list !model)))
  done;
  assert (V.to_list base=values);
  (* Exercise a mixture of constant leaves, sealed pages and ordinary
     leaves. Splitting a leaf during an update must rebalance its spine. *)
  let init=V.append (V.make 6145 7) (V.page 1024 Fun.id) in
  let current=ref init and model=V.to_array init in
  for step=0 to 4000 do
    let i=Random.State.int random (Array.length model) in
    let old= !current in
    current:=V.set old i step;
    assert (V.get old i=model.(i));
    model.(i)<-step;
    if step mod 100=0 then (
      assert (V.height !current<24);
      let want=V.of_array model in
      assert (V.equal Int.equal !current want && V.equal Int.equal want !current);
      assert (V.to_list (V.reverse !current)=List.rev (Array.to_list model)))
  done;
  assert (V.get init 0=7 && V.get init 6145=0);
  assert (V.to_list (V.slice init 6143 6148)=[7;7;0;1;2])

let decimals () =
  let random = Random.State.make [| 7; 41 |] in
  for _ = 1 to 512 do
    let bits = Random.State.bits64 random in
    let number = Int64.float_of_bits bits in
    if Float.is_finite number then (
      let s = Value.decimal_string number in
      assert (String.contains s '.');
      assert (not (String.contains s 'e'));
      assert (float_of_string s = number))
  done

(* Every consumer sees the same step protocol. Test with computed groups,
   an actual nil element, and an End that has an observable effect. *)
let sequences () =
  check {|join("·", "é🇬🇧👩‍🚀")|} {|"é·🇬🇧·👩‍🚀"|};
  check "chunk(2, #[3, 1, 3, 2])" "[[3, 1], [2]]";
  reject "chunk(0, #[])" "Domain";
  reject "chunk(0, #{})" "Type";
  reject {|join("-", #{})|} "Type";
  reject "bound([])" "Name";
  reject {src|require(true, "Unbounded")|src} "Domain";
  reject "unfold(_, id, 0)" "Arity";
  reject "memoize(unfold)(0, id, _)" "Arity";
  reject "(unfold >> first)(0, id, nil)" "Arity";
  reject "first(unfold(0, |_| [1]))" "Pattern";
  check {src|
    let source = unfold(1, |n| if n <= 3 { [n, n+1] })
    let xs = source |> flat_map(|x| [nil, x])
    let [a,..mid,z] = xs
    [a,mid,z,xs[-3],size(xs),[..xs]]
  |src} "[nil, [1, nil, 2, nil], 3, 2, 6, [nil, 1, nil, 2, nil, 3]]";
  check {src|
    let mut n=0
    let xs=unfold(0, |x| { n=n+1; if x < 2 { [x,x+1] } })
    match xs {
      [a,b,c] { nil }
      [a,..more] { [n,list(more),list(more),n] }
    }
  |src} "[3, [1], [1], 3]";
  check {src|
    let mut n=0
    let xs=1.. |> map(|x| { n=n+1; x })
    let pairs=zip(xs, [10,20])
    [n,list(limit(2,pairs)),n,list(pairs),n]
  |src} "[0, [[1, 10], [2, 20]], 2, [[1, 10], [2, 20]], 5]";
  check "list(zip([],unfold(1, |_| 1/0)))" "[]";
  reject "list(zip(unfold(1, |_| 1/0), []))" "ZeroDivision";
  check "1.. |> flat_map(repeat) |> limit(3) |> list" "[1, 1, 1]";
  check "list(limit(0,unfold(1, |_| 1/0)))" "[]";
  check "list(limit(2,#{1:nil,2:false,3:0}))" "[[1, nil], [2, false]]";
  check "list(by(2, skip(2, seq([1,2,3,4,5]))))" "[3, 5]";
  reject "list(skip(3,map(|_| 1/0,1..3)))" "ZeroDivision";
  check {src|uncons("👩‍🚀é")|src} {|["👩‍🚀", "é"]|}

let list_size () =
  check {src|
    let count_items=size
    let size=|_| 42
    let xs=[nil,false,0]
    [size(xs),count_items(xs),count_items(_)(xs),count_items(seq(xs))]
  |src} "[42, 3, 3, 3]";
  check {src|
    let mut n=0
    let xs=map(|x| {n=n+1; x}, 1..=3)
    [size(xs),n]
  |src} "[3, 3]";
  let overridden=Runner.core ~standard:"let size = |_| 17" "size([1,2])" in
  assert (Value.display overridden = "17")

(* Both modes see the exact same library bytes. Inspect the cursor to prove
   one path dispatched map directly and the other executed its Santa body. *)
let specializations () =
  let reference=Runner.core ~optimized:false ~standard:Standard.source in
  let mapping="map(id, 1..=3)" in
  (match eval mapping,reference mapping with
   | Value.Stream {step=Select("map",_,_);_},Value.Stream {step=Unfold _;_} -> ()
   | _ -> failwith "expected specialized and ordinary map cursors");
  let observe f src =
    try Value.display (f src) with
    | Value.Error (code,p,_,_) -> Printf.sprintf "%s at %d:%d" code p.line p.column in
  List.iter (fun src ->
    let got=observe eval src and want=observe reference src in
    if got<>want then failwith (Printf.sprintf "%s gave %s, expected %s" src got want))
    [
      "let xs=5..=1; [sum(xs),fold(10,+,xs),reduce(+,xs),min(xs),max(xs)]";
      "let xs=5..1; [sum(xs),fold(10,+,xs),reduce(+,xs),min(xs),max(xs)]";
      "let xs=1..1; [sum(xs),fold(10,+,xs),min(xs),max(xs)]";
      "reduce(+,1..1)";
      "let xs=4..=2; [skip(0,xs), skip(1,xs), skip(2,xs), skip(3,xs), skip(4,xs)]";
      "let xs=seq(#{1:nil,2:false}); [take(2,xs),list(xs)]";
      "let xs=skip(3,1..); [match xs { LazySequence(_) { 1 } },take(3,xs),take(3,xs)]";
      {|[uncons([]),uncons([nil]),uncons(""),uncons("éx"),uncons(#[]),uncons(#[2,1]),uncons(#{}),uncons(#{1:2,3:4})]|};
      "[uncons(3..1),uncons(1..1),uncons(1..=1),uncons(2..),uncons(5..=3)]";
      "let mut n=0; let xs=map(|x| { n=n+1; x },1..); let [x,tail]=uncons(xs); [x,n,first(tail),n,first(tail),n]";
      "uncons(uncons)";
      "1; uncons(2)";
      "uncons(map(|x| 1/x,0..))";
      "breakable(|| uncons(map(|x| { break x },7..)))";
      "map(uncons,[[1,2],#[3],4..5])";
      "let mut n=0; let a=map(|x| { n=n+1; x },1..); [take(2,limit(8,skip(3,a))),n]";
      "let mut n=0; let a=map(|x| { n=n+1; x },1..); [list(limit(8,limit(2,a))),n]";
      "let f=|x| if x==4 { 1/0 } else { x }; take(3,map(f,1..))";
      "let f=|x| if x==4 { 1/0 } else { x }; take(4,map(f,1..))";
      "let xs=iterate(_+1,0); [take(2,rest(xs)), first(xs),take(2,xs)]";
      "let xs=flat_map(|x| [nil,x],1..); [take(3,rest(xs)),take(4,xs)]";
      "let xs=cycle([nil,false,1]); [take(3,rest(xs)),take(4,xs)]";
      "let xs=map(_+1,1..); match xs { [a,b,c] {nil} [_,..tail] {take(5,tail)} }";
      "let mut c=1; let xs=map(|x|x+c,1..); let add=|a,b|{c=c+1; a+b}; fold(0,add,limit(3,xs))";
      "let xs=map(2*_,[1,2,2305843009213693952,4,5.5]); [xs,reduce(+,xs)]";
      "let f=|a,b| a*b+1; fold(1,f,[1,2,3,4,5])";
      "let f=|a,b| a*b+1; fold(1,f,[1,2,3,2305843009213693951,5])";
      "let f=|a,b| a/b; fold(24,f,[2,3,0])";
      "let mut calls=[]; let xs=map(|x| {calls=push(x,calls); x}, 1..6); [min(xs), calls]";
      "min(#{1:5,2:3})";
      "max(3,2,3.0,1)";
      "max([nil,1])";
      "let s=#[nil,false,0]; [size(s),includes?(s,nil),excludes?(s,false),size(s-#[0])]";
      "let d=#{1:nil,2:false}; [size(d),includes?(d,1),includes?(d,3),values(map(id,d))]";
      "includes?(#[1], || 1)";
      "into(#{}, [[1,2],[1,nil],[2,false]])";
      "list(map(_+1,filter(_%2==0,1..8)))";
      "filter_map(id,[nil,false,0,[],#[]])";
      "transform(|x| [x,x], [2])";
      "map(|x| x+1, #{1:4,2:9})";
      "map(|x| x%2, #[1,2,3])";
      "let partial = map(false); partial([])";
      "let xs = []; take(false, xs)";
      "let aliases = [sum,fold(0,+),size]; map(|f| f([1,2,3]), aliases)";
      "reduce(+,[])";
      "reduce(+,#{1:2,2:3})";
      "fold(0,|a,b| if b==2 { break a } else { a+b }, 1..)";
      "each(|x| if x==2 { break x },1..)";
      "breakable(|| count(|x| { break x },1..))";
      "breakable(|| sum(map(|x| { break x },1..)))";
      "sum([9007199254740992,1,-9007199254740992,0.0])";
      "sum([bit_shift_left(1,1024),0.0,nil])";
      "sum([bit_shift_left(1,1024),0.0])";
      "let mut n=0; let xs=map(|x| { n=n+1; x }, 1..); [take(2,xs),n,take(1,xs),n]";
      "let x=seq([1,2,3]); let y=zip(x,repeat(3)); [list(y),list(y)]";
      "take(5,cycle([nil,false]))";
      "let xs=flat_map(|x| [x,x],1..); [first(xs),second(xs)]";
      "let map=|f,xs| 123; map(id, [1])";
      "let a=[1,2]; [assoc(-2, a, a), assoc(4, nil, a), a]";
      "update(-3, |_| 1/0, [1,2])";
      "update(0, |_| 1/0, [])";
      "update(|| 1, |_| 1/0, #{})";
      "let mut a=[1,2,3]; a=update(-2,|x| {a=[];x+1},a); a";
      "let d=#{1:nil}; [update(2,|x| x??5,d), update(1,id,d),d]";
      "let xs=[1,2,3]; [rotate(-4,xs),rotate(0,xs),rotate(7,xs),reverse(xs)]";
      "let mut calls=[]; let f=|x,y| {calls=push([x,y],calls);x-y}; [sort(f,[5,1,2,1,4]),calls]";
      "sort(|x,y| nil,[2,1])";
      "breakable(||sort(|x,y| {break y},[1,2,3]))";
      "breakable(||update(1, |x| {break x}, [2,4]))";
      {|join("", ["a","́","👩","‍🚀","🇺","🇸"])|};
      {|join(" ", [nil,false,1.5,[1,2],#{1:2}])|};
      {|join(".",map(_+1,1..4))|};
      {|let f=join("-"); [f(""), f("á🇺🇸b"), f(#[3,1,3,2])]|};
      "let pairs=chunk(2); [pairs(#[]), pairs(#[nil, false, 0])]";
      "chunk(0, #[3, 1])";
      {|let s="👩‍🚀á🇺🇸b"; [reverse(s),chunk(2,s),chunk(1,s),replace("",".",s)]|};
      {|[replace("",".",""), replace("aa",".","aaaaa"),replace("aa",".","aaaa")]|};
      "let xs=[0,1,2,3,4]; [chunk(2,xs),chunk(9,xs),chunk(1,[])]";
      "let xs=map(id, 1..5); [xs[-1],xs[-4],xs[-5],xs[-999999999999999999999999]]";
      {|breakable(||join("",map(|n| {break n},1..)))|};
      "let n=-513; [bit_or(n,15),bit_and(n,-23),bit_xor(n,42),bit_not(n),bit_shift_right(n,99),bit_shift_left(n,12)]";
    ]

let undo_log () =
  check {|let mut calls=0; let f=memoize |x| {calls=calls+1; nil};
    f([1, #[2,3]]); f([1, #[3,2]]); f([1.0, #[2,3]]); calls|} "2";
  reject "let f=memoize(id); f([[id]])" "Hash";
  let open Value in
  let store={read=(fun _ -> None);emit=ignore;log=None} in
  let cell=Eval.cell true (Some (integer 1)) in
  let memo=fresh_memo store in
  let write n =
    write_cell store cell (integer n);
    write_memo store memo KNil (integer n) in
  let count ()=List.length (Option.get store.log).undo in
  isolated store (fun () ->
    for i=1 to 1000 do write i done;
    assert (count ()=2);
    (try isolated store (fun () -> write 1001; assert (count ()=2); raise Exit)
     with Exit -> ());
    assert (cell.contents=Some(integer 1000));
    assert (find_memo memo KNil=Some(integer 1000));
    isolated store (fun () ->
      let k=KList [KInt Z.one] in
      write_memo store memo k Nil;
      assert (find_memo memo KNil=Some(integer 1000));
      assert (find_memo memo k=Some Nil));
    assert (find_memo memo (KList [KInt Z.one])=None);
    write 1002;
    assert (count ()=2));
  assert (cell.contents=Some(integer 1));
  assert (find_memo memo KNil=None);
  assert (cell.saved_in==base_epoch && memo.cached_in==base_epoch);
  let local,cache=isolated store (fun () ->
    let local=Eval.cell ~born:(epoch store) true None and cache=fresh_memo store in
    let update n=write_cell store local (integer n);write_memo store cache KNil (integer n) in
    update 17;
    assert (count ()=0);
    isolated store (fun () -> update 18; update 19; assert (count ()=2));
    assert (local.contents=Some(integer 17) && find_memo cache KNil=Some(integer 17));
    update 20;
    assert (count ()=0);
    local,cache) in
  assert (local.contents=Some(integer 20) && find_memo cache KNil=Some(integer 20));
  isolated store (fun () -> write_cell store local Nil; assert (count ()=1));
  assert (local.contents=Some(integer 20))

let local_calls () =
  check "let outer=|a| |x| x+a; let f=outer(3); [f(7),outer(8)(2)]" "[10, 10]";
  check "let f=|x| {let y=|| x; let x=1; [x,y()]}; f(8)" "[1, 8]";
  check "let f=|x| if let [x]=[3] {x} else {x}; f(7)" "3";
  check "let f=|x| match 4 { x { x } }; f(7)" "4";
  check "let mut x=1; let f=|x| x+1; [f(4),x]" "[5, 1]";
  reject "let mut x=1; let f=|x| { x=2 }; f(4)" "Immutable";
  check {src|
    let make=|n| {let mut x=n; |d| {x=x+d; x}}
    let saved=list(map(make,0..100))
    [saved[0](1),saved[99](2),saved[0](1)]
  |src} "[1, 101, 2]";
  let open Value in
  let store={read=(fun _ -> None);emit=ignore;log=None} in
  let ctx={store;current="<top-level>";callers=[];library=None} in
  let env=Eval.bootstrap ctx Standard.source in
  let closure=isolated store (fun () ->
    let value,_=Eval.setup ctx env (Parser.parse {src|
      let mut n=0
      let f=memoize(|x| {n=n+1; n})
      let make=|| {let mut x=1; x=2; || {x=x+1; [x,n,f(2)]}}
      each(|i| {let mut local=i; local=i+1; memoize(id)(i)}, 0..1000)
      f(2)
      make()
    |src}) in
    assert ((Option.get store.log).undo=[]);
    value) in
  let call ()=display (Eval.apply ctx Syntax.origin closure []) in
  assert (call ()="[3, 1, 1]");
  isolated store (fun () -> assert (call ()="[4, 1, 1]"));
  assert (call ()="[4, 1, 1]")

let graphemes () =
  let open Value in
  let agree s =
    let units=Unicode.units s in
    let offsets=Traversal.segments s in
    assert (Traversal.unit_count s offsets=List.length units);
    List.iteri (fun i x ->
      assert (Traversal.substring s offsets i (i+1)=Str x)) units;
    assert (Traversal.segments s == offsets);
    let store={read=(fun _ -> None);emit=ignore;log=None} in
    let ctx={store;current="<top-level>";callers=[];library=None} in
    let rec pull acc xs=match Traversal.probe Eval.apply ctx Syntax.origin xs with
      | None -> List.rev acc | Some(x,rest) -> pull (x::acc) rest in
    let lazily=Traversal.(stream ctx Syntax.origin (Skip(Z.zero,Str s))) in
    let want=List.map (fun x -> Str x) units in
    assert (pull [] lazily=want);
    assert (pull [] (Str s)=want) in
  List.iter agree
    ["";String.make 120 'a';String.make 300 'b'^"á\r\n🇺🇸👩‍🚀";String.make 2000 'c'];
  (* Place the one exceptional scalar at each offset within a word. *)
  for i=0 to 17 do
    List.iter (fun x -> agree (String.make i 'a'^x^String.make (17-i) 'b'))
      ["\r\n";"\r";"é";"\127";"\012"]
  done;
  let random=Random.State.make [|15;1|] in
  let scalars=[|"a";"\r";"\n";"é";"\u{301}";"🇺";"🇸";"👩";"\u{200D}";"🚀";"각";"ᄀ";"ᅡ";"क";"्"|] in
  for _=1 to 400 do
    agree (String.concat "" (List.init (Random.State.int random 40)
      (fun _ -> scalars.(Random.State.int random (Array.length scalars)))))
  done;
  let compared text n=Printf.sprintf
    {|let a="%s" * %d; let b=a+"!"; 0..%d |> count(|i| a[i] == b[i])|} text (n/10) n in
  growth "alternating between two Strings" (compared "abcdefghij") 10000;
  growth "alternating between two accented Strings" (compared "abcdéfghij") 4000;
  growth "zipping a String" (fun n ->
    Printf.sprintf {|size(zip("abcdefghij" * %d, 0..))|} (n/10)) 20000

let borrowed_pages () =
  let open Value in
  (* One large untouched page, one updated page and a partial tail.
     Reading or sealing the outer pages must not scan them. *)
  let reads=ref 0 in
  let start=V.page 1024 (fun i -> incr reads; integer i) in
  let source=V.append start (V.append (V.make 1024 (integer 0))
                              (V.of_list [Bool false;Nil])) in
  let b=Numeric.copy (Seq source) in
  assert (!reads=0);
  assert (Numeric.get b 3=3 && !reads=1);
  assert (Numeric.get b (-2)=Numeric.no);
  Numeric.set b 1200 42;
  Numeric.set b 2051 99;
  let result=match Numeric.freeze b with Seq v -> v | _ -> assert false in
  assert (!reads=1);
  assert (V.length result=2052 && V.length source=2050);
  assert (V.get result 1200=integer 42 && V.get source 1200=integer 0);
  assert (V.get result 2048=Bool false && V.get result 2050=Nil);
  assert (V.get result 2051=integer 99);
  let copied=Numeric.copy (Seq (V.slice result 3 2052)) in
  assert (Numeric.get copied 0=3);
  Numeric.set copied 0 10;
  assert (Numeric.get copied 0=10 && V.get source 3=integer 3);
  (* A sparse extension can cover several untouched pages. Verify every
     element against a flat model while alternating reads and writes. *)
  let random=Random.State.make [|7;29|] in
  let model=Array.init 12347 (fun i -> if i mod 5=0 then Nil else integer i) in
  let mutable_list=Numeric.copy (Seq (V.of_array model)) in
  for _=0 to 1500 do
    let i=Random.State.int random (Array.length model) in
    assert (Numeric.decode (Numeric.get mutable_list i)=model.(i));
    let value=if i mod 7=0 then Nil else integer (-i) in
    Numeric.set mutable_list i (Numeric.encode value);
    model.(i)<-value
  done;
  Numeric.set mutable_list 16000 17;
  let result=match Numeric.freeze mutable_list with Seq v -> v | _ -> assert false in
  Array.iteri (fun i x -> assert (V.get result i=x)) model;
  for i=Array.length model to 15999 do assert (V.get result i=Nil) done;
  assert (V.get result 16000=integer 17);
  (* A late non-scalar forces a complete retry. Partial writes and scalar
     updates in the speculative run must both be discarded. *)
  check {src|
    let src=[1] * 1024 + ["later"]
    let mut dst=[0] * 1025
    let mut count=0
    0..1025 |> each |i| {
      count=count+1
      dst=assoc(i,src[i],dst)
    }
    [count,dst[0],dst[-1]]
  |src} {|[1025, 1, "later"]|};
  (* Reuse a nonuniform snapshot through several short batches. *)
  check {src|
    let mut xs=list(0..2049)
    let first=xs
    0..64 |> each |i| { xs=assoc(i, xs[1024+i], xs) }
    let second=xs
    0..64 |> each |i| { xs=assoc(1024+i, xs[i]+1, xs) }
    [first[1],second[1],second[1025],xs[1025],xs[-1]]
  |src} "[1, 1025, 1025, 1026, 2048]"

let numeric_loops () =
  borrowed_pages ();
  check "sum(1..=100000000000000000000)"
    "5000000000000000000050000000000000000000";
  check {src|
    let original=[0] * 8388608
    let mut result=original
    0..1024 |> each |i| { result=assoc(i*1024,i+1,result) }
    let changed=assoc(0,nil,result)
    [size(result),original[0],result[0],changed[0],result[1024],result[-1]]
  |src} "[8388608, 0, 1, nil, 2, 0]";
  check {src|
    let mut x=[42] * 1025
    let old=x
    0..512 |> each |i| {x=assoc(i+1030,i,x)}
    [old[-1],x[0],x[1024],x[1025],x[1029],x[1030],x[-1]]
  |src} "[42, 42, 42, nil, nil, 0, 511]";
  check {src|
    let mut x=[nil] * 3072
    0..1024 |> each |i| {
      x=assoc(i,i-2147483648,x)
      x=assoc(1024+i,2147483647+i,x)
      x=assoc(2048+i,if i % 2 == 0 { true } else { false },x)
    }
    let old=x
    x=assoc(2048,nil,x)
    [x[0],x[1],x[2],x[3],x[1024],x[1025],old[2048],x[2048],x[-1]]
  |src} "[-2147483648, -2147483647, -2147483646, -2147483645, 2147483647, 2147483648, true, nil, false]";
  check {src|
    let mut x=[7] * 1031
    0..1024 |> each |i| {x=assoc(i,i,x)}
    let before=x
    0..1024 |> each |i| {x=assoc(i,before[1023-i],x)}
    [x[0],x[1023],x[1024],before[0],before[1023]]
  |src} "[1023, 0, 7, 0, 1023]";
  check {src|
    let links=[1,2,0]
    let mut x=0
    0..512 |> each |i| { x=iterate(|v| links[v],x) |> get(7) }
    x
  |src} "2";
  check {src|
    let links=[1,2,0]
    let mut x=0
    let iterate=|f,s| [1,2,3]
    0..512 |> each |i| { x=iterate(|v| links[v],x) |> get(0) }
    x
  |src} "1";
  check {src|
    let mut a=[2,3]
    let previous=a
    let get_now=|| a
    0..513 |> each |i| {
      a = a |> assoc(0,a[-1]) |> assoc(1,a[0])
    }
    [previous,get_now()]
  |src} "[[2, 3], [3, 2]]";
  check {src|
    let mut t=#{2:nil}
    let before=t
    0..=512 |> each |i| {
      t=assoc(i % 3, i, t)
      t=assoc(4, nil, t)
    }
    [before,t,keys(t)]
  |src} "[#{2: nil}, #{2: 512, 0: 510, 4: nil, 1: 511}, [2, 0, 4, 1]]";
  check {src|
    let mut a=[1]
    0..=512 |> each |i| { a = assoc(4, i, a) }
    512..0 |> each |i| { a = assoc(-1, a[-1]+i, a) }
    a
  |src} "[1, nil, nil, nil, 131840]";
  check {src|
    let mut t=#{}
    let mut n=0
    0..600 |> each |i| {
      n = n+1
      t=assoc(if i==550 { -1 } else { i }, n, t)
    }
    [size(t),n,t[-1]]
  |src} "[600, 600, 551]";
  check {src|
    let mut n=0
    let mut a=[0]
    let assoc = |k, x, xs| [x+1]
    let get = |k, xs| xs[k]+2
    0..512 |> each |i| {
      a = a |> assoc(0, i)
      n = get(0,a)
    }
    [a,n]
  |src} "[[512], 514]";
  check {src|
    let mut x=1
    0..512 |> each |i| {
      let mut x=i
      x=x+1
    }
    x
  |src} "1";
  check {src|
    let mut x=0
    let mut y=0
    0..512 |> each |i| {
      x=i && 2
      y=i || 0
    }
    [x,y]
  |src} "[true, true]";
  check {src|
    let mut x=2305843009213693900
    0..600 |> each |_| { x=x+1 }
    x
  |src} "2305843009213694500";
  check {src|
    let mut x=0
    0..512 |> each |i| { x=x+1; if i==300 { break nil } }
    x
  |src} "301";
  check {src|
    let a=[0]
    let recur=|v,n| {
      let k=size(v)
      if k>=10001 { return v[-2] }
      let ys = if n>0 { v + [n, v[-1]+1] } else { push(n,v) }
      recur(ys,k+1)
    }
    [recur(a,1),a]
  |src} "[9998, [0]]";
  reject "let x=[1]; 0..512 |> each |i| { x=assoc(0,i,x) }" "Immutable";
  reject "let mut x=[1]; 0..512 |> each |i| { x=assoc(-2,i,x) }" "Domain";
  let open Value in
  let store={read=(fun _ -> None);emit=ignore;log=None} in
  (* Assert that these examples actually take the optimized paths. *)
  let f=eval "let mut a=#{}; |i| { a = a |> assoc(i%3,i) }" in
  assert (Numeric.each store f (Interval(Z.zero,Some (Z.of_int 512),false)));
  let callback=match f with Fn {target=User c;_} -> c | _ -> assert false in
  let a=Names.find "a" callback.visible in
  assert (display (Option.get a.contents)="#{0: 510, 1: 511, 2: 509}");
  let f=eval {src|
    let f=|a,i| {
      if i==200 { return a[-1] }
      let next=if i%2 { a+[i,i+1] } else { push(i,a) }
      f(next,i+1)
    }
    f
  |src} in
  let loop=match f with Fn {target=User c;_} -> c | _ -> assert false in
  assert (Numeric.tail_loop loop [list [];integer 0]=Some (integer 200));
  let c=Eval.cell true (Some (integer 1)) in
  isolated store (fun () -> write_cell store c (integer 3);
    assert (c.contents=Some(integer 3)));
  assert (c.contents=Some(integer 1))

let loop_costs () =
  let p=Printf.sprintf in
  growth "tail loop reading a Dictionary" (fun n -> p {|
    let next=0..%d |> map(|i| [i, (i * 7 + 3) %% %d]) |> dict
    let run=|state, n| {
      let [pos, acc]=state
      if n == 0 { return acc }
      run([next[pos], acc + pos], n - 1)
    }
    run([0, 0], %d)|} n n n) 5000;
  growth "short loops over a Dictionary" (fun n -> p {|
    let table=0..%d |> map(|i| [i, i]) |> dict
    let mut total=0
    0..%d |> each |row| { 0..=512 |> each |c| { total=total + table[c] } }|} n (n/250)) 25000;
  (* An effect-free call that the compiler does not know forces the ordinary
     evaluator. Copying a page per write costs several times as much. *)
  let scattered prefix=cpu (fun () -> eval (p {|
    let mut grid=list(0..400000)
    0..400 |> each |c| { 0..400 |> each |r| { %sgrid=assoc(r * 1000 + c, c, grid) } }|} prefix)) in
  let ordinary=scattered "id(0); " in
  let compiled=scattered "" in
  if compiled>2. *. ordinary +. 0.3 then
    failwith (p "scattered writes took %.2fs, ordinary evaluation %.2fs" compiled ordinary);
  (* A Dictionary larger than the loop is read through its own index. *)
  check {src|
    let table=0..600 |> map(|i| [i, if i == 500 { "x" } else { i }]) |> dict
    let mut total=0
    let mut last=nil
    0..100 |> each |i| { total=total + table[i] + get(i, table) + (table[-1] ?? size(table)) }
    let small=total
    0..70 |> each |i| { last=table[i + 431] }
    [small, last]
  |src} {|[69900, "x"]|}

let resources () =
  let settings=Gc.get () in
  Gc.set {settings with stack_limit=1024*1024};
  (* The first frame is wherever the stack ran out. *)
  let runaway source=match eval source with
    | exception Value.Error("Resource",p,_,(name,q)::frames) ->
        assert (p=q && p.line=1 && name<>"<top-level>");
        assert (List.length frames>5000);
        assert (fst (List.nth frames (List.length frames-1))="<top-level>")
    | _ -> failwith (source^" should exhaust the stack") in
  runaway "let f = |n| 1 + f(n + 1); f(0)";
  runaway "let f = |n| sum(map(|x| f(x + 1), [n])); f(0)";
  runaway "let f = memoize(|n| 1 + f(n + 1)); f(0)";
  runaway "let f = |n| breakable(|| 1 + f(n)); f(0)";
  check "let f = |n| if n == 0 { 0 } else { 1 + f(n - 1) }; f(10000)" "10000";
  check "let f = |n| if n == 0 { 0 } else { 1 + fold(0, |_, x| f(x), [n - 1]) }; f(5000)" "5000";
  let deep n=Printf.sprintf "fold(nil, |t, x| [x, t], 0..%d)" n in
  reject (Printf.sprintf "let a=%s; let b=%s; a == b" (deep 1000000) (deep 1000000)) "Resource";
  reject (String.make 1000000 '('^"1") "Resource";
  Gc.set settings;
  let at source line column=match eval source with
    | exception Value.Error("Resource",p,_,_) when (p.line,p.column)=(line,column) -> ()
    | _ -> failwith (Printf.sprintf "%s should give Resource at %d:%d" source line column) in
  at "1\n[1, 2] * 5000000000000000000000" 2 8;
  at "1\nbit_shift_left(1, 1000000000000000000000000000000)" 2 1;
  at "let mut n=3; 0..40 |> each |_| { n = n * n }" 1 40;
  at {|"ab" * 1000000000000000|} 1 6;
  check "bit_shift_left(0, 1000000000000000000000000000000)" "0";
  check "bit_shift_right(bit_shift_left(-3, 3000000), 3000000)" "-3";
  check {|["abc" * 5, "" * 100000000000000000000, "ab" * 0, "é" * 1]|}
    {|["abcabcabcabcabc", "", "", "é"]|};
  growth "display of nested Lists"
    (fun n -> Printf.sprintf {|size("" + %s)|} (deep n)) 5000

(* Failed output must end the run, whatever the format, with one line. *)
let failed_output binary =
  if Sys.file_exists "/dev/full" then
    List.iter (fun arguments ->
      let errors=Filename.temp_file "cupid" ".err" in
      let status=Sys.command (Printf.sprintf "%s %s >/dev/full 2>%s"
        (Filename.quote binary) arguments (Filename.quote errors)) in
      let lines=In_channel.with_open_bin errors In_channel.input_all |> String.split_on_char '\n' in
      Sys.remove errors;
      if status<>1 || List.length lines<>2 then
        failwith (Printf.sprintf "%s: status %d, %s" arguments status (String.concat "|" lines)))
      ["-e 1";"-v";"-h";"-o json -e 1";"-o jsonl -e 1";"-e '1.. |> each(puts)'"]

(* The conformance cases fix the words. These check that both library modes
   agree on them, and the details that only a text diagnostic shows. *)
let messages binary =
  let says source wanted =
    List.iter (fun optimized ->
      match Runner.core ~standard:Standard.source ~optimized source with
      | exception Syntax.Static(_,_,got) | exception Value.Error(_,_,got,_) when got=wanted -> ()
      | exception Syntax.Static(_,_,got) | exception Value.Error(_,_,got,_) ->
          failwith (Printf.sprintf "%s says %S, not %S" source got wanted)
      | _ -> failwith (source^" should fail")) [true;false] in
  says "map(id, 5)" "`map` needs a collection or sequence, but got an Integer.";
  says "first(5)" "`first` needs a sequence, but got an Integer.";
  says "let t=take(2); t(#{})" "`take` needs a sequence, but got a Dictionary.";
  says "list(1, 2)" "`list` takes 1 argument, but got 2.";
  says "map(upper, [1])" "`map` got a value of the wrong type.";
  says "flat_map(id, 1..) |> list" "`flat_map` got a value of the wrong type.";
  says "min([1, nil])" "`min` got a value of the wrong type.";
  says "sort(<, [1, nil])" "Cannot use `<` on nil and an Integer.";
  says "let BoundedRange(r)=1.." "Expected a bounded range, but got an open range.";
  says "breakable(5)" "`breakable` needs a function, but got an Integer.";
  says "let f=memoize(|x| x); f(1, 2)" "`f` takes 1 argument, but got 2.";
  let ends source wanted =
    let errors=Filename.temp_file "cupid" ".err" in
    ignore (Sys.command (Printf.sprintf "%s -e %s 2>%s" (Filename.quote binary)
      (Filename.quote source) (Filename.quote errors)));
    let got=In_channel.with_open_bin errors In_channel.input_all in
    Sys.remove errors;
    if not (String.ends_with ~suffix:wanted got) then
      failwith (Printf.sprintf "%s reports %S, not %S" source got wanted) in
  ends "nil\r\n\tnil + \"é\"" "  2 |  nil + \"é\"\n           ^\nCannot use `+` on nil and a String.\n";
  ends "1 \"a\nb\"" "  1 | 1 \"a\n        ^^\nDid not expect `\"a` here.\n";
  ends "let #{total: t}=#{}; totle" "Unknown name `totle`. Did you mean `total`?\n";
  ends "part_one: part_on" "Unknown name `part_on`.\n";
  ends "abcd; let ab=1; let abcdef=2" "Unknown name `abcd`.\n";
  ends (String.make 200 ' '^"1/0"^String.make 200 ' ')
    (Printf.sprintf "  1 | ...%s1/0%s...\n%s^\nCannot divide by zero.\n"
      (String.make 49 ' ') (String.make 48 ' ') (String.make 59 ' '))

(* A growing program must end in Resource, keep its earlier output and stay
   within the budget. A dying process would report another status. *)
let memory_limit binary =
  let run ?(mib=64) arguments =
    let out=Filename.temp_file "cupid" ".out" and errors=Filename.temp_file "cupid" ".err" in
    let status=Sys.command (Printf.sprintf "SANTA_CUPID_MEMORY=%d %s %s >%s 2>%s"
      mib (Filename.quote binary) arguments (Filename.quote out) (Filename.quote errors)) in
    let read path=
      let text=In_channel.with_open_bin path In_channel.input_all in Sys.remove path; text in
    let printed=read out in
    status,printed,read errors in
  let expect name wanted actual=
    if wanted<>actual then
      failwith (Printf.sprintf "%s should give %s, got %s" name wanted actual) in
  let message="The program needs too much memory or too many nested calls." in
  let stops source =
    let status,out,errors=run ("-e "^Filename.quote ({|puts("kept"); |}^source)) in
    if status<>2 || out<>"kept\n" || not (String.starts_with ~prefix:"Resource error at " errors) then
      failwith (Printf.sprintf "%s: status %d, %s%s" source status out errors) in
  List.iter stops [
    "[..1..]";
    "(1..)[-10000000000]";
    "let [..xs, x]=map(id, 1..)";
    "set(1..)";
    {|1.. |> join(",")|};
    "fold([], |xs, x| push(x, xs), 1..)";
    "fold(#{}, |d, x| assoc(x, x, d), 1..)";
    {|let f=|s| f(s + s); f("ab")|};
    "fold(3, |n, _| n * n, 1..)";
    (* A hundred Integers of a megabyte each hardly touch the minor heap. *)
    "let n=bit_shift_left(1, 10000000); 1.. |> map(|i| n + i) |> list";
    "let f=memoize(|n| [n]); 1.. |> each(|n| f(n))";
    "1.. |> map(|x| |y| x + y) |> list";
    "fold(1.., |xs, _| map(|x| x + 1, xs), 1..)";
    "let mut d=#{}; 0..100000000 |> each(|i| { d=assoc(i % 60000000, i, d) })";
    "let f=|xs, n| { if n == 0 { return size(xs) }; f(xs + [n], n - 1) }; f([], 60000000)";
    "[1, 2] * 100000000000";
    "sort(<, [1, 2] * 100000000000)";
    "#[[0] * 100000000000]";
    "#[[1, 2] * 2305843009213693951]";
    {|"ab" * 100000000000|};
    {|regex_match("(a|b)*c", "a" * 1000000)|}];
  (* Private pages for these scattered keys need far more than the entries. *)
  let sparse="let mut m=#{}; 0..600000 |> each(|i| { m=assoc(i*1024 % 67108864, i*5000000, m) }); size(m)" in
  let status,printed,errors=run ("-e "^Filename.quote sparse) in
  expect "sparse Dictionary" "0:65536\n" (Printf.sprintf "%d:%s%s" status printed errors);
  let list_at ?(mark="^^^^") place line column source=
    Printf.sprintf "Resource error %s line %d, column %d\n\n  %d | %s\n%s\n%s\n" place line column
      line source (String.make (5+column) ' '^mark) message in
  let check name arguments out errors =
    let status,printed,reported=run arguments in
    expect name "2" (string_of_int status);
    expect name out printed; expect name errors reported in
  (* The loop fits in pages, but its Dictionary does not fit beside them. *)
  let source="0..2000000 |> each(|i| { d=assoc(i, i, d) })" in
  check "loop result" ("-e "^Filename.quote ("let mut d=#{}\n"^source^"\nsize(d)")) ""
    (list_at ~mark:"^^^^^" "at" 2 28 source^"  in <lambda>, line 2, column 28\n  in <top-level>, line 2, column 12\n");
  check "position" "-e '\n1.. |> list'" "" (list_at ~mark:"^^" "at" 2 5 "1.. |> list");
  check "part_two" "-e 'let f=|xs| list(xs)\npart_one: 1\npart_two: f(2..)'" "part_one: 1\n"
    (list_at "at" 1 12 "let f=|xs| list(xs)"^"  in f, line 1, column 12\n  in <top-level>, line 3, column 11\n");
  check "test" "-t -e 'part_one: if input { list(1..) } else { 0 }\ntest: { input: 0; part_one: 0 }\ntest: { input: 1; part_one: 0 }'"
    "Test 1: pass\n" (list_at "at" 1 22 "part_one: if input { list(1..) } else { 0 }");
  let module_file=Filename.temp_file "cupid" ".santa" in
  let entry=Filename.temp_file "cupid" ".santa" in
  let write path text=Out_channel.with_open_bin path (fun oc -> output_string oc text) in
  let name=Filename.basename module_file in
  write module_file "1.. |> list";
  write entry (Printf.sprintf "import \"./%s\"" name);
  check "import" (Filename.quote entry) ""
    (list_at ~mark:"^^" ("in "^name^",") 1 5 "1.. |> list");
  Sys.remove module_file; Sys.remove entry;
  let error={|"code":"Resource","message":"The program needs too much memory or too many nested calls.","location":{"line":1,"column":5},"stack":[{"function":"<top-level>","line":1,"column":5}]}|} in
  check "json" "-o json -e '1.. |> list'" ({|{"type":"error",|}^error^"\n") "";
  let _,lines,_=run "-o jsonl -e '1.. |> list'" in
  let last=({|[{"op":"replace","path":"/status","value":"error"},{"op":"add","path":"/error","value":{|}^error^"}]\n") in
  if not (String.ends_with ~suffix:last lines) then expect "jsonl" last lines;
  (* Garbage does not count, and a larger budget lets the same program end. *)
  let passes ?mib source answer =
    let status,out,errors=run ?mib ("-e "^Filename.quote source) in
    expect source ("0 "^answer^"\n") (Printf.sprintf "%d %s%s" status out errors) in
  passes {|let xs=list(0..500000); fold(0, |n, _| n + size("x" * 1000000), 0..300) + size(xs)|} "300500000";
  let source="0..3000000 |> list |> size" in
  stops source;
  passes ~mib:256 source "3000000"

let () =
  failed_output Sys.argv.(1);
  messages Sys.argv.(1);
  memory_limit Sys.argv.(1);
  resources ();
  loop_costs ();
  boundaries ();
  section_errors ();
  imports ();
  binding_errors ();
  numeric_loops ();
  specializations ();
  undo_log ();
  local_calls ();
  graphemes ();
  sequences ();
  list_size ();
  vectors ();
  decimals ();
  check "let solve = _ |> map(_ * 3) |> sum; solve(1..=8)" "108";
  check "let f = |x, y, ..z| [x, y, z]; f(_, 6, _)(_, nil)(7)" "[7, 6, [nil]]";
  check "let a = #[2, 1]; let b = #[1, 2]; #{a: 3, b: 5}" "#{#[2, 1]: 5}";
  check "let [x, .._, y] = 0..100000000000000000000; [x, y]"
    "[0, 99999999999999999999]";
  check "let [Integer(x), .._, Nil(y), z] = seq([4,5]); [x,y,z]" "[4, nil, 5]";
  check {src|
    let even = |n| if n { odd(n - 1) } else { true }
    let odd = |n| if n { even(n - 1) } else { false }
    even(120000)
  |src} "true";
  check {src|
    let jump = |n| if n { return (id >> jump)(n-1) } else { break 17 }
    breakable(|| jump(5000))
  |src} "17";
  check {src|
    let mut calls = 0
    let source = map(|x| { calls = calls + 1; x }, 1..)
    match source {
      [a, b, c] { nil }
      [a, ..rest] { [a, calls, take(4, rest), calls] }
    }
  |src} "[1, 4, [2, 3, 4, 5], 5]";
  check {src|
    let f = || { let g = || h(); let h = || 8; g() }
    let h = || 9
    f()
  |src} "8";
  check {src|
    let f = memoize(|n| if n < 2 { n } else { f(n-1) + f(n-2) })
    f(80)
  |src} "23416728348467685";
  reject "let f = || future; f(); let future = || 3" "Name";
  reject "1/0; part_two: 3" "Section";
  reject "let [x, Integer(x)] = 1/0" "Syntax";
  reject "read(\"anything\")" "Name";
  check "let f = || { break nil }; breakable(f)" "nil";
  check {src|regex_match("((a)?b)+", "abb")|src} {|["b", nil]|};
  check {src|[regex_match("b+", "abbc"), regex_match("(?:x)*", "ab"), regex_match("z", "ab"), regex_match("(z)?", "ab")]|src}
    {|[["bb"], [""], [], [nil]]|};
  reject "type(1)" "Name";
  (* Only the definition in the library has the direct step. *)
  check "let uncons=|xs| nil; [uncons([1]), list(seq([1]))]" "[nil, [1]]";
  check "let uncons=|xs| [size(xs), xs]; uncons(#[4, 5])" "[2, #[4, 5]]";
  growth "uncons on a Set" (Printf.sprintf
    "let go=|s, n| if let [_, rest]=uncons(s) { go(rest, n + 1) } else { n }; go(set(0..%d), 0)") 5000;
  check {src|[lower("ΟΣ"), upper("weiß"), size("é")]|src} {|["ος", "WEISS", 1]|}
