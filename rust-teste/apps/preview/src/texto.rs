//! Seleção e busca no texto de uma página, a partir das palavras e retângulos que o leitor devolve (leitor.rs).
//! Só contas: nada de Windows aqui (testado abaixo).

/// uma palavra da página, com o retângulo nas medidas da página
#[derive(Clone, Debug, Default)]
pub struct Palavra {
    pub texto: String,
    /// linhas do mesmo número são a mesma linha do documento; vêm na ordem de leitura
    pub linha: u32,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}
impl Palavra {
    fn letras(&self) -> usize {
        self.texto.chars().count()
    }
    /// o x do limite antes da letra `n`. O leitor só dá o retângulo da palavra: cada letra leva um pedaço na
    /// proporção da sua largura aproximada.
    fn x(&self, n: usize) -> f32 {
        let total: f32 = self.texto.chars().map(peso).sum();
        let antes: f32 = self.texto.chars().take(n).map(peso).sum();
        self.x0 + (self.x1 - self.x0) * antes / total.max(0.001)
    }
    fn letra_em(&self, x: f32) -> usize {
        (0..=self.letras()).min_by(|&a, &b| (self.x(a) - x).abs().total_cmp(&(self.x(b) - x).abs())).unwrap_or(0)
    }
}
/// a largura de uma letra, mais ou menos, comparada com a de um "a"
fn peso(c: char) -> f32 {
    match c {
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.5,
        'f' | 't' | 'r' | 'I' | '(' | ')' | '[' | ']' | '-' => 0.7,
        'm' | 'w' | 'M' | 'W' | '@' => 1.5,
        c if c.is_uppercase() => 1.2,
        _ => 1.0,
    }
}

/// um limite entre letras: (palavra, letra de 0 até o número de letras). A ordem é a de leitura.
pub type Pos = (usize, usize);

/// as linhas: intervalos de palavras com o mesmo número
fn linhas(p: &[Palavra]) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = Vec::new();
    for i in 0..p.len() {
        match v.last_mut() {
            Some(l) if p[l.0].linha == p[i].linha => l.1 = i + 1,
            _ => v.push((i, i + 1)),
        }
    }
    v
}
/// (x0, y0, x1, y1) de um intervalo de palavras
fn caixa(p: &[Palavra]) -> (f32, f32, f32, f32) {
    p.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |c, w| (c.0.min(w.x0), c.1.min(w.y0), c.2.max(w.x1), c.3.max(w.y1)))
}

/// o ponteiro está em cima de uma linha de texto (aí o arrasto seleciona em vez de mover a página)
pub fn sobre_texto(p: &[Palavra], x: f32, y: f32) -> bool {
    linhas(p).iter().any(|&(i, f)| {
        let c = caixa(&p[i..f]);
        x >= c.0 - 2.0 && x <= c.2 + 2.0 && y >= c.1 - 1.0 && y <= c.3 + 1.0
    })
}

/// o limite mais perto do ponteiro; None sem texto na página
pub fn posicao(p: &[Palavra], x: f32, y: f32) -> Option<Pos> {
    let ls = linhas(p);
    if ls.is_empty() {
        return None;
    }
    let tudo = caixa(p);
    if y < tudo.1 {
        return Some((0, 0));
    }
    if y > tudo.3 {
        let u = p.len() - 1;
        return Some((u, p[u].letras()));
    }
    let fora = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
    let nota = |&(i, f): &(usize, usize)| {
        let c = caixa(&p[i..f]);
        // a linha na altura do ponteiro vale mais que a mais perto na horizontal (colunas)
        fora(y, c.1, c.3) * 8.0 + fora(x, c.0, c.2)
    };
    let &(i, f) = ls.iter().min_by(|a, b| nota(a).total_cmp(&nota(b)))?;
    let w = (i..f).rev().find(|&k| p[k].x0 <= x).unwrap_or(i);
    Some((w, p[w].letra_em(x)))
}

/// a palavra inteira de um limite (duplo clique)
pub fn palavra(p: &[Palavra], em: Pos) -> (Pos, Pos) {
    ((em.0, 0), (em.0, p.get(em.0).map(|w| w.letras()).unwrap_or(0)))
}

/// ideogramas e kana não levam espaço entre si (o leitor devolve um por palavra)
fn sem_espaco(a: &str, b: &str) -> bool {
    let cjk = |c: Option<char>| c.is_some_and(|c| matches!(c as u32, 0x3000..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF));
    cjk(a.chars().last()) && cjk(b.chars().next())
}

fn ordem(a: Pos, b: Pos) -> (Pos, Pos) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// o texto entre dois limites, com uma quebra de linha entre as linhas
pub fn trecho(p: &[Palavra], a: Pos, b: Pos) -> String {
    let (de, ate) = ordem(a, b);
    let mut s = String::new();
    let mut anterior: Option<usize> = None;
    for i in de.0..=ate.0 {
        let Some(w) = p.get(i) else { break };
        let ini = if i == de.0 { de.1 } else { 0 };
        let fim = if i == ate.0 { ate.1 } else { w.letras() };
        if fim <= ini {
            continue;
        }
        if let Some(j) = anterior {
            if p[j].linha != w.linha {
                s.push_str("\r\n");
            } else if !sem_espaco(&p[j].texto, &w.texto) {
                s.push(' ');
            }
        }
        s.extend(w.texto.chars().skip(ini).take(fim - ini));
        anterior = Some(i);
    }
    s
}

/// os retângulos (um por linha) do trecho entre dois limites
pub fn marcas(p: &[Palavra], a: Pos, b: Pos) -> Vec<(f32, f32, f32, f32)> {
    let (de, ate) = ordem(a, b);
    let mut v = Vec::new();
    for (i, f) in linhas(p) {
        if f <= de.0 || i > ate.0 {
            continue;
        }
        let c = caixa(&p[i..f]);
        let x0 = if de.0 >= i { p[de.0].x(de.1) } else { c.0 };
        let x1 = if ate.0 < f { p[ate.0].x(ate.1) } else { c.2 };
        if x1 > x0 {
            v.push((x0, c.1, x1, c.3));
        }
    }
    v
}

fn minuscula(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}
/// as ocorrências de `consulta` (maiúsculas e minúsculas iguais), dentro de cada linha
pub fn buscar(p: &[Palavra], consulta: &str) -> Vec<(Pos, Pos)> {
    let q: Vec<char> = consulta.chars().map(minuscula).collect();
    let mut v = Vec::new();
    if q.is_empty() {
        return v;
    }
    for (i, f) in linhas(p) {
        // a linha em letras, e para cada uma o limite antes e o limite depois
        let mut letras = Vec::new();
        let mut antes = Vec::new();
        let mut depois = Vec::new();
        for k in i..f {
            if k > i && !sem_espaco(&p[k - 1].texto, &p[k].texto) {
                letras.push(' ');
                antes.push((k - 1, p[k - 1].letras()));
                depois.push((k, 0));
            }
            for (n, c) in p[k].texto.chars().enumerate() {
                letras.push(minuscula(c));
                antes.push((k, n));
                depois.push((k, n + 1));
            }
        }
        let mut n = 0;
        while n + q.len() <= letras.len() {
            if letras[n..n + q.len()] == q[..] {
                v.push((antes[n], depois[n + q.len() - 1]));
                n += q.len();
            } else {
                n += 1;
            }
        }
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    /// cada palavra com 10 de largura por letra; linhas de 20 em 20
    fn pagina(linhas: &[&str]) -> Vec<Palavra> {
        let mut v = Vec::new();
        for (l, t) in linhas.iter().enumerate() {
            let mut x = 0.0;
            for w in t.split(' ') {
                let larg = w.chars().count() as f32 * 10.0;
                v.push(Palavra { texto: w.into(), linha: l as u32, x0: x, y0: l as f32 * 20.0, x1: x + larg, y1: l as f32 * 20.0 + 12.0 });
                x += larg + 10.0;
            }
        }
        v
    }

    #[test]
    fn posicao_e_trecho() {
        let p = pagina(&["Hello big world", "second line"]);
        assert!(sobre_texto(&p, 5.0, 6.0));
        assert!(sobre_texto(&p, 55.0, 6.0)); // o espaço entre palavras
        assert!(!sobre_texto(&p, 300.0, 6.0));
        assert_eq!(posicao(&p, 0.0, -5.0), Some((0, 0)));
        assert_eq!(posicao(&p, 0.0, 99.0), Some((4, 4)));
        assert_eq!(posicao(&p, 21.0, 6.0), Some((0, 2)));
        assert_eq!(posicao(&p, 500.0, 6.0), Some((2, 5)));
        assert_eq!(trecho(&p, (0, 2), (1, 2)), "llo bi");
        assert_eq!(trecho(&p, (3, 3), (2, 0)), "world\r\nsec");
        assert_eq!(trecho(&p, (0, 5), (1, 0)), "");
        assert_eq!(palavra(&p, (2, 3)), ((2, 0), (2, 5)));
    }

    #[test]
    fn marcas_por_linha() {
        let p = pagina(&["Hello big world", "second line"]);
        assert_eq!(marcas(&p, (0, 0), (0, 5)), vec![(0.0, 0.0, 50.0, 12.0)]);
        // o "i" é estreito: o "b" de "big" leva 12 dos 30
        assert_eq!(marcas(&p, (1, 1), (3, 2)), vec![(72.0, 0.0, 150.0, 12.0), (0.0, 20.0, 20.0, 32.0)]);
    }

    #[test]
    fn busca_dentro_da_linha() {
        let p = pagina(&["Hello big world", "BIG deal"]);
        assert_eq!(buscar(&p, "big"), vec![((1, 0), (1, 3)), ((3, 0), (3, 3))]);
        // atravessa o espaço
        assert_eq!(buscar(&p, "o b"), vec![((0, 4), (1, 1))]);
        assert_eq!(buscar(&p, "world big"), vec![]);
        assert_eq!(buscar(&p, ""), vec![]);
        assert_eq!(trecho(&p, (0, 4), (1, 1)), "o b");
    }

    #[test]
    fn ideogramas_sem_espaco() {
        let mut p = pagina(&["東 京"]);
        p[1].x0 = 10.0;
        p[1].x1 = 20.0;
        assert_eq!(trecho(&p, (0, 0), (1, 1)), "東京");
        assert_eq!(buscar(&p, "東京"), vec![((0, 0), (1, 1))]);
    }
}
