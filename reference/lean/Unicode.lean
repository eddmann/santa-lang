/- Unicode 15.1 data only. Layout is documented by
   implementations/dancer/tools/unicode.py. Segmentation below implements
   UAX #29 using the reverse history of the current cluster. -/
import Std

namespace Santa.Model.Unicode

structure Tables where
  props : ByteArray := ByteArray.empty
  casing : ByteArray := ByteArray.empty

def word (data : ByteArray) (start width : Nat) : Nat := Id.run do
  let mut n := 0
  for i in [0:width] do
    n := n * 256 + (data.get! (start+width-1-i)).toNat
  return n

def findRow (data : ByteArray) (stride key : Nat) : Nat := Id.run do
  let mut lo := 0
  let mut hi := data.size / stride
  for _ in [0:hi.log2+1] do
    if lo >= hi then break
    let middle := (lo + hi) / 2
    if word data (middle*stride) 4 <= key then lo := middle+1 else hi := middle
  return (lo - 1) * stride

def flags (t : Tables) (c : Char) : Nat :=
  if t.props.size == 0 then 0 else
  word t.props (findRow t.props 6 c.toNat + 4) 2

def boundary (previous : List Nat) (next : Nat) : Bool := Id.run do
  let p :: rest := previous | return true
  let a := p % 16
  let b := next % 16
  if a == 1 && b == 2 then return false
  if [1,2,3].contains a || [1,2,3].contains b then return true
  if a == 9 && [9,10,12,13].contains b then return false
  if [12,10].contains a && [10,11].contains b then return false
  if [13,11].contains a && b == 11 then return false
  if [4,5,8].contains b || a == 7 then return false
  if next / 32 % 4 == 1 then
    let mut linker := false
    for v in previous do
      let prop := v / 32 % 4
      if prop == 2 then linker := true
      if prop < 2 then
        if prop == 1 && linker then return false
        break
  if a == 5 && next / 16 % 2 == 1 then
    let before := rest.dropWhile fun x => x % 16 == 4
    if before.head?.any (fun n => n / 16 % 2 == 1) then return false
  if a == 6 && b == 6 then
    return (previous.takeWhile (fun x => x % 16 == 6)).length % 2 == 0
  return true

def units (t : Tables) (s : String) : List String := Id.run do
  let mut out := []
  let mut cluster := ""
  let mut history := []
  for c in s.toList do
    let prop := flags t c
    if !cluster.isEmpty && boundary history prop then
      out := cluster :: out
      cluster := ""
      history := []
    history := prop :: history
    cluster := cluster.push c
  if !cluster.isEmpty then out := cluster :: out
  return out.reverse

/-- The first unit and the rest. Read only as far as the first boundary, so
    pulling a long String item by item does not segment it again each time. -/
def first (t : Tables) (s : String) : String × String := Id.run do
  let mut pos := s.iter
  let mut history := []
  for _ in [0:s.utf8ByteSize] do
    if !pos.hasNext then break
    let prop := flags t pos.curr
    if !history.isEmpty && boundary history prop then break
    history := prop :: history
    pos := pos.next
  return (s.extract 0 pos.i,s.extract pos.i s.endPos)

def mapping (t : Tables) (upper : Bool) (c : Char) : String := Id.run do
  let i := findRow t.casing 28 c.toNat
  if t.casing.size == 0 || word t.casing i 4 != c.toNat then return String.singleton c
  let base := i + (if upper then 4 else 16)
  let mut result := ""
  for j in [0:3] do
    let v := word t.casing (base+4*j) 4
    if v != 0 then result := result.push (Char.ofNat v)
  return result

def changeCase (t : Tables) (upper : Bool) (s : String) : String := Id.run do
  let chars := s.toList
  let mut prev := false
  let mut out := ""
  let ignored := fun c => flags t c / 2048 % 2 == 1
  let cased := fun c => flags t c / 1024 % 2 == 1
  for (i,c) in chars.enum do
    if !upper && c == 'Σ' && prev &&
        !(((chars.drop (i+1)).dropWhile ignored).head?.any cased) then
      out := out.push 'ς'
    else out := out ++ mapping t upper c
    if !ignored c then prev := cased c
  return out

def trim (t : Tables) (s : String) : String :=
  let ws := fun c => flags t c / 512 % 2 == 1
  String.mk (((s.toList.dropWhile ws).reverse.dropWhile ws).reverse)

end Santa.Model.Unicode
