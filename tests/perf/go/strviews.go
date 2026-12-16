package main

import (
	"fmt"
	"strconv"
	"strings"
	"time"
)

func main() {
	lines0 := make([]string, 0, 300000)
	for i := 0; i < 300000; i++ {
		lines0 = append(lines0, "line "+strconv.Itoa(i)+" alpha beta gamma delta "+strconv.Itoa(i%97))
	}
	text := strings.Join(lines0, "\n")
	lines := strings.Split(text, "\n")
	padded := make([]string, 0, len(lines))
	for _, l := range lines {
		padded = append(padded, "  \t"+l+"  ")
	}
	t := time.Now()
	lap := func(what string, v int) {
		fmt.Printf("str %s %d %d\n", what, v, time.Since(t).Milliseconds())
		t = time.Now()
	}
	total := 0
	for r := 0; r < 3; r++ {
		for _, l := range strings.Split(text, "\n") {
			total += len(l)
		}
	}
	lap("splitLines", total)
	words := 0
	for i := 0; i < 100000; i++ {
		ws := strings.Split(lines[i], " ")
		words += len(ws)
		if len(ws) > 6 {
			words += len(ws[6])
		}
	}
	lap("splitWords", words)
	sl := 0
	for r := 0; r < 3; r++ {
		for _, l := range lines {
			b := l
			if len(b) > 10 {
				b = b[2:10]
			} else if len(b) > 2 {
				b = b[2:]
			} else {
				b = ""
			}
			sl += len(b)
		}
	}
	lap("sliceShort", sl)
	tl := 0
	for r := 0; r < 3; r++ {
		for _, l := range lines {
			tail := ""
			if len(l) > 5 {
				tail = l[5:]
			}
			if strings.HasPrefix(tail, "1") {
				tl++
			}
			tl += len(tail)
		}
	}
	lap("sliceTail", tl)
	tr := 0
	for r := 0; r < 3; r++ {
		for _, l := range padded {
			tr += len(strings.TrimSpace(l))
		}
	}
	lap("trim", tr)
	num := 0
	for _, l := range lines {
		e := strings.Index(l[5:], " ") + 5
		num += (len(l[5:e]) + e) % 7
	}
	lap("field", num)
	rest := strings.Join(lines[:6000], "\n")
	eaten := 0
	for len(rest) > 0 {
		k := strings.Index(rest, "\n")
		if k < 0 {
			eaten += len(rest)
			break
		}
		eaten += k
		rest = rest[k+1:]
	}
	lap("eat", eaten)
	counts := map[string]int{}
	for _, l := range lines {
		k := l
		if len(k) > 12 {
			k = k[:12]
		}
		counts[k]++
	}
	lap("keys", len(counts))
	wide := make([]string, 0, 60000)
	for i := 0; i < 60000; i++ {
		wide = append(wide, strconv.Itoa(i)+" "+strings.Repeat("lorem ipsum dolor sit amet ", 9))
	}
	t = time.Now()
	wl := 0
	for r := 0; r < 3; r++ {
		for _, l := range wide {
			tail := ""
			if len(l) > 8 {
				tail = l[8:]
			}
			if strings.HasPrefix(tail, "o") {
				wl++
			}
			wl += len(tail)
		}
	}
	lap("sliceLong", wl)
}
