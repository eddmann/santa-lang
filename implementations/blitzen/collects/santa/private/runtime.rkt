#lang racket/base
(require racket/list racket/match racket/string "values.rkt" "patterns.rkt")
(provide (all-defined-out) (all-from-out "values.rkt" "patterns.rkt"))

;; A snapshot is a write journal. Roll back the first write to each existing
;; location, including module and memo caches. Identities never need copying.
(define journal (make-parameter #f))
(define (store! box value)
  (define changes (journal))
  (when (and changes (not (hash-has-key? changes box)))
    (hash-set! changes box (unbox box)))
  (set-box! box value))
(define (branch thunk)
  (define changes (make-ephemeron-hasheq))
  (dynamic-wind void
                (lambda () (parameterize ([journal changes]) (thunk)))
                (lambda () (for ([(box v) (in-hash changes)]) (set-box! box v)))))

;; Visible bindings and forward references are distinct. A future ordinary
;; binding contributes a blocker, never a visible name.
(struct slot (value writable?))
(struct scope ([visible #:mutable] captured [future #:mutable]))
(define (new-scope) (scope (hasheq) '() #f))
(define (child env [same-body? #f])
  (scope (scope-visible env) (scope-captured env) (and same-body? (scope-future env))))
(define (install! env name location)
  (set-scope-visible! env (hash-set (scope-visible env) (identifier-key name) location)))
(define (define-value! env name v [mutable? #f])
  (install! env name (slot (box v) mutable?)))
(define (extend! env bindings [mutable? #f])
  (for ([entry (in-list bindings)]) (define-value! env (car entry) (cdr entry) mutable?)))
(define (declare! env pat mutable? v)
  (cond [(eq? 'bind (node-kind pat))
         (when (node-data pat) (define-value! env (node-data pat) v mutable?))]
        [else (extend! env (decompose pat v) mutable?)])
  v)
(define (reserve specs)
  (define out (make-vector (length specs)))
  (for/fold ([later (hasheq)]) ([spec (in-list (reverse specs))] [i (in-range (sub1 (length specs)) -1 -1)])
    (match-define (list names function? writable?) spec)
    (define location (and function? (slot (box 'uninitialized) writable?)))
    (vector-set! out i (cons location later))
    (for/fold ([h later]) ([name (in-list names)]) (hash-set h (identifier-key name) location)))
  out)
(define (before! env slots index)
  (define current (vector-ref slots index))
  (set-scope-future! env (cdr current))
  (car current))

(define standard (make-parameter #f))
(define native-libraries (make-parameter (hash)))
(define (declare-function! env name mutable? reserved memo? init)
  (define recursive?
    (or (not memo?) (eq? (hash-ref (scope-visible env) 'memoize #f)
                         (hash-ref (scope-visible (standard)) 'memoize #f))))
  (define location (if (and reserved recursive?) reserved (slot (box 'uninitialized) mutable?)))
  (define inside (child env #t))
  (when recursive? (install! inside name location))
  (define v (init inside (and recursive? name) env))
  (define result (if (eq? env (standard)) (hash-ref (native-libraries) name v) v))
  (set-box! (slot-value location) result)
  (install! env name location)
  result)

(define file-names (make-parameter (hash)))
(define (distance a b)
  (define n (string-length b))
  (define row (build-vector (add1 n) values))
  (for ([c (in-string a)] [i (in-naturals 1)])
    (define prev (vector-ref row 0))
    (vector-set! row 0 i)
    (for ([d (in-string b)] [j (in-naturals 1)])
      (define old (vector-ref row j))
      (vector-set! row j (min (add1 old) (add1 (vector-ref row (sub1 j))) (+ prev (if (char=? c d) 0 1))))
      (set! prev old)))
  (vector-ref row n))
(define (suggest name p)
  (define len (string-length name))
  (define max (cond [(< len 3) 0] [(< len 5) 1] [else 2]))
  (define best #f)
  (for ([s (in-list (append (hash-ref (file-names) (pos-file p) '()) (map car signatures)))]
        #:when (and (positive? max) (<= (abs (- len (string-length s))) max) (not (equal? s name))))
    (define d (distance name s))
    (when (<= d max) (set! best s) (set! max (sub1 d))))
  (if best (format " Did you mean `~a`?" best) ""))
(define (resolve env name p)
  (define cell
    (or (hash-ref (scope-visible env) name #f)
        (for/first ([h (in-list (scope-captured env))] #:when (hash-has-key? h name)) (hash-ref h name))))
  (unless cell (fail 'Name p "Unknown name `~a`.~a" name (suggest (symbol->string name) p)))
  (when (eq? (unbox (slot-value cell)) 'uninitialized) (fail 'Name p "`~a` has no value yet." name))
  cell)
(define (lookup env name p) (unbox (slot-value (resolve env name p))))
(define (writable env name p)
  (define cell (resolve env name p))
  (unless (slot-writable? cell)
    (fail 'Immutable p "Cannot change `~a`. Declare it with `let mut` to allow that." name))
  (slot-value cell))
(define (assign! box v) (store! box v) v)

;; A returned jump crosses the current prompt before resuming the target.
;; Ordinary function calls keep a separate prompt for early returns.
(struct jump (f args))
(struct guarded (next))
(struct remember (next cache key))
(define (deferred? v) (or (jump? v) (guarded? v) (remember? v)))
(define (remember! cache key result)
  (store! cache (hash-set (unbox cache) key result))
  result)
(struct partial (target stored))
(define return-point (make-continuation-prompt-tag 'return))
(define break-point (make-continuation-prompt-tag 'break))
(define (boundary thunk)
  ;; Bound continuation-mark searches even when the surrounding host has
  ;; no Santa frames (the common case for a top-level callback).
  (with-continuation-mark depth-key (depth)
    (with-continuation-mark frames-key (frames)
      (with-continuation-mark name-key (current-name)
        (with-origin (blame) (request) (run-boundary thunk))))))
(define (run-boundary thunk)
  (call-with-continuation-prompt
   (lambda ()
     (call-with-continuation-prompt thunk return-point
       (lambda (p v) (fail 'Control p "`return` has no function to leave."))))
   break-point (lambda (p v stack) (raise (problem 'Control "`break` has nothing to stop." p stack)))))
(define (leave p v) (abort-current-continuation return-point p v))
(define (stop p v)
  (abort-current-continuation break-point p v (cons (cons (current-name) p) (frames))))
(define (breakable thunk)
  (call-with-continuation-prompt thunk break-point (lambda (p v trace) v)))
(define (with-return thunk)
  (call-with-continuation-prompt thunk return-point (lambda (p v) v)))
(define (close-over env name params library? body)
  (define visible (scope-visible env))
  (define forward (if (scope-future env) (cons (scope-future env) (scope-captured env)) (scope-captured env)))
  (define rest? (and (pair? params) (eq? 'rest (node-kind (last params)))))
  (define direct? (exact-integer? params))
  (define n (if direct? params (- (length params) (if rest? 1 0))))
  (define (direct args) (body (scope visible forward #f) args))
  (define (run args)
    (define local (scope visible forward #f))
    (let loop ([ps params] [xs args])
      (cond [(null? ps) (body local)]
            [(eq? 'rest (node-kind (car ps)))
             (declare! local (node-data (car ps)) #f (list->treelist xs))
             (body local)]
            [else (declare! local (car ps) #f (car xs))
                  (loop (cdr ps) (cdr xs))])))
  (callable n (if rest? +inf.0 n) name (if library? 'internal 'user) (if direct? direct run) #f))
(define (run-chain f args user?)
  ;; Keep deferred memo writes in data, so a long chain of saturated calls
  ;; does not need an extra control frame per cache miss. An escaping break
  ;; abandons precisely the writes inside the corresponding delimiter.
  (define (commit pending value)
    (for ([item (in-list pending)]) (remember! (car item) (cdr item) value))
    value)
  (let loop ([result (jump f args)] [pending '()] [handler? #f])
    (cond
      [(jump? result)
       (define target (jump-f result))
       (define next
         (if user?
             (with-continuation-mark name-key (or (callable-name target) "<lambda>")
               ((callable-run target) (jump-args result)))
             ((callable-run target) (jump-args result))))
       (loop next pending handler?)]
      [(remember? result)
       (loop (remember-next result)
             (cons (cons (remember-cache result) (remember-key result)) pending) handler?)]
      [(guarded? result)
       (define (resume) (loop (guarded-next result) '() #t))
       ;; Adjacent tail-position breakable delimiters are equivalent to one.
       (if (and handler? (null? pending)) (resume) (commit pending (breakable resume)))]
      [else (commit pending result)])))
(define (run-user f args site)
  (when (>= (depth) 2048) (fail 'Resource site))
  (with-continuation-mark frames-key (cons (cons (current-name) site) (frames))
    (with-continuation-mark depth-key (add1 (depth))
      (with-origin #f #f (run-chain f args #t)))))
(define (arg-count n)
  (case n [(0) "no arguments"] [(1) "1 argument"] [else (format "~a arguments" n)]))
(define (arity-error f count p)
  (define name (or (callable-public f) (callable-name f)))
  (fault 'Arity (origin p)
         (format "~a takes ~a, but got ~a."
                 (if name (format "`~a`" name) "This function") (arg-count (callable-max f)) count)))
(define (fill stored actual)
  (cond [(null? stored) actual] [(null? actual) stored]
        [(eq? 'hole (car stored)) (cons (car actual) (fill (cdr stored) (cdr actual)))]
        [else (cons (car stored) (fill (cdr stored) actual))]))
(define (invoke f actual p [tail? #f] [direct #f])
  (unless (callable? f) (fail 'Type p "Cannot call ~a." (describe f)))
  (define count (length actual))
  (when (> count (callable-max f)) (arity-error f count p))
  (define missing (max 0 (- (callable-min f) count)))
  (define slots (if (zero? missing) actual (append actual (make-list missing 'hole))))
  (define holes (for/sum ([x (in-list slots)] #:when (eq? x 'hole)) 1))
  (define kind (callable-kind f))
  (define name (callable-public f))
  (define (dispatch)
    (case kind
      [(user) (if (and tail? (not (library-site? p))) (jump f slots)
                  (run-user f slots (caller p)))]
      [(internal) (if (and tail? (library-site? p)) (jump f slots) (run-chain f slots #f))]
      [(partial)
       (match-define (partial target saved) (callable-run f))
       (invoke target (fill saved slots) p tail?)]
      [else ((callable-run f) slots p tail?)]))
  (cond
    [(positive? holes)
     (callable holes (+ holes (- (callable-max f) (length slots))) (or name (callable-name f)) 'partial
               (if (and (eq? kind 'partial) (not name))
                   (let ([old (callable-run f)])
                     (partial (partial-target old) (fill (partial-stored old) slots)))
                   (partial f slots)) #f)]
    ;; A public function used as a callback owns its contract failures.
    ;; Cross the boundary before unwrapping a partial or composition. A
    ;; direct library call keeps the outer operation as the responsible one,
    ;; even if the program passed the same function as data.
    [(and (library-site? p) (blame) (not (and direct (equal? direct name)))
          (not (eq? kind 'user)) (memq f (responsibility-args (blame))))
     (define site (caller p))
     (with-continuation-mark blame-key #f (invoke f actual site))]
    [(and name (not (library-site? p)) (not (blame)))
     (with-origin (responsibility name slots p) p (dispatch))]
    [else (dispatch)]))
(define (composition f g p)
  (unless (and (callable? f) (callable? g))
    (fail 'Type p "Cannot use `>>` on ~a and ~a." (describe f) (describe g)))
  (callable (callable-min f) (callable-max f) #f 'composed
            (lambda (args site tail?) (invoke g (list (invoke f args site)) site tail?)) #f))

(define modules (make-parameter #f))
(define loaded (make-parameter #f))
(define (import-module name)
  (define cache (loaded))
  (hash-ref (unbox cache) name
            (lambda ()
              (define v (boundary (lambda () ((hash-ref (modules) name) (child (standard))))))
              (store! cache (hash-set (unbox cache) name v))
              v)))

(struct program (setup suites tests dependencies names))
(struct fixture (slow? setup suites))
(define (try-arms env subject arms)
  (define observations (make-hash))
  (let loop ([arms arms])
    (cond [(null? arms) 'nil]
          [else
           (match-define (list pattern guard body) (car arms))
           (define bindings (decompose pattern subject 'match observations))
           (define local (child env #t))
           (cond [(and bindings (begin (extend! local bindings) (or (not guard) (truth (guard local)))))
                  (body local)]
                 [else (loop (cdr arms))])])))
(define (spread-set m xs p)
  (spread-fold xs p m (lambda (m v) (insert m (check-key v p)))))
(define (spread-list xs p)
  (reverse (spread-fold xs p '() (lambda (out v) (cons v out)))))
