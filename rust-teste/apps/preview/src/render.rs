//! O PDF no Windows.Data.Pdf: abrir e desenhar as páginas numa thread, e desenhar uma página na hora (exportar,
//! ocultar, imprimir).

use super::*;

/// o erro do Windows de senha que falta ou está errada
fn e_de_senha(e: &Error) -> bool {
    e.code() == ERROR_INVALID_PASSWORD.to_hresult() || e.code().0 as u32 == 0x8007052B
}
pub fn open_pdf(path: &str) -> Result<PdfDocument> {
    match open_pdf_windows(path) {
        // o Windows não abre a cifra AES-256 do PDF 2.0 (0x80048040, mesmo com a senha certa): o lopdf decifra na
        // memória, sem gravar nada no disco
        Err(e) if !e_de_senha(&e) => match paginas::decifrar(std::path::Path::new(path), &edicao::senha()) {
            paginas::Cifra::Aberto(b) => pdf_da_memoria(&b),
            paginas::Cifra::Senha => Err(Error::from(ERROR_INVALID_PASSWORD.to_hresult())),
            paginas::Cifra::Nao => Err(e),
        },
        r => r,
    }
}
fn pdf_da_memoria(b: &[u8]) -> Result<PdfDocument> {
    let ms = InMemoryRandomAccessStream::new()?;
    let dw_ = comum::windows::Storage::Streams::DataWriter::CreateDataWriter(&ms)?;
    dw_.WriteBytes(b)?;
    dw_.StoreAsync()?.get()?;
    dw_.DetachStream()?;
    ms.Seek(0)?;
    PdfDocument::LoadFromStreamAsync(&ms)?.get()
}
fn open_pdf_windows(path: &str) -> Result<PdfDocument> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.get()?;
    let senha = edicao::senha();
    if senha.is_empty() {
        PdfDocument::LoadFromFileAsync(&file)?.get()
    } else {
        PdfDocument::LoadFromFileWithPasswordAsync(&file, &HSTRING::from(senha))?.get()
    }
}
pub fn render_page(wic: &IWICImagingFactory, doc: &PdfDocument, page: i32, width: i32) -> Result<Option<(u32, u32, Vec<u8>)>> {
    let pg = doc.GetPage(page as u32)?;
    let ms = InMemoryRandomAccessStream::new()?;
    let opt = PdfPageRenderOptions::new()?;
    opt.SetDestinationWidth(width as u32)?;
    opt.SetBackgroundColor(Color { A: 255, R: 255, G: 255, B: 255 })?;
    pg.RenderWithOptionsToStreamAsync(&ms, &opt)?.get()?;
    ms.Seek(0)?;
    let st: IStream = unsafe { CreateStreamOverRandomAccessStream(&ms.cast::<IUnknown>()?)? };
    Ok(decode_stream(wic, &st))
}

/// desenha agora as páginas pedidas de um arquivo, a `ppp` pontos por polegada (numa thread à parte: esperar o
/// Windows.Data.Pdf na thread da janela trava)
pub fn desenhar(caminho: &str, paginas_: &[usize], ppp: f32) -> Vec<(usize, imagem::Img)> {
    let (c, v) = (caminho.to_string(), paginas_.to_vec());
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut o = Vec::new();
        let Ok(wic) = (unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }) else { return o };
        let Ok(doc) = open_pdf(&c) else { return o };
        for i in v {
            // o tamanho que o Windows dá é em pontos de tela (96 por polegada)
            let Ok(s) = doc.GetPage(i as u32).and_then(|p| p.Size()) else { continue };
            let largura = (s.Width / 96.0 * ppp).round().clamp(32.0, 7000.0);
            if let Ok(Some((w, h, px))) = render_page(&wic, &doc, i as i32, largura as i32) {
                o.push((i, imagem::Img { w, h, px }));
            }
        }
        o
    })
    .join()
    .unwrap_or_default()
}

// ---- thread do PDF
#[derive(Clone, Copy)]
struct Job {
    gen: i32,
    page: i32,
    width: i32,
    mini: bool,
}
#[derive(Default)]
struct Fila {
    jobs: VecDeque<Job>,
    path: String,
    gen: i32,
    quit: bool,
}
pub struct PageResult {
    pub gen: i32,
    pub page: i32,
    pub width: i32,
    pub mini: bool,
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}
pub struct InfoResult {
    pub gen: i32,
    pub sizes: Vec<(f32, f32)>,
    pub error: String,
}
static FILA: OnceLock<(Mutex<Fila>, Condvar)> = OnceLock::new();
fn fila() -> &'static (Mutex<Fila>, Condvar) {
    FILA.get_or_init(|| (Mutex::new(Fila { gen: -1, ..Default::default() }), Condvar::new()))
}

/// outro documento (ou o mesmo, mudado): os pedidos antigos caem
pub fn abrir(path: String, gen: i32) {
    dbg(format!("abrir gen={gen} {path}"));
    let (m, cv) = fila();
    let mut f = m.lock().unwrap();
    f.jobs.clear();
    f.path = path;
    f.gen = gen;
    cv.notify_one();
}
pub fn sair() {
    let (m, cv) = fila();
    m.lock().unwrap().quit = true;
    cv.notify_all();
}
pub fn request(page: i32, width: i32, mini: bool) {
    let (m, cv) = fila();
    let mut f = m.lock().unwrap();
    let g = a().gen;
    if let Some(j) = f.jobs.iter_mut().find(|j| j.page == page && j.gen == g && j.mini == mini) {
        j.width = width;
        return;
    }
    let j = Job { gen: g, page, width, mini };
    // as páginas na tela passam na frente das miniaturas
    if mini {
        f.jobs.push_back(j);
    } else {
        let i = f.jobs.iter().position(|j| j.mini).unwrap_or(f.jobs.len());
        f.jobs.insert(i, j);
    }
    cv.notify_one();
}

pub fn dbg(t: String) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("C:\\wacos-teste\\pv.log") {
        let _ = writeln!(f, "{t}");
    }
}
pub fn pdf_thread() {
    dbg("thread start".into());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(wic) = (unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }) else { return };
    let mut doc: Option<PdfDocument> = None;
    let mut doc_gen = -1;
    loop {
        let (job, path, gen) = {
            let (m, cv) = fila();
            let mut f = m.lock().unwrap();
            while !(f.quit || !f.jobs.is_empty() || f.gen != doc_gen) {
                f = cv.wait(f).unwrap();
            }
            if f.quit {
                return;
            }
            let job = if f.gen == doc_gen { f.jobs.pop_front() } else { None };
            (job, f.path.clone(), f.gen)
        };
        dbg(format!("wake gen={gen} doc_gen={doc_gen} path={path} job={}", job.is_some()));
        if gen != doc_gen {
            doc_gen = gen;
            doc = None;
            if path.is_empty() {
                continue;
            }
            let mut info = InfoResult { gen, sizes: Vec::new(), error: String::new() };
            let r = open_pdf(&path);
            dbg(format!("open_pdf ok={} err={:?}", r.is_ok(), r.as_ref().err()));
            match r {
                Ok(d) => {
                    let n = d.PageCount().unwrap_or(0);
                    for i in 0..n {
                        if let Ok(s) = d.GetPage(i).and_then(|p| p.Size()) {
                            info.sizes.push((s.Width, s.Height));
                        }
                    }
                    doc = Some(d);
                }
                Err(e) => {
                    let senha = e_de_senha(&e);
                    info.error = tr(if senha { "O PDF tem senha." } else { "Não foi possível abrir o PDF." });
                }
            }
            dbg(format!("post info pages={}", info.sizes.len()));
            post_box(WM_PV_INFO, info);
            continue;
        }
        let (Some(d), Some(job)) = (&doc, job) else { continue };
        if job.gen != doc_gen || job.page < 0 || job.page >= d.PageCount().unwrap_or(0) as i32 {
            continue;
        }
        let (w_, h, px) = render_page(&wic, d, job.page, job.width).ok().flatten().unwrap_or_default();
        post_box(WM_PV_PAGE, PageResult { gen: job.gen, page: job.page, width: job.width, mini: job.mini, w: w_, h, px });
    }
}
