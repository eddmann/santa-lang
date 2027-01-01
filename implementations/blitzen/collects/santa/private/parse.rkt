#lang racket/base
(require racket/list racket/match "scan.rkt")
(provide parse ungroup section? start-site)

(define tags '(Nil Boolean Integer Decimal String List Set Dictionary BoundedRange UnboundedRange LazySequence Function))
(define precedence
  (for*/hash ([(ops i) (in-indexed '(("??") ("||") ("&&") ("==" "!=") ("<" ">" "<=" ">=")
                                      ("|>") (">>") (".." "..=") ("+" "-") ("*" "/" "%" "`")))]
              [op (in-list ops)])
    (values op i)))

(define (ungroup e) (if (eq? 'group (node-kind e)) (ungroup (node-data e)) e))
(define (start-site e)
  (match e
    [(node (or 'binary 'index 'infix) _ (list _ left _)) (start-site left)]
    [_ (node-site e)]))
(define (section? e) (eq? (node-kind e) 'section))

;; Close one placeholder region. Nested regions were closed during parsing.
(define (lift e)
  (define params '())
  (define (go n)
    (match n
      [(node 'hole p _)
       (define name (gensym))
       (set! params (cons (node 'bind p name) params))
       (node 'name p name)]
      [(node 'group p a) (node 'group p (go a))]
      [(node 'unary p (list op a)) (node 'unary p (list op (go a)))]
      [(node 'call p (list a args)) (node 'call p (list (go a) args))]
      [(node (and k (or 'binary 'index 'infix)) p (list op a b))
       (if (equal? op ">>") n
           (node k p (list op (go a) (if (or (equal? op "|>") (eq? k 'index)) b (go b)))))]
      [_ n]))
  (define result (go e))
  (if (null? params) result (node 'lambda (start-site e) (list (reverse params) result))))

(define (parse ts [core? #f])
  (define i 0)
  (define (token [offset 0]) (vector-ref ts (min (sub1 (vector-length ts)) (+ i offset))))
  (define (kind [offset 0]) (tok-kind (token offset)))
  (define (site) (tok-site (token)))
  (define (at? k) (equal? (kind) k))
  (define (next!) (begin0 (tok-value (token)) (set! i (add1 i))))
  (define (accept k) (and (at? k) (next!)))
  (define (need k) (or (accept k) (unexpected (site))))
  (define delimited? (make-parameter #f))
  (define stop-pipe? (make-parameter #f))
  (define block-ahead? (make-parameter #f))
  (define-syntax-rule (inside e ...)
    (parameterize ([delimited? #t] [stop-pipe? #f] [block-ahead? #f]) e ...))
  (define (broken? [offset 0])
    (and (not (delimited?)) (tok-newline? (token offset))
         (not (member (kind offset) '("|>" ">>" "??" "else")))))
  (define (comma-list end read-one)
    (inside
     (let loop ()
       (cond [(accept end) '()]
             [else (define x (read-one))
                   (cons x (if (accept ",") (loop) (begin (need end) '())))]))))
  (define (literal)
    (node 'literal (site)
          (case (kind)
            [("nil") (next!) 'nil] [("true") (next!) #t] [("false") (next!) #f]
            [else (next!)])))
  (define (signed [integer-only? #f])
    (define neg (accept "-"))
    (unless (or (at? 'integer) (and (not integer-only?) (at? 'decimal))) (unexpected (site)))
    (canonical-zero (if neg (- (next!)) (next!))))
  (define bound (make-parameter #f))
  (define (binding p name)
    (when name
      (when (hash-ref (bound) name #f) (unexpected p))
      (hash-set! (bound) name #t))
    (node 'bind p name))
  (define (patterns mode closing context)
    (define has-rest? #f)
    (define fields (make-hash))
    (comma-list
     closing
     (lambda ()
       (define p (site))
       (when (and has-rest? (not (eq? context 'positions))) (unexpected p))
       (cond
         [(accept "..")
          (when has-rest? (unexpected p))
          (set! has-rest? #t)
          (node 'rest p (binding (site) (if (accept "_") #f (need 'name))))]
         [(eq? context 'dict)
          (define name? (at? 'name))
          (define key (if name? (next!) (need 'string)))
          (when (hash-ref fields key #f) (unexpected p))
          (hash-set! fields key #t)
          (node 'field p (list key (if (and name? (not (at? ":"))) (binding p key)
                                       (begin (need ":") (pattern mode)))))]
         [else (pattern mode)]))))
  (define (pattern mode)
    (define p (site))
    (cond
      [(accept "_") (binding p #f)]
      [(accept 'name) =>
       (lambda (name)
         (cond
           [(and (not (broken?)) (accept "("))
            (define tag (string->symbol name))
            (unless (memq tag tags) (unexpected p))
            (define sub (inside (pattern mode)))
            (need ")") (node 'tag p (list tag sub))]
           [else (binding p name)]))]
      [(accept "[") (node 'positions p (patterns mode "]" 'positions))]
      [(accept "#{") (node 'fields p (patterns mode "}" 'dict))]
      [(not mode) (unexpected p)]
      [(member (kind) '(string "true" "false" "nil")) (literal)]
      [else
       (define a (signed))
       (if (and (exact? a) (member (kind) '(".." "..=")))
           (let* ([closed? (equal? (next!) "..=")]
                  [b (and (or closed? (at? "-") (at? 'integer)) (signed #t))])
             (node 'interval p (list a b closed?)))
           (node 'literal p a))]))
  (define (bind) (parameterize ([bound (make-hash)]) (pattern #f)))
  (define (suite) (if (at? "{") (block) (region)))
  (define (block)
    (define p (site))
    (need "{")
    (define items (parameterize ([delimited? #f] [stop-pipe? #f] [block-ahead? #f]) (body)))
    (need "}") (node 'block p items))
  (define (fun [trailing? #f])
    (define p (site))
    (define params
      (if (accept "||") '()
          (begin (need "|") (parameterize ([bound (make-hash)]) (patterns #f "|" 'params)))))
    (node 'lambda p (list params (parameterize ([stop-pipe? (or trailing? (stop-pipe?))]) (suite)))))
  (define (condition) (parameterize ([block-ahead? #t]) (region)))
  (define (arm)
    (define pat (parameterize ([bound (make-hash)]) (pattern #t)))
    (define guard (and (accept "if") (condition)))
    (list pat guard (block)))
  (define (items end [arg? #f])
    (comma-list
     end
     (lambda ()
       (define p (site))
       (define spread (accept ".."))
       (define x (expr))
       (define naked (ungroup x))
       (define hole? (eq? 'hole (node-kind naked)))
       (cond [(and spread hole?) (unexpected (node-site naked))]
             [spread (node 'spread p (lift x))]
             [(and hole? arg?) naked]
             [else (lift x)]))))
  (define (entry)
    (define k (region))
    (cond [(accept ":") (list k (region))]
          [(eq? 'name (node-kind k)) (list (node 'literal (node-site k) (node-data k)) k)]
          [else (unexpected (site))]))
  (define (primary)
    (define p (site))
    (case (kind)
      [(integer decimal string "true" "false" "nil") (literal)]
      [(name) (node 'name p (next!))]
      [("_") (node 'hole p (next!))]
      [("import") (next!) (node 'import p (list (site) (need 'string)))]
      [("(") (next!) (define e (inside (expr))) (need ")") (node 'group p e)]
      [("{" ) (block)]
      [("|" "||") (fun)]
      [("[") (next!) (node 'list p (items "]"))]
      [("#[") (next!) (node 'set p (items "]"))]
      [("#{") (next!) (node 'dict p (comma-list "}" entry))]
      [("if")
       (next!)
       (define pat (and (accept "let") (begin0 (bind) (need "="))))
       (define subject (condition))
       (define yes (block))
       (define no (and (accept "else") (if (at? "if") (primary) (block))))
       (node 'if p (list pat subject yes no))]
      [("match")
       (next!)
       (define subject (condition))
       (need "{")
       (define arms (inside (let loop ()
                              (if (accept "}") '()
                                  (cons (arm) (begin (accept ",") (loop)))))))
       (node 'match p (list subject arms))]
      [else (if (member (kind) operators) (node 'operator p (next!)) (unexpected p))]))
  (define (postfix start)
    (let loop ([x start])
      (define p (site))
      (cond
        [(broken?) x]
        [(accept "(")
         (define args (items ")" #t))
         (define all (if (and (not (broken?)) (at? "|")) (append args (list (fun #t))) args))
         (define op (ungroup x))
         (loop (node 'call (if (eq? 'operator (node-kind op)) (node-site op) (start-site x))
                     (list x all)))]
        [(accept "[")
         (define key (inside (region)))
         (need "]") (loop (node 'index p (list #f x key)))]
        [(at? "|") (loop (node 'call (start-site x) (list x (list (fun #t)))))]
        [else x])))
  (define (operand?)
    (and (not (broken?)) (not (and (block-ahead?) (at? "{")))
         (or (member (kind) '(integer decimal string name "true" "false" "nil" "import" "_"
                                      "(" "{" "|" "[" "#[" "#{" "if" "match" "!" "-" "+" "*" "/" "%")))))
  (define (prefix)
    (define p (site))
    (cond
      [(accept "!") (node 'unary p (list "!" (prefix)))]
      [(accept "-")
       (define op (node 'operator p "-"))
       (cond [(not (operand?)) (postfix op)]
             [(at? "(")
              ;; Parse the argument list once. A lone non-spread argument
              ;; is grouped in a negation and shares its placeholder region.
              (define paren (site))
              (next!)
              (define args (inside
                            (cond [(or (at? ")") (at? "..")) (cons #f (items ")" #t))]
                                  [else (define x (expr))
                                        (if (accept ",")
                                            (cons #f (cons (if (eq? 'hole (node-kind (ungroup x)))
                                                               (ungroup x) (lift x))
                                                           (items ")" #t)))
                                            (begin (need ")") (list x)))])))
              (if (car args)
                  (node 'unary p (list "-" (postfix (node 'group paren (car args)))))
                  (postfix (node 'call p (list op (cdr args)))))]
             [else (node 'unary p (list "-" (prefix)))])]
      [else (postfix (primary))]))
  (define (binary min)
    (let loop ([x (prefix)])
      (define p (site))
      (define level (hash-ref precedence (kind) -1))
      (cond [(or (< level min) (broken?) (and (stop-pipe?) (at? "|>"))) x]
            [else
             (define op (next!))
             (define named (and (equal? op "`") (begin0 (node 'name (site) (need 'name)) (need "`"))))
             (define y (and (or (not (equal? op "..")) (operand?))
                            (binary (if (equal? op "??") level (add1 level)))))
             (define expr
               (cond [named (node 'infix p (list named x y))]
                     [else (node 'binary p (list op (if (equal? op ">>") (lift x) x)
                                                 (if (member op '(">>" "|>")) (lift y) y)))]))
             (loop expr)])))
  (define (expr)
    (define p (site))
    (cond [(accept "let")
           (define mutable? (and (accept "mut") #t))
           (define pat (bind))
           (need "=")
           (node 'let p (list mutable? pat (region)))]
          [(and (at? 'name) (not (broken? 1)) (equal? (kind 1) "="))
           (define name (next!)) (need "=") (node 'assign p (list name (region)))]
          [else (binary 0)]))
  (define (region) (lift (expr)))
  (define (seps) (when (accept ";") (seps)))
  (define (item)
    (define p (site))
    (cond
      [(or (at? "@") (and (at? 'name) (not (broken? 1)) (equal? (kind 1) ":")))
       (define attr (and (accept "@") (begin0 (need 'name) (seps))))
       (define label (need 'name))
       (need ":")
       (node 'section p (list attr label (suite)))]
      [(or (at? "return") (at? "break")) (node (string->symbol (next!)) p (region))]
      [else (region)]))
  (define (body)
    (seps)
    (let loop ()
      (cond [(or (at? 'end) (at? "}")) '()]
            [else
             (define x (item))
             (unless (or (at? 'end) (at? "}") (at? ";") (tok-newline? (token))) (unexpected (site)))
             (seps)
             (cons x (loop))])))
  (define tree (body))
  (unless (at? 'end) (unexpected (site)))
  (for ([t (in-vector ts)] #:when (and (eq? 'decimal (tok-kind t)) (eqv? +inf.0 (tok-value t))))
    (static-error 'Numeric (tok-site t) "This number is out of range."))
  (check-sections tree core?)
  tree)

(define (check-sections items core?)
  (define labels '("input" "part_one" "part_two"))
  (define (names body) (for/list ([x (in-list body)] #:when (section? x)) (cadr (node-data x))))
  (define solutions (names items))
  (define (visit n [scope #f] [seen #f])
    (match n
      [(node 'section p (list attr name body))
       (define test? (equal? name "test"))
       (define (fail msg . args) (apply static-error 'Section p msg args))
       (unless (and scope (or (member name labels) (and test? (eq? scope 'root))))
         (fail "`~a` cannot go here." name))
       (when (and attr (not (and test? (equal? attr "slow"))))
         (fail "Only `test` can be marked, and only as `@slow`."))
       (when (and (not test?) (hash-ref seen name #f)) (fail "`~a` appears twice." name))
       (hash-set! seen name #t)
       (cond
         [test?
          (unless (eq? (node-kind body) 'block) (fail "`test` needs a block in braces."))
          (unless (ormap (lambda (k) (member k (cdr labels))) (names (node-data body)))
            (fail "This test has nothing to check."))
          (check-body (node-data body) 'fixture)]
         [else
          (when (and (eq? scope 'fixture) (member name (cdr labels)) (not (member name solutions)))
            (fail "There is no `~a` to test." name))
          (visit body)])]
      [(node _ _ data) (visit data)]
      [(? list?) (for-each visit n)]
      [_ (void)]))
  (define (check-body body scope)
    (define seen (make-hash))
    (for ([item (in-list body)]) (visit item scope seen)))
  (check-body items (and (not core?) 'root)))
