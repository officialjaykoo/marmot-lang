package main

import "fmt"

func main() {
	q := make([]int, 0, 1024)
	head := 0
	for i := 0; i < 1000; i++ {
		q = append(q, i)
	}
	sum := 0
	for i := 0; i < 3000000; i++ {
		x := q[head]
		head++
		if head > 4096 && head*2 > len(q) {
			q = append(q[:0], q[head:]...)
			head = 0
		}
		sum += x % 1000
		q = append(q, (x*31+7)%1000003)
		if i%4 == 0 {
			q = append(q, x%977)
		}
	}
	fmt.Printf("%d %d\n", sum, len(q)-head)
}
