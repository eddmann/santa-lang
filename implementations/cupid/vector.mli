(** Persistent vector. Arrays crossing this interface are copied. *)
type 'a t
val empty : 'a t
val singleton : 'a -> 'a t
val make : int -> 'a -> 'a t
val uniform : 'a t -> 'a option
(* [page n f] is an immutable block of at most 1,024 items. [f] must be
    pure and capture only immutable data. *)
val page : int -> (int -> 'a) -> 'a t
val length : 'a t -> int
val height : 'a t -> int
val append : 'a t -> 'a t -> 'a t
val push : 'a t -> 'a -> 'a t
val of_list : 'a list -> 'a t
val of_array : 'a array -> 'a t
val get : 'a t -> int -> 'a
val set : 'a t -> int -> 'a -> 'a t
val slice : 'a t -> int -> int -> 'a t
val reverse : 'a t -> 'a t
val iter : ('a -> unit) -> 'a t -> unit
val to_list : 'a t -> 'a list
val to_array : 'a t -> 'a array
val equal : ('a -> 'a -> bool) -> 'a t -> 'a t -> bool

module Builder : sig
  type 'a builder
  val create : 'a t -> 'a builder
  val add : 'a builder -> 'a -> unit
  val splice : 'a builder -> 'a t -> unit
  val finish : 'a builder -> 'a t
end
