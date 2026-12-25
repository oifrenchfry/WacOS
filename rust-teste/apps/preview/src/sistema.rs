//! O que a Pré-Visualização pede ao Windows: decodificar e codificar (WIC), redimensionar, área de transferência,
//! arrastar para fora, abrir vários arquivos e as preferências.

use super::*;
use comum::windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use comum::windows::Win32::System::Ole::DROPEFFECT_COPY;
use comum::windows::Win32::UI::Shell::Common::ITEMIDLIST;
use imagem::Img;

pub fn wic() -> &'static IWICImagingFactory {
    &a().wic
}

pub fn ext_of(p: &str) -> String {
    std::path::Path::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
pub fn is_pdf(p: &str) -> bool {
    ext_of(p) == "pdf"
}
pub fn is_image(p: &str) -> bool {
    ["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "ico", "jfif", "avif", "dds", "jxr", "psd"].contains(&ext_of(p).as_str())
}
pub fn file_name(p: &str) -> String {
    p.rsplit(['\\', '/']).next().unwrap_or(p).to_string()
}
pub fn sem_extensao(p: &str) -> String {
    let mut n = file_name(p);
    if let Some(i) = n.rfind('.').filter(|&i| i > 0) {
        n.truncate(i);
    }
    n
}
/// um caminho livre na pasta temporária, com o nome pedido
pub fn temporario(nome: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("wacos-preview-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    d.join(nome)
}

// ---- imagens

fn do_fluxo(st: &IStream) -> Option<Img> {
    let (w, h, px) = decode_stream(wic(), st)?;
    Some(Img { w, h, px })
}

/// os pixels da imagem, já de pé (a orientação do EXIF vale)
pub fn decodificar(b: &[u8]) -> Option<Img> {
    if b.starts_with(b"8BPS") {
        return psd::ler(b);
    }
    let st = unsafe { SHCreateMemStream(Some(b)) }?;
    let img = do_fluxo(&st)?;
    // o HEIF do Windows já entrega de pé; JPEG e TIFF vêm como a câmera gravou
    let de_pe = b.starts_with(&[0xFF, 0xD8]) || b.starts_with(b"II*\0") || b.starts_with(b"MM\0*");
    Some(match exif::ler(b).filter(|_| de_pe) {
        Some(x) => imagem::orientar(img, x.orientacao),
        None => img,
    })
}

pub fn ler_imagem(caminho: &str) -> Option<Img> {
    decodificar(&std::fs::read(caminho).ok()?)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Formato {
    Jpeg,
    Png,
    Tiff,
    Bmp,
    Gif,
    Heic,
}

impl Formato {
    pub fn da_extensao(e: &str) -> Option<Formato> {
        Some(match e {
            "jpg" | "jpeg" | "jfif" => Formato::Jpeg,
            "png" => Formato::Png,
            "tif" | "tiff" => Formato::Tiff,
            "bmp" => Formato::Bmp,
            "gif" => Formato::Gif,
            "heic" | "heif" => Formato::Heic,
            _ => return None,
        })
    }
    pub fn extensao(self) -> &'static str {
        match self {
            Formato::Jpeg => "jpg",
            Formato::Png => "png",
            Formato::Tiff => "tif",
            Formato::Bmp => "bmp",
            Formato::Gif => "gif",
            Formato::Heic => "heic",
        }
    }
    pub fn nome(self) -> &'static str {
        match self {
            Formato::Jpeg => "JPEG",
            Formato::Png => "PNG",
            Formato::Tiff => "TIFF",
            Formato::Bmp => "BMP",
            Formato::Gif => "GIF",
            Formato::Heic => "HEIC",
        }
    }
}

fn bitmap_de(img: &Img) -> Result<IWICBitmap> {
    unsafe { wic().CreateBitmapFromMemory(img.w, img.h, &GUID_WICPixelFormat32bppPBGRA, img.w * 4, &img.px) }
}

fn codificar_em(img: &Img, f: Formato, qualidade: f32, arquivo: &std::path::Path) -> Result<()> {
    // sem transparência nesses formatos: o fundo fica branco
    let chapada;
    let img = if matches!(f, Formato::Jpeg | Formato::Bmp | Formato::Heic) && !img.opaca() {
        chapada = imagem::sobre_branco(img);
        &chapada
    } else {
        img
    };
    unsafe {
        let src = bitmap_de(img)?;
        let st = wic().CreateStream()?;
        let p = wz(&arquivo.to_string_lossy());
        st.InitializeFromFilename(pc(&p), GENERIC_WRITE.0)?;
        let cont = match f {
            Formato::Jpeg => GUID_ContainerFormatJpeg,
            Formato::Png => GUID_ContainerFormatPng,
            Formato::Tiff => GUID_ContainerFormatTiff,
            Formato::Bmp => GUID_ContainerFormatBmp,
            Formato::Gif => GUID_ContainerFormatGif,
            Formato::Heic => GUID_ContainerFormatHeif,
        };
        let enc = wic().CreateEncoder(&cont, std::ptr::null())?;
        enc.Initialize(&st, WICBitmapEncoderNoCache)?;
        let mut fe: Option<IWICBitmapFrameEncode> = None;
        let mut props: Option<IPropertyBag2> = None;
        enc.CreateNewFrame(&mut fe, &mut props)?;
        let fe = fe.ok_or_else(|| Error::from(E_FAIL))?;
        if matches!(f, Formato::Jpeg | Formato::Heic) {
            if let Some(bag) = &props {
                let mut nome = wz("ImageQuality");
                let opc = PROPBAG2 { pstrName: PWSTR(nome.as_mut_ptr()), ..Default::default() };
                let v = VARIANT::from(qualidade.clamp(0.05, 1.0));
                let _ = bag.Write(1, &opc, &v);
            }
        }
        fe.Initialize(props.as_ref())?;
        fe.SetSize(img.w, img.h)?;
        let mut fmt = match f {
            Formato::Jpeg | Formato::Bmp | Formato::Heic => GUID_WICPixelFormat24bppBGR,
            Formato::Gif => GUID_WICPixelFormat8bppIndexed,
            _ => GUID_WICPixelFormat32bppBGRA,
        };
        fe.SetPixelFormat(&mut fmt)?;
        let cv = wic().CreateFormatConverter()?;
        if f == Formato::Gif {
            let pal = wic().CreatePalette()?;
            pal.InitializeFromBitmap(&src, 256, true)?;
            cv.Initialize(&src, &fmt, WICBitmapDitherTypeErrorDiffusion, &pal, 50.0, WICBitmapPaletteTypeCustom)?;
            fe.SetPalette(&pal)?;
        } else {
            cv.Initialize(&src, &fmt, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        }
        fe.WriteSource(&cv, std::ptr::null())?;
        fe.Commit()?;
        enc.Commit()
    }
}

/// os bytes do arquivo no formato pedido; `original` = de onde levar os metadados (JPEG)
pub fn codificar(img: &Img, f: Formato, qualidade: f32, original: Option<&[u8]>) -> Option<Vec<u8>> {
    let tmp = temporario(&format!("cod.{}", f.extensao()));
    let r = codificar_em(img, f, qualidade, &tmp);
    if let Err(e) = &r {
        eprintln!("codificar {}: {e}", f.nome());
    }
    let b = r.ok().and_then(|_| std::fs::read(&tmp).ok());
    let _ = std::fs::remove_file(&tmp);
    let b = b?;
    Some(match original {
        Some(o) if f == Formato::Jpeg => exif::levar_metadados(o, &b),
        _ => b,
    })
}

/// grava por inteiro num vizinho e troca: uma falha não deixa o arquivo pela metade
pub fn gravar_atomico(destino: &str, b: &[u8]) -> bool {
    let tmp = format!("{destino}.tmp");
    let ok = std::fs::write(&tmp, b).is_ok() && (0..20).any(|_| std::fs::rename(&tmp, destino).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(50)); false });
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

pub fn redimensionar(img: &Img, w: u32, h: u32) -> Option<Img> {
    if w == 0 || h == 0 || w > 30000 || h > 30000 || (w as u64 * h as u64) > 200_000_000 {
        return None;
    }
    unsafe {
        let src = bitmap_de(img).ok()?;
        let s = wic().CreateBitmapScaler().ok()?;
        s.Initialize(&src, w, h, WICBitmapInterpolationModeFant).ok()?;
        let mut px = vec![0u8; w as usize * h as usize * 4];
        s.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some(Img { w, h, px })
    }
}

// ---- área de transferência

fn formato_png() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}

fn dados_da_area(fmt: u32) -> Option<Vec<u8>> {
    unsafe {
        let h = GetClipboardData(fmt).ok()?;
        let g = HGLOBAL(h.0);
        let n = GlobalSize(g);
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(g);
        Some(v)
    }
}

/// um CF_DIB vira um BMP (o cabeçalho de arquivo na frente) para o WIC ler
fn dib_para_bmp(d: &[u8]) -> Option<Vec<u8>> {
    let u32_ = |i: usize| d.get(i..i + 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
    let tam = u32_(0)?;
    let bits = u16::from_le_bytes([*d.get(14)?, *d.get(15)?]) as u32;
    let compressao = u32_(16)?;
    let mut cores = u32_(32)?;
    if cores == 0 && bits <= 8 {
        cores = 1 << bits;
    }
    let mascaras = if compressao == 3 && tam == 40 { 12 } else { 0 };
    let dados = 14u32.checked_add(tam)?.checked_add(cores.checked_mul(4)?)?.checked_add(mascaras)?;
    let mut o = b"BM".to_vec();
    o.extend((d.len() as u32 + 14).to_le_bytes());
    o.extend([0u8; 4]);
    o.extend(dados.to_le_bytes());
    o.extend_from_slice(d);
    Some(o)
}

/// há imagem (ou arquivo de imagem) para colar
pub fn area_tem_imagem() -> bool {
    unsafe { IsClipboardFormatAvailable(formato_png()).is_ok() || IsClipboardFormatAvailable(8 /* CF_DIB */).is_ok() || IsClipboardFormatAvailable(15 /* CF_HDROP */).is_ok() }
}

pub fn colar_imagem() -> Option<Img> {
    unsafe {
        OpenClipboard(a().hwnd).ok()?;
        let png = dados_da_area(formato_png());
        let dib = if png.is_none() { dados_da_area(8) } else { None };
        let mut arquivo = None;
        if png.is_none() && dib.is_none() {
            if let Ok(h) = GetClipboardData(15) {
                let mut b = [0u16; 1024];
                let n = DragQueryFileW(HDROP(h.0), 0, Some(&mut b));
                if n > 0 {
                    arquivo = Some(from_w(&b[..n as usize]));
                }
            }
        }
        let _ = CloseClipboard();
        if let Some(p) = png {
            return decodificar(&p);
        }
        if let Some(d) = dib {
            let mut img = decodificar(&dib_para_bmp(&d)?)?;
            // muitos programas deixam o alfa zerado no DIB: aí a imagem é opaca
            if img.px.chunks_exact(4).all(|p| p[3] == 0) {
                img.px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
            }
            return Some(img);
        }
        arquivo.filter(|p| is_image(p)).and_then(|p| ler_imagem(&p))
    }
}

fn por_na_area(fmt: u32, b: &[u8]) -> bool {
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, b.len()) else { return false };
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(g);
            return false;
        }
        std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
        let _ = GlobalUnlock(g);
        if SetClipboardData(fmt, HANDLE(g.0)).is_err() {
            let _ = GlobalFree(g);
            return false;
        }
        true
    }
}

/// a imagem na área de transferência: PNG (com transparência) e DIB (para os programas antigos)
pub fn copiar_imagem(img: &Img) -> bool {
    if img.vazia() {
        return false;
    }
    let png = codificar(img, Formato::Png, 1.0, None);
    let (w, h) = (img.w as usize, img.h as usize);
    let chapada = imagem::sobre_branco(img);
    let hdr = std::mem::size_of::<BITMAPINFOHEADER>();
    let mut dib = vec![0u8; hdr + w * h * 4];
    let bh = BITMAPINFOHEADER { biSize: hdr as u32, biWidth: w as i32, biHeight: h as i32, biPlanes: 1, biBitCount: 32, ..Default::default() };
    unsafe {
        std::ptr::copy_nonoverlapping(&bh as *const _ as *const u8, dib.as_mut_ptr(), hdr);
    }
    for y in 0..h {
        // de baixo para cima
        dib[hdr + y * w * 4..hdr + (y + 1) * w * 4].copy_from_slice(&chapada.px[(h - 1 - y) * w * 4..(h - y) * w * 4]);
    }
    unsafe {
        if OpenClipboard(a().hwnd).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let mut ok = por_na_area(8, &dib);
        if let Some(p) = png {
            ok |= por_na_area(formato_png(), &p);
        }
        let _ = CloseClipboard();
        ok
    }
}

// ---- arrastar para fora e abrir vários

/// arrasta arquivos para a Mesa, o Finder, um e-mail...
pub fn arrastar(caminhos: &[String]) {
    unsafe {
        let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
        for c in caminhos {
            let p = wz(c);
            let mut id: *mut ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(pc(&p), None, &mut id, 0, None).is_ok() && !id.is_null() {
                ids.push(id);
            }
        }
        if !ids.is_empty() {
            let dados = SHCreateShellItemArrayFromIDLists(&ids).and_then(|v| v.BindToHandler::<_, IDataObject>(None, &BHID_DataObject));
            match dados {
                Ok(d) => {
                    let _ = ReleaseCapture();
                    let _ = SHDoDragDrop(a().hwnd, &d, None, DROPEFFECT_COPY);
                }
                Err(e) => eprintln!("arrastar: {e}"),
            }
        }
        for id in ids {
            ILFree(Some(id));
        }
    }
}

/// a janela Abrir com vários arquivos
pub fn escolher_varios() -> Vec<String> {
    unsafe {
        let Ok(d) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return Vec::new() };
        let (n1, f1, n2, f2) = (wz(&tr("Imagens e PDF")), wz("*.pdf;*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.tif;*.tiff;*.webp;*.heic;*.ico;*.psd;*.avif"), wz(&tr("Todos")), wz("*.*"));
        let specs = [
            comum::windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC { pszName: pc(&n1), pszSpec: pc(&f1) },
            comum::windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC { pszName: pc(&n2), pszSpec: pc(&f2) },
        ];
        let _ = d.SetFileTypes(&specs);
        let _ = d.SetOptions(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM);
        if d.Show(a().hwnd).is_err() {
            return Vec::new();
        }
        let Ok(r) = d.GetResults() else { return Vec::new() };
        (0..r.GetCount().unwrap_or(0))
            .filter_map(|i| {
                let p = r.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const c_void));
                s
            })
            .collect()
    }
}

// ---- preferências

#[derive(Clone, Default)]
pub struct Prefs {
    /// pôr o nome nas anotações (desligado de fábrica)
    pub autor_nas_notas: bool,
    pub autor: String,
    /// a cor em volta do documento (índice em TELAS; 0 = a do tema)
    pub tela: usize,
    pub pdf_escuro: bool,
    /// 0 rolagem contínua, 1 uma página, 2 duas páginas
    pub vista: i32,
    /// a barra lateral (lateral::MINIATURAS...)
    pub lateral: i32,
}

pub fn prefs_ler() -> Prefs {
    let mut p = Prefs { lateral: lateral::MINIATURAS, ..Default::default() };
    for l in app2d::read_lines(&data_path("preview.txt")) {
        let Some((k, v)) = l.split_once('=') else { continue };
        match k.trim_start_matches('\u{FEFF}') {
            "autor_nas_notas" => p.autor_nas_notas = v == "1",
            "autor" => p.autor = v.to_string(),
            "tela" => p.tela = v.parse().unwrap_or(0),
            "pdf_escuro" => p.pdf_escuro = v == "1",
            "vista" => p.vista = v.parse().unwrap_or(0).clamp(0, 2),
            "lateral" => p.lateral = v.parse().unwrap_or(1).clamp(0, lateral::FOLHA),
            _ => {}
        }
    }
    if p.autor.is_empty() {
        p.autor = std::env::var("USERNAME").unwrap_or_default();
    }
    p
}

pub fn prefs_gravar() {
    let p = &a().prefs;
    let v = vec![
        format!("autor_nas_notas={}", p.autor_nas_notas as i32),
        format!("autor={}", p.autor),
        format!("tela={}", p.tela),
        format!("pdf_escuro={}", p.pdf_escuro as i32),
        format!("vista={}", p.vista),
        format!("lateral={}", p.lateral),
    ];
    if a().foto.is_none() {
        app2d::write_lines(&data_path("preview.txt"), &v);
    }
}
