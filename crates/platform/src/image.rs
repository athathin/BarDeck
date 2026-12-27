//! Pictures in and out of memory: icons, files, bitmaps.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Premultiplied BGRA.
#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.w, self.h)
    }
}

impl Pixels {
    pub fn rgba(&self) -> Vec<u8> {
        self.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
    }
    /// Shrink by averaging; used for colour extraction and blurring.
    pub fn shrink(&self, w: u32, h: u32) -> Pixels {
        let (w, h) = (w.clamp(1, self.w.max(1)), h.clamp(1, self.h.max(1)));
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let (y0, y1) = (y * self.h / h, ((y + 1) * self.h / h).max(y * self.h / h + 1));
            for x in 0..w {
                let (x0, x1) = (x * self.w / w, ((x + 1) * self.w / w).max(x * self.w / w + 1));
                let mut s = [0u32; 4];
                for yy in y0..y1 {
                    for p in self.bgra[((yy * self.w + x0) * 4) as usize..((yy * self.w + x1) * 4) as usize].as_chunks::<4>().0 {
                        for i in 0..4 {
                            s[i] += p[i] as u32;
                        }
                    }
                }
                let n = (y1 - y0) * (x1 - x0);
                out.extend(s.map(|v| (v / n) as u8));
            }
        }
        Pixels { w, h, bgra: out }
    }
    /// Three box passes: close to a Gaussian and fast.
    pub fn blur(&mut self, radius: usize) {
        let (w, h) = (self.w as usize, self.h as usize);
        if w == 0 || h == 0 || radius == 0 {
            return;
        }
        let mut tmp = vec![0u8; self.bgra.len()];
        let pass = |src: &[u8], dst: &mut [u8], n: usize, lines: usize, step: usize, line: usize| {
            for l in 0..lines {
                let at = |i: isize| l * line + (i.clamp(0, n as isize - 1) as usize) * step;
                for c in 0..4 {
                    let r = radius as isize;
                    let mut sum: u32 = (-r..=r).map(|i| src[at(i) + c] as u32).sum();
                    for i in 0..n as isize {
                        dst[at(i) + c] = (sum / (2 * r as u32 + 1)) as u8;
                        sum = sum + src[at(i + r + 1) + c] as u32 - src[at(i - r) + c] as u32;
                    }
                }
            }
        };
        for _ in 0..3 {
            pass(&self.bgra, &mut tmp, w, h, 4, w * 4);
            pass(&tmp, &mut self.bgra, h, w, w * 4, 4);
        }
    }
}

pub(crate) fn wic() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}
fn copy_out(f: &IWICImagingFactory, src: &IWICBitmapSource, max: u32) -> Result<Pixels> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Err(E_FAIL.into());
        }
        let mut src = src.clone();
        if max > 0 && w.max(h) > max {
            let k = max as f64 / w.max(h) as f64;
            (w, h) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
            src = s.cast()?;
        }
        let c = f.CreateFormatConverter()?;
        c.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        c.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}
/// A moving picture: what is seen, and for how long.
pub type Film = Vec<(Pixels, std::time::Duration)>;
/// The pictures of a GIF, whole ones, not wider or higher than `max` and not more than `most` of them: of longer ones some are
/// left out.
pub fn film(bytes: &[u8], max: u32, most: u32) -> Result<Film> {
    unsafe {
        let f = wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(bytes)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let number = |r: &IWICMetadataQueryReader, name: PCWSTR| {
            let mut v = Default::default();
            r.GetMetadataByName(name, &mut v).ok()?;
            u32::try_from(&v).ok()
        };
        let all = d.GetMetadataQueryReader()?;
        let (w, h) = (number(&all, w!("/logscrdesc/Width")).unwrap_or(0) as usize, number(&all, w!("/logscrdesc/Height")).unwrap_or(0) as usize);
        let n = d.GetFrameCount()?;
        if w == 0 || h == 0 || w * h > 4_000_000 || n == 0 {
            return Err(E_FAIL.into());
        }
        let k = (max as f32 / w.max(h) as f32).min(1.0);
        let step = n.div_ceil(most.max(1));
        let mut page = vec![0u8; w * h * 4];
        let mut out: Film = vec![];
        for i in 0..n {
            let frame = d.GetFrame(i)?;
            let about = frame.GetMetadataQueryReader()?;
            let of = |name| number(&about, name).unwrap_or(0) as usize;
            let (left, top, left_as) = (of(w!("/imgdesc/Left")), of(w!("/imgdesc/Top")), of(w!("/grctlext/Disposal")));
            // Players take less than two hundredths for a mistake.
            let long = match of(w!("/grctlext/Delay")) {
                0 | 1 => 10,
                d => d.min(1000),
            };
            let p = copy_out(&f, &frame.cast()?, 0)?;
            let before = (left_as == 3).then(|| page.clone());
            let (pw, ph) = ((p.w as usize).min(w.saturating_sub(left)), (p.h as usize).min(h.saturating_sub(top)));
            for y in 0..ph {
                for x in 0..pw {
                    let from = (y * p.w as usize + x) * 4;
                    if p.bgra[from + 3] > 127 {
                        let to = ((y + top) * w + x + left) * 4;
                        page[to..to + 4].copy_from_slice(&p.bgra[from..from + 4]);
                    }
                }
            }
            let long = std::time::Duration::from_millis(long as u64 * 10);
            if i % step == 0 {
                let seen = Pixels { w: w as u32, h: h as u32, bgra: page.clone() };
                out.push((if k < 1.0 { seen.shrink((w as f32 * k) as u32, (h as f32 * k) as u32) } else { seen }, long));
            } else if let Some(l) = out.last_mut() {
                l.1 += long;
            }
            match before {
                Some(b) => page = b,
                None if left_as == 2 => (0..ph).for_each(|y| page[((y + top) * w + left) * 4..][..pw * 4].fill(0)),
                None => {}
            }
        }
        Ok(out)
    }
}
/// Decode a picture file, scaled down so that its longer side is at most `max` (0: as it is).
pub fn load(path: &str, max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        // Icon files hold several sizes; take the biggest.
        let mut best: Option<(u32, IWICBitmapFrameDecode)> = None;
        for i in 0..d.GetFrameCount()?.min(16) {
            let fr = d.GetFrame(i)?;
            let (mut w, mut h) = (0, 0);
            fr.GetSize(&mut w, &mut h)?;
            if best.as_ref().is_none_or(|b| w > b.0) {
                best = Some((w, fr));
            }
        }
        let (_, fr) = best.ok_or(Error::from(E_FAIL))?;
        copy_out(&f, &fr.cast()?, max)
    }
}
pub fn decode(bytes: &[u8], max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(bytes)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        copy_out(&f, &d.GetFrame(0)?.cast()?, max)
    }
}
pub fn save_png(path: &std::path::Path, p: &Pixels) -> Result<()> {
    unsafe {
        let f = wic()?;
        let bmp = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.bgra)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&bmp, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or(Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.SetSize(p.w, p.h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        fr.SetPixelFormat(&mut fmt)?;
        fr.WriteSource(&c, std::ptr::null())?;
        fr.Commit()?;
        e.Commit()
    }
}

/// Pixels of a GDI bitmap. Frees nothing.
pub fn from_hbitmap(b: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut m = BITMAP::default();
        if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _)) == 0 || m.bmWidth <= 0 || m.bmHeight == 0 {
            return None;
        }
        let (w, h) = (m.bmWidth, m.bmHeight.abs());
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(bgra.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (n != 0).then_some(Pixels { w: w as u32, h: h as u32, bgra })
    }
}
fn premultiply(p: &mut Pixels) {
    for q in p.bgra.as_chunks_mut::<4>().0 {
        let a = q[3] as u32;
        for c in &mut q[..3] {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
}
pub fn from_hicon(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(icon, &mut i).ok()?;
        let color = (!i.hbmColor.is_invalid()).then(|| from_hbitmap(i.hbmColor)).flatten();
        let mask = from_hbitmap(i.hbmMask);
        let _ = DeleteObject(i.hbmColor.into());
        let _ = DeleteObject(i.hbmMask.into());
        let mut p = color?;
        if p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0) {
            // An old icon without alpha: the mask says what is transparent.
            let m = mask?;
            for (q, m) in p.bgra.as_chunks_mut::<4>().0.iter_mut().zip(m.bgra.as_chunks::<4>().0) {
                q[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        premultiply(&mut p);
        Some(p)
    }
}
/// Twice the middle of what can be seen well.
fn middle(p: &Pixels) -> Option<(usize, usize)> {
    let w = p.w as usize;
    let solid = p.bgra.as_chunks::<4>().0.iter().enumerate().filter(|(_, q)| q[3] > 128).map(|(i, _)| (i % w, i / w));
    let (x0, y0, x1, y1) = solid.fold((usize::MAX, usize::MAX, 0, 0), |m, (x, y)| (m.0.min(x), m.1.min(y), m.2.max(x + 1), m.3.max(y + 1)));
    (x1 > 0).then_some((x0 + x1, y0 + y1))
}
/// Trim transparent margins, so icons from different sources end up the same size.
pub fn trim(p: Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let on = |x: usize, y: usize| p.bgra[(y * w + x) * 4 + 3] > 12;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if on(x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x1 <= x0 {
        return p;
    }
    // Keep it square, with the drawing in the middle: a soft shadow to one side does not move it.
    let (cx, cy) = middle(&p).unwrap_or((x0 + x1, y0 + y1));
    let reach = |c: usize, from: usize, to: usize| (2 * to).abs_diff(c).max(c.abs_diff(2 * from));
    let s = reach(cx, x0, x1).max(reach(cy, y0, y1));
    // Margins this small are left as they are.
    let s = if s * 100 >= w.max(h) * 92 { s.max(w).max(h) } else { s };
    if (s, s, cx, cy) == (w, h, w, h) {
        return p;
    }
    let mut out = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let (sx, sy) = ((cx + 2 * x) as isize - s as isize, (cy + 2 * y) as isize - s as isize);
            let (sx, sy) = (sx / 2, sy / 2);
            if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                let i = (sy as usize * w + sx as usize) * 4;
                out[(y * s + x) * 4..][..4].copy_from_slice(&p.bgra[i..i + 4]);
            }
        }
    }
    Pixels { w: s as u32, h: s as u32, bgra: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_pictures_of_a_gif_are_put_together() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        // Two pixels wide: red is drawn on the left, then blue on the right, which is cleared again before red is drawn once more.
        let mut b = b"GIF89a\x02\x00\x01\x00\x81\x00\x00".to_vec();
        b.extend([255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0]);
        for (x, colour, delay, after) in [(0u8, 0x44u8, 5u8, 1u8), (1, 0x4c, 0, 2), (0, 0x44, 20, 1)] {
            b.extend([0x21, 0xf9, 4, after << 2, delay, 0, 0, 0, 0x2c, x, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, colour, 1, 0]);
        }
        b.push(0x3b);
        let f = film(&b, 100, 20).unwrap();
        const RED: [u8; 4] = [0, 0, 255, 255];
        const BLUE: [u8; 4] = [255, 0, 0, 255];
        let seen: Vec<_> = f.iter().map(|(p, long)| (p.bgra.clone(), long.as_millis())).collect();
        assert_eq!(seen, [([RED, [0; 4]].concat(), 50), ([RED, BLUE].concat(), 100), ([RED, [0; 4]].concat(), 200)]);
        // Fewer pictures, the same time.
        let few = film(&b, 100, 2).unwrap();
        assert_eq!((few.len(), few.iter().map(|f| f.1.as_millis()).sum::<u128>()), (2, 350));
        assert!(film(b"GIF89a", 100, 20).is_err());
    }
    #[test]
    fn trimming_keeps_the_drawing() {
        let mut p = Pixels { w: 32, h: 32, bgra: vec![0; 32 * 32 * 4] };
        for y in 12..20 {
            for x in 8..24 {
                p.bgra[(y * 32 + x) * 4 + 3] = 255;
            }
        }
        let t = trim(p);
        assert_eq!((t.w, t.h), (16, 16));
        assert_eq!(t.bgra.as_chunks::<4>().0.iter().filter(|q| q[3] == 255).count(), 8 * 16);
    }
    #[test]
    fn a_large_drawing_is_centred_too() {
        // 60 of 64 pixels, against the upper edge, with a shadow below.
        let mut p = Pixels { w: 64, h: 64, bgra: vec![0; 64 * 64 * 4] };
        for y in 0..64 {
            for x in 2..62 {
                p.bgra[(y * 64 + x) * 4 + 3] = if y < 60 { 255 } else { 40 };
            }
        }
        let t = trim(p);
        let rows: Vec<_> = t.bgra.chunks(t.w as usize * 4).enumerate().filter(|(_, r)| r.contains(&255)).map(|r| r.0).collect();
        assert_eq!(rows.len(), 60, "all of it is still there");
        assert_eq!(rows[0], t.h as usize - 1 - rows[59]);
        assert_eq!(trim(t.clone()), t, "and stays where it is");
    }
    #[test]
    fn blur_keeps_brightness() {
        let mut p = Pixels { w: 40, h: 20, bgra: vec![100; 40 * 20 * 4] };
        p.blur(6);
        assert!(p.bgra.iter().all(|v| *v == 100));
        assert_eq!(p.shrink(4, 4).bgra, vec![100; 64]);
    }
}
