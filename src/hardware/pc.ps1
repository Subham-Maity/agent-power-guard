# The maker, the type of PC, the memory and the drives
$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$out = [ordered]@{}
try {
    $cs = Get-CimInstance Win32_ComputerSystem | Select-Object -First 1
    $bb = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
    # Still there when WMI does not answer
    $bios = Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
    $out.models = @(
        @{ maker = "$($cs.Manufacturer)"; model = "$($cs.Model)"; family = "$($cs.SystemFamily)" },
        @{ maker = "$($bios.SystemManufacturer)"; model = "$($bios.SystemProductName)"; family = "$($bios.SystemFamily)" },
        @{ maker = "$($bb.Manufacturer)"; model = "$($bb.Product)"; family = '' },
        @{ maker = "$($bios.BaseBoardManufacturer)"; model = "$($bios.BaseBoardProduct)"; family = '' }
    )
    $out.mobile = ($cs.PCSystemType -eq 2)
} catch {}
try {
    $out.chassis = @(Get-CimInstance Win32_SystemEnclosure | ForEach-Object { $_.ChassisTypes } | ForEach-Object { [int]$_ })
} catch {}
try {
    $kinds = @{
        20 = 'DDR'; 21 = 'DDR2'; 22 = 'DDR2'; 24 = 'DDR3'; 26 = 'DDR4'; 27 = 'LPDDR'
        28 = 'LPDDR2'; 29 = 'LPDDR3'; 30 = 'LPDDR4'; 34 = 'DDR5'; 35 = 'LPDDR5'
    }
    $out.ram_sticks = @(Get-CimInstance Win32_PhysicalMemory | ForEach-Object {
        $speed = if ($_.ConfiguredClockSpeed -gt 0) { [int]$_.ConfiguredClockSpeed } else { [int]$_.Speed }
        @{
            gb = [math]::Round([double]$_.Capacity / 1GB, 1); gen = "$($kinds[[int]$_.SMBIOSMemoryType])"; speed = $speed
            mfg = "$($_.Manufacturer)"; part = "$($_.PartNumber)"
        }
    })
} catch {}
try {
    $bus = @{ 7 = 'USB'; 8 = 'RAID'; 11 = 'SATA'; 12 = 'SD'; 13 = 'MMC'; 17 = 'NVMe' }
    $media = @{ 3 = 'HDD'; 4 = 'SSD'; 5 = 'SCM' }
    $disks = @(Get-CimInstance -Namespace root\Microsoft\Windows\Storage -ClassName MSFT_PhysicalDisk | ForEach-Object {
        @{ name = "$($_.FriendlyName)"; gb = [math]::Round([double]$_.Size / 1GB); kind = "$($bus[[int]$_.BusType]) $($media[[int]$_.MediaType])" }
    })
    if ($disks.Count -eq 0) {
        $disks = @(Get-CimInstance Win32_DiskDrive | ForEach-Object {
            @{ name = "$($_.Model)"; gb = [math]::Round([double]$_.Size / 1GB); kind = "$($_.InterfaceType)" }
        })
    }
    $out.drives = $disks
} catch {}
$out | ConvertTo-Json -Depth 4 -Compress
