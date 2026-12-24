import Foundation
import OBCDomain
@testable import OBCPlanner
@testable import OBCUI
import Testing

/// The rules are those of the web, which has the tests of each one. These check that the app gives and takes the right values.
@Suite("Explore")
struct ExploreWordsTests {
    private static let today = "2026-07-01"
    /// A line of three points in micro degrees: its first one, then the steps.
    private static let line = "[8000000, 47000000, 10000, 0, 0, 10000]"
    private static func route(_ id: Int, _ name: String, loop: Bool = true, km: Double, climb: Int = 100, hardest: Int = 0, more: String = "") -> String {
        """
        {"id": \(id), "kind": "hiking", "name": "\(name)", "rank": 1, "loop": \(loop), "length_m": \(km * 1000), "ascent_m": \(climb), "descent_m": \(climb),
         "moving_s": 7200, "hardest": \(hardest), "cells": ["9-267-180"], "line_udeg": \(line), "profile_m": [400, 410, 420, 430], "via": [1]\(more)}
        """
    }
    private static func file(_ name: String, _ json: String) -> RouteCatalog.File { .init(name: name, json: Data(json.utf8)) }
    private static let release = PlannerRelease(id: "r", region: "test", bounds: [7, 46, 9, 48], basemap: URL(string: "https://maps.test")!, places: URL(string: "https://maps.test")!,
        glyphs: "", sprites: "", terrain: "", terrain_attribution: "", search: URL(string: "https://maps.test")!, routing: URL(string: "https://maps.test")!,
        manifest: URL(string: "https://maps.test")!, overlays: URL(string: "https://maps.test")!)

    private func words() async throws -> ExploreWords {
        let words = ExploreWords()
        let routes = [Self.route(1, "Lake path", km: 4), Self.route(2, "Ridge round · 14.0 km", km: 14, climb: 900, hardest: 2), Self.route(3, "To the hut", loop: false, km: 5),
                      Self.route(4, "Stage 2", loop: false, km: 20, more: #", "trail": 9, "trail_stage": 2, "stage": 2"#),
                      // It leads to the start of stage 2, but its own line starts there.
                      Self.route(5, "Stage 1", loop: false, km: 10, climb: 300, more: #", "trail": 9, "trail_stage": 1, "stage": 1"#)]
        try await words.add(.init(release: Self.release, files: [
            Self.file("routes", #"{"routes": [\#(routes.joined(separator: ","))]}"#),
            Self.file("facts", """
                {"places": {"hut": {"kind": "hut", "name": "Alphütte", "at_udeg": [8000000, 47000000]}},
                 "routes": {"1": {"parking": [], "lifts": [], "places": [["hut", 500]], "paved_pct": 5, "big_road_pct": 0, "water_pct": 40, "canopy_pct": 10, "snow_free": [80, 300]}}}
                """),
            Self.file("trails", """
                {"trails": [{"id": 9, "kind": "hiking", "name": "Long way", "ref": "4", "rank": 3, "loop": false, "length_m": 90000, "ascent_m": 4000, "stage_count": 5,
                  "far_udeg": [[8000000, 47000000, 100000, 0]]},
                 {"id": 10, "kind": "hiking", "name": "Long way", "rank": 4, "loop": false, "length_m": 90000, "ascent_m": 4000, "stage_count": 90, "far_udeg": []},
                 {"id": 11, "kind": "hiking", "name": "Long way - part Switzerland", "rank": 4, "loop": false, "length_m": 90000, "ascent_m": 4000, "stage_count": 20, "far_udeg": []}]}
                """),
        ]), isMiles: false)
        return words
    }

    @Test func theFirstSearchFindsTheRoundTrips() async throws {
        let words = try await words(), search = try await words.opening(.hiking, today: Self.today)
        let list = try await words.list(.init(search: search, today: Self.today, here: [8, 47.1]))
        // Free of snow comes first, a stage of a long trail is no route for a day, and no name holds a length.
        #expect(list.map(\.name) == ["Lake path", "Ridge round"])
        #expect(list[0].tag == "Loop" && list[0].isFree == true && list[1].grade == "T3")
        #expect(try #require(list[0].away).rounded(.toNearestOrAwayFromZero) == 11119)
        // Two trails have one name, so a list tells their levels too. A third is a part of one of them, on the same line.
        #expect(try await words.trails(.hiking).map(\.listName) == ["Long way · International", "Long way · National"])
        #expect(try await words.lines(.init(search: search, today: Self.today)).map(\.id) == [1, 2])
    }

    @Test func aChoiceCarriesTheNextSearch() async throws {
        let words = try await words(), search = try await words.opening(.hiking, today: Self.today)
        let choices = try await words.choices(.init(search: search, today: Self.today))
        #expect(choices.lengths.map(\.label) == ["<5", "5–10", "10–20", "20+"] && choices.chosen.isEmpty)
        let short = try await words.choices(.init(search: choices.lengths[0].search, today: Self.today))
        #expect(short.lengths[0].isOn && short.chosen.map(\.label) == ["Under 5\u{a0}km"] && short.chosen[0].search == search)
        #expect(try await words.list(.init(search: choices.lengths[0].search, today: Self.today)).map(\.name) == ["Lake path"])
        let typed = try await words.typed(.init(search: search, today: Self.today, text: "ridge"))
        #expect(typed.routes.map(\.name) == ["Ridge round"])
        // Words that are understood show what they find.
        let found = try await words.typed(.init(search: search, today: Self.today, text: "under 5 km"))
        #expect(found.words == ["Under 5\u{a0}km"] && found.count == 1 && found.routes.map(\.name) == ["Lake path"])
    }

    @Test func aNameFindsItsRouteWhateverIsChosen() async throws {
        let words = try await words(), search = try await words.opening(.hiking, today: Self.today)
        // The first search has round trips only.
        let typed = try await words.typed(.init(search: search, today: Self.today, text: "to the h"))
        #expect(typed.words.isEmpty && typed.count == 1)
        #expect(try await words.list(.init(search: search, today: Self.today, sort: "length", name: "to the h")).map(\.name) == ["To the hut"])
        #expect(try await words.lines(.init(search: search, today: Self.today, name: "to the h")).map(\.id) == [3])
        // A part inside a word is no name.
        #expect(try await words.typed(.init(search: search, today: Self.today, text: "xyz")).count == 0)
    }

    @Test @MainActor func aSavedRouteIsAPlanOfTheSameLine() async throws {
        let words = try await words()
        let page = try #require(try await words.page(.init(route: 1, shape: "loop"), today: Self.today))
        #expect(page.facts.map(\.text).contains("Alphütte") && page.line.count == 3 && page.heights.count == 3)
        let record = page.record(id: RouteID("saved"))
        #expect(record.summary.distanceMeters == 4000 && record.activity == .hiking && record.route.points.count == 3)
        let model = PlannerModel(service: PlannerService())
        model.open(try #require(record.plan), as: record.id)
        #expect(model.isLoop && model.isSaved && model.points.map(\.place.coordinate) == [Coordinate(latitude: 47, longitude: 8), Coordinate(latitude: 47, longitude: 8.01)])
    }

    @Test func aWayThereAndBackTurnsAtItsFarEnd() async throws {
        let words = try await words()
        let back = try #require(try await words.page(.init(route: 3, shape: "back"), today: Self.today))
        #expect(back.line.count == 5 && back.line.first == back.line.last && back.meters == 10000 && back.tag == "There and back")
        #expect(back.plan == .init(points: [[8, 47], [8.01, 47], [8.01, 47.01], [8.01, 47]], turnarounds: [0, 2], isLoop: true))
        // The same way as a stage of a trail goes one way.
        let stage = try #require(try await words.page(.init(route: 4), today: Self.today))
        #expect(stage.line.count == 3 && !stage.plan.isLoop && stage.plan.points.count == 3 && stage.tag == "One way")
    }

    @Test func theStagesOfALongTrailAreTheDaysOfARoute() async throws {
        let words = try await words(), file = Data("""
            {"routes": [{"id": 9, "kind": "hiking", "name": "Long way", "rank": 3, "loop": false, "length_m": 90000, "ascent_m": 4000, "descent_m": 4000, "stage_count": 4, "parts": [
              {"id": 7, "stage": 0, "name": "Long way, Spiez – Thun", "missing": true, "end_m": 1, "start_udeg": [1, 2], "end_udeg": [3, 4]},
              {"id": 5, "stage": 1, "name": "Long way, Thun – Bern", "length_m": 10000, "ascent_m": 300, "end_m": 2, "backwards": true},
              {"id": 4, "stage": 2, "name": "Long way, Bern – Biel", "length_m": 20000, "ascent_m": 100, "end_m": 3},
              {"id": 8, "stage": 3, "name": "Long way, Biel – Basel", "missing": true, "end_m": 4, "start_udeg": [1, 2], "end_udeg": [3, 4]}]}]}
            """.utf8)
        let page = try #require(try await words.trailPage(file)), way = try await words.way(page)
        #expect(way.groups.count == 1 && !way.isWhole && way.numbers == "1–2")
        let record = try #require(PlannedRouteRecord(way.longest, name: "Long way 1–2", bike: way.bike, id: RouteID("trail-9")))
        // The first stage goes against its own line, so it ends where the second one starts.
        #expect(record.route.points.count == 5 && record.days.map(\.end) == [2, 4] && record.summary.distanceMeters == 30000 && record.summary.elevationGainMeters == 400)
        let plan = try #require(record.plan)
        #expect(plan.routePoints.map(\.kind) == [.start, .via, .night, .via, .finish] && plan.placeNames == ["Thun", "Bern", "Biel"] && plan.days == 2)
        #expect(record.dayRoutes.map(\.summary.name) == ["Long way 1–2, day 1", "Long way 1–2, day 2"] && record.dayRoutes[1].plan?.routePoints.first?.label == "Bern")
    }
}

@Suite("The line on a picture")
struct CoverLineTests {
    @Test func aShortStretchBehindARidgeDoesNotCutTheLine() {
        let line = CoverLine(x: [0, 100, 105, 200, 300, nil, 400, 500], y: [0, 0, 0, 0, 0, nil, 0, 0], eye: [150, 150, 20, 150, 20, 0, 150, 150])
        #expect(line.runs == [.init(from: 0, to: 3, isVisible: true), .init(from: 3, to: 4, isVisible: false), .init(from: 6, to: 7, isVisible: true)])
    }
    @Test func aBoxShowsTheWholeWidthOfThePicture() {
        let line = CoverLine(x: [70, 890], y: [500, 620], eye: [150, 150])
        #expect(line.cut(for: CGSize(width: 300, height: 200)) == CGRect(x: 0, y: 0, width: 960, height: 640))
        // A lower box stays in the picture, near the route.
        #expect(line.cut(for: CGSize(width: 960, height: 440)) == CGRect(x: 0, y: 200, width: 960, height: 440))
        // A higher one has room for the keys of a page over it, and more under it for the name.
        #expect(line.cut(for: CGSize(width: 960, height: 940)) == CGRect(x: 0, y: -100, width: 960, height: 940))
    }
    @Test func aPlaceOfTheRouteIsOnTheLineInTheBox() throws {
        let line = CoverLine(x: [100, 300, nil, 500], y: [200, 400, nil, 400], eye: [150, 150, 0, 150]), box = CGSize(width: 480, height: 320)
        let way = [(47, 8), (47, 8.01), (47.01, 8.01), (47.01, 8.02)].map { Coordinate(latitude: $0.0, longitude: $0.1) }
        let half = try #require(line.place(of: Coordinate(latitude: 47, longitude: 8.005), on: way, in: box))
        #expect(hypot(half.x - 100, half.y - 150) < 0.01)
        // This stretch leads behind the eye.
        #expect(line.place(of: Coordinate(latitude: 47.005, longitude: 8.01), on: way, in: box) == nil)
    }
}
