import XCTest
@testable import Routes

final class TransitTests: XCTestCase {
    func testDistanceAndCap() {
        for (stops, expected) in [(-1, 0), (0, 0), (1, 130), (4, 220), (10, 400), (11, 400)] {
            XCTAssertEqual(fare(stops), expected, "stops=\(stops)")
        }
    }
}
