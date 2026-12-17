func fare(_ stops: Int) -> Int {
    stops > 0 ? 100 + 30 * min(stops, 10) : 0
}
