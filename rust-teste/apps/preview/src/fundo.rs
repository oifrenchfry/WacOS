//! Remover Fundo e Copiar Assunto, como no Mac: o modelo U-2-Net pequeno (modelo/u2netp.onnx, Apache 2.0) no
//! Windows ML, sem mandar a foto para lugar nenhum. Num Windows que não roda o modelo (o Windows 10 não tem o
//! opset 11) vale a conta de imagem.rs, que só acerta fundos lisos.

use super::*;
use comum::windows::AI::MachineLearning::*;
use comum::windows::Foundation::Collections::IIterable;
use comum::windows::Storage::Streams::{DataWriter, RandomAccessStreamReference};

static MODELO: &[u8] = include_bytes!("../modelo/u2netp.onnx");
const LADO: usize = 320;

fn pelo_modelo(img: &imagem::Img) -> Result<Vec<u8>> {
    // o modelo vê a imagem esticada em 320x320, normalizada como no treino
    let base = imagem::sobre_branco(&imagem::reduzir(img, 1280));
    let (w, h) = (base.w as usize, base.h as usize);
    let media = [0.485f32, 0.456, 0.406];
    let desvio = [0.229f32, 0.224, 0.225];
    let mut dados = vec![0f32; 3 * LADO * LADO];
    let maximo = base.px.chunks_exact(4).map(|p| p[0].max(p[1]).max(p[2])).max().unwrap_or(255).max(1) as f32;
    for y in 0..LADO {
        let (y0, y1) = (y * h / LADO, ((y + 1) * h / LADO).max(y * h / LADO + 1).min(h));
        for x in 0..LADO {
            let (x0, x1) = (x * w / LADO, ((x + 1) * w / LADO).max(x * w / LADO + 1).min(w));
            let mut s = [0u32; 3];
            for yy in y0..y1 {
                for p in base.px[(yy * w + x0) * 4..(yy * w + x1) * 4].chunks_exact(4) {
                    for k in 0..3 {
                        s[k] += p[2 - k] as u32; // BGRA -> RGB
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            for k in 0..3 {
                dados[k * LADO * LADO + y * LADO + x] = (s[k] as f32 / n / maximo - media[k]) / desvio[k];
            }
        }
    }
    let fluxo = InMemoryRandomAccessStream::new()?;
    let escreve = DataWriter::CreateDataWriter(&fluxo)?;
    escreve.WriteBytes(MODELO)?;
    escreve.StoreAsync()?.get()?;
    escreve.DetachStream()?;
    let modelo = LearningModel::LoadFromStream(&RandomAccessStreamReference::CreateFromStream(&fluxo)?)?;
    let sessao = LearningModelSession::CreateFromModel(&modelo)?;
    let ligacao = LearningModelBinding::CreateFromSession(&sessao)?;
    let forma = IIterable::<i64>::try_from(vec![1i64, 3, LADO as i64, LADO as i64])?;
    let tensor = TensorFloat::CreateFromArray(&forma, &dados)?;
    ligacao.Bind(&modelo.InputFeatures()?.GetAt(0)?.Name()?, &tensor)?;
    let saida = sessao.Evaluate(&ligacao, &HSTRING::from("u2netp"))?;
    let primeira: TensorFloat = saida.Outputs()?.Lookup(&modelo.OutputFeatures()?.GetAt(0)?.Name()?)?.cast()?;
    let v = primeira.GetAsVectorView()?;
    let mut m = vec![0f32; LADO * LADO];
    for (i, x) in m.iter_mut().enumerate() {
        *x = v.GetAt(i as u32)?;
    }
    let (lo, hi) = m.iter().fold((f32::MAX, f32::MIN), |a, &x| (a.0.min(x), a.1.max(x)));
    let vao = (hi - lo).max(1e-6);
    // contraste na borda: quase fundo some de vez, quase assunto fica inteiro
    let m: Vec<u8> = m.iter().map(|&x| ((((x - lo) / vao - 0.1) / 0.8).clamp(0.0, 1.0) * 255.0) as u8).collect();
    Ok(imagem::ampliar_mascara(&m, LADO as u32, LADO as u32, img.w, img.h))
}

/// a máscara do assunto (0 = fundo), do tamanho da imagem; None se não houver um assunto. O bool diz se foi o modelo.
pub fn assunto(img: &imagem::Img) -> Option<(Vec<u8>, bool)> {
    match pelo_modelo(img) {
        Ok(m) => {
            let frente = m.iter().filter(|&&v| v > 128).count();
            (frente > m.len() / 200).then_some((m, true))
        }
        Err(e) => {
            eprintln!("remover fundo: o Windows ML não rodou o modelo ({e})");
            imagem::sujeito(img).map(|m| (m, false))
        }
    }
}
