# Regenera oui.tsv, la tabla de fabricantes de tarjetas de red que usa el
# escáner, a partir del registro público del IEEE.
#
# Uso, desde cualquier carpeta:
#
#     pwsh crates/jomar-core/datos/actualizar-oui.ps1
#
# Descarga https://standards-oui.ieee.org/oui/oui.csv (unos 4 MB) y se queda
# solo con lo que hace falta: el prefijo de tres bytes y el nombre de la
# organización, una entrada por línea, ordenadas. Las direcciones postales
# del registro original no se guardan.
#
# Después hay que compilar y pasar los tests (`cargo test -p jomar-core oui`)
# y hacer commit de oui.tsv. Conviene repetirlo una o dos veces al año: los
# fabricantes registran prefijos nuevos continuamente.

[CmdletBinding()]
param(
    # Origen de los datos; admite también la ruta de un oui.csv ya descargado.
    [string]$Origen = 'https://standards-oui.ieee.org/oui/oui.csv'
)

$ErrorActionPreference = 'Stop'
$destino = Join-Path $PSScriptRoot 'oui.tsv'
$temporal = $null

if ($Origen -match '^https?://') {
    $temporal = Join-Path ([IO.Path]::GetTempPath()) ("oui-{0}.csv" -f [guid]::NewGuid())
    Write-Host "Descargando $Origen"
    Invoke-WebRequest -Uri $Origen -OutFile $temporal
    $csv = $temporal
} else {
    $csv = $Origen
}

try {
    $entradas = [System.Collections.Generic.SortedDictionary[string, string]]::new([StringComparer]::Ordinal)
    foreach ($fila in Import-Csv -LiteralPath $csv -Encoding utf8) {
        $prefijo = $fila.Assignment.Trim().ToUpperInvariant()
        # Un único espacio entre palabras y sin tabuladores, que son el separador.
        $nombre = ($fila.'Organization Name' -replace '\s+', ' ').Trim()
        if ($prefijo -notmatch '^[0-9A-F]{6}$') { continue }
        # «Private» es un prefijo cuyo dueño no quiere figurar: no aporta nada.
        if (-not $nombre -or $nombre -eq 'Private') { continue }
        $entradas[$prefijo] = $nombre
    }
    if ($entradas.Count -lt 20000) {
        throw "Solo se han leído $($entradas.Count) prefijos: el fichero de origen no parece el registro completo."
    }
    $lineas = foreach ($par in $entradas.GetEnumerator()) { "$($par.Key)`t$($par.Value)" }
    # UTF-8 sin BOM y con finales LF, para que el fichero sea idéntico en
    # cualquier sistema.
    [IO.File]::WriteAllText($destino, (($lineas -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
    Write-Host "Escritos $($entradas.Count) prefijos en $destino"
} finally {
    if ($temporal -and (Test-Path -LiteralPath $temporal)) { Remove-Item -LiteralPath $temporal }
}
