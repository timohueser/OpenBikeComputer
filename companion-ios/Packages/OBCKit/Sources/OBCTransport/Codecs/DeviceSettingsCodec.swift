import Foundation
import OBCDomain

/// The Config object of the device (`specs/ble-interface.md` §7.3).
enum DeviceSettingsCodec {
    static let length = 90
    /// The kind of each bit of `place_kinds`, then of `place_kinds_more`.
    private static let placeBits: [[DeviceSettings.PlaceKind]] = [
        [.water, .campsites, .lodging, .groceries, .pharmacies, .bikeRepair, .trains],
        [.food, .cableCars, .passes, .shelters, .toilets, .restStops, .viewpoints],
    ]

    static func encode(_ settings: DeviceSettings) -> Data {
        var data = Data()
        func put(_ byte: Int) { data.append(UInt8(clamping: byte)) }
        func put(_ isOn: Bool) { put(isOn ? 1 : 0) }
        func put16(_ value: Int) { let value = UInt16(clamping: value); put(Int(value & 0xFF)); put(Int(value >> 8)) }
        func put<Choice: CaseIterable & Equatable>(_ choice: Choice) { put(Array(Choice.allCases).firstIndex(of: choice)!) }
        func put(_ bytes: [UInt8], in length: Int) { put(bytes.count); data.append(contentsOf: bytes + Array(repeating: 0, count: length - bytes.count)) }

        func putKinds(_ part: Int) { put(placeBits[part].enumerated().reduce(0) { $0 | (settings.kinds.contains($1.element) ? 1 << $1.offset : 0) }) }

        put(settings.isImperial)
        put16(settings.interval); put(settings.savesPower)
        put(settings.fields.prefix(StatPages.most).map(\.id), in: StatPages.most); put16(settings.flip)
        put(Array(settings.name.truncatedToUTF8Bytes(DeviceSettings.maxNameUTF8Bytes).utf8), in: DeviceSettings.maxNameUTF8Bytes)
        put(settings.climbPanel); put(settings.idle)
        put(settings.layers.contains(.clock)); put(settings.layers.contains(.scale))
        put(settings.bikeType); put(settings.waypoints); put(settings.language)
        put(settings.layers.contains(.contours)); put(settings.brightness)
        put(settings.hidesClosed); put(settings.results / 2 - 1)
        put(settings.layers.contains(.peaks)); put(settings.layers.contains(.landmarks)); put(settings.showsPlaces)
        putKinds(0)
        put(settings.theme)
        put(settings.maxHeartRate ?? 0); put16(settings.ftp ?? 0)
        put(settings.sound); put(settings.keyTones)
        putKinds(1)
        return data
    }

    /// Bytes past the known ones belong to a newer device.
    static func decode(_ data: Data) throws -> DeviceSettings {
        guard data.count >= length else { throw DeviceError.readFailed }
        var rest = data[...]
        func byte() -> Int { Int(rest.removeFirst()) }
        func isOn() -> Bool { byte() != 0 }
        func byte16() -> Int { byte() | byte() << 8 }
        func choice<Choice: CaseIterable>(_ other: Choice) -> Choice { let index = byte(), all = Array(Choice.allCases); return all.indices.contains(index) ? all[index] : other }
        func bytes(in length: Int) -> [UInt8] { let count = min(byte(), length); defer { rest = rest.dropFirst(length) }; return Array(rest.prefix(count)) }

        var settings = DeviceSettings(), layers = Set<DeviceSettings.MapLayer>()
        func layer(_ layer: DeviceSettings.MapLayer) { if isOn() { layers.insert(layer) } }
        func kinds(_ part: Int) { let bits = byte(); settings.kinds.formUnion(placeBits[part].enumerated().filter { bits & 1 << $0.offset != 0 }.map(\.element)) }
        settings.isImperial = isOn()
        settings.interval = byte16(); settings.savesPower = isOn()
        settings.fields = bytes(in: StatPages.most).compactMap(StatField.init(id:)); settings.flip = byte16()
        settings.name = String(decoding: bytes(in: DeviceSettings.maxNameUTF8Bytes), as: UTF8.self)
        settings.climbPanel = choice(.auto); settings.idle = choice(.s30)
        layer(.clock); layer(.scale)
        settings.bikeType = choice(.road); settings.waypoints = choice(.approach); settings.language = choice(.english)
        layer(.contours); settings.brightness = byte()
        settings.hidesClosed = isOn(); settings.results = 2 + 2 * byte()
        layer(.peaks); layer(.landmarks); settings.layers = layers
        settings.showsPlaces = isOn()
        settings.kinds = []; kinds(0)
        settings.theme = choice(.light)
        let heart = byte(), ftp = byte16(); settings.maxHeartRate = heart == 0 ? nil : heart; settings.ftp = ftp == 0 ? nil : ftp
        settings.sound = choice(.loud); settings.keyTones = isOn()
        kinds(1)
        return settings
    }
}
