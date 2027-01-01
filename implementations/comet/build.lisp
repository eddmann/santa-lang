(dolist (file '("base" "parse" "text" "pages" "tables" "values" "bindings" "calls" "compiler" "link"
                "regex" "services" "accelerate" "runner" "read" "cli"))
  (load (concatenate 'string file ".lisp")))
(in-package :comet)
(load-unicode)
(let* ((root (or (sb-ext:posix-getenv "SANTA_ROOT") "../.."))
       (*names* (make-hash-table :test #'equal)) (*sources* (make-hash-table :test #'equal)))
  (setf *signatures*
        (append (with-open-file (s (cat root "/stdlib/arguments.txt"))
                  (loop for line = (read-line s nil nil) while line collect (split-text " " line)))
                '(("puts" "..Value") ("read" "String"))))
  (let ((problem (catch 'failure (bootstrap (decoded (file-bytes (cat root "/stdlib/standard.santa")) nil)))))
    (when (issue-p problem) (error "Standard library: ~S" problem))))
(accelerate)
(defparameter *adapter* (member "transport-test" sb-ext:*posix-argv* :test #'equal))
(when *adapter* (load "transport-test.lisp"))
(sb-ext:save-lisp-and-die (if *adapter* "santa-transport.tmp" "build/comet.tmp") :toplevel #'main :executable t
                          :save-runtime-options t :purify t)
