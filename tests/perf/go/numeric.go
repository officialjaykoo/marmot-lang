package main

import "fmt"

func main() {
	n := 5000000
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
	x := 0.0
	for i := 1; i <= 5000000; i++ {
		x += 1 / (float64(i) * float64(i))
	}
	fmt.Printf("primes %d\nbasel %.9f\n", count, x)
}
