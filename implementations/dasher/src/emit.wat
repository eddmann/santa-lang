;; Standalone artifact emission. The template contains a passive segment for
;; the linked graph and a final function for the entry program. Replace both
;; in Wasm, preserving all other sections, including the runtime and names.
;; No source decoding, parsing, or module resolution occurs at start.
(data $em_data "\00\00\00\00")
(global $em_in (mut i32) (i32.const 0))
(global $em_out (mut i32) (i32.const 0))
(global $em_last (mut i32) (i32.const 0))
(global $em_sites (mut eqref) (ref.null eq))
(global $em_entry (mut eqref) (ref.null eq))

(func $em_room (param $end i32)
  (local $pages i32)
  (local.set $pages (i32.add (i32.shr_u (local.get $end) (i32.const 16)) (i32.const 1)))
  (if (i32.gt_u (local.get $pages) (memory.size)) (then
    (if (i32.eq (memory.grow (i32.sub (local.get $pages) (memory.size))) (i32.const -1)) (then unreachable)))))
(func $em_byte (param $b i32)
  (call $em_room (global.get $em_out))
  (i32.store8 (global.get $em_out) (local.get $b))
  (global.set $em_out (i32.add (global.get $em_out) (i32.const 1))))
(func $em_copy (param $from i32) (param $to i32)
  (local $len i32)
  (local.set $len (i32.sub (local.get $to) (local.get $from)))
  (call $em_room (i32.add (global.get $em_out) (local.get $len)))
  (memory.copy (global.get $em_out) (local.get $from) (local.get $len))
  (global.set $em_out (i32.add (global.get $em_out) (local.get $len))))
(func $em_uint (param $n i32)
  (block $end (loop $part
    (br_if $end (i32.lt_u (local.get $n) (i32.const 128)))
    (call $em_byte (i32.or (local.get $n) (i32.const 128)))
    (local.set $n (i32.shr_u (local.get $n) (i32.const 7)))
    (br $part)))
  (call $em_byte (local.get $n)))
(func $em_read (result i32)
  (i32.load8_u (global.get $em_in))
  (global.set $em_in (i32.add (global.get $em_in) (i32.const 1))))
(func $em_uleb (result i32)
  (local $n i32) (local $shift i32) (local $b i32)
  (loop $part
    (local.set $b (call $em_read))
    (local.set $n (i32.or (local.get $n)
      (i32.shl (i32.and (local.get $b) (i32.const 127)) (local.get $shift))))
    (local.set $shift (i32.add (local.get $shift) (i32.const 7)))
    (br_if $part (i32.and (local.get $b) (i32.const 128))))
  (local.get $n))
;; Reserve a five-byte unsigned LEB for a section or function size.
(func $em_begin (result i32)
  (global.get $em_out)
  (global.set $em_out (i32.add (global.get $em_out) (i32.const 5))))
(func $em_end (param $mark i32)
  (local $n i32) (local $k i32)
  (local.set $n (i32.sub (i32.sub (global.get $em_out) (local.get $mark)) (i32.const 5)))
  (loop $part
    (i32.store8 (i32.add (local.get $mark) (local.get $k)) (i32.or (local.get $n) (i32.const 128)))
    (local.set $n (i32.shr_u (local.get $n) (i32.const 7)))
    (local.set $k (i32.add (local.get $k) (i32.const 1)))
    (br_if $part (i32.lt_u (local.get $k) (i32.const 4))))
  (i32.store8 offset=4 (local.get $mark) (local.get $n)))

;; Graph encoding: single bytes for small scalars and short array lengths,
;; extended unsigned LEB for larger values, little-endian IEEE decimals.
(func $em_pack (param $x eqref)
  (local $n i32) (local $j i32)
  (if (ref.is_null (local.get $x)) (then (call $em_byte (i32.const 252)) return))
  (if (ref.test (ref i31) (local.get $x)) (then
    (local.set $n (call $u (local.get $x)))
    (if (i32.lt_u (local.get $n) (i32.const 128)) (then (call $em_byte (local.get $n)) return))
    (call $em_byte (i32.const 253))
    (call $em_uint (local.get $n))
    return))
  (if (ref.test (ref $decimal) (local.get $x)) (then
    (call $em_byte (i32.const 254))
    (call $em_room (i32.add (global.get $em_out) (i32.const 8)))
    (f64.store (global.get $em_out) (struct.get $decimal 0 (ref.cast (ref $decimal) (local.get $x))))
    (global.set $em_out (i32.add (global.get $em_out) (i32.const 8)))
    return))
  (local.set $n (call $len (local.get $x)))
  (if (i32.lt_u (local.get $n) (i32.const 124))
    (then (call $em_byte (i32.add (i32.const 128) (local.get $n))))
    (else (call $em_byte (i32.const 255)) (call $em_uint (local.get $n))))
  (block $end (loop $items
    (br_if $end (i32.ge_u (local.get $j) (local.get $n)))
    (call $em_pack (call $get (local.get $x) (local.get $j)))
    (local.set $j (i32.add (local.get $j) (i32.const 1)))
    (br $items))))

;; Sites are immutable triples. Intern scalar triples on restore so a named
;; lambda's binding retains the exact object used to reserve its let cell.
(func $em_site (param $x eqref) (result eqref)
  (local $key i32) (local $link eqref) (local $a eqref)
  (if (i32.eqz (i32.and (ref.test (ref i31) (call $get (local.get $x) (i32.const 0)))
      (i32.and (ref.test (ref i31) (call $get (local.get $x) (i32.const 1)))
        (ref.test (ref i31) (call $get (local.get $x) (i32.const 2)))))) (then (return (local.get $x))))
  (local.set $key (i32.and (call $num (local.get $x) (i32.const 1)) (i32.const 8191)))
  (local.set $link (call $get (global.get $em_sites) (local.get $key)))
  (block $new (loop $find
    (br_if $new (ref.is_null (local.get $link)))
    (local.set $a (call $get (local.get $link) (i32.const 0)))
    (if (i32.and (i32.eq (call $num (local.get $a) (i32.const 0)) (call $num (local.get $x) (i32.const 0)))
        (i32.and (i32.eq (call $num (local.get $a) (i32.const 1)) (call $num (local.get $x) (i32.const 1)))
          (i32.eq (call $num (local.get $a) (i32.const 2)) (call $num (local.get $x) (i32.const 2)))))
      (then (return (local.get $a))))
    (local.set $link (call $get (local.get $link) (i32.const 1)))
    (br $find)))
  (call $set (global.get $em_sites) (local.get $key)
    (array.new_fixed $a 2 (local.get $x) (call $get (global.get $em_sites) (local.get $key))))
  (local.get $x))
(func $em_unpack (result eqref)
  (local $b i32) (local $n i32) (local $x eqref) (local $j i32)
  (local.set $b (call $em_read))
  (if (i32.lt_u (local.get $b) (i32.const 128)) (then (return (call $i (local.get $b)))))
  (if (i32.eq (local.get $b) (i32.const 252)) (then (return (ref.null eq))))
  (if (i32.eq (local.get $b) (i32.const 253)) (then (return (call $i (call $em_uleb)))))
  (if (i32.eq (local.get $b) (i32.const 254)) (then
    (local.set $x (struct.new $decimal (f64.load (global.get $em_in))))
    (global.set $em_in (i32.add (global.get $em_in) (i32.const 8)))
    (return (local.get $x))))
  (local.set $n (if (result i32) (i32.eq (local.get $b) (i32.const 255))
    (then (call $em_uleb)) (else (i32.sub (local.get $b) (i32.const 128)))))
  (local.set $x (call $new (local.get $n)))
  (block $end (loop $items
    (br_if $end (i32.ge_u (local.get $j) (local.get $n)))
    (call $set (local.get $x) (local.get $j) (call $em_unpack))
    (local.set $j (i32.add (local.get $j) (i32.const 1)))
    (br $items)))
  (if (i32.eq (local.get $n) (i32.const 3)) (then (return (call $em_site (local.get $x)))))
  (local.get $x))
(func $start (export "start")
  (local $n i32)
  (memory.init $em_data (global.get $heap) (i32.const 0) (i32.const 4))
  (local.set $n (i32.load (global.get $heap)))
  (if (i32.eqz (local.get $n)) (then unreachable))
  (call $em_room (i32.add (global.get $heap) (local.get $n)))
  (memory.init $em_data (global.get $heap) (i32.const 4) (local.get $n))
  (global.set $em_in (global.get $heap))
  (global.set $optimized (call $em_read))
  (global.set $em_sites (call $new (i32.const 8192)))
  (global.set $files (call $em_unpack))
  (global.set $em_sites (ref.null eq))
  (call $r_start)
  (global.set $em_entry (call $get (global.get $entry) (i32.const 0))))

;; Code generation for the program's ordinary statements. Keep the current
;; node in a local for each expression depth. Operands are evaluated in
;; source order and passed on the Wasm stack to the runtime primitive.
(func $em_call (param $delta i32)
  (call $em_byte (i32.const 0x10))
  (call $em_uint (i32.sub (global.get $em_last) (local.get $delta))))
(func $em_local (param $index i32)
  (call $em_byte (i32.const 0x20)) (call $em_uint (local.get $index)))
(func $em_field (param $source i32) (param $slot i32) (param $target i32)
  (call $em_local (local.get $source))
  (call $em_byte (i32.const 0x41))
  ;; i32.const uses *signed* LEB even for nonnegative array indices.
  (block $small (loop $next
    (br_if $small (i32.lt_u (local.get $slot) (i32.const 64)))
    (call $em_byte (i32.or (local.get $slot) (i32.const 128)))
    (local.set $slot (i32.shr_u (local.get $slot) (i32.const 7)))
    (br $next)))
  (call $em_byte (local.get $slot))
  (call $em_call (i32.const 1))
  (call $em_byte (i32.const 0x21)) (call $em_uint (local.get $target)))
(func $em_child (param $x eqref) (param $d i32) (param $slot i32)
  (local $child i32)
  (local.set $child (i32.add (local.get $d) (i32.const 1)))
  (call $em_field (local.get $d) (local.get $slot) (local.get $child))
  (call $em_expr (call $get (local.get $x) (local.get $slot)) (local.get $child)))
(func $em_expr (param $x eqref) (param $d i32)
  (local $k i32) (local $op eqref)
  (local.set $k (call $tag (local.get $x)))
  (call $em_local (local.get $d))
  (if (i32.eq (local.get $k) (i32.const 20)) (then (call $em_call (i32.const 3)) return))
  (if (i32.eq (local.get $k) (i32.const 23)) (then (call $em_call (i32.const 12)) return))
  (if (i32.eq (local.get $d) (i32.const 65)) (then (local.set $k (i32.const 0))))
  (if (i32.eq (local.get $k) (i32.const 30)) (then
    (call $em_child (local.get $x) (local.get $d) (i32.const 4))
    (call $em_call (i32.const 7)) return))
  (if (i32.eq (local.get $k) (i32.const 31)) (then
    (local.set $op (call $get (local.get $x) (i32.const 3)))
    (if (i32.eqz (i32.or (call $same (local.get $op) (@s "??"))
        (i32.or (call $same (local.get $op) (@s "||")) (call $same (local.get $op) (@s "&&")))))
      (then
        (call $em_child (local.get $x) (local.get $d) (i32.const 4))
        (call $em_child (local.get $x) (local.get $d) (i32.const 5))
        (call $em_call (i32.const 8)) return))))
  (call $em_local (i32.const 1))
  (if (i32.eq (local.get $k) (i32.const 21)) (then (call $em_call (i32.const 4)) return))
  (if (i32.eq (local.get $k) (i32.const 29)) (then (call $em_call (i32.const 5)) return))
  (if (i32.eq (local.get $k) (i32.const 27)) (then
    (call $em_child (local.get $x) (local.get $d) (i32.const 5))
    (call $em_call (i32.const 6)) return))
  (if (i32.eq (local.get $k) (i32.const 28)) (then
    (call $em_call (i32.const 10))
    (call $em_child (local.get $x) (local.get $d) (i32.const 4))
    (call $em_call (i32.const 11)) return))
  (if (i32.eq (local.get $k) (i32.const 33)) (then
    (call $em_child (local.get $x) (local.get $d) (i32.const 3))
    (call $em_call (i32.const 9)) return))
  ;; Branching, matching, short-circuiting and nested bodies retain the
  ;; shared evaluator so callback, transfer and tail semantics stay aligned.
  (call $em_call (i32.const 13)))
(func $em_code
  (local $body eqref) (local $j i32)
  (local.set $body (call $get (global.get $entry) (i32.const 0)))
  (call $em_byte (i32.const 1)) (call $em_byte (i32.const 64)) (call $em_byte (i32.const 0x6d))
  (call $em_local (i32.const 0)) (call $em_call (i32.const 15))
  (call $em_byte (i32.const 0x04)) (call $em_byte (i32.const 0x40))
  (call $em_local (i32.const 0)) (call $em_local (i32.const 1)) (call $em_call (i32.const 14))
  (call $em_byte (i32.const 0x0f)) (call $em_byte (i32.const 0x0b))
  (call $em_local (i32.const 0)) (call $em_local (i32.const 1)) (call $em_call (i32.const 2))
  (call $em_byte (i32.const 0xd0)) (call $em_byte (i32.const 0x6d))
  (block $end (loop $items
    (br_if $end (i32.ge_u (local.get $j) (call $len (local.get $body))))
    (call $em_byte (i32.const 0x1a))
    (call $em_field (i32.const 0) (local.get $j) (i32.const 2))
    (call $em_expr (call $get (local.get $body) (local.get $j)) (i32.const 2))
    (local.set $j (i32.add (local.get $j) (i32.const 1)))
    (br $items)))
  (call $em_byte (i32.const 0x0b)))

;; Rewrite in fresh space above the supplied template, then move the complete
;; module down to the exported scratch address. The template has three IO
;; function imports. No indices change when replacing the last definition.
(func $em_rewrite_code (param $begin i32)
  (local $n i32) (local $mark i32)
  (local.set $n (call $em_uleb))
  (global.set $em_last (i32.add (local.get $n) (i32.const 2)))
  (block $last (loop $skip
    (br_if $last (i32.eq (local.get $n) (i32.const 1)))
    (global.set $em_in (i32.add (call $em_uleb) (global.get $em_in)))
    (local.set $n (i32.sub (local.get $n) (i32.const 1)))
    (br $skip)))
  (call $em_copy (local.get $begin) (global.get $em_in))
  (local.set $mark (call $em_begin))
  (call $em_code)
  ;; Preserve the template evaluator if generated code exceeds the portable
  ;; Wasm function size limit. The linked data segment is still complete.
  (if (i32.gt_u (i32.sub (global.get $em_out) (local.get $mark)) (i32.const 7500000)) (then
    (global.set $em_out (i32.add (local.get $mark) (i32.const 5)))
    (call $em_byte (i32.const 0))
    (call $em_local (i32.const 0)) (call $em_local (i32.const 1))
    (call $em_call (i32.const 14)) (call $em_byte (i32.const 0x0b))))
  (call $em_end (local.get $mark)))
(func $em_rewrite_data (param $begin i32) (param $end i32)
  (local $mark i32) (local $header i32)
  ;; Copy the active literal pool and the segment count. Replace only the
  ;; trailing passive segment (flags=1, size=4, four zero bytes).
  (call $em_copy (local.get $begin) (i32.sub (local.get $end) (i32.const 6)))
  (call $em_byte (i32.const 1))
  (local.set $mark (call $em_begin))
  (local.set $header (global.get $em_out))
  (global.set $em_out (i32.add (global.get $em_out) (i32.const 4)))
  (call $em_byte (global.get $optimized))
  (call $em_pack (global.get $files))
  (i32.store (local.get $header) (i32.sub (i32.sub (global.get $em_out) (local.get $header)) (i32.const 4)))
  (call $em_end (local.get $mark)))
(func $emit (export "emit") (param $len i32) (result i32)
  (local $base i32) (local $id i32) (local $begin i32) (local $end i32) (local $mark i32) (local $size i32)
  (local.set $base (i32.add (global.get $heap) (local.get $len)))
  (global.set $em_out (local.get $base))
  (global.set $em_in (i32.add (global.get $heap) (i32.const 8)))
  (call $em_copy (global.get $heap) (global.get $em_in))
  (block $done (loop $sections
    (br_if $done (i32.ge_u (global.get $em_in) (local.get $base)))
    (local.set $id (call $em_read))
    (local.set $end (i32.add (call $em_uleb) (global.get $em_in)))
    (local.set $begin (global.get $em_in))
    (call $em_byte (local.get $id))
    (local.set $mark (call $em_begin))
    (block $finish
      (if (i32.eq (local.get $id) (i32.const 10)) (then (call $em_rewrite_code (local.get $begin)) (br $finish)))
      (if (i32.eq (local.get $id) (i32.const 11)) (then (call $em_rewrite_data (local.get $begin) (local.get $end)) (br $finish)))
      (call $em_copy (local.get $begin) (local.get $end)))
    (call $em_end (local.get $mark))
    (global.set $em_in (local.get $end))
    (br $sections)))
  (local.set $size (i32.sub (global.get $em_out) (local.get $base)))
  (memory.copy (global.get $heap) (local.get $base) (local.get $size))
  (local.get $size))

;; Fixed call targets numbered backwards from $run_entry. Keep these last.
;; 15. Calling compile again on a loaded instance may change its entry.
(func $em_other (param $xs eqref) (result i32)
  (i32.eqz (ref.eq (global.get $em_entry) (local.get $xs))))
;; 14
(func $em_fallback (param $xs eqref) (param $env eqref) (result eqref)
  (return_call $body (local.get $xs) (local.get $env) (i32.const 0)))
;; 13
(func $em_eval (param $x eqref) (param $env eqref) (result eqref)
  (return_call $eval (local.get $x) (local.get $env) (i32.const 0)))
;; 12
(func $em_load (param $x eqref) (result eqref) (return_call $load (local.get $x)))
;; 11
(func $em_assign (param $cell eqref) (param $v eqref) (result eqref)
  (return_call $assign (local.get $cell) (local.get $v)))
;; 10
(func $em_writable (param $x eqref) (param $env eqref) (result eqref)
  (return_call $writable (local.get $env) (call $get (local.get $x) (i32.const 3)) (call $get (local.get $x) (i32.const 1))))
;; 9
(func $em_apply (param $x eqref) (param $env eqref) (param $f eqref) (result eqref)
  (local $callee eqref) (local $name eqref)
  (local.set $callee (call $get (local.get $x) (i32.const 3)))
  (if (i32.eq (call $tag (local.get $callee)) (i32.const 21))
    (then (local.set $name (call $get (local.get $callee) (i32.const 3)))))
  (return_call $apply_named (local.get $f)
    (call $eval_items (call $get (local.get $x) (i32.const 4)) (local.get $env) (i32.const 0))
    (call $get (local.get $x) (i32.const 1)) (i32.const 0) (local.get $name)))
;; 8
(func $em_binary (param $x eqref) (param $a eqref) (param $b eqref) (result eqref)
  (local $op eqref) (local $s eqref)
  (local.set $op (call $get (local.get $x) (i32.const 3)))
  (local.set $s (call $get (local.get $x) (i32.const 1)))
  (if (call $same (local.get $op) (@s "|>")) (then
    (return_call $apply (local.get $b) (array.new_fixed $a 1 (local.get $a)) (local.get $s) (i32.const 0))))
  (return_call $binary (local.get $a) (local.get $b) (local.get $op) (local.get $s)))
;; 7
(func $em_unary (param $x eqref) (param $v eqref) (result eqref)
  (return_call $unary (local.get $v) (call $get (local.get $x) (i32.const 3)) (call $get (local.get $x) (i32.const 1))))
;; 6
(func $em_bind (param $x eqref) (param $env eqref) (param $v eqref) (result eqref)
  (return_call $bind (local.get $env) (local.get $v) (call $get (local.get $x) (i32.const 3))
    (call $get (local.get $x) (i32.const 1)) (call $num (local.get $x) (i32.const 4))))
;; 5
(func $em_closure (param $x eqref) (param $env eqref) (result eqref)
  (return_call $closure (local.get $env) (local.get $x)))
;; 4
(func $em_lookup (param $x eqref) (param $env eqref) (result eqref)
  (return_call $lookup (local.get $env) (call $get (local.get $x) (i32.const 3)) (call $get (local.get $x) (i32.const 1))))
;; 3
(func $em_literal (param $x eqref) (result eqref) (call $get (local.get $x) (i32.const 3)))
;; 2
(func $em_reserve (param $xs eqref) (param $env eqref)
  (return_call $reserve (local.get $env) (local.get $xs)))
;; 1
(func $em_get (param $x eqref) (param $idx i32) (result eqref)
  (return_call $get (local.get $x) (local.get $idx)))
;; 0. The generated function has this same type.
(func $run_entry (param $xs eqref) (param $env eqref) (result eqref)
  (return_call $em_fallback (local.get $xs) (local.get $env)))
