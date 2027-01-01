/- One input tree per line. First line is the shared library. Every
   subsequent tree runs against the same immutable initial machine state. -/
import Eval
import Lean.Data.Json

namespace Santa.Model

def decode : Nat → Lean.Json → Except String Tree
  | 0,_ => .error "tree too deep"
  | _+1,.null => .ok .nil
  | _+1,.bool b => .ok (.bool b)
  | _+1,.str s => .ok (.str s)
  | _+1,.num ⟨m,0⟩ => .ok (.int m)
  | _+1,.num ⟨m,e⟩ =>
    match roundUnits (m * scale) (10^e) with
    | none => .error "invalid decimal"
    | some x => .ok (.dec x)
  | n+1,.arr xs => return .list (← xs.toList.mapM (decode n))
  | _+1,.obj _ => .error "unexpected object in tree"

def describe (result : Except Signal V) : String × String :=
  match result with
  | .ok value => ("value",display value)
  | .error (.error code) => ("error",code)
  | .error (.unsupported feature) => ("unsupported",feature)
  | .error .exhausted => ("inconclusive","depth")
  | .error _ => ("error","Control")

def parseTree (s : String) := (Lean.Json.parse s).bind (decode 1024)

/-- The legacy digest service is an external function. The model only
    consumes concrete input/output pairs. The command-line wrapper obtains
    missing answers locally and replays the pure evaluation from its snapshot. -/
def digest (s : String) : IO String :=
  IO.FS.withTempFile fun file path => do
    file.write s.toUTF8
    file.flush
    let output ← IO.Process.run {cmd := "md5sum", args := #["--",path.toString]}
    return output.take 32

def execute (depth : Nat) (tree : Tree) (initial : Store) :
    Nat → IO (String × String × Nat)
  | 0 => return ("inconclusive","service budget",0)
  | n+1 => do
    let (result,after) := ((script depth tree).run).run initial
    match result with
    | .error (.needDigest input) =>
      let response ← digest input
      execute depth tree {initial with digests := (input,response) :: initial.digests} n
    | _ =>
      let (k,m) := describe result
      return (k,m,after.pulls - initial.pulls)

def session (depth : Nat) : IO Unit := do
  let input ← IO.getStdin
  let output ← IO.getStdout
  let .ok library := parseTree (← input.getLine) | throw (IO.userError "invalid standard library tree")
  let folder := "../../implementations/dancer/unicode/"
  let tables : Unicode.Tables := ⟨← IO.FS.readBinFile (folder ++ "properties.bin"),
    ← IO.FS.readBinFile (folder ++ "case.bin")⟩
  let (created,st) := ((bootstrap depth library).run).run {tables, suffixLimit := depth}
  if let .error e := created then throw (IO.userError s!"library failure: {repr e}")
  repeat
    let line ← input.getLine
    if line.isEmpty then break
    let (key,msg,pulls) ← match parseTree line with
      | .error e => pure ("unsupported",e,0)
      | .ok tree => execute depth tree st 1025
    output.putStrLn (Lean.Json.mkObj [(key,.str msg), ("pulls",Lean.toJson pulls)]).compress
    output.flush

end Santa.Model

def main (args : List String) : IO Unit :=
  Santa.Model.session ((args.head?.bind String.toNat?).getD 2048)
