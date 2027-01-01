#lang racket/base
(require racket/list racket/string "unicode.rkt")
(provide search)

;; Continuation-passing matchers return #f to try the next alternative. Each
;; path has its own immutable captures, including during greedy backtracking.
(define (search pattern input all? invalid)
  (define n (string-length input))
  (define m (string-length pattern))
  (define i 0)
  (define captures 0)
  (define metacharacters (string->list "\\.^$|?*+()[]{}"))
  (define (peek [offset 0]) (and (< (+ i offset) m) (string-ref pattern (+ i offset))))
  (define (take-char) (begin0 (or (peek) (invalid)) (set! i (add1 i))))
  (define (accept c) (and (eqv? c (peek)) (take-char)))
  (define (expect c) (unless (accept c) (invalid)))
  (define (digits)
    (define start i)
    (let loop () (when (and (peek) (char<=? #\0 (peek) #\9)) (take-char) (loop)))
    (and (< start i) (string->number (substring pattern start i))))
  (define (negate f) (lambda (c) (not (f c))))
  (define (escape)
    (define c (take-char))
    (case c
      [(#\d) digit?] [(#\D) (negate digit?)]
      [(#\s) whitespace?] [(#\S) (negate whitespace?)]
      [(#\w) word?] [(#\W) (negate word?)]
      [(#\n) #\newline] [(#\r) #\return] [(#\t) #\tab] [(#\f) #\page]
      [else (if (or (memv c metacharacters) (memv c '(#\- #\/))) c (invalid))]))
  (define (predicate v) (if (procedure? v) v (lambda (c) (char=? c v))))
  (define (class-item) (if (accept #\\) (escape) (take-char)))
  (define (class)
    (define complement? (accept #\^))
    (let loop ([items '()])
      (cond
        [(accept #\])
         (when (null? items) (invalid))
         (define (member? c) (ormap (lambda (f) (f c)) items))
         (if complement? (negate member?) member?)]
        [else
         (when (and (pair? items) (eqv? (peek) #\-) (not (eqv? (peek 1) #\]))) (invalid))
         (define a (class-item))
         (cond [(and (eqv? (peek) #\-) (not (eqv? (peek 1) #\])))
                (take-char)
                (define b (class-item))
                (unless (and (char? a) (char? b) (char<=? a b)) (invalid))
                (loop (cons (lambda (c) (char<=? a c b)) items))]
               [else (loop (cons (predicate a) items))])])))
  (define (consume pred)
    (lambda (j groups k) (and (< j n) (pred (string-ref input j)) (k (add1 j) groups))))
  (define (test pred) (lambda (j groups k) (and (pred j) (k j groups))))
  (define (boundary? j)
    (define (is-word i) (and (< -1 i n) (word? (string-ref input i))))
    (not (eq? (is-word (sub1 j)) (is-word j))))
  (define (group)
    (define key
      (cond [(accept #\?) (expect #\:) #f]
            [else (set! captures (add1 captures)) captures]))
    (define inside (alternatives))
    (expect #\))
    (if key
        (lambda (j groups k)
          (inside j groups (lambda (end h) (k end (hash-set h key (substring input j end))))))
        inside))
  (define (repeat atom first last lo hi reluctant?)
    (define (reset h)
      (for/fold ([h h]) ([key (in-range first (add1 last))]) (hash-remove h key)))
    (lambda (j groups k)
      (let loop ([at j] [h groups] [count 0])
        (define (done) (and (>= count lo) (k at h)))
        (define (more)
          (and (< count hi)
               (atom at (reset h)
                     (lambda (end updated)
                       (if (and (= end at) (>= (add1 count) lo))
                           (k end updated)
                           (loop end updated (add1 count)))))))
        (if reluctant? (or (done) (more)) (or (more) (done))))))
  (define (piece)
    (define first (add1 captures))
    (define assertion? #f)
    (define (assert pred) (set! assertion? #t) (test pred))
    (define atom
      (cond [(accept #\^) (assert zero?)] [(accept #\$) (assert (lambda (j) (= n j)))]
            [(accept #\.) (consume (lambda (c) (not (char=? c #\newline))))]
            [(accept #\[) (consume (class))]
            [(accept #\() (group)]
            [(accept #\\)
             (cond [(accept #\b) (assert boundary?)] [(accept #\B) (assert (negate boundary?))]
                   [else (consume (predicate (escape)))])]
            [(memv (peek) metacharacters) (invalid)]
            [else (consume (predicate (take-char)))]))
    (define-values (lo hi)
      (cond [(accept #\?) (values 0 1)]
            [(accept #\*) (values 0 +inf.0)]
            [(accept #\+) (values 1 +inf.0)]
            [(accept #\{)
             (define lower (or (digits) (invalid)))
             (define upper (if (accept #\,) (or (digits) +inf.0) lower))
             (expect #\}) (values lower upper)]
            [else (values #f #f)]))
    (cond [(not lo) atom]
          [(or assertion? (> lo hi)) (invalid)]
          [else (repeat atom first captures lo hi (accept #\?))]))
  (define (sequence)
    (define atoms (let loop () (if (memv (peek) '(#f #\| #\))) '() (cons (piece) (loop)))))
    (lambda (j h k)
      (let loop ([remaining atoms] [j j] [h h])
        (cond [(null? remaining) (k j h)]
              [else ((car remaining) j h (lambda (end next) (loop (cdr remaining) end next)))]))))
  (define (alternatives)
    (define options (let loop () (cons (sequence) (if (accept #\|) (loop) '()))))
    (lambda (j h k) (for/or ([choice (in-list options)]) (choice j h k))))
  (define matcher (alternatives))
  (when (peek) (invalid))
  (let loop ([start 0] [out '()])
    (cond [(> start n) (reverse out)]
          [(matcher start (hasheqv) cons) =>
           (lambda (match)
             (define end (car match))
             (define text (substring input start end))
             (cond [all? (loop (if (= start end) (add1 end) end) (cons text out))]
                   [(zero? captures) (list text)]
                   [else (for/list ([id (in-range 1 (add1 captures))]) (hash-ref (cdr match) id 'nil))]))]
          [else (loop (add1 start) out)])))
