package main

import (
	"fmt"
	"sort"
)

func main() {
	xs := []int{}
	seed := 11
	for i := 0; i < 300000; i++ {
		seed = (seed * 48271) % 2147483647
		xs = append(xs, seed%100000)
	}
	sorted := append([]int{}, xs...)
	sort.Ints(sorted)
	doubled := make([]int, 0, len(sorted))
	for _, x := range sorted {
		doubled = append(doubled, x*2)
	}
	big := []int{}
	for _, x := range doubled {
		if x > 100000 {
			big = append(big, x)
		}
	}
	total := 0
	for _, x := range big {
		total = (total + x) % 1000000007
	}
	fmt.Printf("first %d %d\nlast %d\nbig %d\ntotal %d\n", sorted[0], sorted[1], sorted[len(sorted)-1], len(big), total)
}
