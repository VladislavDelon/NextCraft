Get-Process | Where-Object { $_.MainWindowTitle -match 'NextCraft|Minecraft' } | ForEach-Object { "{0} {1} '{2}'" -f $_.Id, $_.ProcessName, $_.MainWindowTitle }
Get-Process java,javaw -ErrorAction SilentlyContinue | ForEach-Object { "{0} {1} '{2}'" -f $_.Id, $_.ProcessName, $_.MainWindowTitle }
