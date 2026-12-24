/// The colour of a slope: 0 to 4 down, 5 flat, 6 to 10 up, and 11 for an unknown one.
enum RouteGrade {
    static func band(_ grade: Double?) -> Int {
        guard let grade, grade.isFinite else { return 11 }
        let magnitude = (abs(grade) * 10).rounded() / 10
        let level = [3.0, 6, 10, 15, 20].filter { magnitude >= $0 }.count
        return 5 + (grade < 0 ? -level : level)
    }
}
