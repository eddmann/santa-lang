#lang racket/base
(require (for-syntax racket/base) "private/runtime.rkt" "private/expand.rkt" "private/run.rkt")
(provide (rename-out [santa-module #%module-begin]))

;; Recontextualize the generated forms once, so references to runtime
;; primitives are lexically bound here. No Santa source is parsed at run time.
(define-syntax (santa-module stx)
  (syntax-case stx ()
    [(_ forms path sources)
     (with-syntax ([code (datum->syntax #'santa-module (syntax->datum #'forms))])
       #'(#%plain-module-begin
          (define compiled code)
          (define (run #:test? [test? #f] #:slow? [slow? #f] #:output [output 'text])
            (parameterize ([start-clock (inexact->exact (floor (current-inexact-monotonic-milliseconds)))])
              (execute compiled bundled-library #t output 'path 'sources test? slow?)))
          (provide run)
          (module+ main (exit (run)))))]))
