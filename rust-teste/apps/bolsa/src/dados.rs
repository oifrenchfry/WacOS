//! As respostas do Yahoo Finance (/v8/finance/chart, /v1/finance/search e /ws/fundamentals-timeseries) e os
//! números na tela. Sem Windows aqui.
//! O serviço não é oficial e não pede chave; se mudar, o app mostra "—".

use serde_json::Value;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Cotacao {
    pub nome: String,
    pub moeda: String,
    pub bolsa: String,
    pub preco: f64,
    /// o fechamento antes do período do gráfico (no 1D: o de ontem)
    pub anterior: f64,
    pub maxima: Option<f64>,
    pub minima: Option<f64>,
    pub abertura: Option<f64>,
    pub volume: Option<f64>,
    pub max_ano: Option<f64>,
    pub min_ano: Option<f64>,
    /// (instante unix, preço de fechamento)
    pub pontos: Vec<(i64, f64)>,
    /// o volume de cada ponto (0 quando o Yahoo não manda)
    pub volumes: Vec<f64>,
}

impl Cotacao {
    pub fn variacao(&self) -> f64 {
        self.preco - self.anterior
    }
    pub fn percentual(&self) -> f64 {
        if self.anterior == 0.0 {
            0.0
        } else {
            self.variacao() / self.anterior * 100.0
        }
    }
}

pub fn cotacao(json: &str) -> Option<Cotacao> {
    let v: Value = serde_json::from_str(json).ok()?;
    let r = &v["chart"]["result"][0];
    let m = &r["meta"];
    let preco = m["regularMarketPrice"].as_f64()?;
    let texto = |k: &str| m[k].as_str().unwrap_or_default().to_string();
    let nome = [texto("shortName"), texto("longName"), texto("symbol")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
    let q = &r["indicators"]["quote"][0];
    let (pontos, volumes): (Vec<(i64, f64)>, Vec<f64>) = r["timestamp"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, t)| Some(((t.as_i64()?, q["close"][i].as_f64()?), q["volume"][i].as_f64().unwrap_or(0.0))))
        .unzip();
    let anterior = m["previousClose"].as_f64().or_else(|| m["chartPreviousClose"].as_f64()).or_else(|| pontos.first().map(|p| p.1)).unwrap_or(preco);
    Some(Cotacao {
        nome,
        moeda: texto("currency"),
        bolsa: [texto("fullExchangeName"), texto("exchangeName")].into_iter().find(|s| !s.is_empty()).unwrap_or_default(),
        preco,
        anterior,
        maxima: m["regularMarketDayHigh"].as_f64(),
        minima: m["regularMarketDayLow"].as_f64(),
        abertura: m["regularMarketOpen"].as_f64().or_else(|| q["open"].as_array().and_then(|a| a.iter().find_map(Value::as_f64))),
        volume: m["regularMarketVolume"].as_f64(),
        max_ano: m["fiftyTwoWeekHigh"].as_f64(),
        min_ano: m["fiftyTwoWeekLow"].as_f64(),
        pontos,
        volumes,
    })
}

/// (símbolo, nome, "tipo · bolsa")
pub fn busca(json: &str) -> Vec<(String, String, String)> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    v["quotes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|q| {
            let s = q["symbol"].as_str()?.to_string();
            let nome = q["shortname"].as_str().or_else(|| q["longname"].as_str()).unwrap_or(&s).to_string();
            let onde: Vec<&str> = [q["typeDisp"].as_str(), q["exchDisp"].as_str()].into_iter().flatten().collect();
            simbolo_ok(&s).then_some((s, nome, onde.join(" · ")))
        })
        .take(10)
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Noticia {
    pub titulo: String,
    pub fonte: String,
    pub link: String,
    /// unix
    pub quando: i64,
}

/// as notícias que vêm junto da busca; só as com endereço https
pub fn noticias(json: &str) -> Vec<Noticia> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    v["news"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let link = n["link"].as_str()?;
            (link.starts_with("https://") && !link.contains(['"', ' '])).then(|| Noticia {
                titulo: n["title"].as_str().unwrap_or_default().to_string(),
                fonte: n["publisher"].as_str().unwrap_or_default().to_string(),
                link: link.to_string(),
                quando: n["providerPublishTime"].as_i64().unwrap_or(0),
            })
        })
        .filter(|n| !n.titulo.is_empty())
        .collect()
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Fundamentos {
    pub valor_mercado: Option<f64>,
    /// preço / lucro
    pub pl: Option<f64>,
    /// lucro por ação
    pub lpa: Option<f64>,
}

/// o último valor de cada série
pub fn fundamentos(json: &str) -> Option<Fundamentos> {
    let v: Value = serde_json::from_str(json).ok()?;
    let mut f = Fundamentos::default();
    for r in v["timeseries"]["result"].as_array()? {
        let Some(tipo) = r["meta"]["type"][0].as_str() else { continue };
        let ultimo = r[tipo].as_array().and_then(|a| a.iter().rev().find_map(|x| x["reportedValue"]["raw"].as_f64()));
        match tipo {
            "trailingMarketCap" => f.valor_mercado = ultimo,
            "trailingPeRatio" => f.pl = ultimo,
            "trailingDilutedEPS" => f.lpa = ultimo,
            _ => {}
        }
    }
    Some(f)
}

/// o que pode ir num endereço e no arquivo da lista
pub fn simbolo_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 20 && s.chars().all(|c| c.is_ascii_alphanumeric() || "^.-=".contains(c))
}

/// 4 casas para o que vale menos de 1 (moedas, ações de centavos), 2 para o resto
pub fn casas(preco: f64) -> usize {
    if preco != 0.0 && preco.abs() < 1.0 {
        4
    } else {
        2
    }
}

/// um preço: 1234567.891 -> "1,234,567.89" (ou com os separadores trocados)
pub fn numero(v: f64, virgula_decimal: bool) -> String {
    com_casas(v, casas(v), virgula_decimal)
}

/// a variação usa as casas do preço e o percentual, sempre 2
pub fn com_casas(v: f64, casas: usize, virgula_decimal: bool) -> String {
    let t = format!("{:.*}", casas, v.abs());
    let (inteiro, fracao) = t.split_once('.').unwrap_or((&t, ""));
    let (milhar, decimal) = if virgula_decimal { ('.', ',') } else { (',', '.') };
    let mut o = String::new();
    if v < 0.0 && t.chars().any(|c| c.is_ascii_digit() && c != '0') {
        o.push('-');
    }
    for (i, c) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i) % 3 == 0 {
            o.push(milhar);
        }
        o.push(c);
    }
    if !fracao.is_empty() {
        o.push(decimal);
        o.push_str(fracao);
    }
    o
}

/// 48_213_000 -> "48.21M"
pub fn grande(v: f64, virgula_decimal: bool) -> String {
    for (lim, s) in [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")] {
        if v.abs() >= lim {
            return numero(v / lim, virgula_decimal) + s;
        }
    }
    format!("{v:.0}")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cotacao_com_buracos() {
        let j = r#"{"chart":{"result":[{"meta":{"symbol":"AAPL","shortName":"Apple Inc.","currency":"USD","regularMarketPrice":110.0,"chartPreviousClose":100.0,"regularMarketVolume":5},
            "timestamp":[1,2,3],"indicators":{"quote":[{"open":[null,101.0,102.0],"close":[101.0,null,110.0]}]}}],"error":null}}"#;
        let c = cotacao(j).unwrap();
        assert_eq!((c.nome.as_str(), c.percentual(), c.abertura), ("Apple Inc.", 10.0, Some(101.0)));
        assert_eq!(c.pontos, vec![(1, 101.0), (3, 110.0)]);
        assert!(cotacao(r#"{"chart":{"result":null,"error":{"code":"Not Found"}}}"#).is_none());
        assert!(cotacao("Too Many Requests").is_none());
    }

    #[test]
    fn noticias_e_fundamentos() {
        let j = r#"{"news":[{"title":"A","publisher":"P","link":"https://x.example/a","providerPublishTime":5},{"title":"B","link":"file:///c"},{"title":"","link":"https://x.example/c"}]}"#;
        assert_eq!(noticias(j), vec![Noticia { titulo: "A".into(), fonte: "P".into(), link: "https://x.example/a".into(), quando: 5 }]);
        let j = r#"{"timeseries":{"result":[{"meta":{"type":["trailingMarketCap"]},"trailingMarketCap":[{"reportedValue":{"raw":1.0}},{"reportedValue":{"raw":2.5}},null]},{"meta":{"type":["trailingPeRatio"]}}]}}"#;
        assert_eq!(fundamentos(j), Some(Fundamentos { valor_mercado: Some(2.5), pl: None, lpa: None }));
        assert!(fundamentos("Too Many Requests").is_none());
    }

    #[test]
    fn busca_e_numeros() {
        let j = r#"{"quotes":[{"symbol":"AAPL","shortname":"Apple Inc.","typeDisp":"Equity","exchDisp":"NASDAQ"},{"symbol":"bad symbol"},{"isYahooFinance":false}]}"#;
        assert_eq!(busca(j), vec![("AAPL".into(), "Apple Inc.".into(), "Equity · NASDAQ".into())]);
        assert!(simbolo_ok("^GSPC") && simbolo_ok("BRL=X") && !simbolo_ok("a/b"));
        assert_eq!(numero(1234567.891, false), "1,234,567.89");
        assert_eq!(numero(-1234.5, true), "-1.234,50");
        assert_eq!(numero(0.12346, false), "0.1235");
        assert_eq!(numero(-0.00001, false), "0.0000");
        assert_eq!(com_casas(-0.47, casas(341.54), false), "-0.47");
        assert_eq!(com_casas(0.4168, 2, false), "0.42");
        assert_eq!(grande(48_213_000.0, false), "48.21M");
    }
}
