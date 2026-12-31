#if DEBUG
import Testing
@testable import OBCUI

struct RouteGradeTests {
    @Test func colorsMatchDesktopThresholdsInBothDirections() {
        let grades: [Double?] = [-50, -20, -15, -10, -6, -3, 0, 3, 6, 10, 15, 20, 50, nil]
        #expect(grades.map(RouteGrade.band) == [0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 10, 11])
        for grade in [2.94, 2.96, 6, 9.99999, 15, 19.96, 50] {
            #expect(RouteGrade.band(-grade) + RouteGrade.band(grade) == 10)
        }
    }
}
#endif
