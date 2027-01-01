(in-package :comet)
(defvar *path*)
(defparameter *usage*
  "Usage: santa [-o text|json|jsonl] [-t [-s]] [-e SOURCE | [--] FILE]
Read standard input by default.
  -t --test     run tests       -s --slow    include slow tests
  -o --output   select format   -e --eval    evaluate source
  -v --version  show version    -h --help    show usage
  santa fmt [OPTIONS] [PATH]   format Santa source
  santa check [OPTIONS] [PATH] check Santa source")
(defun usage-error (&optional (message *usage*))
  (write-line message *error-output*) (throw 'exit 1))
(defun source-line (text line)
  (loop with i = 0 for n from 1
        for j = (position-if (lambda (c) (member c '(#\Return #\Newline))) text :start i)
        when (= n line) return (substitute #\Space #\Tab (subseq text i j))
        while j do (setf i (1+ j))
        (when (and (char= (char text j) #\Return) (< i (length text)) (eql #\Newline (char text i))) (incf i))))
(defun text-diagnostic (issue)
  (let* ((tk (issue-site issue)) (line (tok-line tk)) (col (tok-col tk))
         (name (or (tok-file tk) *path*)) (source (gethash (tok-file tk) *sources*))
         (row (when source (source-line source line))) (out *error-output*))
    (format out "~A error ~Aline ~D, column ~D~%~%" (issue-code issue)
            (if name (fmt "in ~A, " name) "at ") line col)
    (when (and row (<= (length row) 100))
      (let ((prefix (fmt "  ~D | " line)) (token (source-line (tok-text tk) 1)))
        (format out "~A~A~%~A~A~%" prefix row (make-string (+ (length prefix) col -1) :initial-element #\Space)
                (make-string (max 1 (length token)) :initial-element #\^))))
    (write-line (issue-message issue) out)
    (when (cdr (issue-frames issue))
      (loop for (name . point) in (issue-frames issue) do
        (format out "  in ~A, ~@[~A, ~]line ~D, column ~D~%" name (tok-file point)
                (tok-line point) (tok-col point))))))
(defun run-cli (args)
  (let ((*path* nil) (*format* :text) (*slow* nil) (*console* (expandable)) (*streaming* nil)
        (*linked-modules* (make-hash-table :test #'equal)) (*names* (make-hash-table :test #'equal))
        (*sources* (make-hash-table :test #'equal))
        (inline nil) (seen nil) (tests nil) (version nil))
    (labels ((once (key) (if (member key seen) (usage-error) (push key seen)))
             (arg () (if args (pop args) (usage-error))))
      (loop while args for x = (pop args) do
        (cond
          ((one-of x "-h" "--help")
           (when (or seen args) (usage-error)) (write-line *usage*) (return-from run-cli 0))
          ((one-of x "-v" "--version") (once :version) (setf version t))
          ((one-of x "-t" "--test") (once :test) (setf tests t))
          ((one-of x "-s" "--slow") (once :slow) (setf *slow* t))
          ((one-of x "-e" "--eval") (once :source) (setf inline (arg)))
          ((one-of x "-o" "--output")
           (once :format)
           (let ((fmt (arg)))
             (setf *format* (cond ((equal fmt "json") :json) ((equal fmt "jsonl") :jsonl)
                                  ((equal fmt "text") :text) (t (usage-error))))))
          (t (once :source)
             (setf *path* (cond ((equal x "--") (arg)) ((starts "-" x) (usage-error)) (t x)))
             (when args (usage-error))))))
    (when (and *slow* (not tests)) (usage-error))
    (when version
      (when (set-difference seen '(:version :format)) (usage-error))
      (if (eq *format* :text) (write-line "Comet 2.0.0")
          (json-line (obj "reindeer" "Comet" "version" "2.0.0")))
      (return-from run-cli 0))
    (let* ((cwd (namestring (truename "./")))
           (path (and *path* (absolute-path cwd *path*)))
           (*base* (if path (directory-of path) cwd))
           (override (sb-ext:posix-getenv "SANTA_CONFORMANCE_LIBRARY"))
           (core (equal "1" (sb-ext:posix-getenv "SANTA_COMET_CORE")))
           (result
             (catch 'failure
               (when override
                 (let ((bytes (file-bytes override)))
                   (unless bytes (usage-error "Cannot read Santa library."))
                   (bootstrap (decoded bytes nil))))
               (let* ((source (or inline
                                  (decoded (if path (or (and (plusp (length *path*)) (file-bytes path))
                                                        (usage-error "Cannot read source file."))
                                               (slurp (sb-sys:make-fd-stream 0 :input t
                                                                             :element-type '(unsigned-byte 8))))
                                           nil)))
                      (body (link-source path source nil (not core)))
                      (program (compile-body body)) (parts (suites body)))
                 (if tests (run-tests program parts body) (run-solution program parts))))))
      (if (issue-p result) (progn (diagnostic result) 2) result))))
(defun main ()
  (let ((*start* (get-internal-real-time)) (*package* (find-package :comet)))
    (sb-int:with-float-traps-masked (:underflow :inexact)
      (sb-ext:exit :code (catch 'exit (run-cli (cdr sb-ext:*posix-argv*)))))))
