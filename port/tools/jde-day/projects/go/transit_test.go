package main

import "testing"

func TestDistanceAndCap(t *testing.T) {
	for _, tc := range [][2]int{{-1, 0}, {0, 0}, {1, 130}, {4, 220}, {10, 400}, {11, 400}} {
		if got := fare(tc[0]); got != tc[1] {
			t.Errorf("fare(%d) = %d, want %d", tc[0], got, tc[1])
		}
	}
}
