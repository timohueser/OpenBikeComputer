import Foundation
import Observation

/// Kilometres or miles: the setting behind each length, height and speed of the app. A view that writes one follows a change by itself.
@MainActor @Observable
final class LengthUnits {
    static let shared = LengthUnits()
    private static let key = "units.miles"

    var isMiles: Bool { didSet { store.set(isMiles, forKey: Self.key) } }
    @ObservationIgnored private let store: UserDefaults

    /// The region of the phone decides until the rider does.
    init(store: UserDefaults = .standard, region: Locale.MeasurementSystem = Locale.current.measurementSystem) {
        self.store = store
        isMiles = store.object(forKey: Self.key) as? Bool ?? (region != .metric)
    }

    /// A kilometre or a mile, in metres.
    var length: Double { isMiles ? 1609.344 : 1000 }
    /// A metre or a foot, in metres.
    var height: Double { isMiles ? 0.3048 : 1 }
}
