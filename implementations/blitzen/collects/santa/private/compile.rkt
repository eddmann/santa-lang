#lang racket/base
(require racket/list racket/match racket/string racket/path racket/file
         "scan.rkt" "parse.rkt")
(provide compile-library compile-program)

;; This module produces Racket forms. All user data, including identifiers,
;; is quoted. Only identifiers introduced here can bind generated Racket code.
(define links (make-parameter (hash)))
(define (quote-data x) (list 'quote x))
(define (bound-names pat)
  (match pat
    [(node 'bind _ name) (if name (list name) '())]
    [(node _ _ sub) (bound-names sub)]
    [(? list?) (append-map bound-names pat)]
    [_ '()]))
(define (function-form pat rhs)
  (and (eq? 'bind (node-kind pat)) (node-data pat)
       (match (ungroup rhs)
         [(node 'lambda _ _) 'direct]
         [(node 'call _ (list f (list x)))
          (and (equal? (node-kind (ungroup f)) 'name)
               (equal? (node-data (ungroup f)) "memoize")
               (eq? 'lambda (node-kind (ungroup x))) 'memo)]
         [_ #f])))
(define (spec e)
  (match (ungroup e)
    [(node 'let _ (list mutable? pat rhs)) (list (bound-names pat) (function-form pat rhs) mutable?)]
    [_ '( () #f #f)]))
(define (body-form body tail?)
  (define items (filter-not section? body))
  (define specs (map spec items))
  (define last-index (sub1 (length items)))
  ;; Only a closure can consult a forward reference or blocker.
  (define (has-lambda? x)
    (match x
      [(node 'lambda _ _) #t]
      [(node _ _ data) (has-lambda? data)]
      [(? list?) (ormap has-lambda? x)]
      [_ #f]))
  (define reserve? (and (ormap (lambda (s) (pair? (car s))) specs) (has-lambda? items)))
  (cond
    [(null? items) ''nil]
    [else
     (define forms
       (for/list ([x (in-list items)] [i (in-naturals)])
         (define expr (emit x (and tail? (= i last-index)) (and reserve? 'location)))
         (if reserve? `(let ([location (before! env slots ,i)]) ,expr) expr)))
     (if reserve? `(let ([slots (reserve ',specs)]) ,@forms) `(begin ,@forms))]))
(define (args-form args)
  (if (ormap (lambda (a) (eq? 'spread (node-kind a))) args)
      `(append ,@(for/list ([a (in-list args)])
                   (match a
                     [(node 'spread p x) `(spread-list ,(emit x) ',p)]
                     [_ `(list ,(emit a))])))
      `(list ,@(map emit args))))
(define (binding-form mutable? pat rhs reserved)
  (define kind (function-form pat rhs))
  (cond
    [kind
     (define direct (ungroup rhs))
     (define init
       (if (eq? kind 'memo)
           (match-let ([(node 'call p (list f (list x))) direct])
             `(invoke (let ([env outer]) ,(emit f)) (list ,(emit x #f #f 'label)) ',p))
           (emit direct #f #f 'label)))
     `(declare-function! env ',(node-data pat) ,mutable? ,reserved ,(eq? kind 'memo)
                         (lambda (env label outer) ,init))]
    [else `(declare! env ',pat ,mutable? ,(emit rhs))]))
(define in-function? (make-parameter #f))
(define locals (make-parameter (hash)))
;; Simple, immutable parameters can be lexical Racket bindings. Stay on
;; the scope path for any rebinding or assignment, even in nested bodies,
;; and for memoize, whose location determines recursive initialization.
(define (lambda-form p params body label)
  (define names (map node-data params))
  (define (conflict? e)
    (match e
      [(node 'bind _ name) (and name (member name names))]
      [(node 'assign _ (list name rhs)) (or (member name names) (conflict? rhs))]
      [(node _ _ data) (conflict? data)]
      [(? list?) (ormap conflict? e)]
      [_ #f]))
  (define direct?
    (and (<= (length params) 8) (andmap (lambda (x) (eq? 'bind (node-kind x))) params)
         (not (member "memoize" names)) (not (conflict? body))))
  (define ids (if direct? (map (lambda (_) (gensym)) names) '()))
  (define local-names
    (if direct? (for/fold ([h (locals)]) ([name names] [id ids]) (hash-set h name id))
        (locals)))
  (define returns? (box #f))
  (define form
    (parameterize ([locals local-names] [in-function? returns?])
      (emit body #t)))
  (define run (if (unbox returns?) `(with-return (lambda () ,form)) form))
  (define proc
    (if direct?
        `(lambda (env args)
           (let ,(for/list ([id ids] [i (in-naturals)]) `[,id (list-ref args ,i)]) ,run))
        `(lambda (env) ,run)))
  `(close-over env ,label ',(if direct? (length names) params) ,(eq? (pos-file p) 'library) ,proc))
(define (emit e [tail? #f] [reserved #f] [label #f])
  (match e
    [#f ''absent]
    [(node 'group _ arg) (emit arg tail? reserved label)]
    [(node 'literal _ (? string? x)) `(wrap ,x)]
    [(node 'literal _ x) (quote-data (canonical-zero x))]
    [(node 'hole _ _) ''hole]
    [(node 'name p name) (or (hash-ref (locals) name #f) `(lookup env ',(identifier-key name) ',p))]
    [(node 'operator p name) `(lookup (standard) ',(identifier-key name) ',p)]
    [(node 'import p _) `(import-module ',(hash-ref (links) p))]
    [(node 'assign p (list name rhs)) `(assign! (writable env ',(identifier-key name) ',p) ,(emit rhs))]
    [(node 'let _ (list mutable? pat rhs)) (binding-form mutable? pat rhs reserved)]
    [(node 'unary p (list op x)) `(one-op ,op ,(emit x) ',p)]
    [(node 'binary p (list op a b))
     (define left (emit a))
     (define right (emit b (and tail? (equal? op "??"))))
     (case op
       [("&&") `(and (truth ,left) (truth ,right))]
       [("||") `(or (truth ,left) (truth ,right))]
       [("??") `(let ([v ,left]) (if (nil? v) ,right v))]
       [("|>") `(let ([v ,left]) (invoke ,right (list v) ',p ,tail?))]
       [(">>") `(composition ,left ,right ',p)]
       [("==" "!=")
        (define result `(equal? ,left ,right))
        (if (equal? op "==") result `(not ,result))]
       [("+" "-" "*" "<" ">" "<=" ">=")
        ;; Each operand runs once, in source order. Only the exact Integer
        ;; case can use Racket arithmetic without Santa promotion or checks.
        `(let ([a ,left] [b ,right])
           (if (and (exact-integer? a) (exact-integer? b))
               (,(string->symbol op) a b)
               (binary-op ,op a b ',p)))]
       [else `(binary-op ,op ,left ,right ',p)])]
    [(node 'infix p (list f a b))
     `(let ([v ,(emit a)]) (invoke ,(emit f) (list v ,(emit b)) ',p ,tail?))]
    [(node 'index p (list _ xs key)) `(subscript ,(emit xs) ,(emit key) ',p)]
    [(node 'list _ args) `(list->treelist ,(args-form args))]
    [(node 'set _ args)
     `(let ([out empty-set])
        ,@(for/list ([a (in-list args)])
            (match a
              [(node 'spread p x) `(set! out (spread-set out ,(emit x) ',p))]
              [_ `(set! out (insert out (check-key ,(emit a) ',(start-site a))))]))
        out)]
    [(node 'dict _ entries)
     `(let ([out empty-dict])
        ,@(for/list ([a (in-list entries)])
            (match-define (list k v) a)
            `(set! out (insert out (check-key ,(emit k) ',(start-site k)) ,(emit v))))
        out)]
    [(node 'lambda p (list params body))
     (lambda-form p params body label)]
    [(node 'call p (list f args))
     ;; Keep the lexical callee name separate from the diagnostic location.
     ;; It distinguishes a standard binding from a parameter at dispatch.
     (define target (ungroup f))
     (define direct (and (eq? 'name (node-kind target)) (node-data target)))
     `(invoke ,(emit f) ,(args-form args) ',p ,tail? ',direct)]
    [(node 'block _ items) `(let ([env (child env)]) ,(body-form items tail?))]
    [(node 'if _ (list pat condition yes no))
     (define then (emit yes tail?))
     (define otherwise (if no (emit no tail?) ''nil))
     (if pat
         `(let* ([v ,(emit condition)] [bindings (and (not (nil? v)) (decompose ',pat v 'if))])
            (if bindings (let ([env (child env #t)]) (extend! env bindings) ,then) ,otherwise))
         `(if (truth ,(emit condition)) ,then ,otherwise))]
    [(node 'match _ (list x arms))
     `(try-arms env ,(emit x)
                (list ,@(for/list ([arm (in-list arms)])
                          (match-define (list pat guard suite) arm)
                          `(list ',pat ,(and guard `(lambda (env) ,(emit guard)))
                                 (lambda (env) ,(emit suite tail?))))))]
    [(node 'return p arg)
     (when (in-function?) (set-box! (in-function?) #t))
     `(leave ',p ,(emit arg (and (in-function?) #t)))]
    [(node 'break p arg) `(stop ',p ,(emit arg))]))
(define (setup-form items) `(lambda (env) ,(body-form items #f)))
(define (suites-form items)
  `(hash ,@(append-map
            (lambda (s)
              (match (node-data s)
                [(list _ "test" _) '()]
                [(list _ key e) (list (quote-data (string->symbol key)) `(lambda (env) ,(emit e)))]))
            (filter section? items))))
(define (tests-form items)
  `(list ,@(for/list ([item (in-list items)]
                      #:when (and (section? item) (equal? "test" (cadr (node-data item)))))
             (match-define (list attr _ (node 'block _ body)) (node-data item))
             `(fixture ,(and attr #t) ,(setup-form body) ,(suites-form body)))))

(define (compile-library bs)
  (setup-form (parse (scan (decode bs 'library) 'library) #t)))

(define (compile-program bs [path #f] [core? #f] [record! void] [dependency! void])
  (define root (and path (simplify-path (path->complete-path path) #f)))
  (define base (and root (path-only root)))
  (define edges (make-hash))
  (define active (make-hash))
  (define modules (make-hash))
  (define names (make-hash))
  (define (visit bytes file id)
    (hash-set! active file #t)
    (define s (decode bytes id))
    (record! id s)
    (define ts (scan s id))
    (define tree (parse ts (or core? id)))
    (hash-set! names id
               (remove-duplicates
                (for/list ([(t i) (in-indexed (in-vector ts))]
                           #:when (and (eq? (tok-kind t) 'name)
                                       (not (equal? (tok-kind (vector-ref ts (add1 i))) ":"))))
                  (tok-value t))))
    (for ([(t i) (in-indexed (in-vector ts))] #:when (equal? (tok-kind t) "import"))
      (define p (tok-site t))
      (define target (vector-ref ts (add1 i)))
      (define name (tok-value target))
      (define spelling (pos-text (tok-site target)))
      (define (bad) (static-error 'Import p "Cannot import ~a." spelling))
      (unless (and file (or (string-prefix? name "./") (string-prefix? name "../"))
                   (string-suffix? name ".santa") (not (regexp-match? #rx"[\\\\\u0000]" name)))
        (bad))
      (define next (simplify-path (build-path (path-only file) name) #f))
      (define key (path->string (find-relative-path base next)))
      (when (hash-has-key? active next)
        (static-error 'Import p "Importing ~a leads back to itself." spelling))
      (hash-set! edges p key)
      (unless (hash-has-key? modules key)
        (define data (with-handlers ([exn:fail? (lambda (_) (bad))]) (file->bytes next)))
        (dependency! next)
        (hash-set! modules key (setup-form (visit data next key)))))
    (hash-remove! active file)
    tree)
  (parameterize ([links edges])
    (define main (visit bs root #f))
    `(program ,(setup-form main) ,(suites-form main) ,(tests-form main)
              (hash ,@(append-map (lambda (entry) (list (car entry) (cdr entry))) (hash->list modules)))
              ',(make-immutable-hash (hash->list names)))))
