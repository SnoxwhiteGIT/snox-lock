# Snox Screen Time Lock -- reines WPF-Script, keine EXE, keine P/Invoke.
# Wird vom ESP32-Payload via curl.exe + powershell -f gestartet.
# $Minutes kommt entweder als Positional-Arg, als -Minutes Named-Arg, oder
# aus dem umgebenden Scope (falls per iex eingebunden).

param([int]$Minutes = 1)

Add-Type -AssemblyName PresentationFramework

$xaml = @'
<Window xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation'
        WindowState='Maximized' WindowStyle='None' Topmost='True'
        Background='Black' ResizeMode='NoResize' ShowInTaskbar='False'
        Title='Bildschirmzeit'>
  <Grid>
    <StackPanel HorizontalAlignment='Center' VerticalAlignment='Center'>
      <TextBlock Name='T' Foreground='White' FontSize='220' FontWeight='Bold'
                 HorizontalAlignment='Center'/>
      <TextBlock Foreground='#AAAAAA' FontSize='48' Margin='0,20,0,0'
                 HorizontalAlignment='Center'
                 Text='Bildschirmzeit gesperrt'/>
    </StackPanel>
  </Grid>
</Window>
'@

$window = [Windows.Markup.XamlReader]::Parse($xaml)
$timeBlock = $window.FindName('T')
$endTime = (Get-Date).AddMinutes($Minutes)

$timer = New-Object Windows.Threading.DispatcherTimer
$timer.Interval = [TimeSpan]::FromMilliseconds(200)
$timer.add_Tick({
    $remaining = $endTime - (Get-Date)
    if ($remaining.TotalSeconds -le 0) {
        $timer.Stop()
        $window.Close()
        return
    }
    $totalSecs = [int]$remaining.TotalSeconds
    $timeBlock.Text = '{0:D2}:{1:D2}' -f [int]($totalSecs / 60), [int]($totalSecs % 60)
    try { $window.Activate() | Out-Null } catch {}
})
$timer.Start()

# Alle Tasten die ans Fenster kommen schlucken (Esc, Alt+F4, etc.).
$window.add_PreviewKeyDown({ $_.Handled = $true })

$window.ShowDialog() | Out-Null
