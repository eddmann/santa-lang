;; Three capabilities supplied by the embedder. No language operations.
(import "io" "source" (func $sourceFile (param eqref eqref) (result eqref)))
(import "io" "read" (func $read (param eqref) (result eqref)))
(import "io" "puts" (func $puts (param eqref)))
