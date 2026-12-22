
using namespace System.Management.Automation
using namespace System.Management.Automation.Language

Register-ArgumentCompleter -Native -CommandName 'gronx' -ScriptBlock {
    param($wordToComplete, $commandAst, $cursorPosition)

    $commandElements = $commandAst.CommandElements
    $command = @(
        'gronx'
        for ($i = 1; $i -lt $commandElements.Count; $i++) {
            $element = $commandElements[$i]
            if ($element -isnot [StringConstantExpressionAst] -or
                $element.StringConstantType -ne [StringConstantType]::BareWord -or
                $element.Value.StartsWith('-') -or
                $element.Value -eq $wordToComplete) {
                break
        }
        $element.Value
    }) -join ';'

    $completions = @(switch ($command) {
        'gronx' {
            [CompletionResult]::new('-e', '-e', [CompletionResultType]::ParameterName, 'Execute CMD for each output line; a {} placeholder is replaced with the line, otherwise the line is passed as the last argument')
            [CompletionResult]::new('--exec', '--exec', [CompletionResultType]::ParameterName, 'Execute CMD for each output line; a {} placeholder is replaced with the line, otherwise the line is passed as the last argument')
            [CompletionResult]::new('-p', '-p', [CompletionResultType]::ParameterName, 'Select only the subtree at PATH (e.g. .user.name, .items[0].id, .. )')
            [CompletionResult]::new('--path', '--path', [CompletionResultType]::ParameterName, 'Select only the subtree at PATH (e.g. .user.name, .items[0].id, .. )')
            [CompletionResult]::new('-F', '-F ', [CompletionResultType]::ParameterName, 'Keep only values containing the fixed string FIXED')
            [CompletionResult]::new('--filter', '--filter', [CompletionResultType]::ParameterName, 'Keep only values containing the fixed string FIXED')
            [CompletionResult]::new('-E', '-E ', [CompletionResultType]::ParameterName, 'Keep only values matching the regular expression REGEX')
            [CompletionResult]::new('--regex', '--regex', [CompletionResultType]::ParameterName, 'Keep only values matching the regular expression REGEX')
            [CompletionResult]::new('--generate-completion', '--generate-completion', [CompletionResultType]::ParameterName, 'Generate shell completion script')
            [CompletionResult]::new('-V', '-V ', [CompletionResultType]::ParameterName, 'Print version')
            [CompletionResult]::new('--version', '--version', [CompletionResultType]::ParameterName, 'Print version')
            [CompletionResult]::new('-u', '-u', [CompletionResultType]::ParameterName, 'Reverse the operation (turn assignments back into JSON)')
            [CompletionResult]::new('--ungron', '--ungron', [CompletionResultType]::ParameterName, 'Reverse the operation (turn assignments back into JSON)')
            [CompletionResult]::new('-v', '-v', [CompletionResultType]::ParameterName, 'Print just the values of provided assignments')
            [CompletionResult]::new('--values', '--values', [CompletionResultType]::ParameterName, 'Print just the values of provided assignments')
            [CompletionResult]::new('--value', '--value', [CompletionResultType]::ParameterName, 'Print just the values of provided assignments')
            [CompletionResult]::new('-c', '-c', [CompletionResultType]::ParameterName, 'Colorize output (default on tty)')
            [CompletionResult]::new('--colorize', '--colorize', [CompletionResultType]::ParameterName, 'Colorize output (default on tty)')
            [CompletionResult]::new('-m', '-m', [CompletionResultType]::ParameterName, 'Monochrome (don''t colorize output)')
            [CompletionResult]::new('--monochrome', '--monochrome', [CompletionResultType]::ParameterName, 'Monochrome (don''t colorize output)')
            [CompletionResult]::new('-s', '-s', [CompletionResultType]::ParameterName, 'Treat each line of input as a separate JSON object')
            [CompletionResult]::new('--stream', '--stream', [CompletionResultType]::ParameterName, 'Treat each line of input as a separate JSON object')
            [CompletionResult]::new('-j', '-j', [CompletionResultType]::ParameterName, 'Represent gron data as JSON stream')
            [CompletionResult]::new('--json', '--json', [CompletionResultType]::ParameterName, 'Represent gron data as JSON stream')
            [CompletionResult]::new('-n', '-n', [CompletionResultType]::ParameterName, 'Don''t sort output (preserves JSON document order; faster)')
            [CompletionResult]::new('--no-sort', '--no-sort', [CompletionResultType]::ParameterName, 'Don''t sort output (preserves JSON document order; faster)')
            [CompletionResult]::new('--generate-man', '--generate-man', [CompletionResultType]::ParameterName, 'Generate man page (roff format)')
            [CompletionResult]::new('-h', '-h', [CompletionResultType]::ParameterName, 'Print help')
            [CompletionResult]::new('--help', '--help', [CompletionResultType]::ParameterName, 'Print help')
            break
        }
    })

    $completions.Where{ $_.CompletionText -like "$wordToComplete*" } |
        Sort-Object -Property ListItemText
}
