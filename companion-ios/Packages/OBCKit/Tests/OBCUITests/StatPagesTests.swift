import OBCDomain
import Testing

@Suite struct StatPagesTests {
    @Test func aWideFieldStartsARowAndTheListAPage() {
        let pages = StatPages([.speed, .clock, .waypoints, .power])
        #expect(pages.starts == [0, 2, 6, 12])
        #expect(pages.count == 3)
        #expect(StatPages([]).count == 1)
    }
    @Test func aNewFieldTakesTheFreePlaceItFits() {
        #expect(StatPages([.speed, .clock]).free == [1, 4, 5])
        #expect(StatPages.adding(.power, at: 1, to: [.speed, .clock]) == [.speed, .power, .clock])
        #expect(StatPages.adding(.power, at: 4, to: [.speed, .clock]) == [.speed, .clock, .power])
        #expect(StatPages.adding(.water, at: 1, to: [.speed, .clock]) == [.speed, .clock, .water])
        #expect(StatPages.adding(.power, at: 0, to: []) == [.power])
    }
    @Test func aFieldMovesToTheCellUnderTheFinger() {
        let fields: [StatField] = [.speed, .averageSpeed, .ridden, .toGo, .climbed, .toClimb]
        #expect(StatPages.moving(.toClimb, to: 0, in: fields) == [.toClimb, .speed, .averageSpeed, .ridden, .toGo, .climbed])
        #expect(StatPages.moving(.speed, to: 3, in: fields) == [.averageSpeed, .ridden, .toGo, .speed, .climbed, .toClimb])
        #expect(StatPages.moving(.clock, to: 2, in: [.speed, .power, .grade, .cadence, .clock]) == [.speed, .power, .clock, .grade, .cadence])
        #expect(StatPages.moving(.speed, to: 40, in: fields).last == .speed)
        // It stays behind the wide one, although there is a free cell before.
        #expect(StatPages.moving(.speed, to: 4, in: [.speed, .power, .clock]) == [.power, .clock, .speed])
    }
    @Test func theCellsCoverEveryField() {
        #expect(StatField.allCases.count == 27)
        #expect(StatField.allCases.filter { $0.cells == 2 }.count == 10)
    }
}
