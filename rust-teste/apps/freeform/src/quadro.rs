//! Um quadro: a lista do que está nele (traços, formas, notas, textos e imagens) em coordenadas do quadro, o que
//! está debaixo de um ponto, mover e redimensionar, e desfazer/refazer. Gravado em JSON. Sem Windows aqui.

use serde::{Deserialize, Serialize};

/// quantos passos o desfazer lembra
const MAX_DESFAZER: usize = 100;
/// menor lado de uma nota, texto, imagem ou forma ao redimensionar
pub const MINIMO: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Forma {
    Retangulo,
    Arredondado,
    Elipse,
    Triangulo,
    Linha,
    Seta,
}

impl Forma {
    pub fn e_linha(self) -> bool {
        matches!(self, Forma::Linha | Forma::Seta)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo")]
pub enum Item {
    Traco {
        pontos: Vec<(f32, f32)>,
        cor: u8,
        largura: f32,
        #[serde(default)]
        marcador: bool,
    },
    /// de (x, y) a (x + l, y + a); numa linha ou seta, l e a podem ser negativos (a direção)
    Forma { forma: Forma, x: f32, y: f32, l: f32, a: f32, cor: u8, #[serde(default)] texto: String },
    Nota { x: f32, y: f32, l: f32, a: f32, cor: u8, texto: String },
    Texto { x: f32, y: f32, l: f32, a: f32, cor: u8, texto: String },
    Imagem { x: f32, y: f32, l: f32, a: f32, arquivo: String },
}

/// (esquerda, topo, direita, base)
pub type Caixa = (f32, f32, f32, f32);

fn distancia_segmento(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let c = vx * vx + vy * vy;
    let t = if c > 0.0 { (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / c).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - vx * t).hypot(p.1 - a.1 - vy * t)
}

impl Item {
    pub fn caixa(&self) -> Caixa {
        match self {
            Item::Traco { pontos, largura, .. } => {
                let mut c = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for &(x, y) in pontos {
                    c = (c.0.min(x), c.1.min(y), c.2.max(x), c.3.max(y));
                }
                if pontos.is_empty() {
                    return (0.0, 0.0, 0.0, 0.0);
                }
                let m = largura / 2.0;
                (c.0 - m, c.1 - m, c.2 + m, c.3 + m)
            }
            Item::Forma { x, y, l, a, .. } | Item::Nota { x, y, l, a, .. } | Item::Texto { x, y, l, a, .. } | Item::Imagem { x, y, l, a, .. } => (x.min(x + l), y.min(y + a), x.max(x + l), y.max(y + a)),
        }
    }

    /// o ponto toca o item (com `folga` em volta dos traços e linhas)
    pub fn toca(&self, p: (f32, f32), folga: f32) -> bool {
        match self {
            Item::Traco { pontos, largura, .. } => {
                let d = largura / 2.0 + folga;
                match pontos.as_slice() {
                    [u] => (p.0 - u.0).hypot(p.1 - u.1) <= d,
                    v => v.windows(2).any(|s| distancia_segmento(p, s[0], s[1]) <= d),
                }
            }
            Item::Forma { forma, x, y, l, a, .. } if forma.e_linha() => distancia_segmento(p, (*x, *y), (x + l, y + a)) <= folga + 3.0,
            _ => {
                let c = self.caixa();
                p.0 >= c.0 && p.0 <= c.2 && p.1 >= c.1 && p.1 <= c.3
            }
        }
    }

    pub fn mover(&mut self, dx: f32, dy: f32) {
        match self {
            Item::Traco { pontos, .. } => {
                for p in pontos {
                    p.0 += dx;
                    p.1 += dy;
                }
            }
            Item::Forma { x, y, .. } | Item::Nota { x, y, .. } | Item::Texto { x, y, .. } | Item::Imagem { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
        }
    }

    /// leva o canto de baixo à direita (ou a ponta da linha) até `p`; imagens mantêm a proporção
    pub fn redimensionar(&mut self, p: (f32, f32)) {
        match self {
            Item::Traco { pontos, largura, .. } => {
                let m = *largura / 2.0;
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for &(x, y) in pontos.iter() {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
                if pontos.len() < 2 {
                    return;
                }
                let kx = if x1 - x0 > 1.0 { (p.0 - m - x0).max(MINIMO) / (x1 - x0) } else { 1.0 };
                let ky = if y1 - y0 > 1.0 { (p.1 - m - y0).max(MINIMO) / (y1 - y0) } else { 1.0 };
                for q in pontos {
                    *q = (x0 + (q.0 - x0) * kx, y0 + (q.1 - y0) * ky);
                }
            }
            Item::Forma { forma, x, y, l, a, .. } if forma.e_linha() => {
                *l = p.0 - *x;
                *a = p.1 - *y;
            }
            Item::Imagem { x, l, a, .. } => {
                let prop = if *l > 0.0 { *a / *l } else { 1.0 };
                *l = (p.0 - *x).max(MINIMO);
                *a = *l * prop;
            }
            Item::Forma { x, y, l, a, .. } | Item::Nota { x, y, l, a, .. } | Item::Texto { x, y, l, a, .. } => {
                *l = (p.0 - *x).max(MINIMO);
                *a = (p.1 - *y).max(MINIMO);
            }
        }
    }

    pub fn texto(&self) -> Option<&str> {
        match self {
            Item::Forma { forma, texto, .. } if !forma.e_linha() => Some(texto),
            Item::Nota { texto, .. } | Item::Texto { texto, .. } => Some(texto),
            _ => None,
        }
    }
    pub fn por_texto(&mut self, t: String) {
        if let Item::Forma { texto, .. } | Item::Nota { texto, .. } | Item::Texto { texto, .. } = self {
            *texto = t;
        }
    }
    pub fn por_cor(&mut self, nova: u8) {
        if let Item::Traco { cor, .. } | Item::Forma { cor, .. } | Item::Nota { cor, .. } | Item::Texto { cor, .. } = self {
            *cor = nova;
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Quadro {
    pub titulo: String,
    pub itens: Vec<Item>,
    /// segundos desde 1970
    #[serde(default)]
    pub alterado: i64,
}

impl Quadro {
    pub fn ler(json: &str) -> Option<Quadro> {
        serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()
    }
    pub fn escrever(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// o item de cima sob o ponto
    pub fn sob(&self, p: (f32, f32), folga: f32) -> Option<usize> {
        self.itens.iter().rposition(|i| i.toca(p, folga))
    }

    /// a caixa de tudo; None se vazio
    pub fn caixa(&self) -> Option<Caixa> {
        self.itens.iter().map(Item::caixa).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }
}

/// os estados anteriores dos itens (desfazer) e os desfeitos (refazer)
#[derive(Default)]
pub struct Historia {
    antes: Vec<Vec<Item>>,
    depois: Vec<Vec<Item>>,
    /// os itens logo depois do último desfazer/refazer: o refazer só vale enquanto nada mudou
    base: Vec<Item>,
}

impl Historia {
    /// chamar com os itens como estavam, antes de uma mudança
    pub fn guardar(&mut self, itens: &[Item]) {
        if self.antes.last().is_some_and(|u| u == itens) {
            return;
        }
        self.antes.push(itens.to_vec());
        if self.antes.len() > MAX_DESFAZER {
            self.antes.remove(0);
        }
    }
    /// joga fora o refazer se algo mudou desde o último desfazer/refazer (só clicar num item não muda)
    fn conferir(&mut self, itens: &[Item]) {
        if self.base != itens {
            self.depois.clear();
        }
    }
    pub fn desfazer(&mut self, itens: &mut Vec<Item>) -> bool {
        self.conferir(itens);
        // um passo que não mudou nada não conta
        while let Some(a) = self.antes.pop() {
            if a != *itens {
                self.depois.push(std::mem::replace(itens, a));
                self.base.clone_from(itens);
                return true;
            }
        }
        false
    }
    pub fn refazer(&mut self, itens: &mut Vec<Item>) -> bool {
        self.conferir(itens);
        let Some(d) = self.depois.pop() else { return false };
        self.antes.push(std::mem::replace(itens, d));
        self.base.clone_from(itens);
        true
    }
}

/// o ponto de um arrasto entra no traço só se andou o bastante (menos pontos, mesma forma)
pub fn junta_ponto(pontos: &mut Vec<(f32, f32)>, p: (f32, f32), passo: f32) {
    if pontos.last().is_none_or(|u| (p.0 - u.0).hypot(p.1 - u.1) >= passo) {
        pontos.push(p);
    }
}
