package main
import ("fmt";"sort")
type Item struct{ id, key int; name string }
func main() {
	items := make([]Item, 0)
	for i := 0; i < 300000; i++ { items = append(items, Item{i, (i * 7919) % 1000003, fmt.Sprintf("n%d", i)}) }
	sort.SliceStable(items, func(a, b int) bool { return items[a].key < items[b].key })
	h := 0
	for i := 0; i < len(items); i += 1000 { h += items[i].id }
	fmt.Printf("%d %d %d\n", items[0].id, items[299999].id, h)
}
