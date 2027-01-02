# Network, Bluetooth, sound, mouse, keyboard, camera and everything on USB
$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$out = [ordered]@{}
$all = @(Get-CimInstance Win32_PnPEntity | Where-Object { $_.Present -and $_.Name })
try {
    $out.network = @(Get-CimInstance Win32_NetworkAdapter | Where-Object {
        $_.PhysicalAdapter -and $_.Name -and $_.Name -notmatch 'Virtual|Hyper-V|TAP|VPN|WAN Miniport|Bluetooth|Loopback|Kernel Debug'
    } | ForEach-Object {
        $wifi = $_.Name -match 'Wi-?Fi|Wireless|802\.11|WLAN|AX\d{3}|BE\d{3}' -or $_.NetConnectionID -match 'Wi-Fi|WLAN'
        "$(if ($wifi) { 'Wi-Fi' } else { 'LAN' }): $("$($_.Name)".Trim()) [$(if ($_.NetConnectionStatus -eq 2) { 'Connected' } else { 'Idle' })]"
    })
} catch {}
try {
    $out.audio = @(
        Get-CimInstance Win32_SoundDevice | Where-Object { $_.Status -eq 'OK' -and $_.Name } | ForEach-Object { $_.Name } |
            Where-Object { $_ -notmatch 'Virtual|VB-Audio|FxSound|^High Definition Audio Device$|^USB Audio 2\.0$' }
        $all | Where-Object { $_.PNPClass -eq 'AudioEndpoint' -and $_.Name -notmatch 'VB-Audio|FxSound' } | ForEach-Object { $_.Name }
    )
} catch {}
# One question for all of them, because each one takes about a second
$details = @{}
try {
    $usb = @($all | Where-Object { $_.DeviceID -match '^USB\\VID_' -and $_.DeviceID -notmatch '&MI_' } | ForEach-Object { $_.DeviceID })
    $paired = @($all | Where-Object { $_.DeviceID -match '^BTH(ENUM|LE)\\DEV_' } | ForEach-Object { $_.DeviceID })
    $connected = '{83DA6326-97A6-4088-9453-A1923F573B29} 15'
    if (($usb + $paired).Count -gt 0) {
        Get-PnpDeviceProperty -InstanceId ($usb + $paired) -KeyName 'DEVPKEY_Device_BusReportedDeviceDesc', $connected | ForEach-Object {
            $details["$($_.InstanceId)|$($_.KeyName)"] = $_.Data
        }
    }
} catch {}
try {
    # Paired phones and speakers that are not connected use nothing
    $out.bluetooth = @($all | Where-Object {
        if ($_.DeviceID -match '^BTH') { $details["$($_.DeviceID)|$connected"] -eq $true } else { $_.PNPClass -eq 'Bluetooth' }
    } | ForEach-Object { $_.Name })
} catch {}
try {
    $out.peripherals = @(
        Get-CimInstance Win32_PointingDevice | Where-Object { $_.Name -and $_.Name -notmatch 'HID-compliant mouse|PS/2|USB Input Device' } | ForEach-Object { "Mouse: $($_.Name)" }
        Get-CimInstance Win32_Keyboard | Where-Object { $_.Name -and $_.Name -notmatch 'Enhanced \(101|HID Keyboard Device|Standard PS/2' } | ForEach-Object { "Keyboard: $($_.Name)" }
        $usb | ForEach-Object { "$($details["$_|DEVPKEY_Device_BusReportedDeviceDesc"])".Trim() } |
            Where-Object { $_ -and $_ -notmatch 'USB Mass Storage|USB Composite|Generic USB|Hub$|Input Device|UASP' }
        $all | Where-Object { $_.PNPClass -eq 'Camera' -or $_.PNPClass -eq 'Image' } | ForEach-Object { "Camera: $($_.Name)" }
    )
} catch {}
$out | ConvertTo-Json -Depth 4 -Compress
