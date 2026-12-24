import Foundation
import OBCDomain
import OBCPlanner
import Testing
@testable import OBCUI

/// The search of the planner with the script of the web planner in place, and a service that answers from a list.
@MainActor
struct PlannerSearchTests {
    private let view = [8.0, 46.5, 8.5, 47.0]

    private func search(_ source: SearchSource, hasRoute: Bool = false) async -> PlannerSearch {
        let model = PlannerModel(service: source)
        if hasRoute {
            model.setRoute(through: [place("a", 47.1, 8.2), place("b", 47.2, 8.3)])
            await model.calculateRoute()
        }
        let search = PlannerSearch(model: model, pause: .zero)
        search.surroundings = { [view] in .init(view: view) }
        return search
    }
    private func place(_ id: String, _ latitude: Double, _ longitude: Double) -> MapPlace {
        MapPlace(id: id, name: id, coordinate: .init(latitude: latitude, longitude: longitude))
    }

    @Test func aKindSearchesTheViewAtOnce() async throws {
        let source = SearchSource([#"{"type":"places","results":[\#(fountain)],"area":"In this map view"}"#]), search = await search(source)
        try await choose("Water", in: .find, of: search)
        #expect(search.stage == .map && search.bar.find == "Water" && search.bar.usesView)
        #expect(search.found?.rows.map(\.place.id) == ["n1"] && search.found?.title == "1 place" && search.found?.area == "In this map view")
        // A place without a name of its own does not say its kind twice.
        #expect(search.found?.rows.first?.detail == "Sarnen · Obwalden · CH")
        let body = try await lastBody(source)
        #expect(body["view"] as? [Double] == view && (body["request"] as? [String: Any])?["type"] as? String == "places")
        #expect(await source.questions.last?.isSentence == false)
    }

    @Test func aSentenceFillsTheSlotsAndTheNextTileKeepsThem() async throws {
        let bakeries = #"{"type":"places","results":[],"request":{"type":"places","what":["bakery"],"where":{"scope":"view"},"open":{"now":true}}}"#
        let source = SearchSource([bakeries, #"{"type":"places","results":[]}"#]), search = await search(source, hasRoute: true)
        search.open()
        search.submit("a bakery that is open")
        await search.task?.value
        #expect(await source.questions.last?.isSentence == true)
        #expect(search.bar.find == "Bakery" && search.bar.when == "Open now" && search.found?.title == "Nothing found")
        // The list offers other kinds in the place of the bakery, until the rider writes.
        search.open()
        #expect(search.offersKinds)
        search.text += " today"
        #expect(!search.offersKinds)
        try await choose("Whole route", in: .where, of: search)
        #expect(search.bar.find == "Bakery" && search.bar.where == "Whole route" && search.bar.when == "Open now" && search.text.isEmpty)
        let body = try await lastBody(source), plan = try #require(body["plan"] as? [String: Any])
        #expect((plan["points"] as? [Any])?.count == 2 && (plan["coordinates"] as? [Any])?.isEmpty == false)
    }

    @Test func anAreaAloneNeedsNoServiceAndAsksWhatToFind() async throws {
        let source = SearchSource([]), search = await search(source)
        search.open()
        search.submit("near me")
        await search.task?.value
        #expect(search.stage == .list(.find) && search.bar.where == "Near me" && search.bar.request == nil)
        #expect(await source.questions.isEmpty)
    }

    @Test func theSearchAsksForThePositionOnce() async throws {
        let source = SearchSource([location, #"{"type":"places","results":[\#(fountain)],"request":\#(campsites)}"#]), search = await search(source)
        var located = 0
        search.locate = { located += 1; return true }
        search.submit("campsites near me")
        await search.task?.value
        #expect(located == 1 && search.found?.rows.count == 1)

        let refused = SearchSource([location]), other = await self.search(refused)
        other.submit("campsites near me")
        await other.task?.value
        #expect(other.found == nil && other.failure == "Allow the location in Settings to search near you." && !other.isBusy)
    }

    @Test func aRouteInWordsWaitsForItsKey() async throws {
        let answer = #"{"type":"change","description":"Route from A to B","changes":[{"op":"route","points":[{"coordinate":[8.1,46.6],"label":"A"},{"coordinate":[8.2,46.7],"label":"B","source":"n2","kind":"town"}]}],"request":{"type":"change","op":"route"}}"#
        let search = await search(SearchSource([answer]))
        search.submit("from A to B")
        await search.task?.value
        let change = try #require(search.found?.change)
        #expect(change.name == "Route from A to B" && change.places.map(\.name) == ["A", "B"] && change.places.last?.id == "n2")

        let days = await self.search(SearchSource([#"{"type":"change","changes":[{"op":"split","goal":"even"}],"request":{"type":"change","op":"split"}}"#]))
        days.submit("three even days")
        await days.task?.value
        #expect(days.found?.change == nil && days.found?.note == "The app cannot do this with the plan yet.")
    }

    @Test func suggestionsKeepTheOrderOfTheServiceAndHideTheView() async throws {
        let town = #"{"source":"n9","name":"Sarnen","kind":"town","precision":"place","lon":8.24,"lat":46.89,"city":"Sarnen","postcode":"6060","region":"Obwalden","country":"ch"}"#
        let lake = #"{"source":"w9","name":"Sarnersee","kind":"lake","precision":"place","lon":8.22,"lat":46.87,"city":"Sarnen","postcode":"","region":"Obwalden","country":"ch"}"#
        let source = SearchSource([#"{"results":[\#(lake),\#(town)]}"#, #"{"results":[\#(town)]}"#, #"{"type":"places","results":[]}"#]), search = await search(source)
        search.surroundings = { .init(view: [8.0071, 46.5012, 8.4925, 46.9581]) }
        search.open()
        search.text = "Sar"
        await search.suggestTask?.value
        #expect(search.suggestions.map(\.place.name) == ["Sarnersee", "Sarnen"] && !search.completes)
        #expect(search.suggestions.map(\.detail) == ["Lake · Sarnen · Obwalden · CH", "Town · 6060 · Obwalden · CH"])
        let asked = try await lastBody(source)
        #expect(asked["view"] as? [Double] == [8, 46.5, 8.5, 46.96])
        #expect(await search.pick(search.suggestions[1])?.id == "n9")

        // The end of a sentence is completed and searched.
        search.text = "water near Sar"
        await search.suggestTask?.value
        #expect(search.completes && search.text == "water near Sar")
        #expect(await search.pick(search.suggestions[0]) == nil)
        await search.task?.value
        #expect(search.text == "water near Sarnen" && search.bar.where == "Near Sarnen" && search.stage == .map)
    }

    @Test func aMovedMapOffersTheSearchAgainAndClosingForgetsAll() async throws {
        let source = SearchSource(Array(repeating: #"{"type":"places","results":[\#(fountain)]}"#, count: 2)), search = await search(source)
        try await choose("Water", in: .find, of: search)
        search.viewMoved()
        #expect(search.isViewOld)
        search.again()
        await search.task?.value
        #expect(!search.isViewOld && search.found?.rows.count == 1)
        search.open(.where)
        search.leaveList()
        #expect(search.stage == .map)
        search.close()
        #expect(search.stage == .off && search.found == nil && search.bar == SearchBar())
    }

    private func lastBody(_ source: SearchSource) async throws -> [String: Any] {
        let questions = await source.questions
        let question = try #require(questions.last)
        return try #require(try JSONSerialization.jsonObject(with: question.body) as? [String: Any])
    }
    private func choose(_ label: String, in slot: PlannerSearch.Slot, of search: PlannerSearch) async throws {
        search.open(slot)
        for _ in 0..<200 where search.choices.find.isEmpty { try await Task.sleep(for: .milliseconds(5)) }
        let choices = switch slot { case .find: search.choices.find; case .where: search.choices.where; case .when: search.choices.when }
        search.choose(try #require(choices.first { $0.label == label }))
        await search.task?.value
    }
}

private let campsites = #"{"type":"places","what":["campsite"],"where":{"scope":"here"}}"#
private let location = #"{"type":"unresolved","code":"location","note":"Set your location to search near you.","request":\#(campsites),"notice":""}"#
private let fountain = #"{"source":"n1","name":"drinking water","kind":"drinking_water","lon":8.24,"lat":46.89,"city":"Sarnen","region":"Obwalden","country":"ch"}"#

private actor SearchSource: PlannerDataSource {
    private var replies: [String]
    private(set) var questions: [PlannerQuestion] = []
    init(_ replies: [String]) { self.replies = replies }

    func release() async throws -> PlannerRelease { testRelease }
    func route(points: [Coordinate], turnarounds: [Int], activity: RouteActivity, preference: RoutePreference, release: PlannerRelease) async throws -> PlannedPath {
        let line = points.map { RoutePoint(coordinate: $0, elevationMeters: 500) }
        return PlannedPath(points: line, distance: MeasuredLine(routePoints: line).length, ascent: 0, seconds: 600,
                           pointIndices: Array(points.indices), elapsed: points.indices.map { Double($0) * 600 })
    }
    func search(_ query: PlannerSearchQuery, release: PlannerRelease) async throws -> [PlannerPlace] { [] }
    func ask(_ question: PlannerQuestion, release: PlannerRelease) async throws -> PlannerAnswer {
        questions.append(question)
        guard !replies.isEmpty else { throw PlannerFailure.unavailable }
        return try PlannerAnswer(json: replies.removeFirst())
    }
}
