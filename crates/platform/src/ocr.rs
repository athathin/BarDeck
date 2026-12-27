//! Text out of pictures, with what Windows brings along. Nothing leaves the computer.
use crate::image::Pixels;
use windows::core::*;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

/// Reads for the languages of the user; without one of those, for any that Windows can read.
fn engine() -> Result<OcrEngine> {
    OcrEngine::TryCreateFromUserProfileLanguages().or_else(|e| {
        let any = OcrEngine::AvailableRecognizerLanguages()?.into_iter().next().ok_or(e)?;
        OcrEngine::TryCreateFromLanguage(&any)
    })
}
/// How much of a text is in words of another alphabet, 0–1. Short ones may be misread: `ας` for `as`.
fn foreign(text: &str) -> f32 {
    let latin = |c: char| c.is_ascii() || ('\u{c0}'..'\u{250}').contains(&c);
    let (mut other, mut all) = (0, 0);
    for w in text.split(|c: char| !c.is_alphabetic()) {
        let n = w.chars().count();
        all += n;
        if n > 2 && !w.chars().any(latin) {
            other += n;
        }
    }
    other as f32 / all.max(1) as f32
}

/// Twice as large, softly: small letters on a screen are hard to read otherwise.
fn double(p: &Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let mut out = Vec::with_capacity(w * h * 16);
    let at = |x: usize, y: usize, c: usize| p.bgra[(y.min(h - 1) * w + x.min(w - 1)) * 4 + c] as u16;
    for y in 0..h * 2 {
        for x in 0..w * 2 {
            let ((x0, y0), (x1, y1)) = ((x / 2, y / 2), (x.div_ceil(2), y.div_ceil(2)));
            out.extend((0..4).map(|c| ((at(x0, y0, c) + at(x1, y0, c) + at(x0, y1, c) + at(x1, y1, c)) / 4) as u8));
        }
    }
    Pixels { w: p.w * 2, h: p.h * 2, bgra: out }
}

/// The text in a picture, line by line; empty when there is none.
pub fn read(p: &Pixels) -> Result<String> {
    if p.w == 0 || p.h == 0 {
        return Ok(String::new());
    }
    let max = OcrEngine::MaxImageDimension()?;
    let k = max as f64 / p.w.max(p.h) as f64;
    let sized = if k < 1.0 {
        p.shrink((p.w as f64 * k) as u32, (p.h as f64 * k) as u32)
    } else if k >= 2.0 && p.w.max(p.h) <= 1600 {
        double(p)
    } else {
        p.clone()
    };
    let bmp = bitmap(&sized)?;
    let main = engine()?;
    let first = with(&main, &bmp)?;
    // One made for Latin letters turns all others into nonsense, while those made for others know Latin ones too.
    let known = main.RecognizerLanguage()?.LanguageTag()?;
    for l in OcrEngine::AvailableRecognizerLanguages()? {
        if l.LanguageTag()? != known {
            let t = with(&OcrEngine::TryCreateFromLanguage(&l)?, &bmp)?;
            if foreign(&t) > 0.2 {
                return Ok(t);
            }
        }
    }
    Ok(first)
}
fn bitmap(p: &Pixels) -> Result<SoftwareBitmap> {
    let w = DataWriter::new()?;
    w.WriteBytes(&p.bgra)?;
    SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32)
}
fn with(engine: &OcrEngine, bmp: &SoftwareBitmap) -> Result<String> {
    let found = engine.RecognizeAsync(bmp)?.join()?;
    Ok(found.Lines()?.into_iter().filter_map(|l| l.Text().ok()).map(|t| t.to_string_lossy()).collect::<Vec<_>>().join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn twice_the_size_and_nothing_else() {
        let p = Pixels { w: 2, h: 1, bgra: vec![0, 0, 0, 255, 100, 100, 100, 255] };
        let d = double(&p);
        assert_eq!((d.w, d.h, d.bgra.len()), (4, 2, 32));
        assert_eq!(d.bgra.as_chunks::<4>().0[..4].iter().map(|c| c[0]).collect::<Vec<_>>(), [0, 50, 100, 100]);
    }
    /// `BARDECK_PICTURE=file.png cargo test -p bardeck-platform reads_a_picture -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a picture"]
    fn reads_a_picture() {
        let _ = unsafe { windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED) };
        for l in OcrEngine::AvailableRecognizerLanguages().unwrap() {
            println!("== {}", l.LanguageTag().unwrap());
            let p = crate::image::load(&std::env::var("BARDECK_PICTURE").unwrap(), 0).unwrap();
            println!("{}", with(&OcrEngine::TryCreateFromLanguage(&l).unwrap(), &bitmap(&double(&p)).unwrap()).unwrap());
        }
        println!("== chosen");
        println!("{}", read(&crate::image::load(&std::env::var("BARDECK_PICTURE").unwrap(), 0).unwrap()).unwrap());
    }
    #[test]
    fn another_alphabet_is_told_from_misread_letters() {
        assert!(foreign("Καλημέρα, το report.pdf είναι έτοιμο") > 0.5);
        assert!(foreign("used ας soon ας they connect, ΑΙ limits, café") < 0.01);
        assert_eq!(foreign("15:30"), 0.0);
    }
    #[test]
    fn nothing_to_read() {
        assert_eq!(read(&Pixels { w: 0, h: 0, bgra: vec![] }).unwrap(), "");
    }
}
