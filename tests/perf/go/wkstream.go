// Streaming through goroutines: 400k lines written with a bufio.Writer, read back whole and
// split, sent in chunks of 10k lines to 4 goroutines (round robin); each parses its lines and
// sends a summary; main writes one JSON line per chunk, in order, with a bufio.Writer.
package main

import (
	"bufio"
	"fmt"
	"os"
	"strconv"
	"strings"
)

type job struct {
	chunk int
	lines []string
}

type stat struct {
	chunk, count, hash int
	longest           string
	sum               float64
}

var words = []string{"alpha", "be", "gamma", "delta", "epsilon", "z", "omicron"}

func summarize(j job) stat {
	s := stat{chunk: j.chunk}
	for _, line := range j.lines {
		parts := strings.Split(line, ",")
		name, word := parts[0], parts[2]
		v, _ := strconv.ParseFloat(parts[1], 64)
		s.sum += v
		for i := 0; i < len(name); i++ {
			s.hash = (s.hash*31 + int(name[i])) % 1000003
		}
		if len(word) > len(s.longest) {
			s.longest = word
		}
		s.count++
	}
	return s
}

func main() {
	f, _ := os.Create("wkstream.in.txt")
	w := bufio.NewWriterSize(f, 1<<20)
	seed := 7
	for i := 0; i < 400000; i++ {
		seed = (seed * 48271) % 2147483647
		fmt.Fprintf(w, "user-%d,%d,%s\n", i, seed%100000, words[seed%7])
	}
	w.Flush()
	f.Close()
	data, _ := os.ReadFile("wkstream.in.txt")
	lines := strings.Split(strings.TrimSuffix(string(data), "\n"), "\n")
	const size = 10000
	var ins [4]chan job
	var outs [4]chan stat
	for k := 0; k < 4; k++ {
		ins[k] = make(chan job, 64)
		outs[k] = make(chan stat, 64)
		go func(in chan job, out chan stat) {
			for j := range in {
				out <- summarize(j)
			}
		}(ins[k], outs[k])
	}
	chunks := (len(lines) + size - 1) / size
	for c := 0; c < chunks; c++ {
		end := min((c+1)*size, len(lines))
		ins[c%4] <- job{c, lines[c*size : end]}
	}
	of, _ := os.Create("wkstream.out.jsonl")
	out := bufio.NewWriterSize(of, 1<<20)
	total := 0.0
	hash := 0
	bytes := 0
	for c := 0; c < chunks; c++ {
		s := <-outs[c%4]
		n, _ := fmt.Fprintf(out, "{\"chunk\":%d,\"count\":%d,\"hash\":%d,\"longest\":\"%s\",\"sum\":%.0f}\n", s.chunk, s.count, s.hash, s.longest, s.sum)
		bytes += n
		total += s.sum
		hash = (hash*31 + s.hash) % 1000003
	}
	out.Flush()
	of.Close()
	fmt.Printf("chunks %d lines %d total %.0f hash %d bytes %d\n", chunks, len(lines), total, hash, bytes)
}
