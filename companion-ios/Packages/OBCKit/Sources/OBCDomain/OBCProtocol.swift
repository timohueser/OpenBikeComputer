import Foundation

/// The frozen wire-protocol surface, in code form. `specs/ble-interface.md` is
/// canonical: if this and the firmware disagree, the firmware wins and this is corrected.
public enum OBCProtocol {
    /// The `protocol_version` this app build is written against. The connect path compares the
    /// device's reported version against it.
    public static let version: UInt16 = 4
}
