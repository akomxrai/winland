# Аварийное восстановление системной панели задач Windows.
# Нужно, если оболочку убили жёстко (диспетчер задач, kill при пересборке `tauri dev`)
# и панель осталась скрытой. Запуск:
#   powershell -ExecutionPolicy Bypass -File .\scripts\restore-taskbar.ps1
# Если и это недоступно: Ctrl+Shift+Esc -> Файл -> Запустить новую задачу -> explorer.exe

Add-Type -Name Win -Namespace Shell -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
[DllImport("user32.dll")]
public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
'@

$SW_SHOW = 5
foreach ($cls in 'Shell_TrayWnd', 'Shell_SecondaryTrayWnd') {
    $h = [IntPtr]::Zero
    while (($h = [Shell.Win]::FindWindowEx([IntPtr]::Zero, $h, $cls, $null)) -ne [IntPtr]::Zero) {
        [void][Shell.Win]::ShowWindow($h, $SW_SHOW)
    }
}
