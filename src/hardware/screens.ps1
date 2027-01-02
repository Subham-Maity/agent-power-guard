# The graphics cards and the screens
$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$out = [ordered]@{}
try {
    # Windows itself never reports more than 4 GB, the driver does
    $vram = @{}
    $cards = @(Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*')
    foreach ($card in $cards) {
        $size = $card.'HardwareInformation.qwMemorySize'
        if ($size -is [byte[]] -and $size.Length -ge 8) { $size = [BitConverter]::ToUInt64($size, 0) }
        if ($card.DriverDesc -and $size -is [ValueType] -and [double]$size -gt 0) {
            $vram["$($card.DriverDesc)"] = [math]::Round([double]$size / 1GB, 1)
        }
    }
    $out.gpus = @(Get-CimInstance Win32_VideoController | ForEach-Object {
        $name = "$($_.Name)"
        $gb = if ($vram.ContainsKey($name)) { $vram[$name] } else { [math]::Round([double]$_.AdapterRAM / 1GB, 1) }
        @{ name = $name; id = "$($_.PNPDeviceID)"; vram = $gb }
    })
} catch {}
try {
    # How a screen is connected tells whether it is built in
    $ways = @{}
    Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorConnectionParams | ForEach-Object {
        $ways[("$($_.InstanceName)" -replace '_\d+$', '').ToUpper()] = [int64]$_.VideoOutputTechnology
    }
    $out.screens = @(Get-CimInstance Win32_PnPEntity -Filter "PNPClass='Monitor'" | Where-Object { $_.Present } | ForEach-Object {
        $edid = (Get-ItemProperty -LiteralPath "HKLM:\SYSTEM\CurrentControlSet\Enum\$($_.DeviceID)\Device Parameters" -Name EDID).EDID
        $hex = if ($edid) { ($edid | ForEach-Object { $_.ToString('x2') }) -join '' } else { '' }
        @{ name = "$($_.Name)"; edid = $hex; way = $ways["$($_.DeviceID)".ToUpper()] }
    })
} catch {}
$out | ConvertTo-Json -Depth 4 -Compress
