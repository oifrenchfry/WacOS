//! Regras e jogo do computador. Sem Windows aqui (os testes rodam em qualquer lugar).
//!
//! Casas 0..64: a1 = 0, h1 = 7, a8 = 56. Peças: 1 peão, 2 cavalo, 3 bispo, 4 torre, 5 dama, 6 rei; brancas > 0.

use std::time::{Duration, Instant};

pub const PEAO: i8 = 1;
pub const CAVALO: i8 = 2;
pub const BISPO: i8 = 3;
pub const TORRE: i8 = 4;
pub const DAMA: i8 = 5;
pub const REI: i8 = 6;

const ROQUE_BR_CURTO: u8 = 1;
const ROQUE_BR_LONGO: u8 = 2;
const ROQUE_PR_CURTO: u8 = 4;
const ROQUE_PR_LONGO: u8 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Lance {
    pub de: u8,
    pub para: u8,
    /// peça da promoção (0 = não é)
    pub promo: i8,
}

impl Lance {
    /// "e2e4", "e7e8q"
    pub fn texto(&self) -> String {
        let mut s = casa(self.de) + &casa(self.para);
        if self.promo != 0 {
            s.push(['n', 'b', 'r', 'q'][(self.promo - CAVALO) as usize]);
        }
        s
    }
}

pub fn casa(c: u8) -> String {
    format!("{}{}", (b'a' + c % 8) as char, c / 8 + 1)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Posicao {
    pub casas: [i8; 64],
    pub brancas: bool,
    roques: u8,
    /// a casa que o peão que andou duas pulou
    passante: Option<u8>,
    /// lances sem captura nem peão (regra dos 50)
    pub relogio: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fim {
    /// venceram as brancas?
    Mate(bool),
    Afogado,
    Cinquenta,
    Repeticao,
    Material,
}

const SALTOS: [(i8, i8); 8] = [(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)];
const RETAS: [(i8, i8); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
const DIAGONAIS: [(i8, i8); 4] = [(1, 1), (-1, 1), (-1, -1), (1, -1)];

fn mover(c: u8, dc: i8, dl: i8) -> Option<u8> {
    let (col, lin) = ((c % 8) as i8 + dc, (c / 8) as i8 + dl);
    ((0..8).contains(&col) && (0..8).contains(&lin)).then(|| (lin * 8 + col) as u8)
}

impl Posicao {
    pub fn inicial() -> Posicao {
        Posicao::fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").expect("posição inicial")
    }

    pub fn fen(s: &str) -> Option<Posicao> {
        let mut p = s.split_whitespace();
        let mut casas = [0i8; 64];
        let (mut lin, mut col) = (7i32, 0i32);
        for ch in p.next()?.chars() {
            match ch {
                '/' => {
                    lin -= 1;
                    col = 0;
                }
                '1'..='8' => col += ch as i32 - '0' as i32,
                _ => {
                    let v = match ch.to_ascii_lowercase() {
                        'p' => PEAO,
                        'n' => CAVALO,
                        'b' => BISPO,
                        'r' => TORRE,
                        'q' => DAMA,
                        'k' => REI,
                        _ => return None,
                    };
                    if !(0..8).contains(&lin) || !(0..8).contains(&col) {
                        return None;
                    }
                    casas[(lin * 8 + col) as usize] = if ch.is_ascii_uppercase() { v } else { -v };
                    col += 1;
                }
            }
        }
        let brancas = p.next()? == "w";
        let r = p.next()?;
        let mut roques = 0;
        for (c, b) in [('K', ROQUE_BR_CURTO), ('Q', ROQUE_BR_LONGO), ('k', ROQUE_PR_CURTO), ('q', ROQUE_PR_LONGO)] {
            if r.contains(c) {
                roques |= b;
            }
        }
        let e = p.next()?.as_bytes();
        let passante = (e.len() == 2).then(|| (e[1] - b'1') * 8 + (e[0] - b'a'));
        let relogio = p.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        Some(Posicao { casas, brancas, roques, passante, relogio })
    }

    fn lado(&self) -> i8 {
        if self.brancas {
            1
        } else {
            -1
        }
    }

    /// a casa `c` é atacada pelas peças do sinal `por`?
    fn atacada(&self, c: u8, por: i8) -> bool {
        let q = &self.casas;
        // um peão branco ataca de baixo para cima
        let dl = if por > 0 { -1 } else { 1 };
        for dc in [-1, 1] {
            if mover(c, dc, dl).is_some_and(|x| q[x as usize] == PEAO * por) {
                return true;
            }
        }
        for (dc, dl) in SALTOS {
            if mover(c, dc, dl).is_some_and(|x| q[x as usize] == CAVALO * por) {
                return true;
            }
        }
        for (dirs, peca) in [(RETAS, TORRE), (DIAGONAIS, BISPO)] {
            for (dc, dl) in dirs {
                if mover(c, dc, dl).is_some_and(|x| q[x as usize] == REI * por) {
                    return true;
                }
                let mut x = c;
                while let Some(y) = mover(x, dc, dl) {
                    let v = q[y as usize];
                    if v != 0 {
                        if v == peca * por || v == DAMA * por {
                            return true;
                        }
                        break;
                    }
                    x = y;
                }
            }
        }
        false
    }

    pub fn rei(&self, lado: i8) -> Option<u8> {
        self.casas.iter().position(|&v| v == REI * lado).map(|i| i as u8)
    }

    pub fn em_xeque(&self) -> bool {
        let l = self.lado();
        self.rei(l).is_some_and(|k| self.atacada(k, -l))
    }

    fn pseudo(&self, out: &mut Vec<Lance>) {
        let l = self.lado();
        for de in 0..64u8 {
            let v = self.casas[de as usize] * l;
            if v <= 0 {
                continue;
            }
            let mut por = |para: u8| out.push(Lance { de, para, promo: 0 });
            match v {
                PEAO => {
                    let (ult, ini) = if l > 0 { (7, 1) } else { (0, 6) };
                    let mut alvos = Vec::with_capacity(4);
                    if let Some(f) = mover(de, 0, l) {
                        if self.casas[f as usize] == 0 {
                            alvos.push(f);
                            if de / 8 == ini {
                                if let Some(ff) = mover(f, 0, l) {
                                    if self.casas[ff as usize] == 0 {
                                        alvos.push(ff);
                                    }
                                }
                            }
                        }
                    }
                    for dc in [-1, 1] {
                        if let Some(x) = mover(de, dc, l) {
                            if self.casas[x as usize] * l < 0 || self.passante == Some(x) {
                                alvos.push(x);
                            }
                        }
                    }
                    for para in alvos {
                        if para / 8 == ult {
                            for promo in [DAMA, CAVALO, TORRE, BISPO] {
                                out.push(Lance { de, para, promo });
                            }
                        } else {
                            out.push(Lance { de, para, promo: 0 });
                        }
                    }
                }
                CAVALO | REI => {
                    let dirs: &[(i8, i8)] = if v == CAVALO { &SALTOS } else { &[(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)] };
                    for &(dc, dl) in dirs {
                        if let Some(x) = mover(de, dc, dl) {
                            if self.casas[x as usize] * l <= 0 {
                                por(x);
                            }
                        }
                    }
                    if v == REI {
                        let base = if l > 0 { 0u8 } else { 56 };
                        let (curto, longo) = if l > 0 { (ROQUE_BR_CURTO, ROQUE_BR_LONGO) } else { (ROQUE_PR_CURTO, ROQUE_PR_LONGO) };
                        if de == base + 4 && !self.atacada(de, -l) {
                            let livre = |c: u8| self.casas[(base + c) as usize] == 0;
                            if self.roques & curto != 0 && self.casas[(base + 7) as usize] == TORRE * l && livre(5) && livre(6) && !self.atacada(base + 5, -l) {
                                por(base + 6);
                            }
                            if self.roques & longo != 0 && self.casas[base as usize] == TORRE * l && livre(1) && livre(2) && livre(3) && !self.atacada(base + 3, -l) {
                                por(base + 2);
                            }
                        }
                    }
                }
                _ => {
                    let dirs: &[(i8, i8)] = match v {
                        BISPO => &DIAGONAIS,
                        TORRE => &RETAS,
                        _ => &[(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)],
                    };
                    for &(dc, dl) in dirs {
                        let mut x = de;
                        while let Some(y) = mover(x, dc, dl) {
                            let t = self.casas[y as usize] * l;
                            if t > 0 {
                                break;
                            }
                            por(y);
                            if t < 0 {
                                break;
                            }
                            x = y;
                        }
                    }
                }
            }
        }
    }

    /// aplica um lance já conferido
    pub fn jogar(&self, m: Lance) -> Posicao {
        let mut p = *self;
        let l = self.lado();
        let (de, para) = (m.de as usize, m.para as usize);
        let peca = p.casas[de];
        let captura = p.casas[para] != 0;
        p.relogio = if captura || peca.abs() == PEAO { 0 } else { p.relogio.saturating_add(1) };
        p.casas[de] = 0;
        p.casas[para] = if m.promo != 0 { m.promo * l } else { peca };
        if peca.abs() == PEAO && self.passante == Some(m.para) {
            p.casas[(m.para as i32 - 8 * l as i32) as usize] = 0;
        }
        p.passante = (peca.abs() == PEAO && (m.para as i32 - m.de as i32).abs() == 16).then(|| ((m.de as u16 + m.para as u16) / 2) as u8);
        if peca.abs() == REI && (m.para as i32 - m.de as i32).abs() == 2 {
            let base = de / 8 * 8;
            let (t_de, t_para) = if m.para % 8 == 6 { (base + 7, base + 5) } else { (base, base + 3) };
            p.casas[t_para] = p.casas[t_de];
            p.casas[t_de] = 0;
        }
        // mexer (ou capturar) rei ou torre acaba com o roque
        for c in [m.de, m.para] {
            p.roques &= !match c {
                0 => ROQUE_BR_LONGO,
                4 => ROQUE_BR_CURTO | ROQUE_BR_LONGO,
                7 => ROQUE_BR_CURTO,
                56 => ROQUE_PR_LONGO,
                60 => ROQUE_PR_CURTO | ROQUE_PR_LONGO,
                63 => ROQUE_PR_CURTO,
                _ => 0,
            };
        }
        p.brancas = !p.brancas;
        p
    }

    pub fn legais(&self) -> Vec<Lance> {
        let mut v = Vec::with_capacity(48);
        self.pseudo(&mut v);
        let l = self.lado();
        v.retain(|&m| {
            let p = self.jogar(m);
            p.rei(l).is_some_and(|k| !p.atacada(k, -l))
        });
        v
    }

    /// para a repetição: a posição sem o relógio
    pub fn chave(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut mix = |b: u8| h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        for &c in &self.casas {
            mix(c as u8);
        }
        mix(self.brancas as u8);
        mix(self.roques);
        // a casa en passant só conta se dá mesmo para capturar
        let p = self.passante.filter(|&c| {
            let dl = if self.brancas { -1 } else { 1 };
            [-1, 1].iter().any(|&dc| mover(c, dc, dl).is_some_and(|x| self.casas[x as usize] == PEAO * self.lado()))
        });
        mix(p.map(|c| c + 1).unwrap_or(0));
        h
    }

    fn sem_material(&self) -> bool {
        let mut menores = Vec::new();
        for (c, &v) in self.casas.iter().enumerate() {
            match v.abs() {
                0 | REI => {}
                CAVALO | BISPO => menores.push((v, c)),
                _ => return false,
            }
        }
        // rei contra rei, rei e uma peça menor, ou bispos todos em casas da mesma cor
        menores.len() <= 1 || (menores.iter().all(|(v, _)| v.abs() == BISPO) && menores.iter().all(|&(_, c)| (c / 8 + c % 8) % 2 == (menores[0].1 / 8 + menores[0].1 % 8) % 2))
    }

    /// `historico`: as chaves das posições anteriores (sem a atual)
    pub fn fim(&self, historico: &[u64]) -> Option<Fim> {
        if self.legais().is_empty() {
            return Some(if self.em_xeque() { Fim::Mate(!self.brancas) } else { Fim::Afogado });
        }
        if self.sem_material() {
            return Some(Fim::Material);
        }
        if self.relogio >= 100 {
            return Some(Fim::Cinquenta);
        }
        let k = self.chave();
        (historico.iter().filter(|&&h| h == k).count() >= 2).then_some(Fim::Repeticao)
    }

    /// notação algébrica ("Nxf7+", "O-O", "e8=Q#")
    pub fn san(&self, m: Lance) -> String {
        let peca = self.casas[m.de as usize].abs();
        let mut s = String::new();
        if peca == REI && (m.para as i32 - m.de as i32).abs() == 2 {
            s += if m.para % 8 == 6 { "O-O" } else { "O-O-O" };
        } else {
            let captura = self.casas[m.para as usize] != 0 || (peca == PEAO && m.de % 8 != m.para % 8);
            if peca == PEAO {
                if captura {
                    s.push((b'a' + m.de % 8) as char);
                }
            } else {
                s.push(['N', 'B', 'R', 'Q', 'K'][(peca - CAVALO) as usize]);
                let outros: Vec<Lance> = self.legais().into_iter().filter(|x| x.para == m.para && x.de != m.de && self.casas[x.de as usize].abs() == peca).collect();
                if !outros.is_empty() {
                    if outros.iter().all(|x| x.de % 8 != m.de % 8) {
                        s.push((b'a' + m.de % 8) as char);
                    } else if outros.iter().all(|x| x.de / 8 != m.de / 8) {
                        s.push((b'1' + m.de / 8) as char);
                    } else {
                        s += &casa(m.de);
                    }
                }
            }
            if captura {
                s.push('x');
            }
            s += &casa(m.para);
            if m.promo != 0 {
                s.push('=');
                s.push(['N', 'B', 'R', 'Q'][(m.promo - CAVALO) as usize]);
            }
        }
        let p = self.jogar(m);
        if p.em_xeque() {
            s.push(if p.legais().is_empty() { '#' } else { '+' });
        }
        s
    }
}

// ---- o computador

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nivel {
    Facil,
    Medio,
    Dificil,
}

const VALOR: [i32; 7] = [0, 100, 320, 330, 500, 900, 0];
const MATE: i32 = 1_000_000;

/// bônus de posição (do lado das brancas)
fn posicional(peca: i8, c: usize, final_: bool) -> i32 {
    let (col, lin) = ((c % 8) as i32, (c / 8) as i32);
    // 0 no centro, 6 no canto
    let longe = (2 * col - 7).abs() / 2 + (2 * lin - 7).abs() / 2;
    match peca {
        PEAO => (lin - 1) * if final_ { 14 } else { 5 } + if (col == 3 || col == 4) && lin >= 3 { 15 } else { 0 },
        CAVALO => 24 - 10 * longe,
        BISPO => 15 - 5 * longe,
        TORRE => (if lin == 6 { 20 } else { 0 }) + (if col == 3 || col == 4 { 6 } else { 0 }),
        DAMA => 6 - 3 * longe,
        REI if final_ => 30 - 12 * longe,
        // no meio do jogo o rei fica nos cantos da primeira fileira
        REI => -18 * lin + if !(2..=5).contains(&col) { 20 } else { 0 },
        _ => 0,
    }
}

/// do ponto de vista de quem joga
fn avaliar(p: &Posicao) -> i32 {
    let material: i32 = p.casas.iter().map(|v| if v.abs() == PEAO { 0 } else { VALOR[v.unsigned_abs() as usize] }).sum();
    let final_ = material <= 2600;
    let mut s = 0;
    for (c, &v) in p.casas.iter().enumerate() {
        if v == 0 {
            continue;
        }
        let a = v.unsigned_abs() as usize;
        let espelho = if v > 0 { c } else { c ^ 56 };
        s += v.signum() as i32 * (VALOR[a] + posicional(a as i8, espelho, final_));
    }
    if p.brancas {
        s
    } else {
        -s
    }
}

struct Busca {
    ate: Instant,
    estourou: bool,
    nos: u64,
    caminho: Vec<u64>,
}

impl Busca {
    fn ordenar(p: &Posicao, v: &mut [Lance]) {
        v.sort_by_key(|m| {
            let presa = VALOR[p.casas[m.para as usize].unsigned_abs() as usize];
            let quem = VALOR[p.casas[m.de as usize].unsigned_abs() as usize];
            -(if presa > 0 { 10 * presa - quem / 10 } else { 0 } + VALOR[m.promo as usize])
        });
    }

    fn tempo(&mut self) -> bool {
        self.nos += 1;
        if self.nos & 1023 == 0 && Instant::now() >= self.ate {
            self.estourou = true;
        }
        self.estourou
    }

    /// só as capturas, para não parar no meio de uma troca
    fn quieta(&mut self, p: &Posicao, mut alfa: i32, beta: i32, fundo: u32) -> i32 {
        let parado = avaliar(p);
        if parado >= beta || fundo == 0 || self.tempo() {
            return parado;
        }
        alfa = alfa.max(parado);
        let mut v = p.legais();
        v.retain(|m| p.casas[m.para as usize] != 0 || m.promo == DAMA);
        Self::ordenar(p, &mut v);
        for m in v {
            let n = -self.quieta(&p.jogar(m), -beta, -alfa, fundo - 1);
            if n >= beta {
                return n;
            }
            alfa = alfa.max(n);
        }
        alfa
    }

    fn negamax(&mut self, p: &Posicao, prof: u32, mut alfa: i32, beta: i32, ply: i32) -> i32 {
        if self.tempo() {
            return 0;
        }
        let k = p.chave();
        if p.relogio >= 100 || self.caminho.contains(&k) {
            return 0;
        }
        let mut v = p.legais();
        if v.is_empty() {
            return if p.em_xeque() { -MATE + ply } else { 0 };
        }
        if prof == 0 {
            return self.quieta(p, alfa, beta, 6);
        }
        Self::ordenar(p, &mut v);
        self.caminho.push(k);
        let mut melhor = -MATE * 2;
        for m in v {
            let n = -self.negamax(&p.jogar(m), prof - 1, -beta, -alfa, ply + 1);
            melhor = melhor.max(n);
            alfa = alfa.max(n);
            if alfa >= beta || self.estourou {
                break;
            }
        }
        self.caminho.pop();
        melhor
    }
}

/// o lance do computador. `semente` sorteia o erro do Fácil e desempata lances iguais
pub fn pensar(p: &Posicao, historico: &[u64], nivel: Nivel, semente: u64) -> Option<Lance> {
    let (max, tempo, ruido) = match nivel {
        Nivel::Facil => (2, Duration::from_millis(600), 90),
        Nivel::Medio => (4, Duration::from_millis(1500), 12),
        Nivel::Dificil => (32, Duration::from_millis(3000), 0),
    };
    let mut acaso = semente | 1;
    let mut sorteio = move |n: i32| {
        acaso ^= acaso << 13;
        acaso ^= acaso >> 7;
        acaso ^= acaso << 17;
        (acaso % (n as u64 + 1)) as i32
    };
    let mut raiz = p.legais();
    if raiz.is_empty() {
        return None;
    }
    // embaralha antes de ordenar: lances de mesmo valor não saem sempre na mesma ordem
    for i in (1..raiz.len()).rev() {
        raiz.swap(i, sorteio(i as i32) as usize);
    }
    Busca::ordenar(p, &mut raiz);
    let mut b = Busca { ate: Instant::now() + tempo, estourou: false, nos: 0, caminho: historico.to_vec() };
    b.caminho.push(p.chave());
    let mut melhor = raiz[0];
    for prof in 1..=max {
        let mut alfa = -MATE * 2;
        let mut desta = None;
        let mut pontos = -MATE * 2;
        for &m in &raiz {
            // o ruído vale por cima do valor exato, por isso a janela aberta quando há ruído
            let piso = if ruido > 0 { -MATE * 2 } else { alfa };
            let n = -b.negamax(&p.jogar(m), prof - 1, -MATE * 2, -piso, 1);
            if b.estourou {
                break;
            }
            let com_ruido = if ruido > 0 && n.abs() < MATE / 2 { n + sorteio(ruido) } else { n };
            if com_ruido > pontos {
                pontos = com_ruido;
                desta = Some(m);
            }
            alfa = alfa.max(n);
        }
        // uma profundidade cortada pelo tempo ainda vale se achou algo (o melhor anterior foi o primeiro olhado)
        if let Some(m) = desta {
            melhor = m;
            let i = raiz.iter().position(|&x| x == m).unwrap_or(0);
            raiz[..=i].rotate_right(1);
        }
        if b.estourou || pontos.abs() > MATE / 2 {
            break;
        }
    }
    Some(melhor)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn perft(p: &Posicao, n: u32) -> u64 {
        if n == 0 {
            return 1;
        }
        p.legais().into_iter().map(|m| perft(&p.jogar(m), n - 1)).sum()
    }

    #[test]
    fn contagem_de_lances() {
        assert_eq!(perft(&Posicao::inicial(), 4), 197_281);
        // "Kiwipete": roques, en passant, promoções
        let k = Posicao::fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        assert_eq!(perft(&k, 3), 97_862);
        let p3 = Posicao::fen("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1").unwrap();
        assert_eq!(perft(&p3, 5), 674_624);
        let p4 = Posicao::fen("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1").unwrap();
        assert_eq!(perft(&p4, 4), 422_333);
    }

    #[test]
    fn mate_afogamento_e_notacao() {
        let p = Posicao::fen("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1").unwrap();
        let m = pensar(&p, &[], Nivel::Medio, 7).unwrap();
        assert_eq!(m.texto(), "a1a8");
        assert_eq!(p.san(m), "Ra8#");
        assert_eq!(p.jogar(m).fim(&[]), Some(Fim::Mate(true)));
        let a = Posicao::fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        assert_eq!(a.fim(&[]), Some(Fim::Afogado));
        assert_eq!(Posicao::fen("8/8/4k3/8/8/3BK3/8/8 w - - 0 1").unwrap().fim(&[]), Some(Fim::Material));
        let dois = Posicao::fen("4k3/8/8/8/8/8/8/R3K2R w KQ - 0 1").unwrap();
        assert_eq!(dois.san(Lance { de: 4, para: 6, promo: 0 }), "O-O");
    }

    #[test]
    fn repeticao() {
        let mut p = Posicao::inicial();
        let mut h = Vec::new();
        for t in ["g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8"] {
            let m = p.legais().into_iter().find(|m| m.texto() == t).unwrap();
            h.push(p.chave());
            p = p.jogar(m);
        }
        assert_eq!(p.fim(&h), Some(Fim::Repeticao));
    }

    #[test]
    fn todo_nivel_devolve_um_lance_legal() {
        let p = Posicao::inicial();
        for n in [Nivel::Facil, Nivel::Medio] {
            assert!(p.legais().contains(&pensar(&p, &[], n, 42).unwrap()));
        }
    }
}
