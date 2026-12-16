package main

import (
	"fmt"
	"sort"
)

// Go has no sorted map: a map plus a sort of the keys at the end.
func main() {
	m := map[int]int{}
	seed := 7
	for i := 0; i < 500000; i++ {
		seed = (seed * 48271) % 2147483647
		m[seed%1000000] = i
	}
	hits := 0
	for i := 0; i < 500000; i++ {
		seed = (seed * 48271) % 2147483647
		if _, ok := m[seed%1000000]; ok {
			hits++
		}
	}
	keys := make([]int, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	sort.Ints(keys)
	sum, n := 0, 0
	for _, k := range keys {
		sum += (k%1000)*(m[k]%1000) + n
		n++
	}
	fmt.Printf("%d %d %d\n", len(m), hits, sum)
}
