#lang santa
let squares = _ |> map(|x| x * x)
part_one: 1..=6 |> squares |> sum
part_two: [1, 2, 3] |> fold(1, *)
test: {
  part_one: 91
  part_two: 6
}
