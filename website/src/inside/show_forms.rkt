#lang racket/base
(require racket/pretty racket/port santa/private/compile)
(pretty-write (cadr (compile-program (port->bytes))))
