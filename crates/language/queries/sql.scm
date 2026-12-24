; Upstream's rules for numbers use Lua patterns where only a regex works, so
; they're colored as strings. A string starts with a quote, a letter or a `$`.
((literal) @number
 (#match? @number "^[-+]?\\s*\\.?\\d"))
