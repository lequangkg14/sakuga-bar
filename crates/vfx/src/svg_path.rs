//! Minimal SVG path parser supporting `M`, `L`, `C`, `Z` commands (absolute).
//! Matches the exact command subset produced by potrace in `sakuga-vfx`.

use tiny_skia::{Path, PathBuilder};

/// Parse an SVG path `d` attribute into a `tiny_skia::Path`.
pub fn parse_svg_path(d: &str) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let bytes = d.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut cmd = b'\0';

    let skip_ws_comma = |idx: &mut usize| {
        while *idx < len && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b',') {
            *idx += 1;
        }
    };

    let read_f32 = |idx: &mut usize| -> Option<f32> {
        skip_ws_comma(idx);
        let start = *idx;
        if *idx < len && (bytes[*idx] == b'-' || bytes[*idx] == b'+') {
            *idx += 1;
        }
        let mut saw_digit = false;
        while *idx < len && bytes[*idx].is_ascii_digit() {
            saw_digit = true;
            *idx += 1;
        }
        if *idx < len && bytes[*idx] == b'.' {
            *idx += 1;
            while *idx < len && bytes[*idx].is_ascii_digit() {
                saw_digit = true;
                *idx += 1;
            }
        }
        if *idx < len && (bytes[*idx] == b'e' || bytes[*idx] == b'E') {
            *idx += 1;
            if *idx < len && (bytes[*idx] == b'-' || bytes[*idx] == b'+') {
                *idx += 1;
            }
            while *idx < len && bytes[*idx].is_ascii_digit() {
                *idx += 1;
            }
        }
        if !saw_digit {
            *idx = start;
            return None;
        }
        let s = std::str::from_utf8(&bytes[start..*idx]).ok()?;
        s.parse::<f32>().ok()
    };

    while i < len {
        skip_ws_comma(&mut i);
        if i >= len {
            break;
        }
        let b = bytes[i];
        if b.is_ascii_alphabetic() {
            cmd = b;
            i += 1;
        }
        match cmd {
            b'M' => {
                let x = read_f32(&mut i)?;
                let y = read_f32(&mut i)?;
                pb.move_to(x, y);
                cmd = b'L';
            }
            b'L' => {
                let x = read_f32(&mut i)?;
                let y = read_f32(&mut i)?;
                pb.line_to(x, y);
            }
            b'C' => {
                let x1 = read_f32(&mut i)?;
                let y1 = read_f32(&mut i)?;
                let x2 = read_f32(&mut i)?;
                let y2 = read_f32(&mut i)?;
                let x = read_f32(&mut i)?;
                let y = read_f32(&mut i)?;
                pb.cubic_to(x1, y1, x2, y2, x, y);
            }
            b'Z' | b'z' => {
                pb.close();
                cmd = b'\0';
            }
            _ => {
                // Skip unknown token gracefully to avoid infinite loops.
                i += 1;
            }
        }
    }

    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words;

    #[test]
    fn parses_all_embedded_words_with_valid_bounds() {
        for key in ["don", "kachi", "shun", "zuza", "gogo", "bashi", "zubaan"] {
            let word = words::get(key).unwrap_or_else(|| panic!("missing word {key}"));
            let path = parse_svg_path(word.path).unwrap_or_else(|| panic!("failed to parse {key}"));
            let bounds = path.bounds();
            assert!(bounds.width() > 50.0, "{key} width too small: {}", bounds.width());
            assert!(bounds.height() > 20.0, "{key} height too small: {}", bounds.height());
        }
    }
}
