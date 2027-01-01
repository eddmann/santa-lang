;;;; Persistent ordered Sets and Dictionaries. A hash trie finds bindings,
;;;; and a separate List records their order. Empty order slots are Lisp nil,
;;;; so a live entry with a Santa nil key or value is always distinguishable.
(in-package :comet)
(defstruct (table (:constructor table (dict &optional (order #()) root (count 0) (start 0) (hash 0))))
  dict order root count start hash)
(defstruct (binding (:constructor binding (hash slot pair))) hash slot pair)

(defun map-table (visit tab)
  (map-items (lambda (pair) (when pair (funcall visit (car pair) (cdr pair)))) (table-order tab)))

;;; Work in 32 bits so products fit in SBCL fixnums. Fold in the high bits
;;; of scalar hashes, and mix again before choosing a branch. Set hashes
;;; accumulate by xor so insertion order has no effect, even inside a List.
(defun mix-hash (x)
  (let* ((a (logand #xffffffff (logxor x (ash x -32))))
         (b (logand #xffffffff (* #x45d9f3b (logxor a (ash a -16))))))
    (logxor b (ash b -16))))
(defun key-hash (x)
  (typecase x
    (table (mix-hash (logxor (table-hash x) (table-count x))))
    (santa-list
     (let ((h (list-size x)))
       (map-items (lambda (item)
                    (setf h (logand #xffffffff (* 16777619 (logxor h (key-hash item))))))
                  x)
       (mix-hash h)))
    (t (mix-hash (sxhash x)))))

;;; A node is either a 16-way branch or a list of bindings with the same
;;; complete hash. Never infer equality from a hash or overwrite a collision.
(defun find-binding (tab k hash)
  (loop with node = (table-root tab) for shift from 0 by 4
        while (vectorp node) do (setf node (aref node (ldb (byte 4 shift) hash)))
        finally (return (and node (= hash (binding-hash (car node)))
                             (find k node :key (lambda (b) (car (binding-pair b))) :test #'same)))))
(defun table-pair (tab k)
  (let ((b (find-binding tab k (key-hash k))))
    (when b (binding-pair b))))

(defun change-trie (node hash prior new &optional (shift 0))
  (cond
    ((vectorp node)
     (let* ((copy (copy-seq node)) (i (ldb (byte 4 shift) hash)))
       (setf (aref copy i) (change-trie (aref node i) hash prior new (+ shift 4)))
       (when (or new (some #'identity copy)) copy)))
    ((and node (/= hash (binding-hash (car node))))
     (let ((branch (make-array 16 :initial-element nil))
           (i (ldb (byte 4 shift) hash))
           (j (ldb (byte 4 shift) (binding-hash (car node)))))
       (setf (aref branch j) node
             (aref branch i) (change-trie (aref branch i) hash prior new (+ shift 4)))
       branch))
    ((not new) (remove prior node))
    (prior (substitute new prior node))
    (t (cons new node))))

(defun insert (tab key value)
  (let* ((hash (key-hash key)) (prior (find-binding tab key hash))
         (dict (table-dict tab)) (order (table-order tab)))
    (when (and prior (or (not dict) (eql value (cdr (binding-pair prior)))))
      (return-from insert tab))
    (let* ((slot (if prior (binding-slot prior) (list-size order)))
           (pair (cons (if prior (car (binding-pair prior)) key) value))
           (new (binding hash slot pair)))
      (table dict
             (if prior (page-update order slot pair) (join-lists order (vector pair)))
             (change-trie (table-root tab) hash prior new)
             (if prior (table-count tab) (1+ (table-count tab)))
             (table-start tab)
             (if prior (table-hash tab) (logxor hash (table-hash tab)))))))

(defun remove-key (tab key)
  (let* ((hash (key-hash key)) (prior (find-binding tab key hash)))
    (unless prior (return-from remove-key tab))
    (let* ((dict (table-dict tab)) (count (1- (table-count tab)))
           (order (page-update (table-order tab) (binding-slot prior) nil)))
      ;; Bound retained holes and release dead branches. Rebuild only after
      ;; enough removals to amortize a pass over the surviving entries.
      (if (< (* 2 count) (list-size order))
          (let ((out (table dict)))
            (map-items (lambda (p) (when p (setf out (insert out (car p) (cdr p))))) order)
            out)
          (table dict order (change-trie (table-root tab) hash prior nil) count
                 (loop for i from (table-start tab) when (element-at order i) return i)
                 (logxor hash (table-hash tab)))))))
