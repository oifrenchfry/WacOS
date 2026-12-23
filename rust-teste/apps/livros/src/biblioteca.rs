//! %APPDATA%\Shell\livros.txt: os livros da biblioteca e onde cada um parou.
//!   L  id  tipo(epub|pdf)  título  autor  capa  capítulo  fração  aberto_em
//!   C  tema  tamanho
//! Sem Windows aqui.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obra {
    pub id: String,
    pub pdf: bool,
    pub titulo: String,
    pub autor: String,
    /// caminho da capa dentro da pasta do livro ("" = sem capa)
    pub capa: String,
    pub capitulo: usize,
    /// 0..1 dentro do capítulo
    pub fracao: f32,
    /// segundos desde 1970 da última abertura (ordem da biblioteca)
    pub aberto: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Biblioteca {
    pub obras: Vec<Obra>,
    /// 0 = automático, 1 = branco, 2 = sépia, 3 = escuro
    pub tema: u8,
    /// % do tamanho da letra
    pub letra: u32,
}

impl Default for Biblioteca {
    fn default() -> Self {
        Biblioteca { obras: Vec::new(), tema: 0, letra: 110 }
    }
}

pub const LETRA_MIN: u32 = 70;
pub const LETRA_MAX: u32 = 220;

/// o nome de pasta de um livro: só o que `identidade` produz
pub fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_hexdigit())
}

impl Biblioteca {
    pub fn ler(linhas: &[String], separar: impl Fn(&str) -> Vec<String>) -> Biblioteca {
        let mut b = Biblioteca::default();
        for l in linhas {
            let f = separar(l);
            match f.first().map(String::as_str) {
                Some("L") if f.len() >= 9 && id_ok(&f[1]) => b.obras.push(Obra {
                    id: f[1].clone(),
                    pdf: f[2] == "pdf",
                    titulo: f[3].clone(),
                    autor: f[4].clone(),
                    capa: f[5].clone(),
                    capitulo: f[6].parse().unwrap_or(0),
                    fracao: f[7].parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0),
                    aberto: f[8].parse().unwrap_or(0),
                }),
                Some("C") if f.len() >= 3 => {
                    b.tema = f[1].parse().unwrap_or(0).min(3);
                    b.letra = f[2].parse().unwrap_or(110).clamp(LETRA_MIN, LETRA_MAX);
                }
                _ => {}
            }
        }
        b
    }

    pub fn escrever(&self, esc: impl Fn(&str) -> String) -> Vec<String> {
        let mut v = vec!["# Livros do WacOS: L = livro, C = leitura".to_string(), format!("C\t{}\t{}", self.tema, self.letra)];
        v.extend(self.obras.iter().map(|o| {
            format!("L\t{}\t{}\t{}\t{}\t{}\t{}\t{:.4}\t{}", o.id, if o.pdf { "pdf" } else { "epub" }, esc(&o.titulo), esc(&o.autor), esc(&o.capa), o.capitulo, o.fracao, o.aberto)
        }));
        v
    }

    /// quanto do livro já passou, 0..100
    pub fn progresso(o: &Obra, capitulos: usize) -> u32 {
        if capitulos == 0 {
            return 0;
        }
        (((o.capitulo as f32 + o.fracao) / capitulos as f32) * 100.0).round().clamp(0.0, 100.0) as u32
    }

    /// as obras, a aberta por último primeiro
    pub fn em_ordem(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.obras.len()).collect();
        v.sort_by_key(|&i| std::cmp::Reverse(self.obras[i].aberto));
        v
    }
}
