pub fn fare(stops: i32) -> i32 {
    if stops <= 0 {
        return 0;
    }
    100 + 30 * stops.min(10)
}

#[test]
fn distance_and_cap() {
    for (stops, expected) in [(-1, 0), (0, 0), (1, 130), (4, 220), (10, 400), (11, 400)] {
        assert_eq!(fare(stops), expected, "stops={stops}");
    }
}
