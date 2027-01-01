;; Each function body, module and section is a direct Wasm function.
;; Their uniform signature lets the call trampoline dispatch a closure
;; without retaining an expression tree.
(type $compiled (func (param eqref) (result eqref)))
(global $library_id (mut eqref) (ref.null eq))
(export "optimized" (global $optimized))

(func $dispatch (param $id eqref) (param $env eqref) (result eqref)
  (call_indirect $code (type $compiled) (local.get $env) (call $u (local.get $id))))

(func $site (param $file i32) (param $offset i32) (param $width i32) (result eqref)
  (array.new_fixed $a 3 (call $i (local.get $file))
    (call $i (local.get $offset)) (call $i (local.get $width))))

;; Reservations and the associated binding may use distinct Wasm values
;; for the same site. The source offset is unique within this lexical scope.
(func $reserved (param $env eqref) (param $site eqref) (result eqref)
  (local $r eqref)
  (local.set $r (call $get (local.get $env) (i32.const 2)))
  (block $end (loop $next
    (br_if $end (ref.is_null (local.get $r)))
    (if (i32.eq (call $num (local.get $site) (i32.const 1))
        (call $num (call $get (local.get $r) (i32.const 0)) (i32.const 1)))
      (then (return (call $get (local.get $r) (i32.const 2)))))
    (local.set $r (call $get (local.get $r) (i32.const 3)))
    (br $next)))
  (ref.null eq))

(func $reserve_binding (param $env eqref) (param $pat eqref) (param $site eqref)
    (param $mut i32) (param $function i32)
  (call $reservation (local.get $env) (local.get $pat) (local.get $site)
    (if (result eqref) (local.get $function)
      (then (call $cell (ref.null eq) (local.get $mut) (i32.const 0)))
      (else (ref.null eq)))))

;; Preserve the slots used by Dasher's closure constructor. The entry
;; slot holds a table index. The two unused fields have no meaning here.
(func $make_closure (param $env eqref) (param $site eqref) (param $params eqref)
    (param $id i32) (param $name eqref) (param $binding eqref) (param $memo i32) (result eqref)
  (call $closure (local.get $env)
    (array.new_fixed $a 6 (ref.null eq) (local.get $site) (ref.null eq)
      (local.get $params) (call $i (local.get $id))
      (if (result eqref) (ref.is_null (local.get $name))
        (then (ref.null eq))
        (else (array.new_fixed $a 3 (local.get $name) (local.get $binding)
          (call $i (local.get $memo))))))))

(func $lambda_body (param $fn eqref) (param $args eqref) (param $capture eqref) (result eqref)
  (local $env eqref) (local $err eqref)
  (local.set $env (call $child (local.get $capture)))
  (call $set (local.get $env) (i32.const 3) (call $i (i32.const 1)))
  (call $parameters (call $field (local.get $fn) (i32.const 3)) (local.get $args) (local.get $env))
  (block $caught (result eqref)
    (try_table (catch $throw $caught)
      (return (call $dispatch (call $field (local.get $fn) (i32.const 4)) (local.get $env))))
    unreachable)
  (local.set $err)
  (if (call $is_transfer (local.get $err) (i32.const 0))
    (then (return (call $get (local.get $err) (i32.const 2)))))
  (throw $throw (local.get $err)))

;; Spreads are drained immediately, before evaluating the next operand.
(func $s_push (param $out eqref) (param $v eqref) (param $site eqref)
    (param $set i32) (param $spread i32) (result eqref)
  (local $xs eqref) (local $pair eqref)
  (if (local.get $spread) (then
    (if (i32.eqz (call $iterable (local.get $v))) (then
      (call $fail (@s "Type") (local.get $site) (array.new_fixed $a 4
        (local.get $v) (ref.null eq) (call $i (i32.const 0)) (call $i (i32.const 0))))))
    (local.set $xs (local.get $v))))
  (loop $next
    (if (local.get $spread) (then
      (local.set $pair (call $pull (local.get $xs) (local.get $site)))
      (if (ref.is_null (local.get $pair)) (then (return (local.get $out))))
      (local.set $v (call $get (local.get $pair) (i32.const 0)))
      (local.set $xs (call $get (local.get $pair) (i32.const 1)))))
    (if (local.get $set)
      (then (local.set $out (call $put (local.get $out) (local.get $v) (ref.null eq) (local.get $site))))
      (else (call $buf_push (local.get $out) (local.get $v))))
    (br_if $next (local.get $spread)))
  (local.get $out))

;; Describe a section-free program using the standard Runner descriptor
;; [setup, input, part_one, part_two, tests, slow]. The first four fields
;; contain table indices or null if the section does not exist.
(func $suite (param $setup i32) (result eqref)
  (array.new_fixed $a 6 (call $i (local.get $setup)) (ref.null eq) (ref.null eq)
    (ref.null eq) (call $new (i32.const 0)) (call $i (i32.const 0))))

(func $program (param $sources eqref) (param $suite eqref) (param $std i32)
  (global.set $files (local.get $sources))
  (global.set $entry (local.get $suite))
  (global.set $library_id (call $i (local.get $std))))

(func (export "start")
  (call $init_program)
  (call $reset_runtime)
  (global.set $std_env (call $bootstrap))
  (drop (call $dispatch (global.get $library_id) (global.get $std_env))))

;; A module's outermost return/break cannot escape into its importer.
(func $module (param $id i32) (result eqref)
  (local $err eqref)
  (block $caught (result eqref)
    (try_table (catch $throw $caught)
      (return (call $dispatch (call $i (local.get $id)) (call $child (global.get $std_env)))))
    unreachable)
  (local.set $err)
  (if (i32.eq (call $tag (local.get $err)) (i32.const 14)) (then
    (call $fail (@s "Control") (call $get (local.get $err) (i32.const 3))
      (array.new_fixed $a 1 (call $get (local.get $err) (i32.const 1))))))
  (throw $throw (local.get $err)))

(func $load_module (param $id i32) (result eqref)
  (local $box eqref)
  (local.set $box (call $get (global.get $cache) (local.get $id)))
  (if (ref.is_null (local.get $box)) (then
    (local.set $box (array.new_fixed $a 1 (call $module (local.get $id))))
    (call $set (global.get $cache) (local.get $id) (local.get $box))))
  (call $get (local.get $box) (i32.const 0)))

;; Each test has a fresh module cache and lexical scope. Input is evaluated
;; once after setup and shared with the puzzle and expectation scopes.
(func (export "setup") (param $fixture eqref) (result eqref)
  (local $suite eqref) (local $out eqref) (local $input eqref)
  (call $reset_runtime)
  (global.set $cache (call $new (table.size $code)))
  (global.set $user_env (call $child (call $globals (global.get $std_env))))
  (local.set $suite (global.get $entry))
  (local.set $out (call $dispatch (call $get (local.get $suite) (i32.const 0)) (global.get $user_env)))
  (global.set $test_env (global.get $user_env))
  (if (i32.eqz (ref.is_null (local.get $fixture))) (then
    (local.set $suite (local.get $fixture))
    (global.set $test_env (call $child (global.get $user_env)))
    (drop (call $dispatch (call $get (local.get $suite) (i32.const 0)) (global.get $test_env)))))
  (local.set $input (call $get (local.get $suite) (i32.const 1)))
  (if (i32.and (i32.eqz (ref.is_null (local.get $input)))
      (i32.eqz (i32.and (ref.is_null (local.get $fixture))
        (i32.and (ref.is_null (call $get (local.get $suite) (i32.const 2)))
                 (ref.is_null (call $get (local.get $suite) (i32.const 3)))))))
    (then
      (local.set $input (call $dispatch (local.get $input) (call $child (global.get $test_env))))
      (call $define (global.get $user_env) (@s "input") (local.get $input))
      (if (i32.eqz (ref.is_null (local.get $fixture)))
        (then (call $define (global.get $test_env) (@s "input") (local.get $input))))))
  (local.get $out))

;; Part and assertion evaluation both pass through this isolation boundary.
(func $branch (param $id eqref) (param $env eqref) (result eqref)
  (local $saved eqref) (local $value eqref)
  (local.set $saved (global.get $cache))
  (global.set $cache (call $clone (local.get $saved)))
  (call $journal_begin)
  (block $failed (result eqref)
    (try_table (catch $throw $failed)
      (local.set $value (call $dispatch (local.get $id) (call $child (local.get $env)))))
    (call $journal_end) (global.set $cache (local.get $saved)) (return (local.get $value)))
  (call $journal_end) (global.set $cache (local.get $saved)) throw $throw)
