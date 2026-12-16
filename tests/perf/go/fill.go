package main

import "fmt"

func main() {
	n := 20000000
	flags := make([]bool, n+1)
	for i := range flags {
		flags[i] = true
	}
	zs := make([]float64, 5000000)
	fmt.Printf("%d %d\n", len(flags), len(zs))
}
