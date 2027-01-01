;; Materialize each literal on first use. Assembly provides the offset table
;; address and its entry count from the interned UTF-32 data segment.
(global $literals (mut (ref null $a)) (ref.null $a))
(func $lit (param $idx i32) (result eqref)
  (local $p i32) (local $n i32) (local $v eqref)
  (if (ref.is_null (global.get $literals))
    (then (global.set $literals (array.new_default $a (i32.const @count)))))
  (local.set $v (array.get $a (global.get $literals) (local.get $idx)))
  (if (ref.is_null (local.get $v)) (then
    (local.set $p (i32.load offset=@base (i32.mul (local.get $idx) (i32.const 4))))
    (local.set $n (i32.load (local.get $p)))
    (local.set $v (call $new (i32.add (local.get $n) (i32.const 1))))
    (call $set (local.get $v) (i32.const 0) (call $i (i32.const 4)))
    (block $end (loop $copy
      (br_if $end (i32.eqz (local.get $n)))
      (call $set (local.get $v) (local.get $n)
        (call $i (i32.load (i32.add (local.get $p) (i32.mul (local.get $n) (i32.const 4))))))
      (local.set $n (i32.sub (local.get $n) (i32.const 1))) (br $copy)))
    (array.set $a (global.get $literals) (local.get $idx) (local.get $v))))
  (local.get $v))
