//! O GIF animado.

use super::*;

// ---- Discord (Luv, build-67): o GIF ficava parado no primeiro quadro. Os quadros são montados na tela lógica do
// GIF (posição de cada um, descarte 2 = apaga o retângulo, 3 = volta ao anterior) e trocados por um timer.
pub struct Gif {
    w: u32,
    h: u32,
    decoder: IWICBitmapDecoder,
    canvas: Vec<u8>,
    next: u32,
    count: u32,
}
// WIC decoder and its stream stay on the UI apartment.
pub static GIF: Global<Option<Gif>> = Global::new(None);
fn gif_bytes(w: u32, h: u32) -> Option<usize> {
    let bytes = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    (bytes > 0 && bytes <= 64 * 1024 * 1024).then_some(bytes)
}

#[test]
fn gif_frame_budget() {
    assert_eq!(gif_bytes(1920, 1080), Some(8294400));
    assert_eq!(gif_bytes(u32::MAX, u32::MAX), None);
    assert_eq!(gif_bytes(8192, 8192), None);
}

pub const T_GIF: usize = 8;
fn meta_u32(q: &IWICMetadataQueryReader, k: &str) -> Option<u32> {
    let kw = wz(k);
    let mut v = PROPVARIANT::default();
    unsafe { q.GetMetadataByName(pc(&kw), &mut v).ok()? };
    u32::try_from(&v).ok().or_else(|| u16::try_from(&v).ok().map(|x| x as u32)).or_else(|| {
        // o descarte do GIF vem como VT_UI1 (17), sem conversão pronta no PROPVARIANT
        let r = v.as_raw();
        unsafe { (r.Anonymous.Anonymous.vt == 17).then(|| r.Anonymous.Anonymous.Anonymous.bVal as u32) }
    })
}
fn decode_gif(wic: &IWICImagingFactory, st: &IStream) -> Option<Gif> {
    unsafe {
        let dec = wic.CreateDecoderFromStream(st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let n = dec.GetFrameCount().ok()?;
        if n < 2 {
            return None;
        }
        let gq = dec.GetMetadataQueryReader().ok();
        let (mut w_, mut h) = (gq.as_ref().and_then(|q| meta_u32(q, "/logscrdesc/Width")).unwrap_or(0), gq.as_ref().and_then(|q| meta_u32(q, "/logscrdesc/Height")).unwrap_or(0));
        if w_ == 0 || h == 0 {
            let fr = dec.GetFrame(0).ok()?;
            fr.GetSize(&mut w_, &mut h).ok()?;
        }
        Some(Gif { w: w_, h, decoder: dec, canvas: vec![0; gif_bytes(w_, h)?], next: 0, count: n })
    }
}

fn next_gif_frame(wic: &IWICImagingFactory, gif: &mut Gif) -> Option<(Vec<u8>, u32)> {
    let (w_, h, k) = (gif.w, gif.h, gif.next);
    let dec = &gif.decoder;
    let tela = &mut gif.canvas;
    if k == 0 {
        tela.fill(0);
    }
    unsafe {
        let fr = dec.GetFrame(k).ok()?;
        let q = fr.GetMetadataQueryReader().ok();
        let m = |key: &str| q.as_ref().and_then(|q| meta_u32(q, key)).unwrap_or(0);
        let (fx, fy, desc, atraso) = (m("/imgdesc/Left"), m("/imgdesc/Top"), m("/grctlext/Disposal"), m("/grctlext/Delay"));
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut fw, mut fh) = (0, 0);
        cv.GetSize(&mut fw, &mut fh).ok()?;
        let mut px = vec![0u8; gif_bytes(fw, fh)?];
        cv.CopyPixels(std::ptr::null(), fw * 4, &mut px).ok()?;
        let antes = if desc == 3 { Some(tela.clone()) } else { None };
        for y in 0..fh {
            let ty = fy + y;
            if ty >= h {
                break;
            }
            for x in 0..fw {
                let tx = fx + x;
                if tx >= w_ {
                    break;
                }
                let s_ = ((y * fw + x) * 4) as usize;
                if px[s_ + 3] == 0 {
                    continue; // transparente: fica o que já estava
                }
                let d = ((ty * w_ + tx) * 4) as usize;
                tela[d..d + 4].copy_from_slice(&px[s_..s_ + 4]);
            }
        }
        // atraso em centésimos; 0 ou 1 os navegadores tratam como 100 ms
        let ms = if atraso <= 1 { 100 } else { atraso * 10 };
        let displayed = tela.clone();
        match desc {
            2 => {
                for y in fy..(fy + fh).min(h) {
                    for x in fx..(fx + fw).min(w_) {
                        let d = ((y * w_ + x) * 4) as usize;
                        tela[d..d + 4].fill(0);
                    }
                }
            }
            3 => {
                if let Some(a_) = antes {
                    *tela = a_;
                }
            }
            _ => {}
        }
        gif.next = (k + 1) % gif.count;
        Some((displayed, ms))
    }
}
pub fn gif_para() {
    *GIF.get() = None;
    unsafe {
        let _ = KillTimer(a().hwnd, T_GIF);
    }
}
/// o próximo quadro do GIF (parado com anotações: a imagem editável é o primeiro quadro)
pub fn gif_tick() {
    let a = a();
    unsafe {
        let _ = KillTimer(a.hwnd, T_GIF);
    }
    if a.pdf || !a.anns.is_empty() || a.pages.len() != 1 {
        return;
    }
    let Some(rt) = a.rt.clone() else { return };
    let Some(gf) = GIF.get().as_mut() else { return };
    if (gf.w, gf.h) != (a.img.w, a.img.h) {
        // a imagem foi recortada ou girada: fica parada
        gif_para();
        return;
    }
    let Some((px, ms)) = next_gif_frame(&a.wic, gf) else {
        gif_para();
        return;
    };
    a.pages[0].bmp = make_bitmap(&rt, gf.w, gf.h, &px);
    unsafe {
        SetTimer(a.hwnd, T_GIF, ms.max(20), None);
    }
    invalidate();
}

/// começa a animar o GIF que acabou de abrir
pub fn iniciar_gif(bytes: Vec<u8>) {
    // from memory: the decoder lives as long as the animation and must not hold the file open
    let Some(mut g) = unsafe { SHCreateMemStream(Some(&bytes)) }.and_then(|st| decode_gif(&a().wic, &st)) else { return };
    let (w, h) = (a().img.w, a().img.h);
    let Some((frame, ms)) = next_gif_frame(&a().wic, &mut g).filter(|_| g.w == w && g.h == h) else { return };
    // o primeiro quadro montado (com a posição certa) vale também para a imagem editável
    a().img = std::rc::Rc::new(imagem::Img { w, h, px: frame });
    if let (Some(rt), Some(p)) = (a().rt.clone(), a().pages.first_mut()) {
        p.bmp = bitmap_da_imagem(&rt, &a().img);
    }
    *GIF.get() = Some(g);
    if a().foto.is_none() {
        unsafe {
            SetTimer(a().hwnd, T_GIF, ms.max(20), None);
        }
    }
}
