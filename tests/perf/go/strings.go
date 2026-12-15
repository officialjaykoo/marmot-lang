package main

import (
	"fmt"
	"strconv"
	"strings"
)

func main() {
	words := []string{"alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"}
	parts := []string{}
	seed := int64(7)
	for i := 0; i < 70000; i++ {
		seed = (seed * 48271) % 2147483647
		parts = append(parts, words[seed%8])
	}
	text := strings.Join(parts, " ")
	vowels, spaces := 0, 0
	sum := int64(0)
	for i := 0; i < len(text); i++ {
		c := text[i]
		if c == 'a' || c == 'e' || c == 'i' || c == 'o' || c == 'u' {
			vowels++
		}
		if c == ' ' {
			spaces++
		}
		sum = (sum + int64(c)*int64(i%7)) % 1000000007
	}
	acc := ""
	for i := 0; i < 20000; i++ {
		acc += strconv.Itoa(i % 10)
	}
	fmt.Printf("length %d\nvowels %d\nspaces %d\nchecksum %d\nacc %d %s\n", len(text), vowels, spaces, sum, len(acc), acc[:12])
}
