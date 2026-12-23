//! Editar > Aparar (Ctrl+T), como no QuickTime do Mac: no lugar da barra de controles aparece a faixa com a moldura
//! amarela e as duas alças. Aparar grava o trecho num arquivo novo (MediaTranscoder); o original fica como está.

use comum::barravideo::Hit;
use comum::windows::core::*;
use comum::windows::Foundation::TimeSpan;
use comum::windows::Media::MediaProperties::*;
use comum::windows::Media::Transcoding::MediaTranscoder;
use comum::windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
use comum::windows::Win32::Foundation::E_FAIL;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::*;

pub const INI: i32 = 100;
pub const FIM: i32 = 101;
pub const TRILHO: i32 = 102;
pub const OK: i32 = 103;
pub const CANCELAR: i32 = 104;
pub const LARGURA: f32 = 560.0;
pub const ALTURA: f32 = 88.0;
/// o menor trecho que as alças deixam (s)
const MINIMO: f64 = 0.5;
/// a largura de cada alça amarela
const ALCA: f32 = 14.0;

pub struct Corte {
    pub ini: f64,
    pub fim: f64,
    /// a alça que está sendo arrastada (INI, FIM ou TRILHO)
    pub arrasta: i32,
    pub salvando: bool,
}

impl Corte {
    pub fn novo(total: f64) -> Corte {
        Corte { ini: 0.0, fim: total, arrasta: 0, salvando: false }
    }
    /// a alça `alca` foi para o instante `t`: as duas nunca se cruzam e sobra ao menos MINIMO segundos
    pub fn mover(&mut self, alca: i32, t: f64, total: f64) {
        let folga = MINIMO.min(total);
        if alca == INI {
            self.ini = t.clamp(0.0, (self.fim - folga).max(0.0));
        } else if alca == FIM {
            self.fim = t.clamp((self.ini + folga).min(total), total);
        }
    }
    /// sem nada cortado não há o que salvar
    pub fn mudou(&self, total: f64) -> bool {
        self.ini > 0.01 || self.fim < total - 0.01
    }
}

/// o instante (s) que corresponde ao x dentro do trilho (a área entre as alças)
pub fn instante(x: f32, trilho: &RectF, total: f64) -> f64 {
    let l = (trilho.right - trilho.left).max(1.0);
    ((x - trilho.left) / l).clamp(0.0, 1.0) as f64 * total
}

/// "vídeo.mp4" -> "vídeo (aparado).mp4"; o que não é áudio vira .mp4, o áudio .m4a
pub fn nome_aparado(origem: &str, audio: bool, sufixo: &str) -> String {
    let base = std::path::Path::new(origem).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{base} ({sufixo}).{}", if audio { "m4a" } else { "mp4" })
}

/// grava o trecho [ini, fim] de `origem` em `destino` (H.264/AAC em MP4, ou AAC em M4A para áudio). Demora: chamar
/// fora da thread da janela.
pub fn exportar(origem: &str, destino: &str, ini: f64, fim: f64) -> Result<()> {
    let entrada = StorageFile::GetFileFromPathAsync(&HSTRING::from(origem))?.get()?;
    let perfil = MediaEncodingProfile::CreateFromFileAsync(&entrada)?.get()?;
    let video = perfil.Video().ok().filter(|v| v.Width().unwrap_or(0) > 0);
    let saida = match &video {
        Some(v) => {
            // o perfil H.264 com o tamanho, a taxa de quadros e a de bits do original
            let p = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?;
            let pv = p.Video()?;
            pv.SetWidth(v.Width()? & !1)?;
            pv.SetHeight(v.Height()? & !1)?;
            let bits = v.Bitrate().unwrap_or(0);
            if bits > 0 {
                pv.SetBitrate(bits.clamp(500_000, 40_000_000))?;
            }
            let (fr, o) = (v.FrameRate()?, pv.FrameRate()?);
            if fr.Numerator().unwrap_or(0) > 0 && fr.Denominator().unwrap_or(0) > 0 {
                o.SetNumerator(fr.Numerator()?)?;
                o.SetDenominator(fr.Denominator()?)?;
            }
            if perfil.Audio().ok().filter(|a| a.SampleRate().unwrap_or(0) > 0).is_none() {
                p.SetAudio(None)?;
            }
            p
        }
        None => MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High)?,
    };
    let dst = std::path::Path::new(destino);
    let (Some(dir), Some(nome)) = (dst.parent(), dst.file_name()) else { return Err(Error::from(E_FAIL)) };
    let pasta = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.as_os_str()))?.get()?;
    let arquivo = pasta.CreateFileAsync(&HSTRING::from(nome), CreationCollisionOption::ReplaceExisting)?.get()?;
    let tc = MediaTranscoder::new()?;
    tc.SetTrimStartTime(TimeSpan { Duration: (ini * 1e7) as i64 })?;
    tc.SetTrimStopTime(TimeSpan { Duration: (fim * 1e7) as i64 })?;
    let prep = tc.PrepareFileTranscodeAsync(&entrada, &arquivo, &saida)?.get()?;
    let r = if prep.CanTranscode()? { prep.TranscodeAsync().and_then(|op| op.get()) } else { Err(Error::from(E_FAIL)) };
    if r.is_err() {
        let _ = std::fs::remove_file(destino);
    }
    r
}

/// desenha a faixa de aparar e devolve as áreas clicáveis
#[allow(clippy::too_many_arguments)]
pub unsafe fn desenha(rt: &ID2D1RenderTarget, b: &ID2D1SolidColorBrush, ww: f32, hh: f32, c: &Corte, pos: f64, total: f64, tempo: &str, tf_texto: &IDWriteTextFormat) -> Vec<Hit> {
    let mut hits = Vec::new();
    b.SetColor(&col(0.12, 0.12, 0.13, 0.92));
    rt.FillRoundedRectangle(&rr(rf(0.5, 0.5, ww - 0.5, hh - 0.5), 14.0, 14.0), b);
    b.SetColor(&col(1.0, 1.0, 1.0, 0.14));
    rt.DrawRoundedRectangle(&rr(rf(0.5, 0.5, ww - 0.5, hh - 0.5), 14.0, 14.0), b, 1.0, None);
    let trilho = rf(14.0 + ALCA, 12.0, ww - 14.0 - ALCA, 46.0);
    let l = trilho.right - trilho.left;
    let x_de = |t: f64| trilho.left + l * if total > 0.0 { (t / total).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (xi, xf) = (x_de(c.ini), x_de(c.fim));
    b.SetColor(&col(1.0, 1.0, 1.0, 0.10));
    rt.FillRectangle(&trilho, b);
    b.SetColor(&col(1.0, 1.0, 1.0, 0.22));
    rt.FillRectangle(&rf(xi, trilho.top, xf, trilho.bottom), b);
    // a moldura amarela com as alças
    let amarelo = col(1.0, 0.80, 0.04, 1.0);
    b.SetColor(&amarelo);
    rt.FillRectangle(&rf(xi, trilho.top - 3.0, xf, trilho.top), b);
    rt.FillRectangle(&rf(xi, trilho.bottom, xf, trilho.bottom + 3.0), b);
    let ae = rf(xi - ALCA, trilho.top - 3.0, xi, trilho.bottom + 3.0);
    let ad = rf(xf, trilho.top - 3.0, xf + ALCA, trilho.bottom + 3.0);
    for a in [ae, ad] {
        rt.FillRoundedRectangle(&rr(a, 4.0, 4.0), b);
    }
    b.SetColor(&col(0.0, 0.0, 0.0, 0.65));
    for a in [ae, ad] {
        let m = (a.left + a.right) / 2.0;
        rt.FillRoundedRectangle(&rr(rf(m - 1.0, 22.0, m + 1.0, 36.0), 1.0, 1.0), b);
    }
    // a posição de agora
    b.SetColor(&col(1.0, 1.0, 1.0, 0.95));
    let xp = x_de(pos).clamp(xi, xf.max(xi));
    rt.FillRectangle(&rf(xp - 1.0, trilho.top, xp + 1.0, trilho.bottom), b);

    let botao = |r: RectF, texto: &str, fundo: comum::windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F, cor: comum::windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F| {
        b.SetColor(&fundo);
        rt.FillRoundedRectangle(&rr(r, 6.0, 6.0), b);
        b.SetColor(&cor);
        rt.DrawText(&w(texto), tf_texto, &r, b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    };
    let rc = rf(14.0, 56.0, 110.0, 80.0);
    let ro = rf(ww - 110.0, 56.0, ww - 14.0, 80.0);
    let alfa = if c.salvando { 0.4 } else { 1.0 };
    botao(rc, &tr("Cancelar"), col(1.0, 1.0, 1.0, 0.16 * alfa), col(1.0, 1.0, 1.0, alfa));
    botao(ro, &tr("Aparar"), col(1.0, 0.80, 0.04, if c.mudou(total) { alfa } else { 0.4 }), col(0.0, 0.0, 0.0, 0.9));
    b.SetColor(&col(1.0, 1.0, 1.0, 0.8));
    let meio = if c.salvando { tr("Salvando…") } else { tempo.to_string() };
    rt.DrawText(&w(&meio), tf_texto, &rf(rc.right, 56.0, ro.left, 80.0), b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);

    if !c.salvando {
        hits.push(Hit { id: INI, r: rf(ae.left - 4.0, ae.top, ae.right + 2.0, ae.bottom) });
        hits.push(Hit { id: FIM, r: rf(ad.left - 2.0, ad.top, ad.right + 4.0, ad.bottom) });
        hits.push(Hit { id: TRILHO, r: trilho });
        hits.push(Hit { id: CANCELAR, r: rc });
        hits.push(Hit { id: OK, r: ro });
    }
    hits
}

#[cfg(test)]
mod testes {
    use super::*;
    use comum::windows::Win32::Media::MediaFoundation::*;
    use comum::windows::Win32::System::Com::*;

    #[test]
    fn alcas_nao_se_cruzam() {
        let mut c = Corte::novo(10.0);
        assert!(!c.mudou(10.0));
        c.mover(INI, 4.0, 10.0);
        c.mover(FIM, 1.0, 10.0);
        assert_eq!((c.ini, c.fim), (4.0, 4.5));
        c.mover(INI, 9.0, 10.0);
        assert_eq!((c.ini, c.fim), (4.0, 4.5));
        c.mover(FIM, 99.0, 10.0);
        c.mover(INI, -3.0, 10.0);
        assert_eq!((c.ini, c.fim), (0.0, 10.0));
        // um vídeo mais curto que o mínimo fica inteiro
        let mut c = Corte::novo(0.2);
        c.mover(INI, 0.1, 0.2);
        c.mover(FIM, 0.1, 0.2);
        assert_eq!((c.ini, c.fim), (0.0, 0.2));
    }

    /// a duração (s) pelo Media Foundation
    unsafe fn duracao(caminho: &str) -> f64 {
        let p = wz(caminho);
        let rd = MFCreateSourceReaderFromURL(pc(&p), None).unwrap();
        let v = rd.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).unwrap();
        u64::try_from(&v).unwrap() as f64 / 1e7
    }

    /// 4 s de um tom em M4A, pelo mesmo gravador da Nova Gravação de Áudio
    unsafe fn tom(caminho: &str) {
        let mut m4a = crate::gravacao::M4a::criar(caminho, 48_000, 2).unwrap();
        for bloco in 0..40u32 {
            let buf = MFCreateMemoryBuffer(4800 * 4).unwrap();
            let mut p: *mut u8 = std::ptr::null_mut();
            buf.Lock(&mut p, None, None).unwrap();
            let d = std::slice::from_raw_parts_mut(p as *mut i16, 4800 * 2);
            for (i, q) in d.chunks_exact_mut(2).enumerate() {
                let t = (bloco * 4800 + i as u32) as f32 / 48_000.0;
                q.fill(((t * 440.0 * std::f32::consts::TAU).sin() * 8000.0) as i16);
            }
            buf.Unlock().unwrap();
            buf.SetCurrentLength(4800 * 4).unwrap();
            let s = MFCreateSample().unwrap();
            s.AddBuffer(&buf).unwrap();
            m4a.escrever(&s).unwrap();
        }
        m4a.fechar().unwrap();
    }

    /// 4 s de vídeo H.264 de 320 x 240 a 30 quadros/s
    unsafe fn filme(caminho: &str) {
        let tipo = |sub: &GUID| {
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, sub).unwrap();
            t.SetUINT64(&MF_MT_FRAME_SIZE, (320u64 << 32) | 240).unwrap();
            t.SetUINT64(&MF_MT_FRAME_RATE, (30u64 << 32) | 1).unwrap();
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1).unwrap();
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).unwrap();
            t
        };
        let p = wz(caminho);
        let sw = MFCreateSinkWriterFromURL(pc(&p), None, None).unwrap();
        let saida = tipo(&MFVideoFormat_H264);
        saida.SetUINT32(&MF_MT_AVG_BITRATE, 800_000).unwrap();
        let v = sw.AddStream(&saida).unwrap();
        sw.SetInputMediaType(v, &tipo(&MFVideoFormat_RGB32), None).unwrap();
        sw.BeginWriting().unwrap();
        for i in 0..120i64 {
            let buf = MFCreateMemoryBuffer(320 * 240 * 4).unwrap();
            let mut p: *mut u8 = std::ptr::null_mut();
            buf.Lock(&mut p, None, None).unwrap();
            std::slice::from_raw_parts_mut(p, 320 * 240 * 4).fill((i * 2) as u8);
            buf.Unlock().unwrap();
            buf.SetCurrentLength(320 * 240 * 4).unwrap();
            let s = MFCreateSample().unwrap();
            s.AddBuffer(&buf).unwrap();
            s.SetSampleTime(i * 333_333).unwrap();
            s.SetSampleDuration(333_333).unwrap();
            sw.WriteSample(v, &s).unwrap();
        }
        sw.Finalize().unwrap();
    }

    #[test]
    fn apara_audio_e_video() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(0x0002_0070, 0).unwrap();
            let dir = std::env::temp_dir().join(format!("wacos-aparar-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let c = |n: &str| dir.join(n).to_string_lossy().into_owned();
            for (origem, destino, fazer) in [(c("tom.m4a"), c("tom2.m4a"), tom as unsafe fn(&str)), (c("filme.mp4"), c("filme2.mp4"), filme as unsafe fn(&str))] {
                fazer(&origem);
                let antes = duracao(&origem);
                assert!((antes - 4.0).abs() < 0.3, "{origem}: {antes}");
                exportar(&origem, &destino, 1.0, 2.5).unwrap();
                let depois = duracao(&destino);
                assert!((depois - 1.5).abs() < 0.3, "{destino}: {depois}");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn nomes() {
        assert_eq!(nome_aparado("C:\\v\\aula.mov", false, "aparado"), "aula (aparado).mp4");
        assert_eq!(nome_aparado("C:\\v\\voz.mp3", true, "trimmed"), "voz (trimmed).m4a");
    }
}
