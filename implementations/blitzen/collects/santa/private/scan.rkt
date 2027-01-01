#lang racket/base
(require racket/list racket/string racket/match)
(provide (all-defined-out))

;; Kept in the emitted code, including for modules linked by the reader.
(struct pos (file line column text) #:prefab)
(struct tok (kind value site newline?) #:transparent)
(struct node (kind site data) #:prefab)
(struct problem (code message site stack) #:transparent)
(define (static-error code site message . args)
  (raise (problem code (apply format message args) site '())))
(define (unexpected p)
  (if (equal? "" (pos-text p))
      (static-error 'Syntax p "The program ends too early.")
      (static-error 'Syntax p "Did not expect `~a` here." (pos-text p))))

(define (split-lines s) (regexp-split #rx"\r\n?|\n" s))
(define (decode bs file)
  (define cv (bytes-open-converter "UTF-8" "UTF-8"))
  (define-values (out count status) (bytes-convert cv bs))
  (bytes-close-converter cv)
  (define raw (bytes->string/utf-8 out))
  (define s (if (string-prefix? raw "\uFEFF") (substring raw 1) raw))
  (unless (eq? status 'complete)
    (define lines (split-lines s))
    (static-error 'Syntax (pos file (length lines) (add1 (string-length (last lines))) "")
                  "The program is not valid UTF-8."))
  s)

;; Racket distinguishes binary64 signed zeros in structural equality and
;; hashing. Santa has just one Decimal zero, including in quoted patterns.
(define (canonical-zero x) (if (eqv? x -0.0) 0.0 x))

(define keywords '("let" "mut" "if" "else" "match" "return" "break" "true" "false" "nil" "import"))
(define operators '("+" "-" "*" "/" "%" "==" "!=" "<" "<=" ">" ">="))
(define punctuation
  (append '("..=" ".." "??" "||" "&&" "|>" ">>" "#[" "#{" "(" ")" "[" "]" "{" "}"
            "@" ":" ";" "," "`" "|" "!" "=" "_") operators))
(define punctuation-rx
  (pregexp (string-append "^(?:" (string-join (map regexp-quote (sort punctuation > #:key string-length)) "|") ")")))
(define escapes
  (hash #\" #\" #\\ #\\ #\n #\newline #\r #\return #\t #\tab #\b #\backspace #\f #\page))
(define (scan s file)
  (define n (string-length s))
  (define i 0)
  (define line 1)
  (define col 1)
  (define newline? #f)
  (define tokens '())
  (define (match-at rx)
    (define m (regexp-match-positions rx s i))
    (and m (cdar m)))
  (define (site [len 1])
    (pos file line col (substring s i (min n (+ i len)))))
  (define (advance! end) (set! col (+ col (- end i))) (set! i end))
  (define (line! end)
    (set! line (add1 line)) (set! col 1) (set! i end))
  (define (emit kind value p)
    (set! tokens (cons (tok kind value p newline?) tokens))
    (set! newline? #f))
  (define (suffix!)
    (when (match-at #px"^(?:[A-Za-z0-9_]|\\?(?!\\?))") (unexpected (site))))
  (define (quoted!)
    (define start i)
    (define p (site))
    (define out (open-output-string))
    (advance! (add1 i))
    (let read ()
      (cond
        [(= i n) (unexpected (site))]
        [(char=? (string-ref s i) #\")
         (advance! (add1 i))
         (emit 'string (get-output-string out)
               (struct-copy pos p [text (car (split-lines (substring s start i)))]))]
        [(char=? (string-ref s i) #\\)
         (unless (< (add1 i) n) (unexpected (site)))
         (write-char (hash-ref escapes (string-ref s (add1 i)) (lambda () (unexpected (site)))) out)
         (advance! (+ i 2)) (read)]
        [(match-at #px"^(?:\r\n?|\n)") =>
         (lambda (end) (write-string s out i end) (line! end) (read))]
        [else (write-char (string-ref s i) out) (advance! (add1 i)) (read)])))
  (let loop ()
    (cond
      [(= i n) (emit 'end #f (site)) (list->vector (reverse tokens))]
      [else
       (cond
         [(match-at #px"^(?:[ \t]+|//[^\r\n]*)") => advance!]
         [(match-at #px"^(?:\r\n?|\n)") => (lambda (j) (line! j) (set! newline? #t))]
         [(char=? (string-ref s i) #\") (quoted!)]
         [(match-at #px"^[A-Za-z](?:[A-Za-z0-9_]|\\?(?!\\?))*") =>
          (lambda (j)
            (define v (substring s i j))
            (emit (if (member v keywords) v 'name) v (site (- j i))) (advance! j))]
         [(match-at #px"^[0-9](?:_?[0-9])*(?:\\.[0-9](?:_?[0-9])*)?") =>
          (lambda (j)
            (define v (string->number (string-replace (substring s i j) "_" "")))
            (emit (if (exact? v) 'integer 'decimal) v (site (- j i)))
            (advance! j) (suffix!))]
         [(match-at punctuation-rx) =>
          (lambda (j)
            (define v (substring s i j))
            (emit v v (site (- j i))) (advance! j)
            (when (and (equal? v "_") (match-at #px"^(?:[A-Za-z0-9_]|\\?(?!\\?))")) (unexpected (tok-site (car tokens)))))]
         [else (unexpected (site))])
       (loop)])))

;; Intern source names once. Placeholder lifting creates uninterned symbols,
;; which must keep their identity even on the general parameter path.
(define (identifier-key name)
  (if (symbol? name) name (string->symbol name)))
