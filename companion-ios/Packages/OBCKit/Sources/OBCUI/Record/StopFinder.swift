import Observation
import OBCDomain
import OBCPlanner

/// Looks for the way to places, before one of them becomes a stop of the ride.
@MainActor @Observable
final class StopFinder {
    enum Answer: Equatable {
        case way(RideWay)
        /// Why there is none.
        case problem(String)
        var way: RideWay? { if case .way(let way) = self { way } else { nil } }
    }
    /// Where the rider is.
    struct Rider { let way: RideWay; let along: Double; let here: Coordinate; let activity: RouteActivity }

    private(set) var answers: [String: Answer] = [:]

    /// One question for each place, all at once.
    func find(_ places: [MapPlace], for rider: Rider, model: PlannerModel) async {
        answers = [:]
        await withTaskGroup(of: (String, Answer?).self) { group in
            for place in places { group.addTask { (place.id, await Self.answer(RideStop(place), for: rider, model: model)) } }
            for await (id, answer) in group where !Task.isCancelled { answers[id] = answer }
        }
    }

    private static func answer(_ stop: RideStop, for rider: Rider, model: PlannerModel) async -> Answer? {
        do { return .way(try await visit([stop], on: rider.way, for: rider, model: model)) }
        catch is CancellationError { return nil }
        catch PlannerFailure.noRoad, PlannerFailure.outsideRegion { return .problem("There is no way to this place") }
        catch { return .problem("The way there needs a connection") }
    }
    /// `way` with `stops`, one after the other.
    static func visit(_ stops: [RideStop], on way: RideWay, for rider: Rider, model: PlannerModel) async throws -> RideWay {
        var way = way
        for stop in stops {
            let question = way.question(for: stop, along: way.along(rider.along, of: rider.way), here: rider.here)
            let path = try await model.service.route(points: question.nodes, turnarounds: question.turnarounds, activity: rider.activity,
                                                     preference: .balanced, release: model.currentRelease())
            way = way.answered(question, by: path)
        }
        return way
    }
}
