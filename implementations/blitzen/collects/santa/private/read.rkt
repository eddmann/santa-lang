#lang racket/base
(require racket/file racket/match racket/string racket/lazy-require)
(provide read-data)

;; Local and cached inputs don't require the HTTP or TLS stack.
(lazy-require ["http.rkt" (fetch)])

(define (read-local p) (bytes->string/utf-8 (file->bytes p)))
;; Publish only a complete UTF-8 response. A write, flush or rename failure
;; is a cache miss on the next invocation and never changes this response.
(define (save-input base file content)
  (with-handlers ([exn:fail? void])
    (define data (string->bytes/utf-8 content))
    (define pending (make-temporary-file "santa-input-~a" #f base))
    (dynamic-wind
     void
     (lambda ()
       (call-with-output-file pending #:exists 'truncate
         (lambda (out) (write-bytes data out) (flush-output out)))
       (when (= (file-size pending) (bytes-length data))
         (rename-file-or-directory pending file)))
     (lambda () (when (file-exists? pending) (delete-file pending))))))

(define (puzzle base year day)
  (define file (build-path base (format "aoc~a_day~a.input" year day)))
  (define token (getenv "SANTA_CLI_SESSION_TOKEN"))
  (cond
    [(or (< year 2015) (not (<= 1 day 25))) 'nil]
    [(file-exists? file) (read-local file)]
    [(or (not token) (equal? token "") (regexp-match? #px"[\r\n]" token)) 'nil]
    [else
     (define content (fetch (format "https://adventofcode.com/~a/day/~a/input" year day) token))
     (when (string? content) (save-input base file content))
     content]))
(define (read-data base path)
  (with-handlers ([exn:fail? (lambda (_) 'nil)])
    (cond
      [(string-prefix? path "aoc://")
       (match (regexp-match #px"^aoc://([0-9]{4})/([0-9]+)$" path)
         [(list _ year day) (puzzle base (string->number year) (string->number day))]
         [_ 'nil])]
      [(regexp-match? #px"^(?i:https?)://" path) (fetch path)]
      [else (read-local (path->complete-path path base))])))
