package main

import "fmt"

type Tree struct {
	value       int
	left, right *Tree
}

func fib(n int) int {
	if n < 2 {
		return n
	}
	return fib(n-1) + fib(n-2)
}

func build(depth, v int) *Tree {
	if depth == 0 {
		return nil
	}
	return &Tree{v, build(depth-1, v*2), build(depth-1, v*2+1)}
}

func sum(t *Tree) int {
	if t == nil {
		return 0
	}
	return t.value + sum(t.left) + sum(t.right)
}

func main() {
	t := build(20, 1)
	fmt.Printf("fib %d\ntree %d\n", fib(35), sum(t))
}
