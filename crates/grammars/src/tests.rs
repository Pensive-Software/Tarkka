use language::{
    Registry, SyntaxCancellation, SyntaxState, TREE_SITTER_LANGUAGES, TokenRole, TokenSpan,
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
fn every_tree_sitter_language_has_a_grammar_whose_query_compiles() {
    assert_eq!(LANGUAGES, TREE_SITTER_LANGUAGES);
    let failed: Vec<_> = LANGUAGES.iter().filter(|id| LOOKUP(id).is_none()).collect();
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
        (
            "client.groovy",
            "def size = MAX_SIZE256\ndef client = HTTPClient\n",
            ("MAX_SIZE256", TokenRole::Constant),
            ("HTTPClient", TokenRole::Constant),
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

#[test]
fn constants_and_numbers_take_their_own_roles() {
    install();
    let registry = Registry::default();
    for (path, source, expected) in [
        (
            "holds.sql",
            "SELECT 'late', '12', 34, 2.5, -6, 7e8, 0xFF FROM holds;\n",
            &[
                ("'late'", TokenRole::String),
                ("'12'", TokenRole::String),
                ("34", TokenRole::Number),
                ("2.5", TokenRole::Number),
                ("6", TokenRole::Number),
                ("7e8", TokenRole::Number),
                ("0xFF", TokenRole::Number),
            ][..],
        ),
        (
            "ferry.yuri",
            "type RGB = vec3f\n\
             let MAX_HOLDS: Int = 12\n\
             let TINT: SRGB = BASE\n\
             fn main(c: HDR): RGBA { SCALE2(LIMIT * Boat) }\n",
            &[
                ("RGB", TokenRole::Type),
                ("MAX_HOLDS", TokenRole::Constant),
                ("Int", TokenRole::Type),
                ("TINT", TokenRole::Constant),
                ("SRGB", TokenRole::Type),
                ("BASE", TokenRole::Constant),
                ("HDR", TokenRole::Type),
                ("RGBA", TokenRole::Type),
                ("SCALE2", TokenRole::Function),
                ("LIMIT", TokenRole::Constant),
                ("Boat", TokenRole::Type),
            ],
        ),
        (
            "hashes.py",
            "SHA256 = 1\n\
             class HTTP2: pass\n\
             def GET2(size: UINT8 = KEY3): pass\n\
             MD5(hashlib.SHA512, SHA3.name)\n",
            &[
                ("SHA256", TokenRole::Constant),
                ("HTTP2", TokenRole::Function),
                ("GET2", TokenRole::Function),
                ("UINT8", TokenRole::Type),
                ("KEY3", TokenRole::Constant),
                ("MD5", TokenRole::Function),
                ("SHA512", TokenRole::Property),
                ("SHA3", TokenRole::Constant),
            ],
        ),
        ("ferry.ron", "(decks: 12)\n", &[("12", TokenRole::Number)]),
        (
            "Vault.sol",
            "import {ERC721} from \"./ERC721.sol\";\n\
             uint256 constant Q96 = 2 ** 96;\n\
             contract WETH9 is ERC20, EIP712 {\n\
                 uint256 constant MAX_UINT256 = 1;\n\
                 error E404();\n\
                 constructor() ERC1155(KEY_1) {}\n\
                 function PERMIT2(uint256 A1) external returns (IERC4626) {\n\
                     if (A1 > LIMIT_64) revert E405();\n\
                     emit LOG4(FEE_2.mul(CAP3));\n\
                     return IERC165(ERC777.owner(Pool({ID6: B7})));\n\
                 }\n\
             }\n",
            &[
                ("ERC721", TokenRole::Variable),
                ("Q96", TokenRole::Constant),
                ("WETH9", TokenRole::Type),
                ("ERC20", TokenRole::Type),
                ("EIP712", TokenRole::Type),
                ("MAX_UINT256", TokenRole::Constant),
                ("E404", TokenRole::Type),
                ("ERC1155", TokenRole::Function),
                ("KEY_1", TokenRole::Constant),
                ("PERMIT2", TokenRole::Function),
                ("A1", TokenRole::Parameter),
                ("IERC4626", TokenRole::Type),
                ("LIMIT_64", TokenRole::Constant),
                ("E405", TokenRole::Type),
                ("LOG4", TokenRole::Type),
                ("FEE_2", TokenRole::Constant),
                ("CAP3", TokenRole::Constant),
                ("IERC165", TokenRole::Function),
                ("ERC777", TokenRole::Variable),
                ("B7", TokenRole::Constant),
            ],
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
        for &(needle, role) in expected {
            has_role(source, &spans, needle, role);
        }
    }
}
