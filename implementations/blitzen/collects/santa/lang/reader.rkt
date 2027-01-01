#lang racket/base
(require racket/port syntax/readerr compiler/cm-accomplice
         "../private/compile.rkt" "../private/scan.rkt")
(provide (rename-out [read-santa read] [read-santa-syntax read-syntax]))

(define (read-santa in) (syntax->datum (read-santa-syntax #f in)))
(define (read-santa-syntax source in)
  (define sources (make-hash))
  (define file (and (path-string? source) (path->string (path->complete-path source))))
  (with-handlers
      ([problem?
        (lambda (err)
          (define p (problem-site err))
          (raise-read-error (problem-message err) (or (pos-file p) source)
                            (pos-line p) (sub1 (pos-column p)) #f (string-length (pos-text p))))])
    (define code
      (compile-program (port->bytes in) file #f
                       (lambda (id text) (hash-set! sources id text)) register-external-file))
    (datum->syntax #f
                   `(module santa-program santa/main
                      ,code ,file ,(make-immutable-hash (hash->list sources))))))
