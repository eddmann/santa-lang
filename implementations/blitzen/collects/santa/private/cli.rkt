#lang racket/base
(require racket/list racket/file racket/lazy-require racket/string racket/match "scan.rkt" "expand.rkt" "run.rkt")
(provide invoke-cli library-bytes->setup)
(lazy-require [racket/port (port->bytes)])

(define help
  #<<USAGE
Blitzen 2.0.0
Usage: santa [options] [--] [FILE]
       santa [options] -e SOURCE
       santa fmt [options] [FILE]
       santa check [options] [FILE]

Read standard input when FILE and SOURCE are omitted.
  -e, --eval SOURCE     Run inline source
  -o, --output FORMAT   text (default), json or jsonl
  -t, --test            Run tests
  -s, --slow            Include slow tests with --test
  -v, --version         Show the version
  -h, --help            Show this help
USAGE
  )
(define version-info (hasheq 'reindeer "Blitzen" 'version "2.0.0"))
(define aliases
  (hash "-h" 'help "--help" 'help "-v" 'version "--version" 'version
        "-e" 'eval "--eval" 'eval "-t" 'test "--test" 'test
        "-s" 'slow "--slow" 'slow "-o" 'output "--output" 'output))
(define (options args invalid)
  (define opts (make-hasheq))
  (define (set-file path)
    (when (hash-has-key? opts 'eval) (invalid))
    (hash-set! opts 'file path))
  (let loop ([xs args])
    (match xs
      ['() (void)]
      [(list "--" path) (set-file path)]
      [(cons arg rest)
       (define name (hash-ref aliases arg #f))
       (cond [(not name)
              (when (or (pair? rest) (string-prefix? arg "-")) (invalid))
              (set-file arg)]
             [(hash-has-key? opts name) (invalid)]
             [(memq name '(eval output))
              (when (null? rest) (invalid))
              (hash-set! opts name (car rest))
              (loop (cdr rest))]
             [else (hash-set! opts name #t) (loop rest)])]))
  (when (and (hash-has-key? opts 'help) (> (hash-count opts) 1)) (invalid))
  (when (and (hash-has-key? opts 'version) (> (hash-count opts) (if (hash-has-key? opts 'output) 2 1))) (invalid))
  (when (and (hash-has-key? opts 'slow) (not (hash-has-key? opts 'test))) (invalid))
  (unless (member (hash-ref opts 'output "text") '("text" "json" "jsonl")) (invalid))
  opts)

;; A test driver may cache the compilation of identical override bytes. It
;; still reads the file for each invocation and always disables replacements.
(define library-bytes->setup (make-parameter load-library))
;; Translate the launcher's wall-clock timestamp to this process's monotonic
;; time base once. The relay passes its own request start in that time base.
(define (launch-time)
  (define wall (string->number (or (getenv "BLITZEN_START_MS") "")))
  (define elapsed (if (exact-nonnegative-integer? wall) (max 0 (- (current-milliseconds) wall)) 0))
  (- (now) elapsed))

(define (invoke-cli args [core? #f] #:start [started (launch-time)])
  (start-clock started)
  (let/ec done
    (define (invalid [msg "Invalid arguments. Run santa --help for usage."])
      (eprintf "~a\n" msg) (done 1))
    (define opts (options args invalid))
    (define (opt k) (hash-ref opts k #f))
    (define mode (string->symbol (hash-ref opts 'output "text")))
    (define path (opt 'file))
    (define sources (make-hash))
    (cond
      [(opt 'help) (displayln help) 0]
      [(opt 'version)
       (if (eq? mode 'text) (displayln "Blitzen 2.0.0") (emit-json version-info)) 0]
      [else
       (define (load path)
         (with-handlers ([exn:fail? (lambda (_) (invalid (format "Cannot read ~a." path)))])
           (file->bytes path)))
       (define source (cond [path (load path)] [(opt 'eval) (string->bytes/utf-8 (opt 'eval))]
                            [else (port->bytes)]))
       (with-handlers ([problem? (lambda (err) (report-error err mode path sources))])
         (define override (and core? (getenv "SANTA_CONFORMANCE_LIBRARY")))
         (define library (if override ((library-bytes->setup) (load override)) bundled-library))
         (define code (load-program source path core? (lambda (id s) (hash-set! sources id s))))
         (execute code library (not override) mode path sources (opt 'test) (opt 'slow)))])))
