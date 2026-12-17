//! Bundled Tree-sitter language catalog and grammar lookup hook.
use std::{borrow::Cow, sync::OnceLock};

use super::native::CompiledGrammar;

pub type GrammarLookup = fn(&str) -> Option<&'static CompiledGrammar>;

static LOOKUP: OnceLock<GrammarLookup> = OnceLock::new();

/// Registers the lookup function that supplies compiled Tree-sitter grammars on desktop builds.
/// Calling it more than once is a no-op.
pub fn install(lookup: GrammarLookup) {
    let _ = LOOKUP.set(lookup);
}

pub(super) fn grammar(language: &str) -> Option<&'static CompiledGrammar> {
    LOOKUP.get().and_then(|lookup| lookup(language))
}

pub(super) fn highlights<'a>(language: &str, upstream: &'a str) -> Cow<'a, str> {
    match language {
        // Keep upstream rules while specializing language-specific token roles.
        "xml" => format!("{upstream}\n{}", include_str!("../../queries/xml.scm")).into(),
        "rust" => format!("{upstream}\n{}", include_str!("../../queries/rust.scm")).into(),
        _ => upstream.into(),
    }
}

/// Every language ID supported by the bundled desktop Tree-sitter grammars.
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
