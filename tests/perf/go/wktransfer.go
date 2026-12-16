// A 4M-element []float64 goes to a goroutine and back 20 times (the slice is passed, no copy);
// the goroutine doubles it in place each time.
package main

import "fmt"

func main() {
	n := 4000000
	buf := make([]float64, n)
	for i := 0; i < n; i++ {
		buf[i] = float64(i % 1000)
	}
	in := make(chan []float64)
	out := make(chan []float64)
	go func() {
		for t := range in {
			for i := range t {
				t[i] = t[i] * 2
			}
			out <- t
		}
	}()
	for k := 0; k < 20; k++ {
		in <- buf
		buf = <-out
	}
	close(in)
	sum := 0.0
	for i := 0; i < n; i++ {
		sum += buf[i]
	}
	fmt.Printf("length %d sum %.0f\n", len(buf), sum)
}
