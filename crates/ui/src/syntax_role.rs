//! The color each kind of token has.

use model::TokenRole;
use theme::SyntaxRole;

/// None for one in the text's own color.
pub(crate) fn syntax_role(role: TokenRole) -> Option<SyntaxRole> {
    Some(match role {
        TokenRole::Keyword => |syntax| syntax.keyword,
        TokenRole::String => |syntax| syntax.string,
        TokenRole::Number => |syntax| syntax.number,
        TokenRole::Comment => |syntax| syntax.comment,
        TokenRole::Type => |syntax| syntax.r#type,
        TokenRole::AbstractClass => |syntax| syntax.abstract_class,
        TokenRole::Interface => |syntax| syntax.interface,
        TokenRole::Enum => |syntax| syntax.r#enum,
        TokenRole::TypeParameter => |syntax| syntax.type_parameter,
        TokenRole::Function => |syntax| syntax.function,
        TokenRole::Method => |syntax| syntax.method,
        TokenRole::StaticMethod => |syntax| syntax.static_method,
        TokenRole::AbstractMethod => |syntax| syntax.abstract_method,
        TokenRole::FunctionCall => |syntax| syntax.call,
        TokenRole::MethodCall => |syntax| syntax.method_call,
        TokenRole::Variable => |syntax| syntax.variable,
        TokenRole::Parameter => |syntax| syntax.parameter,
        TokenRole::CapturedVariable => |syntax| syntax.captured_variable,
        TokenRole::Property => |syntax| syntax.property,
        TokenRole::Constant => |syntax| syntax.constant,
        TokenRole::Annotation => |syntax| syntax.annotation,
        TokenRole::Operator => |syntax| syntax.operator,
        TokenRole::Tag => |syntax| syntax.tag,
        TokenRole::TagAttribute => |syntax| syntax.tag_attribute,
        TokenRole::TagValue => |syntax| syntax.tag_value,
        TokenRole::Plain => return None,
    })
}
