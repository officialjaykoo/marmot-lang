// 200k round trips of a small message to one goroutine (unbuffered channels).
package main

import "fmt"

func main() {
	in := make(chan int)
	out := make(chan int)
	go func() {
		for n := range in {
			out <- n + 1
		}
	}()
	sum := 0
	for i := 0; i < 200000; i++ {
		in <- i
		sum += <-out
	}
	close(in)
	fmt.Printf("sum %d\n", sum)
}
