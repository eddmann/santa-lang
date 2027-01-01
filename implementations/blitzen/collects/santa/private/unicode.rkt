#lang racket/base
(require (for-syntax racket/base racket/path compiler/cm-accomplice))
(provide unit-index units next-unit unicode-upper unicode-lower digit? word? whitespace?)

;; Load the pinned data once at build time, just like the Santa library.
(define-syntax (tables stx)
  (define path (build-path (path-only (syntax-source stx)) "unicode.rktd"))
  (register-external-file path)
  (call-with-input-file path
    (lambda (in) (datum->syntax stx `(values (make-hasheq ',(read in)) ',(read in) ',(read in))))))
(define-values (properties lower upper) (tables))

;; Each vector alternates inclusive starts and exclusive ends.
(define (has? c prop)
  (define v (hash-ref properties prop))
  (define n (char->integer c))
  (let loop ([l 0] [r (vector-length v)])
    (cond [(= l r) (odd? l)]
          [else
           (define i (quotient (+ l r) 2))
           (if (< n (vector-ref v i)) (loop l i) (loop (add1 i) r))])))
(define (digit? c) (has? c 'Nd))
(define (whitespace? c) (has? c 'White_Space))
(define (word? c)
  (for/or ([p '(Alphabetic Mn Mc Me Nd Pc Join_Control)]) (has? c p)))

(define (convert s table)
  (define (cased? i delta)
    (and (< -1 i (string-length s))
         (let ([c (string-ref s i)])
           (if (has? c 'Case_Ignorable) (cased? (+ i delta) delta) (has? c 'Cased)))))
  (define out (open-output-string))
  (for ([(c i) (in-indexed (in-string s))])
    (cond [(and (eq? table lower) (char=? c #\Σ)
                (cased? (sub1 i) -1) (not (cased? (add1 i) 1))) (write-char #\ς out)]
          [(hash-ref table (char->integer c) #f) =>
           (lambda (codes) (for ([n (in-list codes)]) (write-char (integer->char n) out)))]
          [else (write-char c out)]))
  (get-output-string out))
(define (unicode-upper s) (convert s upper))
(define (unicode-lower s) (convert s lower))

(define (gcb c)
  (cond [(char<=? #\space c #\~) 'Other]
        [else (or (for/first ([p '(CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT)]
                              #:when (has? c p)) p)
                  'Other)]))

;; UAX #29 GB3–GB999. The backward tests only inspect the current cluster.
(define (next-unit s [start 0])
  (define n (string-length s))
  (define (indic? i linker?)
    (and (>= i start)
         (let ([c (string-ref s i)])
           (cond [(has? c 'InCB_Linker) (indic? (sub1 i) #t)]
                 [(has? c 'InCB_Extend) (indic? (sub1 i) linker?)]
                 [else (and linker? (has? c 'InCB_Consonant))]))))
  (define (emoji? i)
    (and (>= i start)
         (let ([c (string-ref s i)])
           (if (has? c 'Extend) (emoji? (sub1 i)) (has? c 'Extended_Pictographic)))))
  (let loop ([i (add1 start)] [a (gcb (string-ref s start))])
    (cond
      [(= i n) i]
      [else
       (define c (string-ref s i))
       (define b (gcb c))
       (cond
         [(and (eq? a 'CR) (eq? b 'LF)) (add1 i)]
         [(or (memq a '(CR LF Control)) (memq b '(CR LF Control))) i]
         [(or (and (eq? a 'L) (memq b '(L V LV LVT)))
              (and (memq a '(LV V)) (memq b '(V T)))
              (and (memq a '(LVT T)) (eq? b 'T))
              (memq b '(Extend ZWJ SpacingMark)) (eq? a 'Prepend)
              (and (has? c 'InCB_Consonant) (indic? (sub1 i) #f))
              (and (eq? a 'ZWJ) (has? c 'Extended_Pictographic) (emoji? (- i 2)))
              (and (eq? a 'Regional_Indicator) (eq? b a)
                   (or (= i (add1 start)) (not (has? (string-ref s (- i 2)) 'Regional_Indicator)))))
          (loop (add1 i) b)]
         [else i])])))
(define (units s)
  (let loop ([i 0])
    (cond [(= i (string-length s)) '()]
          [else (define j (next-unit s i))
                (cons (substring s i j) (loop j))])))

;; Share an index between slices of the same backing string. The index
;; contains only offsets, so it cannot keep an otherwise dead source alive.
(define offsets (make-weak-hasheq))
(define (unit-index s start)
  (define n (string-length s))
  (define (build)
    (and (regexp-match? #rx"[^\x00-\x0c\x0e-\x7f]" s)
         (let ([v (make-vector (add1 n))])
           (let loop ([i 0] [j 0])
             (vector-set! v j i)
             (if (= i n) (cons j v) (loop (next-unit s i) (add1 j)))))))
  (define idx (hash-ref! offsets s build))
  (cond
    [idx
     (define v (cdr idx))
     (define first
       (if (zero? start) 0
           (let loop ([lo 0] [hi (car idx)])
             (define mid (quotient (+ lo hi) 2))
             (cond [(= lo hi) lo]
                   [(< (vector-ref v mid) start) (loop (add1 mid) hi)]
                   [else (loop lo mid)]))))
     (values (- (car idx) first) (lambda (i) (vector-ref v (+ first i))))]
    [else (values (- n start) (lambda (i) (+ start i)))]))
