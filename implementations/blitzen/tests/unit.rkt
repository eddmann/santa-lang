#lang racket/base
(require (except-in rackunit fail) racket/port racket/file racket/runtime-path racket/string
         (only-in racket/list range) (only-in santa/private/run emit-json)
         json santa/private/cli santa/private/expand santa/private/runtime santa/private/services
         (prefix-in example: "language.rkt"))

(define-runtime-path library-file "../../../stdlib/standard.santa")
(define standard-bytes (file->bytes library-file))
(define compiled-override (load-library standard-bytes))

(define (evaluate source [optimize? #t])
  (define plan (load-program (string->bytes/utf-8 source) #f #t void))
  (define env (bootstrap (if optimize? bundled-library compiled-override) optimize?))
  (parameterize ([standard env] [file-names (program-names plan)])
    (boundary (lambda () ((program-setup plan) (child env))))))

(test-case "large repetitions share elements and support persistent indexed updates"
  (for ([optimized? '(#f #t)])
    (define (result source) (show (evaluate source optimized?)))
    (check-equal?
     (result "let xs = [|| 7] * 30000000
              [xs[0] == xs[-1], xs[-1](), xs[30000000], ([1, 2, 3] * 10000000)[29999996..]]")
     "[true, 7, nil, [3, 1, 2, 3]]")
    (check-equal?
     (result "let xs = assoc(29999999, 42, [0]); [xs[0], xs[-2..]]")
     "[0, [nil, 42]]")
    (check-equal? (result "[] * 9999999999999999999999") "[]")
    (for ([expr '("[1, 2] * 1073741824" "\"a\" * 16777217")])
      (check-exn (lambda (e) (and (problem? e) (eq? (problem-code e) 'Resource)))
                 (lambda () (evaluate expr optimized?)))))
  (check-equal?
   (show (evaluate "let mut xs = [nil] * 30000000
                    let before = xs
                    xs = assoc(999, 7, xs)
                    xs = assoc(-1, 9, xs)
                    [size(xs), before[999], xs[998..1001], xs[-2..], before[-1]]"))
   "[30000000, nil, [nil, 7, nil], [nil, 9], nil]"))

(test-case "Decimal zero has one representation in literals, patterns and keys"
  (define source
    "[match 0.0 { -0.0 { 1 } _ { 2 } },
      match #{\"z\": [-0.0]} { #{z: [Decimal(-0.0)]} { 3 } _ { 4 } },
      match 0 { -0.0 { 5 } -0 { 6 } },
      match -0.0 { 0.0 { 7 } },
      #{-0.0: 8}[0.0], size(#[0.0, -0.0, -1.0 * 0.0])]")
  (for ([optimized? '(#f #t)])
    (check-equal? (show (evaluate source optimized?)) "[1, 3, 6, 7, 8, 1]")))

(test-case "callback contracts retain their origin through partials and composition"
  (define (check-error code text source)
    (check-exn (lambda (e) (and (problem? e)
                                (eq? code (problem-code e))
                                (equal? text (problem-message e))
                                (= 1 (pos-line (problem-site e)) (pos-column (problem-site e)))))
               (lambda () (evaluate source))))
  (for ([code '(Type Arity Pattern Domain Empty Hash Numeric ZeroDivision Regex)])
    (check-error code "A `require` check failed."
                 (format "map(require(false,_), [\"~a\"])" code)))
  (check-error 'Hash "A `require` check failed." "map(id >> require(false), [\"Hash\"])")
  (check-error 'Arity "A `require` check failed." "fold(false, require, [\"Arity\"])")
  (check-error 'Type "`lines` needs a String, but got nil." "map(lines, [nil])")
  (check-error 'Type "`map` needs a collection or sequence, but got an Integer." "map(require, 5)"))

(test-case "console timestamps include launcher startup"
  (parameterize ([current-environment-variables (environment-variables-copy (current-environment-variables))])
    (putenv "BLITZEN_START_MS" (number->string (- (current-milliseconds) 5000)))
    (define output
      (with-output-to-string
       (lambda () (invoke-cli '("-o" "json" "-e" "puts(1); puts(2)")))))
    (define events (hash-ref (string->jsexpr output) 'console))
    (check-true (<= 5000 (hash-ref (car events) 'timestamp_ms)
                         (hash-ref (cadr events) 'timestamp_ms)))))

(test-case "branch-local cells and module identities"
  (check-equal? (with-output-to-string (lambda () (check-equal? (example:run) 0)))
                "part_one 91\npart_two 6\n")
  (define report (with-output-to-string (lambda () (check-equal? (example:run #:test? #t) 0))))
  (check-true (string-contains? report "Test 1 passed")))

(test-case "the two library paths select different executable definitions"
  (for ([optimized? '(#f #t)])
    (check-equal? (callable-kind (evaluate "uncons" optimized?))
                  (if optimized? 'service 'internal))
    (check-equal? (show (evaluate "take(3, map(_ * 2, 1..))" optimized?)) "[2, 4, 6]")
    (check-equal? (show (evaluate "let key = \"xabc\"[1..]; #{key: 5}[\"abc\"]" optimized?)) "5")))

(test-case "visible locations, future declarations and tail dispatch"
  (check-equal? (evaluate "let x = 7; let f = || x + g(); let x = 0; let g = || 4; f()") 11)
  (check-equal? (evaluate "let a = |n| if n { b(n-1) } else { 9 }; let b = |n| a(n-1); a(20000)") 9)
  (check-equal? (evaluate "let f = memoize(|n| if n { f(n - 1) } else { 7 }); f(10000)") 7)
  (check-equal? (evaluate "let f = |n| if n { breakable(|| f(n - 1)) } else { break 42 }; f(10000)") 42))

(test-case "failed arms share a cursor but later independent probes replay"
  (check-equal?
   (show (evaluate "let mut n = 0; let s = 1.. |> map(|x| { n = n + 1; x });
                    match s { [a,b] { 0 } [a,..r] { [n, take(3,r), n, first(s), n] } }"))
   "[3, [2, 3, 4], 4, 1, 5]"))

(test-case "a branch rolls back aliases and memo writes"
  (define f (evaluate "let mut i = 1; memoize(|x| { i = i + x; i })"))
  (define (call x) (invoke f (list x) (pos #f 1 1 "f")))
  (check-equal? (call 2) 3)
  (check-equal? (branch (lambda () (call 3))) 6)
  (check-equal? (branch (lambda () (call 5) (call 3))) 11)
  (check-equal? (call 2) 3))

(test-case "body rejection precedes effects"
  (check-exn (lambda (v) (and (problem? v) (eq? 'Syntax (problem-code v))))
             (lambda () (evaluate "1 / 0; if false { let Integer() = 5 }"))))

(test-case "lexical parameters, shadowing, assignment errors and return boundaries"
  (for ([optimized? '(#f #t)])
    (define (result source) (show (evaluate source optimized?)))
    (check-equal?
     (result "let make = |x| |y| x + y
              let f = |x| { let read_x = || x; let x = 9; [read_x(), x] }
              let g = |x| { if x { return make(x)(3) }; 0 }
              [make(5)(6), f(7), g(3), g(0)]")
     "[11, [7, 9], 6, 0]")
    (check-exn (lambda (e) (and (problem? e) (eq? (problem-code e) 'Immutable)))
               (lambda () (result "let mut x = 0; let f = |x| { x = 1 / 0 }; f(7)")))))

(test-case "indexed text windows reuse boundaries through suffixes"
  (for ([optimized? '(#f #t)])
    (check-equal?
     (show (evaluate "let s = \"abcdé🇦🇿\\r\\n🎅Z\"
                      let tail = s[3..]
                      [size(s), s[-4..-1], s[5], tail[1..=3], tail[-2], size(tail), tail[100..]]"
                     optimized?))
     "[9, \"🇦🇿\\r\\n🎅\", \"🇦🇿\", \"é🇦🇿\\r\\n\", \"🎅\", 6, \"\"]")))

(test-case "native traversal preserves partial callbacks, nil and late Decimal mode"
  (for ([optimized? '(#f #t)])
    (check-equal?
     (show (evaluate "let mut n = 0
                      let src = map(|x| { n = n + 1; x }, 1..)
                      let rows = zip(src, [nil, false])
                      let d = #{\"a\": 1, \"b\": 2}
                      [list(rows), n, take(1, rows), n, map(+, [2])[0](4),
                       includes?(d, \"a\"), map(_ * 2, d),
                       sum([9007199254740992, 1, -9007199254740992, 0.0])]"
                     optimized?))
     "[[[1, nil], [2, false]], 3, [[1, nil]], 4, 6, true, #{\"a\": 2, \"b\": 4}, 0.0]")))

(test-case "CLI JSON output escapes all controls and retains Unicode"
  (define controls (list->string (map integer->char (range 32))))
  (define text (string-append controls "\"\\🎅" (string #\rubout)))
  (define record (hasheq 'message text 'values (list #f #t 42 'null)))
  (check-equal? (string->jsexpr (with-output-to-string (lambda () (emit-json record)))) record))

(test-case "generated names survive the general parameter path and ordinary shadowing"
  (for ([optimized? '(#f #t)])
    (define (result source) (show (evaluate source optimized?)))
    (check-equal?
     (result "let add = _ + _ + _ + _ + _ + _ + _ + _ + _
              add(1, 2, 3, 4, 5, 6, 7, 8, 9)") "45")
    (check-equal?
     (result "let mut a = 0
              let next = || { a = a + 1; a }
              let b = |a| a * 10
              [b(next()) - next(), a, 1 + 0.5, 1 == 1.0]")
     "[8, 2, 1.5, false]")))

(test-case "replace treats the pattern and replacement literally and respects graphemes"
  (for ([optimized? '(#f #t)])
    (define (result source) (show (evaluate source optimized?)))
    (check-equal? (result "replace(\".\", \"$1\", \"a.b..\")") "\"a$1b$1$1\"")
    (check-equal? (result "replace(\"aa\", \"b\", \"aaa\")") "\"ba\"")
    (check-equal? (result "replace(\"\", \"-\", \"é🇬🇧\")") "\"-é-🇬🇧-\"")
    (check-equal? (result "replace(\"\", \"!\", \"\")") "\"!\"")))
