;; Only the compiler supplies these bytes. WAT assembles each quoted data
;; segment as UTF-8. Dasher strings carry Unicode scalar values in eqrefs.
(type $w_bytes (array (mut i8)))
(func $w_text (param $raw (ref $w_bytes)) (param $scalars i32) (result eqref)
  (local $s eqref) (local $i i32) (local $k i32) (local $cp i32) (local $left i32)
  (local.set $s (call $strnew (local.get $scalars)))
  (block $done (loop $read
    (br_if $done (i32.eq (local.get $k) (local.get $scalars)))
    (local.set $cp (array.get_u $w_bytes (local.get $raw) (local.get $i)))
    (local.set $i (i32.add (local.get $i) (i32.const 1)))
    (if (i32.ge_u (local.get $cp) (i32.const 128)) (then
      ;; Two, three and four byte encodings start with 110, 1110 and 11110.
      (local.set $left (i32.add (i32.const 1)
        (i32.add (i32.ge_u (local.get $cp) (i32.const 224))
                 (i32.ge_u (local.get $cp) (i32.const 240)))))
      (local.set $cp (i32.and (local.get $cp) (i32.shr_u (i32.const 63) (local.get $left))))
      (loop $more
        (local.set $cp (i32.or (i32.shl (local.get $cp) (i32.const 6))
          (i32.and (array.get_u $w_bytes (local.get $raw) (local.get $i)) (i32.const 63))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (local.set $left (i32.sub (local.get $left) (i32.const 1)))
        (br_if $more (local.get $left)))))
    (local.set $k (i32.add (local.get $k) (i32.const 1)))
    (call $set (local.get $s) (local.get $k) (call $i (local.get $cp)))
    (br $read)))
  (local.get $s))

;; Flatten generated array chunks into contiguous argument or pattern slots.
(func $w_concat (param $size i32) (param $blocks eqref) (result eqref)
  (local $out eqref) (local $chunk eqref) (local $i i32) (local $offset i32)
  (local.set $out (call $new (local.get $size)))
  (block $done (loop $next
    (br_if $done (i32.eq (local.get $i) (call $len (local.get $blocks))))
    (local.set $chunk (call $get (local.get $blocks) (local.get $i)))
    (call $copy (local.get $out) (local.get $offset)
      (local.get $chunk) (i32.const 0) (call $len (local.get $chunk)))
    (local.set $offset (i32.add (local.get $offset) (call $len (local.get $chunk))))
    (local.set $i (i32.add (local.get $i) (i32.const 1)))
    (br $next)))
  (local.get $out))
