import Foundation
import OBCDomain
@testable import OBCTransport
import Testing

struct DeviceSettingsCodecTests {
    private static let vector = try! Data(contentsOf: URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("specs/vectors/config-v2.bin"))
    /// What `obc-app` reads from the same bytes. No field has its default.
    private static let settings: DeviceSettings = {
        var settings = DeviceSettings(name: "OBC Tourer")
        settings.isImperial = true; settings.interval = 30; settings.savesPower = true
        settings.fields = [.waypoints, .heartGraph, .energy]; settings.flip = 12
        settings.climbPanel = .manual; settings.idle = .never; settings.bikeType = .touring; settings.waypoints = .always; settings.language = .german
        settings.layers = []; settings.brightness = 2; settings.hidesClosed = false; settings.results = 6
        settings.showsPlaces = false; settings.kinds = [.water, .trains, .cableCars, .viewpoints]
        settings.theme = .dark; settings.maxHeartRate = 185; settings.ftp = 250; settings.sound = .quiet; settings.keyTones = true
        return settings
    }()

    @Test func theVectorOfTheFirmwareReadsAndWritesTheSame() throws {
        #expect(try DeviceSettingsCodec.decode(Self.vector) == Self.settings)
        #expect(DeviceSettingsCodec.encode(Self.settings) == Self.vector)
    }
    @Test(arguments: zip(DeviceSettings.Theme.allCases, [UInt8(0), 1, 2])) func eachThemeHasTheNumberOfTheDevice(theme: DeviceSettings.Theme, number: UInt8) throws {
        var settings = Self.settings
        settings.theme = theme
        let data = DeviceSettingsCodec.encode(settings)
        #expect(data[83] == number)
        #expect(try DeviceSettingsCodec.decode(data) == settings)
    }
    @Test func eachLayerHasItsOwnByte() throws {
        for layer in DeviceSettings.MapLayer.allCases {
            var settings = Self.settings
            settings.layers = [layer]
            #expect(try DeviceSettingsCodec.decode(DeviceSettingsCodec.encode(settings)) == settings)
        }
    }
    @Test func eachPlaceKindHasItsOwnBit() throws {
        for kind in DeviceSettings.PlaceKind.allCases {
            var settings = Self.settings
            settings.kinds = [kind]
            #expect(try DeviceSettingsCodec.decode(DeviceSettingsCodec.encode(settings)) == settings)
        }
    }
    @Test func aNewerDeviceMaySendMoreAndAShortAnswerIsNone() throws {
        #expect(try DeviceSettingsCodec.decode((Data([9]) + Self.vector + Data([7, 7]))[1...]) == Self.settings)
        #expect(throws: DeviceError.readFailed) { try DeviceSettingsCodec.decode(Self.vector.dropLast()) }
    }
    @Test func aLongNameEndsAtACharacter() throws {
        var settings = DeviceSettings(name: String(repeating: "\u{540D}", count: 17))
        let read = try DeviceSettingsCodec.decode(DeviceSettingsCodec.encode(settings))
        settings.name.removeLast()
        #expect(read == settings)
    }
    @Test func everyChangeOfThePhoneIsTaken() {
        let old = DeviceSettings(name: "Trailhead")
        #expect(old.taking(from: old, to: Self.settings) == Self.settings)
        #expect(Self.settings.taking(from: old, to: old) == Self.settings)
    }
}
