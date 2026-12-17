fun main() {
    val cases = listOf(-1 to 0, 0 to 0, 1 to 130, 4 to 220, 10 to 400, 11 to 400)
    for ((stops, expected) in cases) {
        check(fare(stops) == expected) { "Unexpected fare for $stops stops" }
    }
}
