;;;; In the default image only, specialize calls to a few ordinary standard
;;;; closures. Modifying a closure's code retains identity, arity and captures.
(in-package :comet)
(defun specialize (name implementation)
  (let* ((fn (cell-value (lookup name *standard*))) (original (fn-code fn)))
    (setf (fn-code fn)
          (lambda (site args)
            (funcall implementation site args original)))))
(defun fast-size (site args fallback)
  (let ((xs (first args)))
    (typecase xs
      (string (length (units xs)))
      (santa-list (list-size xs))
      (table (table-count xs))
      (otherwise (funcall fallback site args)))))
(defun fast-uncons (site args fallback)
  (let ((xs (first args)))
    (typecase xs
      (table
       (when (plusp (table-count xs))
         (let ((pair (element-at (table-order xs) (table-start xs))))
           (vector (if (table-dict xs) (vector (car pair) (cdr pair)) (car pair))
                   (remove-key xs (car pair))))))
      (span (unless (eql (span-size xs) 0) (vector (span-start xs) (drop-span xs 1))))
      (santa-list (when (plusp (list-size xs)) (vector (element-at xs 0) (list-slice xs 1))))
      (otherwise (funcall fallback site args)))))
(defun fast-assoc (site args fallback)
  (destructuring-bind (i value xs) args
    (cond
      ((and (table-p xs) (table-dict xs)) (insert xs (hashable site i) value))
      ((and (integerp i) (typep xs 'santa-list))
       (let* ((n (list-size xs)) (at (if (minusp i) (+ n i) i)))
         (if (< -1 at n) (page-update xs at value) (funcall fallback site args))))
      (t (funcall fallback site args)))))
(defun fast-includes (site args fallback)
  (destructuring-bind (xs key) args
    (if (table-p xs) (b (table-pair xs (hashable site key))) (funcall fallback site args))))
(defun fast-into (site args fallback)
  (destructuring-bind (dest xs) args
    (cond
      ((not (iterable xs)) (funcall fallback site args))
      ((typep dest 'santa-list)
       (join-lists dest (collect-items site xs)))
      ((table-p dest)
       (enumerate site xs
         (lambda (item)
           (if (table-dict dest)
               (progn
                 (unless (and (typep item 'santa-list) (= (list-size item) 2)) (lib-fail "Pattern"))
                 (setf dest (insert dest (hashable site (element-at item 0)) (element-at item 1))))
               (setf dest (insert dest (hashable site item) nil)))))
       dest)
      (t (funcall fallback site args)))))
(defun accelerate ()
  (specialize "size" #'fast-size)
  (specialize "uncons" #'fast-uncons)
  (specialize "assoc" #'fast-assoc)
  (specialize "includes?" #'fast-includes)
  (specialize "into" #'fast-into))
