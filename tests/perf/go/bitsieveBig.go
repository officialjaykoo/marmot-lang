package main

import "fmt"

func main() {
	n := 200000000
	flags := make([]uint64, (n+1+63)/64)
	for i := range flags {
		flags[i] = ^uint64(0)
	}
	if r := (n + 1) % 64; r != 0 {
		flags[len(flags)-1] = (uint64(1) << r) - 1
	}
	count := 0
	for i := 2; i <= n; i++ {
		if flags[i>>6]>>(uint(i)&63)&1 == 1 {
			count++
			for j := i * 2; j <= n; j += i {
				flags[j>>6] &^= uint64(1) << (uint(j) & 63)
			}
		}
	}
	fmt.Printf("primes %d\n", count)
}
