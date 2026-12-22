
use builtin;
use str;

set edit:completion:arg-completer[gronx] = {|@words|
    fn spaces {|n|
        builtin:repeat $n ' ' | str:join ''
    }
    fn cand {|text desc|
        edit:complex-candidate $text &display=$text' '(spaces (- 14 (wcswidth $text)))$desc
    }
    var command = 'gronx'
    for word $words[1..-1] {
        if (str:has-prefix $word '-') {
            break
        }
        set command = $command';'$word
    }
    var completions = [
        &'gronx'= {
            cand -e 'Execute CMD for each output line; a {} placeholder is replaced with the line, otherwise the line is passed as the last argument'
            cand --exec 'Execute CMD for each output line; a {} placeholder is replaced with the line, otherwise the line is passed as the last argument'
            cand -p 'Select only the subtree at PATH (e.g. .user.name, .items[0].id, .. )'
            cand --path 'Select only the subtree at PATH (e.g. .user.name, .items[0].id, .. )'
            cand -F 'Keep only values containing the fixed string FIXED'
            cand --filter 'Keep only values containing the fixed string FIXED'
            cand -E 'Keep only values matching the regular expression REGEX'
            cand --regex 'Keep only values matching the regular expression REGEX'
            cand --generate-completion 'Generate shell completion script'
            cand -V 'Print version'
            cand --version 'Print version'
            cand -u 'Reverse the operation (turn assignments back into JSON)'
            cand --ungron 'Reverse the operation (turn assignments back into JSON)'
            cand -v 'Print just the values of provided assignments'
            cand --values 'Print just the values of provided assignments'
            cand --value 'Print just the values of provided assignments'
            cand -c 'Colorize output (default on tty)'
            cand --colorize 'Colorize output (default on tty)'
            cand -m 'Monochrome (don''t colorize output)'
            cand --monochrome 'Monochrome (don''t colorize output)'
            cand -s 'Treat each line of input as a separate JSON object'
            cand --stream 'Treat each line of input as a separate JSON object'
            cand -j 'Represent gron data as JSON stream'
            cand --json 'Represent gron data as JSON stream'
            cand -n 'Don''t sort output (preserves JSON document order; faster)'
            cand --no-sort 'Don''t sort output (preserves JSON document order; faster)'
            cand --generate-man 'Generate man page (roff format)'
            cand -h 'Print help'
            cand --help 'Print help'
        }
    ]
    $completions[$command]
}
