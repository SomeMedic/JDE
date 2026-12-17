fun fare(stops: Int): Int = if (stops <= 0) 0 else 100 + 30 * minOf(stops, 10)
