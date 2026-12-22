complete -c gronx -s e -l exec -d 'Execute CMD for each output line; a {} placeholder is replaced with the line, otherwise the line is passed as the last argument' -r
complete -c gronx -s p -l path -d 'Select only the subtree at PATH (e.g. .user.name, .items[0].id, .. )' -r
complete -c gronx -s F -l filter -d 'Keep only values containing the fixed string FIXED' -r
complete -c gronx -s E -l regex -d 'Keep only values matching the regular expression REGEX' -r
complete -c gronx -l generate-completion -d 'Generate shell completion script' -r
complete -c gronx -s V -l version -d 'Print version'
complete -c gronx -s u -l ungron -d 'Reverse the operation (turn assignments back into JSON)'
complete -c gronx -s v -l values -l value -d 'Print just the values of provided assignments'
complete -c gronx -s c -l colorize -d 'Colorize output (default on tty)'
complete -c gronx -s m -l monochrome -d 'Monochrome (don\'t colorize output)'
complete -c gronx -s s -l stream -d 'Treat each line of input as a separate JSON object'
complete -c gronx -s j -l json -d 'Represent gron data as JSON stream'
complete -c gronx -s n -l no-sort -d 'Don\'t sort output (preserves JSON document order; faster)'
complete -c gronx -l generate-man -d 'Generate man page (roff format)'
complete -c gronx -s h -l help -d 'Print help'
