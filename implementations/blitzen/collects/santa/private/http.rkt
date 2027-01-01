#lang racket/base
(require racket/match racket/port racket/string net/http-client net/url openssl)
(provide fetch current-transport send-get)

;; Only the test launcher installs another transport. The URI, request
;; headers and authentication decisions are made before this boundary.
(define (send-get u headers)
  (define tls? (equal? (url-scheme u) "https"))
  (define path (url->string (struct-copy url u [scheme #f] [user #f] [host #f] [port #f] [fragment #f])))
  (define-values (status raw port)
    (http-sendrecv (url-host u) (if (string-prefix? path "/") path (string-append "/" path))
                   #:port (or (url-port u) (if tls? 443 80))
                   #:ssl? (and tls? (ssl-secure-client-context)) #:headers headers))
  (define code (string->number (cadr (string-split (bytes->string/latin-1 status)))))
  (define location
    (for/or ([header (in-list raw)])
      (match (regexp-match #px"(?i:^location:[ \t]*(.*)$)" (bytes->string/latin-1 header))
        [(list _ s) (string-trim s)]
        [_ #f])))
  (define data (port->bytes port))
  (close-input-port port)
  (values code location data))
(define current-transport (make-parameter send-get))
(define (fetch address [token #f])
  (define headers (if token (list (string-append "Cookie: session=" token)) '()))
  (let loop ([u (string->url address)] [remaining 5])
    (cond
      [(or (not (member (url-scheme u) '("http" "https")))
           (not (url-host u)) (equal? "" (url-host u)) (url-user u)) 'nil]
      [else
       (define-values (code location body) ((current-transport) u headers))
       (cond [(<= 200 code 299) (bytes->string/utf-8 body)]
             [(and (not token) (positive? remaining) (memv code '(301 302 303 307 308))
                   location (not (equal? location "")) (not (regexp-match? #px"[ \r\n\t]" location)))
              (loop (combine-url/relative u location) (sub1 remaining))]
             [else 'nil])])))
