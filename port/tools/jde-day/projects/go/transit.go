package main

func fare(stops int) int {
	if stops <= 0 {
		return 0
	}
	return 100 + 30*min(stops, 10)
}
