#lang racket/base
(require net/url santa/private/cli santa/private/http)

;; Never fall back to a public network interface. Inject only at send-get,
;; after the ordinary request (including its credentials) has been built.
(define (loopback? u)
  (and (equal? "http" (url-scheme u)) (equal? "127.0.0.1" (url-host u))
       (not (url-user u)) (url-port u)))
(define (mock u headers)
  (cond
    [(and (equal? "https" (url-scheme u)) (equal? "adventofcode.com" (url-host u))
          (= 443 (or (url-port u) 443)) (not (url-user u)))
     (define origin (string->url (getenv "SANTA_CONFORMANCE_AOC_ORIGIN")))
     (unless (loopback? origin) (error 'transport "Expected a loopback test endpoint"))
     (send-get (struct-copy url u [scheme "http"] [host "127.0.0.1"] [port (url-port origin)])
               (cons "Host: adventofcode.com" headers))]
    [(and (loopback? u) (null? headers)) (send-get u headers)]
    [else (error 'transport "External connections disabled")]))
(parameterize ([current-transport mock])
  (exit (invoke-cli (vector->list (current-command-line-arguments)))))
