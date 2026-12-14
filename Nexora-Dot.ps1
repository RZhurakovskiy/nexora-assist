param([switch]$Send)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes

function Get-DotElements($Parent, $Type) {
    $condition = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty, $Type)
    $Parent.FindAll([System.Windows.Automation.TreeScope]::Descendants, $condition)
}

function Get-OpenDot {
    $root = [System.Windows.Automation.AutomationElement]::RootElement
    $matchesFound = @(
        foreach ($app in Get-Process -Name ChatGPT -ErrorAction SilentlyContinue) {
            if ($app.Path -notlike "$env:ProgramFiles\WindowsApps\OpenAI.Codex_*__2p2nqsd0c76g0\app\ChatGPT.exe") { continue }
            $filter = [System.Windows.Automation.PropertyCondition]::new(
                [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $app.Id)
            foreach ($window in $root.FindAll([System.Windows.Automation.TreeScope]::Children, $filter)) {
                if ($window.Current.ClassName -ne 'Chrome_WidgetWin_1') { continue }
                $selected = @(Get-DotElements $window ([System.Windows.Automation.ControlType]::Button) |
                    Where-Object { $_.Current.ClassName -match '\bsidebar-item\b' -and
                        $_.Current.ClassName -match '(^| )bg-secondary-ghost-hover( |$)' -and
                        $_.Current.Name -match '^Dot(s)?( |$)' })
                if ($selected.Count -ne 1) { continue }
                foreach ($pane in Get-DotElements $window ([System.Windows.Automation.ControlType]::Group)) {
                    if ($pane.Current.ClassName -notmatch '^thread-pane\b') { continue }
                    $transcript = @(Get-DotElements $pane ([System.Windows.Automation.ControlType]::Group) |
                        Where-Object { $_.Current.ClassName -match '^messages-scroll\b' })
                    $editor = @(Get-DotElements $pane ([System.Windows.Automation.ControlType]::Edit) |
                        Where-Object { $_.Current.ClassName -match '^ProseMirror\b' -and $_.Current.IsEnabled })
                    if ($transcript.Count -eq 1 -and $editor.Count -eq 1) {
                        [pscustomobject]@{ Pane=$pane; Editor=$editor[0]; Transcript=$transcript[0]
                            Key="$($app.Id):$($pane.GetRuntimeId() -join '.')" }
                    }
                }
            }
        }
    )
    if ($matchesFound.Count -ne 1) { throw 'Откройте Dot в одном окне ChatGPT для Windows и разверните боковую панель.' }
    $matchesFound[0]
}

function Read-DotRows($Target) {
    foreach ($row in Get-DotElements $Target.Transcript ([System.Windows.Automation.ControlType]::Group)) {
        if ($row.Current.ClassName -notmatch '^message-row\b') { continue }
        foreach ($body in Get-DotElements $row ([System.Windows.Automation.ControlType]::Group)) {
            if ($body.Current.ClassName -notmatch '^message-body\b') { continue }
            $parts = @(foreach ($node in $body.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                    [System.Windows.Automation.Condition]::TrueCondition)) {
                if ($node.Current.ControlType -eq [System.Windows.Automation.ControlType]::ListItem) {
                    "`n- " + $node.Current.Name
                } elseif ($node.Current.ControlType -eq [System.Windows.Automation.ControlType]::Text) {
                    $ancestor = [System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($node)
                    if ($ancestor.Current.ControlType -ne [System.Windows.Automation.ControlType]::ListItem) {
                        $node.Current.Name
                    }
                }
            })
            if ($parts.Count) { [pscustomobject]@{ Author=$row.Current.Name; Text=($parts -join ' ') } }
        }
    }
}

function Test-DotEmpty($Target, $Field) {
    $text = $Field.Current.Value.Trim()
    if (!$text) { return $true }
    if ($text -notin @('Отправить сообщение','Send a message','Send message')) { return $false }
    $disabled = @(Get-DotElements $Target.Pane ([System.Windows.Automation.ControlType]::Button) |
        Where-Object { $_.Current.Name -in @('Отправить','Send') -and !$_.Current.IsEnabled })
    return ($disabled.Count -eq 1)
}

function Set-DotDraft($Key, [string]$Text) {
    if ([string]::IsNullOrWhiteSpace($Text)) { throw 'Введите текст.' }
    $target = Get-OpenDot
    if (!$Key -or $target.Key -ne $Key) { throw 'Окно изменилось. Обновите переписку и проверьте аккаунт.' }
    $field = $target.Editor.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
    if ($field.Current.Value.Trim() -ceq $Text.Trim() -and !(Test-DotEmpty $target $field)) { return }
    if ($field.Current.IsReadOnly -or !(Test-DotEmpty $target $field)) {
        throw 'В Dot уже есть текст или поле недоступно. Черновик не изменён.'
    }
    $field.SetValue($Text)
    for ($i=0; $i -lt 5; $i++) {
        Start-Sleep -Milliseconds 300
        $check = Get-OpenDot
        if ($check.Key -ne $Key) { throw 'Изменилось окно Dot.' }
        $actual = $check.Editor.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
        if ($actual.Current.Value.Trim() -ceq $Text.Trim()) { return }
    }
    throw 'Проверьте текст в Dot. Не удалось подтвердить перенос.'
}

[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
try {
    if ($Send) {
        $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
        Set-DotDraft $request.key $request.text
        $target = Get-OpenDot
        $buttons = @(Get-DotElements $target.Pane ([System.Windows.Automation.ControlType]::Button) |
            Where-Object { $_.Current.Name -in @('Отправить','Send','Send message','Отправить сообщение') -and $_.Current.IsEnabled })
        $value = $target.Editor.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
        if ($target.Key -ne $request.key -or $buttons.Count -ne 1 -or
            $value.Current.Value.Trim() -cne $request.text.Trim()) {
            throw 'Проверьте черновик в Dot. Отправка остановлена.'
        }
        $buttons[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        @{sent=$true} | ConvertTo-Json -Compress
    } else {
        $target = Get-OpenDot
        $rows = @(Read-DotRows $target)
        $field = $target.Editor.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
        $activity = @(Get-DotElements $target.Pane ([System.Windows.Automation.ControlType]::StatusBar) |
            Where-Object { $_.Current.ClassName -match 'typing-indicator' -and $_.Current.Name } |
            ForEach-Object { $_.Current.Name })
        @{key=$target.Key; rows=$rows; busy=!(Test-DotEmpty $target $field); activity=($activity -join ' ')} |
            ConvertTo-Json -Depth 4 -Compress
    }
} catch {
    @{error=$_.Exception.Message} | ConvertTo-Json -Compress
}
