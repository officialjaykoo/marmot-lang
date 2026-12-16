package main

import (
	"fmt"
	"slices"
	"time"
)

type P struct {
	id   int
	x, y float64
	w    int
}

func main() {
	n := 1000000
	t := time.Now()
	lap := func(what string, v int64, extra ...int) {
		fmt.Printf("rec %s %d %d\n", what, v, time.Since(t).Milliseconds())
		t = time.Now()
	}
	ps := []P{}
	for i := 0; i < n; i++ {
		ps = append(ps, P{i, float64(i%1000) * 0.5, float64(i%777) * 0.25, (i * 7919) % 1009})
	}
	lap("build", int64(len(ps)))
	s := 0.0
	for r := 0; r < 5; r++ {
		for _, p := range ps {
			s += p.x*p.y + float64(p.w)
		}
	}
	lap("forOf", int64(s))
	h := 0
	for r := 0; r < 5; r++ {
		for i := 0; i < len(ps); i++ {
			h += ps[i].w
		}
	}
	lap("indexed", int64(h))
	moved := make([]P, len(ps))
	for i, p := range ps {
		moved[i] = P{p.id, p.x + 1, p.y - 1, p.w}
	}
	m := 0.0
	for _, p := range moved {
		m += p.x - p.y
	}
	lap("map", int64(m))
	big := []P{}
	for _, p := range ps {
		if p.w > 500 {
			big = append(big, p)
		}
	}
	lap("filter", int64(len(big)))
	sorted := make([]P, len(ps))
	copy(sorted, ps)
	slices.SortStableFunc(sorted, func(a, b P) int {
		if a.w != b.w {
			return a.w - b.w
		}
		return a.id - b.id
	})
	lap("sort", int64(n))
}
