import Foundation
import OBCDomain

public enum DeviceRenaming {
    /// The name as the device can keep it: without space around it, and not longer than its field.
    public static func normalized(_ name: String) -> String {
        name.trimmingCharacters(in: .whitespacesAndNewlines)
            .truncatedToUTF8Bytes(DeviceSettings.maxNameUTF8Bytes)
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }
}
