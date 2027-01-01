#lang racket/base
(require "runtime.rkt" "compile.rkt"
         (for-syntax racket/base racket/file racket/path compiler/cm-accomplice "compile.rkt"))
(provide bundled-library load-library load-program)

;; Compile the bundled declarations when this Racket module is expanded.
(define-syntax (library stx)
  (define path
    (simplify-path (build-path (path-only (syntax-source stx)) "../../../../../stdlib/standard.santa")))
  (register-external-file path)
  (datum->syntax stx (compile-library (file->bytes path))))
(define bundled-library (library))

(define-namespace-anchor here)
(define (expand-form form)
  (eval form (namespace-anchor->namespace here)))
(define (load-library bytes) (expand-form (compile-library bytes)))
(define (load-program bytes path core? record! [dependency! void])
  (expand-form (compile-program bytes path core? record! dependency!)))
