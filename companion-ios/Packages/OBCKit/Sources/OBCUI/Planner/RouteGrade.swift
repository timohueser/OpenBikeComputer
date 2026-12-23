import Foundation
import OBCDomain

struct RouteGrade {
    struct Sample {
        let distance: Double
        let elevation: Double?
    }
    let samples: [Sample]
    let grades: [Double?]

    /// `line` measures `routePoints`, gaps included.
    init(routePoints: [RoutePoint], line: MeasuredLine? = nil) {
        let line = line ?? MeasuredLine(routePoints: routePoints)
        self.init(samples: zip(line.vertices, routePoints).map {
            Sample(distance: $0.0.distance, elevation: $0.1.elevationIncomplete ? nil : $0.1.elevationMeters)
        })
    }

    // Matches the desktop's 100 m window, shortened at ends and gaps; fragments below 20 m stay unknown.
    init(samples: [Sample]) {
        self.samples = samples
        var grades = [Double?](repeating: nil, count: max(0, samples.count - 1))
        var start = 0
        while start < samples.count {
            guard samples[start].elevation != nil else { start += 1; continue }
            var end = start
            while end + 1 < samples.count, samples[end + 1].elevation != nil { end += 1 }
            var left = start, right = start
            func elevation(_ index: Int, at distance: Double) -> Double {
                let next = min(index + 1, end), length = samples[next].distance - samples[index].distance
                let fraction = length > 0 ? (distance - samples[index].distance) / length : 0
                return samples[index].elevation! + fraction * (samples[next].elevation! - samples[index].elevation!)
            }
            for index in start..<end {
                guard samples[index + 1].distance > samples[index].distance else { continue }
                let middle = (samples[index].distance + samples[index + 1].distance) / 2
                let from = max(samples[start].distance, middle - 50), to = min(samples[end].distance, middle + 50)
                while left < end - 1, samples[left + 1].distance <= from { left += 1 }
                while right < end - 1, samples[right + 1].distance <= to { right += 1 }
                if to - from >= 20 { grades[index] = (elevation(right, at: to) - elevation(left, at: from)) / (to - from) * 100 }
            }
            start = end + 1
        }
        self.grades = grades
    }

    static func band(_ grade: Double?) -> Int {
        guard let grade, grade.isFinite else { return 11 }
        let magnitude = (abs(grade) * 10).rounded() / 10
        let level = [3.0, 6, 10, 15, 20].filter { magnitude >= $0 }.count
        return 5 + (grade < 0 ? -level : level)
    }
}
