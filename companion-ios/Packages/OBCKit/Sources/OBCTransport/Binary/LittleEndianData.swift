import Foundation

// Internal fixed-width wire primitives for codecs that validate their complete shape before
// reaching a field. Direct indexing preserves their existing trapping behavior for programming
// errors; decoders keep their format-specific truncation checks at the call site.
extension Data {
    func readUInt16LE(at index: Index) -> UInt16 {
        UInt16(self[index]) | (UInt16(self[index + 1]) << 8)
    }

    func readUInt32LE(at index: Index) -> UInt32 {
        UInt32(self[index]) | (UInt32(self[index + 1]) << 8)
            | (UInt32(self[index + 2]) << 16) | (UInt32(self[index + 3]) << 24)
    }
}
