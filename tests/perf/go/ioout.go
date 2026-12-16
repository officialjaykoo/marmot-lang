package main

import (
	"bufio"
	"os"
	"strconv"
)

func main() {
	w := bufio.NewWriterSize(os.Stdout, 64*1024)
	for i := 0; i < 1000000; i++ {
		w.WriteString("line " + strconv.Itoa(i) + " " + strconv.Itoa((i*7)%13) + "\n")
	}
	w.Flush()
}
