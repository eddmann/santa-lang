;;;; Test-only image. Refuse public egress, even if environment is incomplete.
(in-package :comet)
(defun local-route (url)
  (let ((base (sb-ext:posix-getenv "SANTA_CONFORMANCE_AOC_ORIGIN"))
        (loopback "http://127.0.0.1:") (origin "https://adventofcode.com"))
    (when (and base (starts loopback base) (every #'digit (subseq base (length loopback)))
               (starts (cat origin "/") url))
      (cat base (subseq url (length origin))))))
(setf *route* #'local-route)
