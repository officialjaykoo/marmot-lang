package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"math"
	"os"
	"unicode/utf16"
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

func u16(s string) int { return len(utf16.Encode([]rune(s))) }

func main() {
	phase := "all"
	if len(os.Args) > 1 {
		phase = os.Args[1]
	}
	path := "iolines2.out.jsonl"
	head := ""
	if phase != "read" {
		f, err := os.Create(path)
		if err != nil {
			panic(err)
		}
		w := bufio.NewWriterSize(f, 1<<20)
		total := 0
		for _, r := range make_(100000) {
			line, _ := json.Marshal(r)
			w.Write(line)
			w.WriteByte('\n')
			total += len(line) + 1
		}
		w.Flush()
		f.Close()
		head = fmt.Sprintf("%d %d", total, total)
	}
	sum, names, active, count := 0.0, 0, 0, 0
	if phase != "write" {
		in, err := os.Open(path)
		if err != nil {
			panic(err)
		}
		sc := bufio.NewScanner(in)
		sc.Buffer(make([]byte, 1<<20), 1<<26)
		var d []Rec
		for sc.Scan() {
			if len(sc.Bytes()) == 0 {
				continue
			}
			var x Rec
			if err := json.Unmarshal(sc.Bytes(), &x); err != nil {
				panic(err)
			}
			d = append(d, x)
		}
		for _, x := range d {
			sum += math.Round(x.Score*100) + x.Meta.Rank + float64(len(x.Tags))
			names += u16(x.Name)
			if x.Active {
				active++
			}
			count++
		}
	}
	fmt.Printf("%s\ncount %d sum %d names %d active %d\n", head, count, int64(sum), names, active)
}
