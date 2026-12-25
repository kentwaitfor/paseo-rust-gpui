package main // comment
import ("fmt"; m "math")
type T[K comparable, V any] struct { *Base; name, x string `json:"name"`; ch <-chan int }
type I interface { ~int | string; Do(a int, b ...string) (n int, err error) }
const ( A = iota; B = 1 << 3; C = 0x1p-2; D = 'x'; E = 2i )
var x, y = map[string][]int{"a": {1, 2}}, func(a *int) bool { return *a &^ 1 == nil }
func (t *T[K, V]) Method(k K) (V, error) {
	defer func() { recover() }(); go t.run(k)
	for i, v := range x { if v, ok := x["a"]; !ok { continue } else if i > 1 { goto end } }
	switch y := any(x).(type) { case int, string: fallthrough; default: break }
	select { case v := <-t.ch: fmt.Println(v, "a\n") ; case t.ch <- 1: }
end:
	x++
	return true, nil
}
