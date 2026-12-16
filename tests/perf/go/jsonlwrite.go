package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
)

type Meta struct {
	Rank  float64 `json:"rank"`
	Ratio float64 `json:"ratio"`
}

type Rec struct {
	Active bool     `json:"active"`
	ID     float64  `json:"id"`
	Meta   Meta     `json:"meta"`
	Name   string   `json:"name"`
	Score  float64  `json:"score"`
	Tags   []string `json:"tags"`
}

func make_(n int) []Rec {
	out := make([]Rec, 0, n)
	seed := 7
	for i := 0; i < n; i++ {
		seed = (seed * 48271) % 2147483647
		q := seed % 100000
		name := fmt.Sprintf("user-%d-%d", i, q)
		if i%97 == 0 {
			name = fmt.Sprintf("user \"%d\" é", i)
		}
		out = append(out, Rec{
			Active: q%3 == 0,
			ID:     float64(i),
			Meta:   Meta{Rank: float64(q % 1000), Ratio: float64(q%977) / 1000},
			Name:   name,
			Score:  float64(q) / 100,
			Tags:   []string{fmt.Sprintf("t%d", q%10), fmt.Sprintf("g%d", q%7)},
		})
	}
	return out
}


func main() {
	path := "jsonlwrite.out.jsonl"
	f, err := os.Create(path)
	if err != nil {
		panic(err)
	}
	w := bufio.NewWriterSize(f, 1<<20)
	enc := json.NewEncoder(w)
	enc.SetEscapeHTML(false)
	for _, r := range make_(300000) {
		if err := enc.Encode(r); err != nil {
			panic(err)
		}
	}
	w.Flush()
	f.Close()
	st, _ := os.Stat(path)
	fmt.Printf("%d %d\n", st.Size(), st.Size())
}
