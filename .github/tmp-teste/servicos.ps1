# TEMPORÁRIO: confere o formato das respostas que os apps leem
$ag = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) WacOS-Stocks/1.0'
function Ver($nome, $url) {
  $r = curl.exe -s -m 30 -A $ag -w "`n%{http_code}" $url
  $txt = ($r -join ' ')
  if ($txt.Length -gt 700) { $txt = $txt.Substring(0, 500) + ' ... ' + $txt.Substring($txt.Length - 150) }
  Write-Output "::notice::$nome $txt"
}
$agora = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
Ver 'timeseries' "https://query1.finance.yahoo.com/ws/fundamentals-timeseries/v1/finance/timeseries/AAPL?type=trailingMarketCap,trailingPeRatio,trailingDilutedEPS&period1=$($agora - 63072000)&period2=$agora"
Ver 'news' "https://query1.finance.yahoo.com/v1/finance/search?quotesCount=0&newsCount=2&q=AAPL"
Ver 'chartmax' "https://query1.finance.yahoo.com/v8/finance/chart/AAPL?range=max&interval=1mo"
Ver 'datamuse' "https://api.datamuse.com/words?max=5&rel_syn=happy"
