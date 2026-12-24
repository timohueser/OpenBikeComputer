extension String {
    /// This string truncated to at most `maxUTF8Bytes` UTF-8 bytes on a Character boundary. It
    /// never splits a grapheme cluster, so the result stays valid UTF-8.
    public func truncatedToUTF8Bytes(_ maxUTF8Bytes: Int) -> String {
        guard utf8.count > maxUTF8Bytes else { return self }
        var result = ""
        var count = 0
        for character in self {
            let width = String(character).utf8.count
            if count + width > maxUTF8Bytes { break }
            result.append(character)
            count += width
        }
        return result
    }
}
