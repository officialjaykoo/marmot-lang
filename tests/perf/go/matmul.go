package main

import "fmt"

func fill(n int, seed int64) []float64 {
	t := make([]float64, n)
	x := seed
	for i := 0; i < n; i++ {
		x = (x * 16807) % 2147483647
		t[i] = float64(x%2001)/1000 - 1
	}
	return t
}

// c[i][j] = sum over p ascending of a[i][p]*b[p][j]: the order of the TS triple loop, with the
// loops arranged i, p, j (cache friendly; each element still adds its products in p order).
func matmul(a, b []float64, m, k, n int) []float64 {
	c := make([]float64, m*n)
	for i := 0; i < m; i++ {
		row := c[i*n : (i+1)*n]
		for p := 0; p < k; p++ {
			av := a[i*k+p]
			brow := b[p*n : (p+1)*n]
			for j := range row {
				row[j] += av * brow[j]
			}
		}
	}
	return c
}

func main() {
	n := 512
	a := fill(n*n, 1)
	b := fill(n*n, 2)
	c := matmul(a, b, n, n, n)
	for round := 1; round < 3; round++ {
		c = matmul(c, b, n, n, n)
		for i := range c {
			c[i] = c[i] / 512
		}
	}
	sum := 0.0
	for i := range c {
		sum += c[i]
	}
	fmt.Printf("sum %.9f\nfirst %.12f\nlast %.12f\n", sum, c[0], c[len(c)-1])
}
