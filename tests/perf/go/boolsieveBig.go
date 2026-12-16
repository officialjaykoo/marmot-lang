package main

import "fmt"

func main() {
	n := 200000000
	flags := make([]bool, n+1)
	for i := range flags {
		flags[i] = true
	}
	count := 0
	for i := 2; i <= n; i++ {
		if flags[i] {
			count++
			for j := i * 2; j <= n; j += i {
				flags[j] = false
			}
		}
	}
	fmt.Printf("primes %d\n", count)
}
