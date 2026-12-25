<# A comment
over lines #> #Requires -Version 5
param([string]$Name = "World", [int[]] $Count = @(1, 2kb, 0xFF, 1.5e-3, .5d), [switch]$Force)
function Get-Greeting { [CmdletBinding()] param()
  $text = "Hello $Name, $($Name.Length + (1 * 2)) ${env:PATH} `"quoted`" ""twice"" $"
  Write-Output 'it''s' | Where-Object { $_.Name -like '*x' -and -not $true -or $a -ieq $null }
  if ($x -ge 5) { return $PSVersionTable } elseif (!$y) { throw "x" } else { break }
  foreach ($i in 1..10) { $i++; $s += "a" ; $z = $i % 2 ; ls | % { $_ } | ? { $matches[1] } }
}
$here = @"
Here $Name and $($a[0]) and "quotes" `$x
"@
$raw = @'
Raw $Name
'@
$hash = @{ Key = 'v'; 'k 2' = 3 }; Get-Thing @hash @$x; C:\path & "cmd" --flag -Param:$x
"open $(Get-Date
) more" + 'open
@"abc" @ $ ; $script:var; Get-ChildItem-Foo ForEach; New-Item -Path x; ` ~ é
"over
lines $x
" end
