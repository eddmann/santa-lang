#lang racket/base
(require racket/string "runtime.rkt")
(provide collection-services stream)

;; Keep call, blame and control handling at the same boundaries as the
;; corresponding Santa definitions. The callback may itself be a partial.
(define site (pos 'library 1 1 ""))
(define (call f . args) (invoke f args site))
(define (lazy? xs) (or (interval? xs) (lazy-seq? xs)))
(define (dict? xs) (and (ordered? xs) (not (ordered-set? xs))))
(define (walk xs seed add)
  (if (dict? xs)
      (for/fold ([a seed]) ([k (in-treelist (ordered-keys xs))])
        (add a (hash-ref (ordered-table xs) k)))
      (spread-fold xs site seed add)))

;; Stepping a persistent stream must repeat the effects on each traversal.
;; The creator owns contract errors. The consumer supplies callback sites.
(define (stream seed next)
  (define creation (blame))
  (define (build state)
    (lazy-seq
     (lambda (p)
       (with-origin creation p
         (let ([pair (next state)]) (and pair (cons (car pair) (build (cdr pair)))))))))
  (build seed))

(define (push x xs)
  (cond [(treelist? xs) (treelist-add xs x)]
        [(text? xs) (text-append xs x)]
        [(dict? xs)
         (unless (and (treelist? x) (= 2 (treelist-length x))) (fail 'Pattern site))
         (insert xs (check-key (treelist-first x) site) (treelist-ref x 1))]
        [(ordered? xs) (insert xs (check-key x site))]
        [else (fail 'Type site)]))
(define (into out xs)
  (cond [(text? out) (join-items "" xs (raw out))]
        [(and (treelist? out) (treelist? xs)) (treelist-append out xs)]
        [(or (treelist? out) (ordered? out))
         (spread-fold xs site out (lambda (out x) (push x out)))]
        [else (fail 'Type site)]))
(define (join-items sep xs [prefix ""])
  (define out (open-output-string))
  (write-string prefix out)
  (spread-fold xs site #t
               (lambda (first? x)
                 (unless first? (write-string sep out))
                 (write-string (as-text x) out)
                 #f))
  (get-output-string out))

(define ((transform mode) f xs)
  ;; 'absent is internal. Neither nil nor false can signal a skipped item.
  (define (apply-one x)
    (define v (call f x))
    (case mode
      [(map) v]
      [(filter) (if (truth v) x 'absent)]
      [(filter_map) (if (nil? v) 'absent v)]
      [else (cond [(nil? v) 'absent]
                  [(and (treelist? v) (= 1 (treelist-length v))) (treelist-first v)]
                  [else (fail 'Pattern site)])]))
  (cond
    [(lazy? xs)
     (define (next rest)
       (define step (probe rest site))
       (and step
            (let ([y (apply-one (car step))])
              (if (eq? y 'absent) (next (cdr step)) (cons y (cdr step))))))
     (stream xs next)]
    [(dict? xs)
     (for/fold ([out empty-dict]) ([k (in-treelist (ordered-keys xs))])
       (define v (apply-one (hash-ref (ordered-table xs) k)))
       (if (eq? v 'absent) out (insert out k v)))]
    [else
     (walk xs (if (ordered? xs) empty-set empty-treelist)
           (lambda (out x)
             (define v (apply-one x))
             (if (eq? v 'absent) out (push v out))))]))

(define (flat-map f xs)
  (define (group x)
    (define v (call f x))
    (unless (or (treelist? v) (lazy? v)) (fail 'Type site))
    v)
  (define (next state)
    (define inner (probe (cdr state) site))
    (cond [inner (cons (car inner) (cons (car state) (cdr inner)))]
          [else
           (define outer (probe (car state) site))
           (and outer (next (cons (cdr outer) (group (car outer)))))]))
  (if (lazy? xs)
      (stream (cons xs empty-treelist) next)
      (walk xs empty-treelist (lambda (out x) (into out (group x))))))

(define (zip args p tail?)
  (for ([xs (in-list args)])
    (unless (accepts? 'Sequence xs) (fail 'Type site)))
  ;; Earlier columns of an incomplete row are still observed.
  (define (next tails)
    (let loop ([xs tails] [row empty-treelist] [rest '()])
      (cond [(null? xs) (cons row (reverse rest))]
            [else (define step (probe (car xs) site))
                  (and step (loop (cdr xs) (treelist-add row (car step)) (cons (cdr step) rest)))])))
  (define rows (stream args next))
  (if (ormap lazy? args) rows (into empty-treelist rows)))

(define (fold seed f xs)
  (breakable (lambda () (walk xs seed (lambda (a x) (call f a x))))))
(define (each f xs)
  (breakable (lambda () (walk xs 'nil (lambda (_ x) (call f x)))))
  'nil)
(define (reduce f xs)
  (breakable
   (lambda ()
     (define v (walk xs 'absent (lambda (a x) (if (eq? a 'absent) x (call f a x)))))
     (if (eq? v 'absent) (fail 'Empty site) v))))
(define (count-items f xs)
  (walk xs 0 (lambda (n x) (if (truth (call f x)) (add1 n) n))))
(define ((search mode) f xs)
  (let/ec done
    (walk xs 'nil
          (lambda (_ x)
            (define v (call f x))
            (case mode
              [(find) (when (truth v) (done x))]
              [(find_map) (unless (nil? v) (done v))]
              [(any?) (when (truth v) (done #t))]
              [(all?) (unless (truth v) (done #f))])))
    (case mode [(any?) #f] [(all?) #t] [else 'nil])))
(define (includes? xs x)
  (cond
    [(ordered? xs) (hash-has-key? (ordered-table xs) (check-key x site))]
    [(text? xs) (unless (text? x) (fail 'Type site))
                (string-contains? (raw xs) (raw x))]
    [(interval? xs)
     (and (exact-integer? x)
          (let ([a (interval-a xs)] [b (interval-b xs)])
            (cond [(not b) (>= x a)]
                  [(> a b) (and (<= x a) ((if (interval-inclusive? xs) >= >) x b))]
                  [else (and (>= x a) ((if (interval-inclusive? xs) <= <) x b))])))]
    [else (let/ec done
            (walk xs #f (lambda (_ v) (and (equal? v x) (done #t)))))]))

;; A later Decimal selects floating arithmetic from the very first item.
;; Track both sums until then. Report overflow only after validation and
;; all pulls have succeeded, including for a sequence with an early Break.
(define (sum xs)
  (when (text? xs) (fail 'Type site))
  (define decimal 0.0)
  (define integer
    (walk xs 0
          (lambda (n x)
            (unless (number? x) (fail 'Type site))
            (set! decimal (+ decimal (exact->inexact x)))
            (and n (exact-integer? x) (+ n x)))))
  (or integer (finite decimal site)))

(define (limit n xs)
  (when (< n 0) (fail 'Domain site))
  (stream (cons n xs)
          (lambda (state)
            (and (positive? (car state))
                 (let ([step (probe (cdr state) site)])
                   (and step (cons (car step) (cons (sub1 (car state)) (cdr step)))))))))
(define (take-items n xs)
  (when (< n 0) (fail 'Domain site))
  (cond [(text? xs) (subscript xs (interval 0 n #f) site)]
        [(treelist? xs) (treelist-take xs (min n (treelist-length xs)))]
        [else (let loop ([rest xs] [left n] [out empty-treelist])
                (define s (and (positive? left) (probe rest site)))
                (if s (loop (cdr s) (sub1 left) (treelist-add out (car s))) out))]))

(define (collection-services service)
  (list
   (service "push" '(Value Value) push)
   (service "into" '(Value Iterable) into)
   (service "join" '(String Sequence) join-items)
   (service "keys" '(Dictionary) ordered-keys)
   (service "values" '(Iterable)
            (lambda (xs) (if (dict? xs) (walk xs empty-treelist treelist-add) xs)))
   (service "map" '(Function Iterable) (transform 'map))
   (service "filter" '(Function Iterable) (transform 'filter))
   (service "filter_map" '(Function Iterable) (transform 'filter_map))
   (service "transform" '(Function Iterable) (transform 'transform))
   (service "flat_map" '(Function Iterable) flat-map)
   (callable 1 +inf.0 "zip" 'service zip "zip")
   (service "fold" '(Value Function Iterable) fold)
   (service "each" '(Function Iterable) each)
   (service "reduce" '(Function Iterable) reduce)
   (service "count" '(Function Iterable) count-items)
   (service "find" '(Function Iterable) (search 'find))
   (service "find_map" '(Function Iterable) (search 'find_map))
   (service "any?" '(Function Iterable) (search 'any?))
   (service "all?" '(Function Iterable) (search 'all?))
   (service "includes?" '(Iterable Value) includes?)
   (service "excludes?" '(Iterable Value) (lambda (xs x) (not (includes? xs x))))
   (service "sum" '(Iterable) sum)
   (service "limit" '(Integer Iterable) limit)
   (service "take" '(Integer Sequence) take-items)))
