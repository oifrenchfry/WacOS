//! Como as fotos viram Memórias (lembrancas.rs desenha): o mesmo dia em anos anteriores, os dias com muitas fotos
//! seguidas (um passeio, uma festa), o melhor de cada mês e de cada ano. Só contas, sem nada do Windows.

/// uma foto: a posição na biblioteca e a data local
#[derive(Clone, Copy)]
pub struct Foto {
    pub i: usize,
    pub ano: i32,
    pub mes: u32,
    pub dia: u32,
    pub favorita: bool,
}

pub type Data = (i32, u32, u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tipo {
    NesteDia,
    Dias(Data, Data),
    Mes(i32, u32),
    Ano(i32),
}

pub struct Memoria {
    pub tipo: Tipo,
    /// posições na biblioteca, da mais antiga para a mais nova
    pub fotos: Vec<usize>,
    pub capa: usize,
}

const MIN_NESTE_DIA: usize = 3;
const MIN_PASSEIO: usize = 8;
const MIN_MES: usize = 12;
const MIN_ANO: usize = 30;
pub const MAXIMO: usize = 24;

/// dias desde 1970-01-01 (calendário gregoriano)
pub fn dia_corrido((a, m, d): Data) -> i64 {
    let a = a as i64 - (m <= 2) as i64;
    let era = a.div_euclid(400);
    let ano_da_era = a - era * 400;
    let m = m as i64;
    let dia_do_ano = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    era * 146097 + ano_da_era * 365 + ano_da_era / 4 - ano_da_era / 100 + dia_do_ano - 719468
}

/// a capa: a favorita do meio, ou a foto do meio
fn capa(v: &[&Foto]) -> usize {
    let favs: Vec<&&Foto> = v.iter().filter(|f| f.favorita).collect();
    if favs.is_empty() {
        v[v.len() / 2].i
    } else {
        favs[favs.len() / 2].i
    }
}

fn memoria(tipo: Tipo, v: &[&Foto]) -> Memoria {
    Memoria { tipo, fotos: v.iter().map(|f| f.i).collect(), capa: capa(v) }
}

/// `fotos` em qualquer ordem. Vêm primeiro "Neste Dia", depois os passeios, os meses e os anos (do mais novo ao mais
/// antigo). O mês e o ano de `hoje` ficam de fora: ainda não acabaram
pub fn montar(fotos: &[Foto], hoje: Data) -> Vec<Memoria> {
    let data = |f: &Foto| (f.ano, f.mes, f.dia);
    let mut v: Vec<&Foto> = fotos.iter().collect();
    v.sort_by_key(|f| (data(f), f.i));
    let mut saida = Vec::new();

    let neste: Vec<&Foto> = v.iter().copied().filter(|f| f.ano < hoje.0 && (f.mes, f.dia) == (hoje.1, hoje.2)).collect();
    if neste.len() >= MIN_NESTE_DIA {
        saida.push(memoria(Tipo::NesteDia, &neste));
    }

    // passeios: dias seguidos (nenhum sem foto no meio) com bastante foto
    let mut passeios = Vec::new();
    let mut ini = 0;
    for k in 1..=v.len() {
        if k == v.len() || dia_corrido(data(v[k])) - dia_corrido(data(v[k - 1])) > 1 {
            let grupo = &v[ini..k];
            let dias = dia_corrido(data(grupo[grupo.len() - 1])) - dia_corrido(data(grupo[0]));
            // quem fotografa todo dia não tem um passeio de meses
            if grupo.len() >= MIN_PASSEIO && dias < 15 {
                passeios.push(memoria(Tipo::Dias(data(grupo[0]), data(grupo[grupo.len() - 1])), grupo));
            }
            ini = k;
        }
    }
    saida.extend(passeios.into_iter().rev().take(12));

    let grupos = |chave: &dyn Fn(&Foto) -> (i32, u32), minimo: usize| {
        let mut g: std::collections::BTreeMap<(i32, u32), Vec<&Foto>> = Default::default();
        for f in &v {
            g.entry(chave(f)).or_default().push(f);
        }
        g.into_iter().rev().filter(|(_, v)| v.len() >= minimo).collect::<Vec<_>>()
    };
    let meses = grupos(&|f| (f.ano, f.mes), MIN_MES);
    saida.extend(meses.iter().filter(|(k, _)| *k < (hoje.0, hoje.1)).take(8).map(|((a, m), v)| memoria(Tipo::Mes(*a, *m), v)));
    let anos = grupos(&|f| (f.ano, 0), MIN_ANO);
    saida.extend(anos.iter().filter(|(k, _)| k.0 < hoje.0).map(|((a, _), v)| memoria(Tipo::Ano(*a), v)));
    saida.truncate(MAXIMO);
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fotos(datas: &[(Data, usize)]) -> Vec<Foto> {
        let mut v = Vec::new();
        for &((ano, mes, dia), n) in datas {
            for _ in 0..n {
                v.push(Foto { i: v.len(), ano, mes, dia, favorita: false });
            }
        }
        v
    }

    #[test]
    fn dias_corridos() {
        assert_eq!(dia_corrido((1970, 1, 1)), 0);
        assert_eq!(dia_corrido((1970, 3, 1)), 59);
        assert_eq!(dia_corrido((2024, 3, 1)) - dia_corrido((2024, 2, 28)), 2);
        assert_eq!(dia_corrido((2025, 1, 1)) - dia_corrido((2024, 12, 31)), 1);
    }

    #[test]
    fn neste_dia_passeio_mes_e_ano() {
        let mut f = fotos(&[((2023, 12, 23), 3), ((2025, 8, 30), 4), ((2025, 8, 31), 4), ((2025, 9, 1), 4), ((2025, 9, 10), 18), ((2026, 12, 23), 5)]);
        f[5].favorita = true;
        let m = montar(&f, (2026, 12, 23));
        let tipos: Vec<Tipo> = m.iter().map(|m| m.tipo).collect();
        assert_eq!(
            tipos,
            [
                Tipo::NesteDia,
                Tipo::Dias((2025, 9, 10), (2025, 9, 10)),
                Tipo::Dias((2025, 8, 30), (2025, 9, 1)),
                Tipo::Mes(2025, 9),
                Tipo::Ano(2025),
            ]
        );
        assert_eq!(m[0].fotos, [0, 1, 2]);
        // a favorita vira a capa
        assert_eq!(m[2].capa, 5);
        assert_eq!(m[4].fotos.len(), 30);
    }

    #[test]
    fn poucas_fotos_nao_fazem_memoria() {
        assert!(montar(&[], (2026, 1, 1)).is_empty());
        assert!(montar(&fotos(&[((2025, 5, 5), 7), ((2025, 1, 1), 2)]), (2026, 1, 1)).is_empty());
        // uma foto todo dia, o ano todo: não é um passeio
        let todo_dia: Vec<((i32, u32, u32), usize)> = (1..=28).map(|d| ((2025, 2, d), 1)).collect();
        assert!(montar(&fotos(&todo_dia), (2026, 1, 1)).iter().all(|m| !matches!(m.tipo, Tipo::Dias(..))));
    }
}
