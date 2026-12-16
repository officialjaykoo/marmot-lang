package main

import (
	"container/heap"
	"fmt"
)

type item struct {
	key  int
	item int
}
type pq []item

func (p pq) Len() int           { return len(p) }
func (p pq) Less(i, j int) bool { return p[i].key > p[j].key }
func (p pq) Swap(i, j int)      { p[i], p[j] = p[j], p[i] }
func (p *pq) Push(x any)        { *p = append(*p, x.(item)) }
func (p *pq) Pop() any {
	old := *p
	n := len(old)
	x := old[n-1]
	*p = old[:n-1]
	return x
}

func main() {
	h := &pq{}
	seed := 7
	for i := 0; i < 1000000; i++ {
		seed = (seed * 48271) % 2147483647
		heap.Push(h, item{seed % 100000, i})
	}
	sum := 0
	for i := 0; i < 1000000; i++ {
		t := heap.Pop(h).(item)
		sum += t.key * ((i % 7) + 1)
	}
	fmt.Printf("%d %d\n", sum, h.Len())
}
