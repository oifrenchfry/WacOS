//! O desenho dos itens de um quadro no render target atual (a janela ou a imagem exportada).

use std::collections::HashMap;
use std::path::Path;

use comum::app2d::*;
use comum::windows::Foundation::Numerics::Matrix3x2;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::*;

use crate::quadro::{Forma, Item};

/// preto/branco, vermelho, laranja, amarelo, verde, azul, roxo, cinza
pub const TINTAS: [(&str, (i32, i32, i32)); 8] = [
    ("Preto", (29, 29, 31)),
    ("Vermelho", (255, 59, 48)),
    ("Laranja", (255, 149, 0)),
    ("Amarelo", (255, 204, 0)),
    ("Verde", (40, 180, 80)),
    ("Azul", (0, 122, 255)),
    ("Roxo", (175, 82, 222)),
    ("Cinza", (142, 142, 147)),
];
/// o papel das notas adesivas, na ordem das tintas
const PAPEIS: [(i32, i32, i32); 8] = [(235, 235, 238), (255, 190, 186), (255, 214, 153), (255, 232, 130), (185, 232, 178), (178, 215, 255), (222, 196, 245), (214, 214, 218)];

pub const TAMANHO_TEXTO: f32 = 17.0;

/// a tinta `i`; o preto vira branco no escuro
pub fn tinta(i: u8, escuro: bool) -> Cor {
    if i == 0 && escuro {
        return rgb(240, 240, 242, 1.0);
    }
    let c = TINTAS[i as usize % TINTAS.len()].1;
    rgb(c.0, c.1, c.2, 1.0)
}
pub fn papel(i: u8) -> Cor {
    let c = PAPEIS[i as usize % PAPEIS.len()];
    rgb(c.0, c.1, c.2, 1.0)
}

/// as imagens do quadro, carregadas uma vez por render target
#[derive(Default)]
pub struct Imagens(HashMap<String, Option<ID2D1Bitmap>>);

impl Imagens {
    pub fn limpar(&mut self) {
        self.0.clear();
    }
    fn pegar(&mut self, pasta: &Path, nome: &str) -> Option<ID2D1Bitmap> {
        // o nome vem do JSON: só um arquivo dentro da pasta das imagens
        if nome.contains(['/', '\\', ':']) || nome.contains("..") {
            return None;
        }
        self.0.entry(nome.to_string()).or_insert_with(|| load_bitmap(&pasta.join(nome))).clone()
    }
}

fn traco_redondo() -> Option<ID2D1StrokeStyle> {
    let p = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
    unsafe { d2d().CreateStrokeStyle(&p, None).ok() }
}

fn caminho(pontos: &[Ponto], fechado: bool) -> Option<ID2D1PathGeometry> {
    unsafe {
        let g = d2d().CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        s.BeginFigure(pontos[0], if fechado { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
        s.AddLines(&pontos[1..]);
        s.EndFigure(if fechado { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        s.Close().ok()?;
        Some(g)
    }
}

/// texto de várias linhas dentro de uma caixa
fn escrito(t: &str, r: RectF, cor: Cor, centro: bool) {
    let alinhar = if centro { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING };
    let f = fmt_full(TAMANHO_TEXTO, DWRITE_FONT_WEIGHT_NORMAL, alinhar, true, None);
    unsafe {
        let _ = f.SetParagraphAlignment(if centro { DWRITE_PARAGRAPH_ALIGNMENT_CENTER } else { DWRITE_PARAGRAPH_ALIGNMENT_NEAR });
    }
    push_clip(r);
    text(t, &f, r, cor);
    pop_clip();
}

/// um item em coordenadas do quadro (a transformação do render target faz o zoom). `sem_texto`: o que está sendo
/// editado fica sem o texto, que aparece no campo por cima
pub fn item(i: &Item, pasta: &Path, imagens: &mut Imagens, escuro: bool, sem_texto: bool) {
    match i {
        Item::Traco { pontos, cor, largura, marcador } => {
            let mut c = tinta(*cor, escuro);
            if *marcador {
                c.a = 0.38;
            }
            let v: Vec<Ponto> = pontos.iter().map(|p| pt(p.0, p.1)).collect();
            unsafe {
                br().SetColor(&c);
                if v.len() == 1 {
                    rt().FillEllipse(&ell(v[0], largura / 2.0, largura / 2.0), br());
                } else if let (Some(g), estilo) = (caminho(&v, false), traco_redondo()) {
                    rt().DrawGeometry(&g, br(), *largura, estilo.as_ref());
                }
            }
        }
        Item::Forma { forma, x, y, l, a, cor, texto } => {
            let c = tinta(*cor, escuro);
            let claro = Cor { a: 0.14, ..c };
            let r = rf(x.min(x + l), y.min(y + a), x.max(x + l), y.max(y + a));
            unsafe {
                br().SetColor(&claro);
                match forma {
                    Forma::Retangulo | Forma::Arredondado => {
                        let k = if *forma == Forma::Arredondado { 14.0 } else { 2.0 };
                        rt().FillRoundedRectangle(&rr(r, k, k), br());
                        br().SetColor(&c);
                        rt().DrawRoundedRectangle(&rr(r, k, k), br(), 2.5, None);
                    }
                    Forma::Elipse => {
                        let e = ell(pt((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0), (r.right - r.left) / 2.0, (r.bottom - r.top) / 2.0);
                        rt().FillEllipse(&e, br());
                        br().SetColor(&c);
                        rt().DrawEllipse(&e, br(), 2.5, None);
                    }
                    Forma::Triangulo => {
                        let v = [pt((r.left + r.right) / 2.0, r.top), pt(r.right, r.bottom), pt(r.left, r.bottom)];
                        if let Some(g) = caminho(&v, true) {
                            rt().FillGeometry(&g, br(), None);
                            br().SetColor(&c);
                            rt().DrawGeometry(&g, br(), 2.5, traco_redondo().as_ref());
                        }
                    }
                    Forma::Linha | Forma::Seta => {
                        let (p, q) = (pt(*x, *y), pt(x + l, y + a));
                        br().SetColor(&c);
                        let estilo = traco_redondo();
                        rt().DrawLine(p, q, br(), 3.0, estilo.as_ref());
                        if *forma == Forma::Seta {
                            let ang = a.atan2(*l);
                            for d in [2.6f32, -2.6] {
                                let ponta = pt(q.x + 14.0 * (ang + d).cos(), q.y + 14.0 * (ang + d).sin());
                                rt().DrawLine(q, ponta, br(), 3.0, estilo.as_ref());
                            }
                        }
                    }
                }
            }
            if !forma.e_linha() && !sem_texto {
                escrito(texto, rf(r.left + 8.0, r.top + 4.0, r.right - 8.0, r.bottom - 4.0), tinta(0, escuro), true);
            }
        }
        Item::Nota { x, y, l, a, cor, texto } => {
            let r = rf(*x, *y, x + l, y + a);
            fill(rf(r.left + 1.0, r.top + 3.0, r.right + 2.0, r.bottom + 4.0), rgb(0, 0, 0, 0.18), 4.0);
            fill(r, papel(*cor), 3.0);
            if !sem_texto {
                escrito(texto, rf(r.left + 12.0, r.top + 10.0, r.right - 12.0, r.bottom - 10.0), rgb(29, 29, 31, 1.0), false);
            }
        }
        Item::Texto { x, y, l, a, cor, texto } => {
            if !sem_texto {
                escrito(texto, rf(*x, *y, x + l, y + a), tinta(*cor, escuro), false);
            }
        }
        Item::Imagem { x, y, l, a, arquivo } => {
            let r = rf(*x, *y, x + l, y + a);
            match imagens.pegar(pasta, arquivo) {
                Some(b) => unsafe { rt().DrawBitmap(&b, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) },
                None => fill(r, rgb(142, 142, 147, 0.3), 4.0),
            }
        }
    }
}

/// tela = quadro * zoom + deslocamento
pub fn transformar(zoom: f32, dx: f32, dy: f32) {
    let m = Matrix3x2 { M11: zoom, M12: 0.0, M21: 0.0, M22: zoom, M31: dx, M32: dy };
    unsafe { rt().SetTransform(&m) }
}
pub fn sem_transformar() {
    unsafe { rt().SetTransform(&mat::ident()) }
}
