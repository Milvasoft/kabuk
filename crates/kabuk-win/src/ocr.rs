//! The words in a picture, read by Windows' own text recognition (PLAN M24). Everything
//! happens on this computer; the languages are those installed in Windows.

use kabuk_snip::picture::Picture;
use kabuk_snip::select::Area;
use kabuk_snip::words::Word;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::System::UserProfile::GlobalizationPreferences;

use crate::sync::io_error;

/// How much two neighbouring parts of a picture too large to be read at once share, so a
/// word on their border is whole in one of them.
const SHARED: i32 = 120;

/// Reads `p`; words are ordered by their lines. Waits for the result, so it runs on a
/// thread of its own ([`crate::system::com_init_mta`]). `None` when no language of the
/// user's can be read.
pub fn read(p: &Picture) -> std::io::Result<Option<Vec<Word>>> {
    let Some(engine) = engine() else {
        return Ok(None);
    };
    let most = OcrEngine::MaxImageDimension().map_err(io_error)? as i32;
    let mut words: Vec<Word> = Vec::new();
    let mut lines = 0;
    for part in parts(p.area(), most) {
        let Some(piece) = p.cut(part) else { continue };
        let found = read_part(&engine, &piece).map_err(io_error)?;
        for mut line in found {
            line.iter_mut()
                .for_each(|w| (w.area.x, w.area.y) = (w.area.x + part.x, w.area.y + part.y));
            // Read already as the end of the part before.
            line.retain(|w| !words.iter().any(|o| same_place(o.area, w.area)));
            if line.is_empty() {
                continue;
            }
            line.iter_mut().for_each(|w| w.line = lines);
            lines += 1;
            words.append(&mut line);
        }
    }
    Ok(Some(words))
}

/// The engine for the user's languages. Windows' own choice is the first of them, but the
/// English one reads no letters of other languages while theirs read English too.
fn engine() -> Option<OcrEngine> {
    let own: Vec<String> = GlobalizationPreferences::Languages()
        .map(|l| l.into_iter().map(|t| t.to_string_lossy()).collect())
        .unwrap_or_default();
    by_use(own)
        .iter()
        .find_map(|tag| OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from(tag)).ok()?).ok())
        .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
}

/// The languages in their own order, English after the others.
fn by_use(mut tags: Vec<String>) -> Vec<String> {
    let english = |t: &String| t.split('-').next().is_some_and(|l| l.eq_ignore_ascii_case("en"));
    tags.sort_by_key(english);
    tags
}

/// Whether two areas are the same word, seen twice.
fn same_place(a: Area, b: Area) -> bool {
    a.within(b).is_some_and(|c| 2 * c.w * c.h > a.w.min(b.w) * a.h.min(b.h))
}

/// `whole` in parts no longer than `most` on a side.
fn parts(whole: Area, most: i32) -> Vec<Area> {
    let along = |len: i32| -> Vec<(i32, i32)> {
        let step = (most - SHARED).max(1);
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            out.push((at, most.min(len - at)));
            if at + most >= len {
                return out;
            }
            at += step;
        }
    };
    let across = along(whole.w);
    along(whole.h)
        .into_iter()
        .flat_map(|(y, h)| across.iter().map(move |(x, w)| Area::new(*x, y, *w, h)))
        .collect()
}

fn read_part(engine: &OcrEngine, p: &Picture) -> windows::core::Result<Vec<Vec<Word>>> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(&p.px)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        p.w as i32,
        p.h as i32,
    )?;
    let found = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut lines = Vec::new();
    for line in found.Lines()? {
        let mut words = Vec::new();
        for w in line.Words()? {
            let r = w.BoundingRect()?;
            words.push(Word {
                text: w.Text()?.to_string_lossy(),
                area: Area::new(
                    r.X.floor() as i32,
                    r.Y.floor() as i32,
                    r.Width.ceil() as i32,
                    r.Height.ceil() as i32,
                ),
                line: 0,
            });
        }
        lines.push(words);
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    //! Edge cases: a picture larger than can be read at once, a word on the border of two
    //! parts, a picture without text, English before and after other languages.
    use super::*;

    #[test]
    fn large_pictures_are_read_in_parts_that_overlap() {
        assert_eq!(parts(Area::new(0, 0, 900, 500), 1000), [Area::new(0, 0, 900, 500)]);
        let p = parts(Area::new(0, 0, 500, 2500), 1000);
        assert_eq!(p[1], Area::new(0, 1000 - SHARED, 500, 1000));
        assert_eq!(p.last().unwrap().bottom(), 2500);
        assert!(same_place(Area::new(0, 0, 50, 10), Area::new(2, 1, 48, 10)));
        assert!(!same_place(Area::new(0, 0, 50, 10), Area::new(45, 0, 50, 10)));
    }

    #[test]
    fn english_reads_only_when_nothing_else_does() {
        let sorted = |t: &[&str]| by_use(t.iter().map(|s| s.to_string()).collect());
        assert_eq!(sorted(&["en-US", "tr", "de-DE"]), ["tr", "de-DE", "en-US"]);
        assert_eq!(sorted(&["de", "EN"]), ["de", "EN"]);
        assert_eq!(sorted(&["en-GB"]), ["en-GB"]);
    }

    #[test]
    fn an_empty_picture_has_no_words() {
        let p = Picture::new(200, 100, vec![255; 200 * 100 * 4]).unwrap();
        let read = std::thread::spawn(move || {
            crate::system::com_init_mta();
            read(&p)
        });
        // A machine without a language to read has nothing to say.
        assert!(read.join().unwrap().unwrap().is_none_or(|w| w.is_empty()));
    }
}
