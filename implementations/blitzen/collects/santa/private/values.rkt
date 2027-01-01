#lang racket/base
(require racket/list racket/match racket/string racket/runtime-path racket/file racket/treelist
         "scan.rkt")
(provide (all-defined-out) (all-from-out racket/treelist "scan.rkt"))

;; Opaque structures give functions and streams identity equality. Treelists,
;; intervals and finite maps compare structurally, including inside keys.
;; Suffixes share the original immutable scalar sequence. Equality and
;; hashing use its contents so a slice is an ordinary dictionary key.
(struct text (source start)
  #:methods gen:equal+hash
  [(define (equal-proc a b rec)
     (and (= (scalar-count a) (scalar-count b))
          (or (eq? (text-source a) (text-source b)) (rec (raw a) (raw b)))))
   (define (hash-proc a rec) (rec (raw a)))
   (define (hash2-proc a rec) (rec (raw a)))])
(define (wrap v) (if (string? v) (text v 0) v))
(define (raw v)
  (cond [(not (text? v)) v]
        [(zero? (text-start v)) (text-source v)]
        [else (substring (text-source v) (text-start v))]))
(define (scalar-count v) (- (string-length (text-source v)) (text-start v)))
(define (text-append a b) (wrap (string-append (raw a) (as-text b))))

(struct callable (min max name kind run [public #:mutable]))
(struct lazy-seq (step))
(struct interval (a b inclusive?) #:transparent)
(struct ordered (set? keys table)
  #:methods gen:equal+hash
  [(define (equal-proc a b rec)
     (and (eq? (ordered-set? a) (ordered-set? b))
          (rec (ordered-table a) (ordered-table b))))
   (define (hash-proc a rec) (rec (ordered-table a)))
   (define (hash2-proc a rec) (rec (ordered-table a)))])
(define empty-set (ordered #t empty-treelist (hash)))
(define empty-dict (ordered #f empty-treelist (hash)))
(define (nil? v) (eq? v 'nil))
(define (tag x)
  (cond [(nil? x) 'Nil] [(boolean? x) 'Boolean]
        [(exact-integer? x) 'Integer] [(flonum? x) 'Decimal]
        [(text? x) 'String] [(treelist? x) 'List]
        [(ordered? x) (if (ordered-set? x) 'Set 'Dictionary)]
        [(interval? x) (if (interval-b x) 'BoundedRange 'UnboundedRange)]
        [(lazy-seq? x) 'LazySequence] [(callable? x) 'Function]
        [else (error 'tag "invalid internal value ~s" x)]))
(define (truth v)
  (cond [(or (nil? v) (not v)) #f]
        [(number? v) (not (zero? v))]
        [(text? v) (positive? (scalar-count v))]
        [(treelist? v) (not (treelist-empty? v))]
        [(ordered? v) (positive? (hash-count (ordered-table v)))]
        [else #t]))
(define (type-name t [distinct? #f])
  (case t
    [(Nil) "nil"] [(Boolean) "a Boolean"] [(Integer) "an Integer"]
    [(Decimal) "a Decimal"] [(String) "a String"] [(List) "a List"]
    [(Set) "a Set"] [(Dictionary) "a Dictionary"]
    [(BoundedRange) (if distinct? "a bounded range" "a range")]
    [(UnboundedRange) (if distinct? "an open range" "a range")]
    [(LazySequence Lazy) "a lazy sequence"] [(Function) "a function"]
    [(Number) "a number"] [(Sequence) "a sequence"] [(Range) "a range"]
    [(Iterable) "a collection or sequence"]))
(define (describe v) (type-name (tag v)))
(define (accepts? t x)
  (case t
    [(Value) #t] [(Number) (number? x)] [(Range) (interval? x)]
    [(Lazy) (lazy-seq? x)] [(Iterable) (iterable? x)]
    [(Sequence) (and (iterable? x) (not (eq? (tag x) 'Dictionary)))]
    [else (eq? t (tag x))]))
(define (iterable? v)
  (or (text? v) (ordered? v) (treelist? v) (lazy-seq? v) (interval? v)))

;; This table is used only to phrase a Type error after the Santa code fails.
(define-runtime-path arguments "../../../../../stdlib/arguments.txt")
(define signatures
  (append (map string-split (file->lines arguments)) '(("puts" "..Value") ("read" "String"))))
(define (needs group)
  (define names (map type-name group))
  (string-join (cons (car names) (map (lambda (s) (regexp-replace #rx"^an? " s "")) (cdr names)))
               ", " #:before-last " or "))
(struct responsibility (name args site))
;; Use lightweight, dynamically scoped continuation marks for these
;; per-call fields. Non-local exits unwind them with the callback.
(define blame-key (make-continuation-mark-key))
(define request-key (make-continuation-mark-key))
(define (blame) (continuation-mark-set-first #f blame-key))
(define (request) (continuation-mark-set-first #f request-key))
(define-syntax-rule (with-origin b p e)
  (let ([owner b] [site p])
    (with-continuation-mark blame-key owner
      (with-continuation-mark request-key site e))))
(define (library-site? p) (eq? (pos-file p) 'library))
(define (origin p) (if (and (library-site? p) (blame)) (responsibility-site (blame)) p))
(define (caller p) (if (library-site? p) (or (request) (origin p)) p))
(define (library-error b code)
  (match-define (responsibility name args p) b)
  (define (msg fmt . xs) (apply format (string-append "`~a` " fmt ".") name xs))
  (case code
    [(Type)
     (define spec (assoc name signatures))
     (or (and spec
              (let loop ([types (cdr spec)] [args args])
                (and (pair? args) (pair? types)
                     (let* ([rest? (string-prefix? (car types) "..")]
                            [tags (map string->symbol (string-split (string-trim (car types) "." #:repeat? #t) "|"))])
                       (if (ormap (lambda (t) (accepts? t (car args))) tags)
                           (loop (if rest? types (cdr types)) (cdr args))
                           (msg "needs ~a, but got ~a" (needs tags) (describe (car args))))))))
         (msg "got a value of the wrong type"))]
    [(Pattern) (msg "got a value of the wrong shape")]
    [(Domain) (msg "got a value out of range")]
    [(Empty) (msg "needs at least one item")]
    [(Regex) (msg "got an invalid pattern")]
    [else #f]))
(define name-key (make-continuation-mark-key))
(define frames-key (make-continuation-mark-key))
(define depth-key (make-continuation-mark-key))
(define (current-name) (continuation-mark-set-first #f name-key "<top-level>"))
(define (frames) (continuation-mark-set-first #f frames-key '()))
(define (depth) (continuation-mark-set-first #f depth-key 0))
(define (fault code p msg)
  (raise (problem code msg p (cons (cons (current-name) p) (frames)))))
(define (fail code p [msg #f] . args)
  (fault code (origin p)
         (or (and (library-site? p) (blame) (library-error (blame) code))
             (and msg (apply format msg args))
             (case code
               [(Numeric) "This number is out of range."]
               [(ZeroDivision) "Cannot divide by zero."]
               [(Resource) "The program exceeded a storage or call depth limit."]
               [else (error 'fail "missing diagnostic ~a" code)]))))
(define (check-key v p)
  (cond [(treelist? v) (for ([x (in-treelist v)]) (check-key x p))]
        [(memq (tag v) '(Dictionary Function LazySequence BoundedRange UnboundedRange))
         (fail 'Hash p "Cannot use ~a as a key or a Set member." (describe v))])
  v)
(define (insert m k [v #t])
  (define h (ordered-table m))
  (ordered (ordered-set? m)
           (if (hash-has-key? h k) (ordered-keys m) (treelist-add (ordered-keys m) k))
           (hash-set h k v)))
(define (without m remove?)
  (for/fold ([out (if (ordered-set? m) empty-set empty-dict)])
            ([k (in-treelist (ordered-keys m))] #:unless (remove? k))
    (insert out k (hash-ref (ordered-table m) k))))
(define (entry m k) (if (ordered-set? m) k (treelist k (hash-ref (ordered-table m) k))))

(define (decimal x)
  (define f (exact->inexact x))
  (cond [(zero? f) "0.0"] [(negative? f) (string-append "-" (decimal (- f)))]
        [else
         (match (regexp-match #px"^([0-9]+)(?:\\.([0-9]+))?e([+-]?[0-9]+)$" (number->string f))
           [#f (number->string f)]
           [(list _ int frac exp)
            (define digits (string-trim (string-append int (or frac "")) "0" #:left? #f #:repeat? #t))
            (define n (+ (string-length int) (string->number exp)))
            (cond [(<= n 0) (string-append "0." (make-string (- n) #\0) digits)]
                  [(>= n (string-length digits))
                   (string-append digits (make-string (- n (string-length digits)) #\0) ".0")]
                  [else (string-append (substring digits 0 n) "." (substring digits n))])])]))
(define (escaped s [json? #f])
  (define out (open-output-string))
  (write-char #\" out)
  (for ([c (in-string s)])
    (case c
      [(#\" #\\ #\newline #\return #\tab #\backspace #\page)
       (write-char #\\ out)
       (write-char (for/first ([(a b) escapes] #:when (eq? c b)) a) out)]
      [else
       (define n (char->integer c))
       (if (and json? (or (< n 32) (= n 127)))
           (begin
             (write-string (if (< n 16) "\\u000" "\\u00") out)
             (write-string (number->string n 16) out))
           (write-char c out))]))
  (write-char #\" out)
  (get-output-string out))
(define (show x)
  ;; Append directly to one buffer even for a deeply nested collection.
  (define out (open-output-string))
  (define (put s) (write-string s out))
  (define (visit x)
    (cond
      [(nil? x) (put "nil")] [(boolean? x) (put (if x "true" "false"))]
      [(exact-integer? x) (put (number->string x))] [(flonum? x) (put (decimal x))]
      [(text? x) (put (escaped (raw x)))]
      [(treelist? x)
       (put "[")
       (for ([v (in-treelist x)] [i (in-naturals)])
         (unless (zero? i) (put ", "))
         (visit v))
       (put "]")]
      [(ordered? x)
       (define set? (ordered-set? x))
       (put (if set? "#[" "#{"))
       (for ([k (in-treelist (ordered-keys x))] [i (in-naturals)])
         (unless (zero? i) (put ", "))
         (visit k)
         (unless set? (put ": ") (visit (hash-ref (ordered-table x) k))))
       (put (if set? "]" "}"))]
      [(interval? x)
       (visit (interval-a x)) (put (if (interval-inclusive? x) "..=" ".."))
       (when (interval-b x) (visit (interval-b x)))]
      [(lazy-seq? x) (put "<LazySequence>")] [(callable? x) (put "<Function>")]))
  (visit x)
  (get-output-string out))
(define (as-text x) (if (text? x) (raw x) (show x)))
(define (finite x p)
  (if (rational? x) (canonical-zero x) (fail 'Numeric p)))
(define (one-op op x p)
  (cond [(equal? op "!") (not (truth x))]
        [(number? x) (finite (- x) p)]
        [else (fail 'Type p "Cannot use `~a` on ~a." op (describe x))]))
(define (repeat-value x count p)
  (when (< count 0) (fail 'Domain p "`*` got a value out of range."))
  (define string? (text? x))
  (define n (if string? (scalar-count x) (treelist-length x)))
  (define empty (if string? (wrap "") empty-treelist))
  (define join (if string? text-append treelist-append))
  (define total (* count n))
  (cond
    [(zero? total) empty]
    [(or (not (fixnum? total)) (> total (if string? 16777216 2147483647))) (fail 'Resource p)]
    ;; Uniform treelists share subtrees at each level, including their leaves.
    [(and (not string?) (= n 1)) (make-treelist count (treelist-first x))]
    [else
     (let loop ([out empty] [v x] [left count])
       (if (= left 1)
           (join out v)
           (loop (if (odd? left) (join out v) out) (join v v) (quotient left 2))))]))
(define (binary-op op x y p)
  (define (bad)
    (if (eq? y 'absent)
        (fail 'Type p "Cannot use `~a` on ~a." op (describe x))
        (fail 'Type p "Cannot use `~a` on ~a and ~a." op (describe x) (describe y))))
  (cond
    [(equal? op "==") (equal? x y)] [(equal? op "!=") (not (equal? x y))]
    [(and (exact-integer? x) (exact-integer? y)
          (not (or (equal? op "..") (equal? op "..="))))
     (case op
       [("+") (+ x y)] [("-") (- x y)] [("*") (* x y)]
       [("<") (< x y)] [(">") (> x y)] [("<=") (<= x y)] [(">=") (>= x y)]
       [("/") (when (zero? y) (fail 'ZeroDivision p))
              (define-values (q r) (quotient/remainder x y))
              (if (or (zero? r) (eq? (negative? x) (negative? y))) q (sub1 q))]
       [("%") (when (zero? y) (fail 'ZeroDivision p)) (modulo x y)])]
    [(member op '("<" ">" "<=" ">="))
     (cond [(and (number? x) (number? y))
            ((case op [("<") <] [(">") >] [("<=") <=] [else >=]) x y)]
           [(and (text? x) (text? y))
            ((case op [("<") string<?] [(">") string>?] [("<=") string<=?] [else string>=?]) (raw x) (raw y))]
           [else (bad)])]
    [(member op '(".." "..="))
     (unless (and (exact-integer? x) (or (exact-integer? y) (eq? y 'absent))) (bad))
     (interval x (and (number? y) y) (equal? op "..="))]
    [(and (number? x) (number? y))
     (define ints? (and (exact? x) (exact? y)))
     (when (and (equal? op "%") (not ints?)) (bad))
     (when (and (member op '("/" "%")) (zero? y)) (fail 'ZeroDivision p))
     (define (promote v) (if ints? v (finite (exact->inexact v) p)))
     (define a (promote x))
     (define b (promote y))
     (finite (case op
               [("+") (+ a b)] [("-") (- a b)] [("*") (* a b)]
               [("/") (if ints? (floor (/ a b)) (/ a b))]
               [("%") (modulo a b)]) p)]
    [(and (equal? op "+") (text? x)) (text-append x y)]
    [(and (equal? op "+") (treelist? x) (treelist? y)) (treelist-append x y)]
    [(and (ordered? x) (ordered? y) (eq? (ordered-set? x) (ordered-set? y)))
     (cond [(equal? op "+")
            (for/fold ([m x]) ([k (in-treelist (ordered-keys y))])
              (insert m k (hash-ref (ordered-table y) k)))]
           [(and (equal? op "-") (ordered-set? x))
            (without x (lambda (k) (hash-has-key? (ordered-table y) k)))]
           [else (bad)])]
    [(and (equal? op "*") (or (text? x) (treelist? x)) (exact-integer? y))
     (repeat-value x y p)]
    [else (bad)]))
