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
        settings.showsPlaces = false; settings.kinds = [.water, .trains]
        settings.isDark = true; settings.maxHeartRate = 185; settings.ftp = 250; settings.sound = .quiet; settings.keyTones = true
        return settings
    }()

    @Test func theVectorOfTheFirmwareReadsAndWritesTheSame() throws {
        #expect(try DeviceSettingsCodec.decode(Self.vector) == Self.settings)
        #expect(DeviceSettingsCodec.encode(Self.settings) == Self.vector)
    }
    @Test func eachLayerHasItsOwnByte() throws {
        for layer in DeviceSettings.MapLayer.allCases {
            var settings = Self.settings
            settings.layers = [layer]
            #expect(try DeviceSettingsCodec.decode(DeviceSettingsCodec.encode(settings)) == settings)
        }
    }
    @Test func aNewerDeviceMaySendMoreAndAShortAnswerIsNone() throws {
        #expect(try DeviceSettingsCodec.decode((Data([9]) + Self.vector + Data([7, 7]))[1...]) == Self.settings)
        #expect(throws: DeviceError.readFailed) { try DeviceSettingsCodec.decode(Self.vector.dropLast()) }
    }
    @Test func aFieldOfANewerDeviceStaysUntilTheFieldsChange() throws {
        var sent = Self.vector
        // The first field gets a number that this app does not know.
        sent[sent.startIndex + 5] = 200
        var settings = try DeviceSettingsCodec.decode(sent)
        #expect(settings.fields == [.heartGraph, .energy])
        settings.isDark.toggle()
        #expect(try DeviceSettingsCodec.decode(DeviceSettingsCodec.encode(settings)).newerFields?.first == 200)
        settings.fields.removeLast()
        #expect(try DeviceSettingsCodec.decode(DeviceSettingsCodec.encode(settings)).newerFields == nil)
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
