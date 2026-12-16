package main

import (
	"fmt"
	"strconv"
	"strings"
	"time"
)

func corpus(korean bool, n int) string {
	lines := make([]string, 0, n)
	for i := 0; i < n; i++ {
		if korean {
			lines = append(lines, "줄 "+strconv.Itoa(i)+" 알파 베타 감마 델타 "+strconv.Itoa(i%97))
		} else {
			lines = append(lines, "line "+strconv.Itoa(i)+" alpha beta gamma delta "+strconv.Itoa(i%97))
		}
	}
	return strings.Join(lines, "\n")
}

func run(name string, korean bool) {
	n := 300000
	text := corpus(korean, n)
	pat := "delta"
	prefix := "line 1"
	if korean {
		pat = "델타"
		prefix = "줄 1"
	}
	t := time.Now()
	lap := func(what string, v int) {
		fmt.Printf("%s %s %d %d\n", name, what, v, time.Since(t).Milliseconds())
		t = time.Now()
	}
	lines := strings.Split(text, "\n")
	total := 0
	for _, l := range lines {
		total += len(l)
	}
	lap("splitLen", total)
	hits := 0
	at := 0
	for {
		k := strings.Index(text[at:], pat)
		if k < 0 {
			break
		}
		hits++
		at += k + 1
		for at < len(text) && !validStart(text, at) {
			at++
		}
	}
	lap("indexOf", hits)
	sum := 0
	for i := 0; i < len(text); i++ {
		sum = (sum + int(text[i])) % 1000003
	}
	lap("codePointAt", sum)
	sl := 0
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
	lap("slice", sl)
	sw := 0
	for _, l := range lines {
		if strings.HasPrefix(l, prefix) {
			sw++
		}
		if strings.Contains(l, pat) {
			sw++
		}
	}
	lap("startsIncl", sw)
	up := 0
	for _, l := range lines {
		up += len(strings.ToUpper(l))
	}
	lap("toUpper", up)
}

func validStart(s string, i int) bool { return s[i]&0xC0 != 0x80 }

func main() {
	run("ascii", false)
	run("korean", true)
}
