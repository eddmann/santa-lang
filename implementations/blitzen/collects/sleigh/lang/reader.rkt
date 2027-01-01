#lang racket/base
(require racket/file racket/port racket/runtime-path syntax/readerr compiler/cm-accomplice
         (prefix-in santa: santa/lang/reader)
         santa/private/runtime santa/private/services santa/private/expand)
(provide (rename-out [read-sleigh read] [read-sleigh-syntax read-syntax]))

;; Optional monorepo bridge. Run the official single-file exporter under
;; Blitzen with just two host operations. Neither one can access files.
(define-runtime-path exporter "../../../../../dialects/sleigh/src/export.santa")
(define (export source bytes)
  (register-external-file exporter)
  (define code (load-program (file->bytes exporter) exporter #f void register-external-file))
  (define library (bootstrap bundled-library #t))
  (define env (child library))
  (define text-in (wrap (decode bytes #f)))
  (define result #f)
  (define (input args site tail?)
    (if (equal? (raw (car args)) "/dev/stdin") text-in 'nil))
  (define (output args site tail?)
    (define payload (map raw (treelist->list (car args))))
    (cond
      [(equal? (car payload) "guest") (set! result (cadr payload))]
      [else
       (raise-read-error (format "~a: ~a" (car payload) (cadr payload))
                         source (caddr payload) (sub1 (cadddr payload)) #f 1)])
    'nil)
  (define-value! env "read" (callable 1 1 "read" 'external input #f))
  (define-value! env "puts" (callable 1 1 "puts" 'external output #f))
  (parameterize ([standard library] [file-names (program-names code)]
                 [modules (program-dependencies code)] [loaded (box (hash))])
    (boundary (lambda () ((program-setup code) env))))
  (or result (error 'sleigh "The exporter produced no Santa source")))

(define (read-sleigh in) (syntax->datum (read-sleigh-syntax #f in)))
(define (read-sleigh-syntax source in)
  (with-handlers ([problem?
                   (lambda (err)
                     (raise-read-error (problem-message err) source #f #f #f #f))])
    (santa:read-syntax source (open-input-string (export source (port->bytes in))))))
