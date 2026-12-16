package main

import "fmt"

func fill(n int, seed int64) []float64 {
	t := make([]float64, n)
	x := seed
	for i := 0; i < n; i++ {
		x = (x * 16807) % 2147483647
		t[i] = (float64(x%2001)/1000 - 1) * 0.05
	}
	return t
}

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

func addRow(a, row []float64, m, n int) []float64 {
	out := make([]float64, m*n)
	for i := 0; i < m; i++ {
		for j := 0; j < n; j++ {
			out[i*n+j] = a[i*n+j] + row[j]
		}
	}
	return out
}

func forward(x, w1, b1, w2, b2 []float64, batch int) []float64 {
	h := addRow(matmul(x, w1, batch, 784, 512), b1, batch, 512)
	for i := range h {
		if h[i] < 0 {
			h[i] = 0
		}
	}
	return addRow(matmul(h, w2, batch, 512, 10), b2, batch, 10)
}

func main() {
	batch := 256
	x := fill(batch*784, 1)
	w1 := fill(784*512, 2)
	b1 := fill(512, 3)
	w2 := fill(512*10, 4)
	b2 := fill(10, 5)
	logits := forward(x, w1, b1, w2, b2, batch)
	for round := 1; round < 4; round++ {
		logits = forward(x, w1, b1, w2, b2, batch)
	}
	counts := make([]int, 10)
	for i := 0; i < batch; i++ {
		best := 0
		for j := 1; j < 10; j++ {
			if logits[i*10+j] > logits[i*10+best] {
				best = j
			}
		}
		counts[best]++
	}
	sum := 0.0
	for i := range logits {
		sum += logits[i]
	}
	fmt.Printf("classes %d,%d,%d,%d,%d,%d,%d,%d,%d,%d\nsum %.9f\nfirst %.12f\n",
		counts[0], counts[1], counts[2], counts[3], counts[4], counts[5], counts[6], counts[7], counts[8], counts[9],
		sum, logits[0])
}
