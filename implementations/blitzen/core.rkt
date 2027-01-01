#lang racket/base
(require santa/private/cli)
(exit (invoke-cli (vector->list (current-command-line-arguments)) #t))
