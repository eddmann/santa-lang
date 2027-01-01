#lang racket/base
(require racket/match racket/list "values.rkt" "unicode.rkt")
(provide decompose probe subscript spread-fold range-size)

(define (range-size r)
  (and (interval-b r) (+ (abs (- (interval-b r) (interval-a r))) (if (interval-inclusive? r) 1 0))))
(define (direction r) (if (and (interval-b r) (> (interval-a r) (interval-b r))) -1 1))
;; #f is End. Every actual item (even #f) is inside a pair.
(define (probe xs p)
  (cond
    [(treelist? xs) (and (not (treelist-empty? xs)) (cons (treelist-first xs) (treelist-rest xs)))]
    [(text? xs)
     (define s (text-source xs))
     (define start (text-start xs))
     (and (< start (string-length s))
          (let ([i (next-unit s start)]) (cons (wrap (substring s start i)) (text s i))))]
    [(interval? xs)
     (define n (range-size xs))
     (define x (interval-a xs))
     (define b (interval-b xs))
     (and (not (eqv? n 0))
          (cons x (if (eqv? n 1) (interval b b #f)
                      (interval (+ x (direction xs)) b (interval-inclusive? xs)))))]
    [(ordered? xs)
     (define keys (ordered-keys xs))
     (and (not (treelist-empty? keys))
          (let ([k (treelist-first keys)])
            (cons (entry xs k) (ordered (ordered-set? xs) (treelist-rest keys)
                                        (hash-remove (ordered-table xs) k)))))]
    [(lazy-seq? xs) ((lazy-seq-step xs) (caller p))]
    [else (fail 'Type p "Cannot spread ~a." (describe xs))]))
(define (spread-fold xs p state add)
  (cond [(text? xs) (for/fold ([a state]) ([x (in-list (units (raw xs)))]) (add a (wrap x)))]
        [(treelist? xs) (for/fold ([a state]) ([x (in-treelist xs)]) (add a x))]
        [(ordered? xs) (for/fold ([a state]) ([k (in-treelist (ordered-keys xs))]) (add a (entry xs k)))]
        [else (let loop ([rest xs] [a state])
                (define step (probe rest p))
                (if step (loop (cdr step) (add a (car step))) a))]))
(define (normalized i n) (if (< i 0) (+ n i) i))
(define (slice-bounds k n)
  (define (clip i) (min n (max 0 i)))
  (define lo (clip (normalized (interval-a k) n)))
  (define hi (if (interval-b k)
                 (clip (+ (normalized (interval-b k) n) (if (interval-inclusive? k) 1 0))) n))
  (values lo (max hi lo)))
(define (subscript xs k p)
  (define (bad) (fail 'Type p "Cannot look up ~a in ~a." (describe k) (describe xs)))
  (cond
    [(ordered? xs)
     (define h (ordered-table xs))
     (check-key k p)
     (if (ordered-set? xs) (if (hash-has-key? h k) k 'nil) (hash-ref h k 'nil))]
    [(and (text? xs) (or (and (exact-integer? k) (<= 0 k 4))
                          (and (interval? k) (not (interval-b k)) (<= 0 (interval-a k) 4))))
     (define s (text-source xs))
     (define n (string-length s))
     (let loop ([i (text-start xs)] [left (if (interval? k) (interval-a k) k)])
       (cond [(or (= i n) (zero? left))
              (cond [(interval? k) (text s i)] [(= i n) 'nil]
                    [else (wrap (substring s i (next-unit s i)))])]
             [else (loop (next-unit s i) (sub1 left))]))]
    [(text? xs)
     (define s (text-source xs))
     (define-values (n offset) (unit-index s (text-start xs)))
     (cond [(interval? k)
            (define-values (lo hi) (slice-bounds k n))
            (if (= hi n) (text s (offset lo)) (wrap (substring s (offset lo) (offset hi))))]
           [(exact-integer? k)
            (define i (normalized k n))
            (if (< -1 i n) (wrap (substring s (offset i) (offset (add1 i)))) 'nil)]
           [else (bad)])]
    [(treelist? xs)
     (define n (treelist-length xs))
     (cond [(interval? k)
            (define-values (lo hi) (slice-bounds k n))
            (treelist-sublist xs lo hi)]
           [(exact-integer? k)
            (define i (normalized k n))
            (if (< -1 i n) (treelist-ref xs i) 'nil)]
           [else (bad)])]
    [(not (exact-integer? k)) (bad)]
    [(and (interval? xs) (or (interval-b xs) (>= k 0)))
     (define n (range-size xs))
     (define i (normalized k n))
     (if (or (< i 0) (and n (>= i n))) 'nil (+ (interval-a xs) (* (direction xs) i)))]
    [(or (interval? xs) (lazy-seq? xs))
     (if (negative? k)
         (subscript (spread-fold xs p empty-treelist treelist-add) k p)
         (let loop ([rest xs] [i k])
           (define step (probe rest p))
           (cond [(not step) 'nil] [(zero? i) (car step)] [else (loop (cdr step) (sub1 i))])))]
    [else (bad)]))

;; An observation is private to one match path. Captured tails retain
;; immutable copies of the observed prefix and the unforced continuation.
(struct cursor ([seen #:mutable] [remaining #:mutable]))
(define (replay seen i rest)
  (lazy-seq (lambda (p)
              (cond [(< i (treelist-length seen))
                     (cons (treelist-ref seen i) (replay seen (add1 i) rest))]
                    [rest (probe rest p)] [else #f]))))

(define (decompose pat value [mode 'must] [observations #f])
  (define match? (eq? mode 'match))
  (define bindings '())
  (let/ec mismatch
    (define (walk pat v path)
      (match-define (node kind p data) pat)
      (define (reject [code 'Pattern] [expected #f])
        (when (eq? mode 'must)
          (define ranges? (and (memq expected '(BoundedRange UnboundedRange)) (interval? v)))
          (fail code p "Expected ~a, but got ~a." (type-name expected ranges?) (type-name (tag v) ranges?)))
        (mismatch #f))
      (case kind
        [(bind) (when data (set! bindings (cons (cons data v) bindings)))]
        [(tag) (unless (eq? (tag v) (car data)) (reject 'Type (car data)))
               (walk (cadr data) v path)]
        [(literal) (unless (equal? (wrap data) v) (reject))]
        [(interval)
         (match-define (list a b closed?) data)
         (unless (and (exact-integer? v)
                      (cond [(not b) (>= v a)]
                            [(< b a) (and (<= b v a) (or closed? (> v b)))]
                            [else (and (<= a v b) (or closed? (< v b)))]))
           (reject))]
        [(fields)
         (unless (eq? 'Dictionary (tag v)) (reject 'Pattern 'Dictionary))
         (define h (ordered-table v))
         (define keys (make-hash))
         (for ([field (in-list data)])
           (match field
             [(node 'rest _ r)
              (when (node-data r)
                (walk r (without v (lambda (k) (hash-has-key? keys k))) path))]
             [(node 'field _ (list key-text sub))
              (define key (wrap key-text))
              (hash-set! keys key #t)
              (when (and match? (not (hash-has-key? h key))) (reject))
              (walk sub (hash-ref h key 'nil) (cons key path))]))]
        [(positions)
         (unless (or (treelist? v) (interval? v) (lazy-seq? v)) (reject 'Pattern 'List))
         (define-values (prefix after) (splitf-at data (lambda (e) (not (eq? 'rest (node-kind e))))))
         (define rest (and (pair? after) (node-data (car after))))
         (define suffix (if rest (cdr after) '()))
         (define a (length prefix))
         (define b (length suffix))
         (when (and match? (treelist? v) (not ((if rest >= =) (treelist-length v) (+ a b)))) (reject))
         (define memo (and match? (lazy-seq? v)
                           (hash-ref! observations path (lambda () (cursor empty-treelist v)))))
         (define remaining v)
         (define count 0)
         (define (read-one)
           (define pair
             (cond
               [(and memo (< count (treelist-length (cursor-seen memo))))
                (cons (treelist-ref (cursor-seen memo) count) #f)]
               [memo
                (define xs (cursor-remaining memo))
                (define step (and xs (probe xs p)))
                (set-cursor-remaining! memo (and step (cdr step)))
                (when step (set-cursor-seen! memo (treelist-add (cursor-seen memo) (car step))))
                step]
               [remaining
                (define step (probe remaining p))
                (when step (set! remaining (cdr step)))
                (when (and (not step) (lazy-seq? remaining)) (set! remaining #f))
                step]
               [else #f]))
           (when pair (set! count (add1 count)))
           pair)
         (for ([sub (in-list prefix)] [i (in-naturals)])
           (define pair (read-one))
           (when (and match? (not pair)) (reject))
           (walk sub (if pair (car pair) 'nil) (cons i path)))
         (cond
           [(not rest) (when (and match? (read-one)) (reject))]
           [(null? suffix)
            (when (node-data rest)
              (walk rest (cond [memo (replay (cursor-seen memo) count (cursor-remaining memo))]
                               [remaining remaining] [else (replay empty-treelist 0 #f)]) path))]
           [else
            (define middle
              (let loop ([out empty-treelist])
                (define step (read-one))
                (if step (loop (treelist-add out (car step))) out)))
            (define start (- (treelist-length middle) b))
            (when (and match? (< start 0)) (reject))
            (walk rest (treelist-take middle (max 0 start)) path)
            (for ([sub (in-list suffix)] [j (in-naturals)])
              (define i (+ start j))
              (walk sub (if (negative? i) 'nil (treelist-ref middle i)) (cons (+ a i) path)))])]))
    (walk pat value '())
    bindings))
