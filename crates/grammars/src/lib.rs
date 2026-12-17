//! Bundled Tree-sitter grammars and their upstream highlight queries (Arborium 2.18.2).
//!
//! Kept in a separate crate from `language` so test binaries that don't need every grammar
//! (`model`, `ui`, `git`, `config`, `lsp`) don't link ~150 MB of static grammar tables.

#[cfg(not(target_arch = "wasm32"))]
mod bundled {
    use std::sync::OnceLock;

    use language::CompiledGrammar;

    macro_rules! grammars {
        ($($name:literal => $module:ident),* $(,)?) => {
            pub(super) fn grammar(language: &str) -> Option<&'static CompiledGrammar> {
                match language {
                    $($name => {
                        static GRAMMAR: OnceLock<Option<CompiledGrammar>> = OnceLock::new();
                        GRAMMAR.get_or_init(|| CompiledGrammar::new(
                            $name,
                            $module::language(),
                            &$module::HIGHLIGHTS_QUERY,
                        )).as_ref()
                    },)*
                    _ => None,
                }
            }

            #[cfg(test)]
            pub(super) const LANGUAGES: &[&str] = &[$($name),*];
        };
    }

    grammars! {
        "ada" => arborium_ada,
        "agda" => arborium_agda,
        "asciidoc" => arborium_asciidoc,
        "asm" => arborium_asm,
        "awk" => arborium_awk,
        "bash" => arborium_bash,
        "batch" => arborium_batch,
        "c" => arborium_c,
        "c-sharp" => arborium_c_sharp,
        "caddy" => arborium_caddy,
        "capnp" => arborium_capnp,
        "cedar" => arborium_cedar,
        "cedarschema" => arborium_cedarschema,
        "clojure" => arborium_clojure,
        "cmake" => arborium_cmake,
        "cobol" => arborium_cobol,
        "commonlisp" => arborium_commonlisp,
        "cpp" => arborium_cpp,
        "css" => arborium_css,
        "d" => arborium_d,
        "dart" => arborium_dart,
        "devicetree" => arborium_devicetree,
        "diff" => arborium_diff,
        "dockerfile" => arborium_dockerfile,
        "dot" => arborium_dot,
        "elisp" => arborium_elisp,
        "elixir" => arborium_elixir,
        "elm" => arborium_elm,
        "erlang" => arborium_erlang,
        "fish" => arborium_fish,
        "fsharp" => arborium_fsharp,
        "gitattributes" => arborium_gitattributes,
        "gleam" => arborium_gleam,
        "glsl" => arborium_glsl,
        "go" => arborium_go,
        "graphql" => arborium_graphql,
        "groovy" => arborium_groovy,
        "haskell" => arborium_haskell,
        "hcl" => arborium_hcl,
        "hlsl" => arborium_hlsl,
        "html" => arborium_html,
        "idris" => arborium_idris,
        "ini" => arborium_ini,
        "javascript" => arborium_javascript,
        "jinja2" => arborium_jinja2,
        "jq" => arborium_jq,
        "jsdoc" => arborium_jsdoc,
        "json" => arborium_json,
        "julia" => arborium_julia,
        "just" => arborium_just,
        "kconfig" => arborium_kconfig,
        "kdl" => arborium_kdl,
        "kotlin" => arborium_kotlin,
        "lean" => arborium_lean,
        "lua" => arborium_lua,
        "make" => arborium_make,
        "markdown" => arborium_markdown,
        "matlab" => arborium_matlab,
        "meson" => arborium_meson,
        "ninja" => arborium_ninja,
        "nix" => arborium_nix,
        "objc" => arborium_objc,
        "ocaml" => arborium_ocaml,
        "odin" => arborium_odin,
        "perl" => arborium_perl,
        "php" => arborium_php,
        "postscript" => arborium_postscript,
        "powershell" => arborium_powershell,
        "prolog" => arborium_prolog,
        "proto" => arborium_proto,
        "python" => arborium_python,
        "query" => arborium_query,
        "r" => arborium_r,
        "regex" => arborium_regex,
        "rego" => arborium_rego,
        "rescript" => arborium_rescript,
        "ron" => arborium_ron,
        "ruby" => arborium_ruby,
        "rust" => arborium_rust,
        "scala" => arborium_scala,
        "scheme" => arborium_scheme,
        "scss" => arborium_scss,
        "solidity" => arborium_solidity,
        "sparql" => arborium_sparql,
        "sql" => arborium_sql,
        "ssh-config" => arborium_ssh_config,
        "starlark" => arborium_starlark,
        "styx" => arborium_styx,
        "svelte" => arborium_svelte,
        "swift" => arborium_swift,
        "textproto" => arborium_textproto,
        "thrift" => arborium_thrift,
        "tlaplus" => arborium_tlaplus,
        "toml" => arborium_toml,
        "tsx" => arborium_tsx,
        "typescript" => arborium_typescript,
        "typst" => arborium_typst,
        "uiua" => arborium_uiua,
        "vb" => arborium_vb,
        "verilog" => arborium_verilog,
        "vhdl" => arborium_vhdl,
        "vim" => arborium_vim,
        "vue" => arborium_vue,
        "wit" => arborium_wit,
        "x86asm" => arborium_x86asm,
        "xml" => arborium_xml,
        "yaml" => arborium_yaml,
        "yuri" => arborium_yuri,
        "zig" => arborium_zig,
        "zsh" => arborium_zsh,
    }
}

/// Registers every bundled Tree-sitter grammar with [`language`]. Idempotent.
#[cfg(not(target_arch = "wasm32"))]
pub fn install() {
    language::install_grammars(bundled::grammar);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use language::{
        Capability, Registry, SyntaxCancellation, SyntaxState, TREE_SITTER_LANGUAGES, TokenRole,
        TokenSpan,
    };
    use text::{Rope, SourceId, SourceStamp, TextSnapshot};

    use super::*;

    fn snapshot(source: &str) -> TextSnapshot {
        let stamp = SourceStamp {
            source: SourceId::default(),
            revision: 0,
        };
        TextSnapshot::new(stamp, &Rope::from_str(source))
    }

    fn has_role(source: &str, spans: &[TokenSpan], needle: &str, role: TokenRole) {
        let start = source.find(needle).unwrap();
        let end = start + needle.len();
        assert!(
            spans.iter().any(|span| span.role() == role
                && span.bytes().start <= start
                && span.bytes().end >= end),
            "missing {role:?} for {needle:?}: {spans:?}"
        );
    }

    #[test]
    fn bundled_queries_compile_and_are_reachable_through_the_registry() {
        install();
        assert_eq!(bundled::LANGUAGES, TREE_SITTER_LANGUAGES);
        let registry = Registry::default();
        let mut failed = Vec::new();
        for &id in bundled::LANGUAGES {
            if bundled::grammar(id).is_none() {
                eprintln!("incompatible query for {id}");
                failed.push(id);
            }
            let extension = registry
                .primary_extension(id)
                .unwrap_or_else(|| panic!("missing catalog entry for {id}"));
            let selection = registry.resolve(&format!("file.{extension}"));
            assert_eq!(selection.language.as_str(), id);
            assert_eq!(selection.provider(Capability::Syntax), Some("tree-sitter"));
            assert_eq!(selection.semantic, None);
        }
        assert!(failed.is_empty(), "incompatible queries: {failed:?}");
    }

    #[test]
    fn bundled_queries_respect_predicates() {
        install();
        let registry = Registry::default();
        for (path, source, expected, rejected) in [
            (
                "CMakeLists.txt",
                "set(my_var value FOO)\n",
                ("FOO", TokenRole::Constant),
                ("value", TokenRole::Constant),
            ),
            (
                "main.odin",
                "package main\nCOUNT :: 1\nmain :: proc() { name := COUNT }\n",
                ("COUNT", TokenRole::Constant),
                ("name", TokenRole::Constant),
            ),
            (
                "struct.mm",
                "struct Example { int member; }; int local = 1;\n",
                ("member", TokenRole::Property),
                ("local", TokenRole::Property),
            ),
            (
                "build.groovy",
                "def local = 1\n",
                ("local", TokenRole::Variable),
                ("local", TokenRole::Parameter),
            ),
        ] {
            let input = snapshot(source);
            let spans = SyntaxState::default()
                .tokens(
                    &input,
                    &registry.resolve(path),
                    &[],
                    0..input.rope().len_bytes(),
                    &SyntaxCancellation::default(),
                )
                .unwrap();
            has_role(source, &spans, expected.0, expected.1);
            let start = source.find(rejected.0).unwrap();
            let end = start + rejected.0.len();
            assert!(
                !spans.iter().any(|span| span.role() == rejected.1
                    && span.bytes().start < end
                    && start < span.bytes().end),
                "{path}: unexpected {:?} for {:?}: {spans:?}",
                rejected.1,
                rejected.0
            );
        }
    }
}
