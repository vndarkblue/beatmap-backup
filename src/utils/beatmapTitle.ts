/**
 * Extracts a readable "Artist - Title" string from an .osz filename if present.
 * For example:
 * - "182958 Sasaki Sayaka - Marine Blue ni Sotte.osz" -> "Sasaki Sayaka - Marine Blue ni Sotte"
 * - "n182958 Sasaki Sayaka - Marine Blue ni Sotte.osz" -> "Sasaki Sayaka - Marine Blue ni Sotte"
 * - "[182958] Artist - Title.osz" -> "Artist - Title"
 * - "Artist - Title.osz" -> "Artist - Title"
 * Returns null if the filename is purely numeric (including no-video n prefix/suffix)
 * or missing title metadata (e.g. "182958.osz", "n182958.osz", "182958n.osz").
 */
export function parseTitleFromFileName(fileName?: string): string | null {
  if (!fileName) return null

  // Remove .osz extension and extra spaces
  const withoutExt = fileName.replace(/\.osz$/i, '').trim()

  // If the filename without extension is just digits (with optional n prefix/suffix and duplicate suffix)
  if (/^(?:n?\d+|\d+n)(\s*\(\d+\))?$/i.test(withoutExt)) {
    return null
  }

  // Remove leading numbers / n-prefixed or n-suffixed IDs / brackets e.g. "182958 ", "n182958 ", "182958n - ", "[182958] "
  const stripped = withoutExt
    .replace(/^(?:\[?(?:n\d+|\d+n?)\]?\s*[-_ ]\s*|(?:n\d+|\d+n?)\s+)/i, '')
    .trim()

  // If empty or only digits or duplicate suffix like "(1)"
  if (!stripped || /^(\(\d+\)|(?:n?\d+|\d+n)(\s*\(\d+\))?)$/i.test(stripped)) {
    return null
  }

  return stripped
}
