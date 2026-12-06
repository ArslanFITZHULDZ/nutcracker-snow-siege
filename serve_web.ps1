# Minimal static server for dist\web (no Python/Node needed). Ctrl+C to stop.
#   powershell -ExecutionPolicy Bypass -File serve_web.ps1 [-Port 8080]
param([int]$Port = 8080)
$root = Join-Path $PSScriptRoot "dist\web"
if (-not (Test-Path (Join-Path $root "index.html"))) { Write-Host "Build first: build_web.bat"; exit 1 }
$types = @{ ".html"="text/html; charset=utf-8"; ".js"="text/javascript"; ".wasm"="application/wasm";
            ".png"="image/png"; ".json"="application/json"; ".wav"="audio/wav"; ".ttf"="font/ttf"; ".txt"="text/plain; charset=utf-8" }
$listener = New-Object System.Net.HttpListener
$listener.Prefixes.Add("http://localhost:$Port/")
$listener.Start()
Write-Host "Snow Siege: http://localhost:$Port/  (Ctrl+C to stop)"
Start-Process "http://localhost:$Port/"
try {
  while ($listener.IsListening) {
    $ctx = $listener.GetContext()
    $path = [Uri]::UnescapeDataString($ctx.Request.Url.AbsolutePath.TrimStart('/'))
    if ($path -eq "") { $path = "index.html" }
    $file = [IO.Path]::GetFullPath((Join-Path $root $path))
    if ($file.StartsWith([IO.Path]::GetFullPath($root)) -and (Test-Path $file -PathType Leaf)) {
      $ext = [IO.Path]::GetExtension($file).ToLower()
      $ctx.Response.ContentType = $(if ($types.ContainsKey($ext)) { $types[$ext] } else { "application/octet-stream" })
      $data = [IO.File]::ReadAllBytes($file)
      $ctx.Response.ContentLength64 = $data.Length
      $ctx.Response.OutputStream.Write($data, 0, $data.Length)
    } else {
      $ctx.Response.StatusCode = 404
    }
    $ctx.Response.Close()
  }
} finally { $listener.Stop() }
