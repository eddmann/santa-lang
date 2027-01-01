;;;; Run from implementations/comet. Show actual compiler output before COMPILE.
(dolist (part '("base" "parse" "text" "pages" "tables" "values" "bindings" "calls" "compiler" "link"))
  (load (concatenate 'string part ".lisp")))
(in-package :comet)
(let* ((*names* (make-hash-table :test #'equal))
       (*sources* (make-hash-table :test #'equal))
       (source (with-output-to-string (out)
                 (loop for c = (read-char *standard-input* nil nil)
                       while c do (write-char c out))))
       (body (parse-source source "double.santa" nil)))
  ;; Replace token structures with their spelling to keep line offsets out
  ;; of the example. Keep the emitted forms otherwise unchanged.
  (labels ((spell (node)
             (cond ((tok-p node) (tok-text node))
                   ((consp node) (cons (spell (car node)) (spell (cdr node))))
                   (t node))))
    (write (spell (emit-body body nil)) :pretty t :right-margin 72)))
