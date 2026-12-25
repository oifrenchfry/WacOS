//! Lê as palavras de cada página com o reconhecimento de texto do Windows (Windows.Media.Ocr), numa thread. O
//! Windows.Data.Pdf só desenha a página: o texto e onde ele está saem da própria imagem, o que também vale para PDF
//! digitalizado e para fotos. O pedido mais novo é lido primeiro (a página que está na tela).

use super::*;
use render::{open_pdf, render_page};
use std::sync::atomic::AtomicI32;
use std::sync::mpsc::{channel, Receiver, Sender};
use texto::Palavra;

pub const WM_PV_PALAVRAS: u32 = WM_APP + 10;

/// o documento aberto: pedidos de outro são descartados
pub static GERACAO: AtomicI32 = AtomicI32::new(0);

pub struct Pedido {
    pub gen: i32,
    pub pagina: usize,
    /// o tamanho da página nas medidas em que as marcas são desenhadas
    pub w: f32,
    pub h: f32,
    pub fonte: Fonte,
}
pub enum Fonte {
    Pdf(String),
    Imagem(Vec<u8>, u32, u32),
}
pub struct Lido {
    pub gen: i32,
    pub pagina: usize,
    /// o tamanho pedido (uma imagem recortada enquanto era lida já tem outro)
    pub w: f32,
    pub h: f32,
    /// None: o Windows não conseguiu ler (sem idioma de reconhecimento instalado, imagem grande demais)
    pub palavras: Option<Vec<Palavra>>,
}

static FILA: OnceLock<Sender<Pedido>> = OnceLock::new();

pub fn pedir(p: Pedido) {
    let fila = FILA.get_or_init(|| {
        let (tx, rx) = channel();
        std::thread::spawn(move || ler(rx));
        tx
    });
    let _ = fila.send(p);
}

/// o reconhecimento do Windows sobre pixels BGRA pré-multiplicados (o fundo transparente vira branco)
pub fn reconhecer(px: &[u8], w: u32, h: u32) -> Option<comum::windows::Media::Ocr::OcrResult> {
    use comum::windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use comum::windows::Media::Ocr::OcrEngine;
    use comum::windows::Storage::Streams::DataWriter;
    let n = w as usize * h as usize;
    if n == 0 || px.len() < n * 4 {
        return None;
    }
    // o motor le melhor com fundo opaco: desfaz o pre-multiplicado e poe branco atras
    let mut op = vec![255u8; n * 4];
    for i in 0..n {
        let al = px[i * 4 + 3] as u32;
        for k in 0..3 {
            op[i * 4 + k] = (((px[i * 4 + k] as u32 * 255 + 255 * (255 - al)) + 127) / 255).min(255) as u8;
        }
    }
    let es = DataWriter::new().ok()?;
    es.WriteBytes(&op).ok()?;
    let buf = es.DetachBuffer().ok()?;
    let sb = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32).ok()?;
    let eng = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    eng.RecognizeAsync(&sb).ok()?.get().ok()
}

fn palavras(px: &[u8], w: u32, h: u32, ex: f32, ey: f32) -> Option<Vec<Palavra>> {
    let res = reconhecer(px, w, h)?;
    let linhas = res.Lines().ok()?;
    let mut v = Vec::new();
    for i in 0..linhas.Size().ok()? {
        let ws = linhas.GetAt(i).ok()?.Words().ok()?;
        for k in 0..ws.Size().ok()? {
            let p = ws.GetAt(k).ok()?;
            let r = p.BoundingRect().ok()?;
            v.push(Palavra { texto: p.Text().ok()?.to_string(), linha: i, x0: r.X * ex, y0: r.Y * ey, x1: (r.X + r.Width) * ex, y1: (r.Y + r.Height) * ey });
        }
    }
    Some(v)
}

/// a largura em que a página do PDF é desenhada para ler: 3x o tamanho dela, dentro do limite do motor
fn largura(w: f32, h: f32) -> i32 {
    let max = comum::windows::Media::Ocr::OcrEngine::MaxImageDimension().unwrap_or(2600) as f32;
    let l = (w * 3.0).clamp(1600.0, 3000.0).min(max);
    l.min(max * w / h.max(1.0)).max(1.0) as i32
}

fn ler(rx: Receiver<Pedido>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(wic) = (unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }) else { return };
    let mut doc: Option<(i32, PdfDocument)> = None;
    let mut fila: Vec<Pedido> = Vec::new();
    loop {
        if fila.is_empty() {
            let Ok(p) = rx.recv() else { return };
            fila.push(p);
        }
        fila.extend(rx.try_iter());
        let Some(p) = fila.pop() else { continue };
        if p.gen != GERACAO.load(Ordering::SeqCst) {
            continue;
        }
        let v = match &p.fonte {
            Fonte::Pdf(caminho) => {
                if doc.as_ref().map(|d| d.0) != Some(p.gen) {
                    doc = open_pdf(caminho).ok().map(|d| (p.gen, d));
                }
                doc.as_ref().and_then(|d| render_page(&wic, &d.1, p.pagina as i32, largura(p.w, p.h)).ok().flatten()).and_then(|(w, h, px)| palavras(&px, w, h, p.w / w as f32, p.h / h as f32))
            }
            Fonte::Imagem(px, w, h) => palavras(px, *w, *h, p.w / *w as f32, p.h / *h as f32),
        };
        post_box(WM_PV_PALAVRAS, Lido { gen: p.gen, pagina: p.pagina, w: p.w, h: p.h, palavras: v });
    }
}
