//! The Tree-sitter languages the catalog offers, and the hook that supplies their grammars.
//!
//! The grammars themselves live in the `grammars` crate, so only the binaries that install them
//! link their tables. Without an installed lookup, Tree-sitter languages get no syntax tokens.
use std::{borrow::Cow, sync::OnceLock};

use super::native::CompiledGrammar;

pub type GrammarLookup = fn(&str) -> Option<&'static CompiledGrammar>;

static LOOKUP: OnceLock<GrammarLookup> = OnceLock::new();

/// Sets the lookup that supplies compiled Tree-sitter grammars. Only the first call takes effect.
pub fn install(lookup: GrammarLookup) {
    let _ = LOOKUP.set(lookup);
}

/// A [`GrammarLookup`] over `"language" => arborium_crate` pairs, each compiled the first time
/// it's asked for.
#[macro_export]
macro_rules! grammar_lookup {
    ($($name:literal => $module:ident),* $(,)?) => {
        |language: &str| -> Option<&'static $crate::CompiledGrammar> {
            match language {
                $($name => {
                    static GRAMMAR: ::std::sync::OnceLock<Option<$crate::CompiledGrammar>> =
                        ::std::sync::OnceLock::new();
                    GRAMMAR
                        .get_or_init(|| $crate::CompiledGrammar::new(
                            $name,
                            $module::language(),
                            &$module::HIGHLIGHTS_QUERY,
                        ))
                        .as_ref()
                })*
                _ => None,
            }
        }
    };
}

pub(super) fn grammar(language: &str) -> Option<&'static CompiledGrammar> {
    LOOKUP.get().and_then(|lookup| lookup(language))
}

pub(super) fn highlights<'a>(language: &str, upstream: &'a str) -> Cow<'a, str> {
    // Keep upstream rules while specializing language-specific token roles.
    let with = |ours: &str| format!("{upstream}\n{ours}").into();
    match language {
        // Upstream only looks for a name that starts in capitals, such as `HTTPClient`.
        "groovy" => upstream
            .replace(r#""^[A-Z][A-Z_]+""#, r#""^[A-Z][A-Z\\d_]+$""#)
            .into(),
        "python" => with(include_str!("../../queries/python.scm")),
        "rust" => with(include_str!("../../queries/rust.scm")),
        "solidity" => with(include_str!("../../queries/solidity.scm")),
        "sql" => with(include_str!("../../queries/sql.scm")),
        "xml" => with(include_str!("../../queries/xml.scm")),
        "yuri" => with(include_str!("../../queries/yuri.scm")),
        _ => upstream.into(),
    }
}

/// The languages whose syntax comes from Tree-sitter. The `grammars` crate bundles a grammar for
/// each, and its tests check the two lists match.
pub const LANGUAGES: &[&str] = &[
    "ada",
    "agda",
    "asciidoc",
    "asm",
    "awk",
    "bash",
    "batch",
    "c",
    "c-sharp",
    "caddy",
    "capnp",
    "cedar",
    "cedarschema",
    "clojure",
    "cmake",
    "cobol",
    "commonlisp",
    "cpp",
    "css",
    "d",
    "dart",
    "devicetree",
    "diff",
    "dockerfile",
    "dot",
    "elisp",
    "elixir",
    "elm",
    "erlang",
    "fish",
    "fsharp",
    "gitattributes",
    "gleam",
    "glsl",
    "go",
    "graphql",
    "groovy",
    "haskell",
    "hcl",
    "hlsl",
    "html",
    "idris",
    "ini",
    "javascript",
    "jinja2",
    "jq",
    "jsdoc",
    "json",
    "julia",
    "just",
    "kconfig",
    "kdl",
    "kotlin",
    "lean",
    "lua",
    "make",
    "markdown",
    "matlab",
    "meson",
    "ninja",
    "nix",
    "objc",
    "ocaml",
    "odin",
    "perl",
    "php",
    "postscript",
    "powershell",
    "prolog",
    "proto",
    "python",
    "query",
    "r",
    "regex",
    "rego",
    "rescript",
    "ron",
    "ruby",
    "rust",
    "scala",
    "scheme",
    "scss",
    "solidity",
    "sparql",
    "sql",
    "ssh-config",
    "starlark",
    "styx",
    "svelte",
    "swift",
    "textproto",
    "thrift",
    "tlaplus",
    "toml",
    "tsx",
    "typescript",
    "typst",
    "uiua",
    "vb",
    "verilog",
    "vhdl",
    "vim",
    "vue",
    "wit",
    "x86asm",
    "xml",
    "yaml",
    "yuri",
    "zig",
    "zsh",
];
