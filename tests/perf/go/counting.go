package main

import "fmt"

func main() {
	counts := map[string]int{}
	seed := 5
	for i := 0; i < 400000; i++ {
		seed = (seed * 48271) % 2147483647
		key := fmt.Sprintf("w%d", seed%5000)
		counts[key]++
	}
	best, bestKey := 0, ""
	for k, v := range counts {
		if v > best || (v == best && k < bestKey) {
			best, bestKey = v, k
		}
	}
	fmt.Printf("distinct %d\nbest %s %d\n", len(counts), bestKey, best)
}
