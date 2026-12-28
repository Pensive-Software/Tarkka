; Upstream groups literals as constants. Preserve their language roles so each
; theme can distinguish numbers, boolean keywords, and named constants.
(integer_literal) @number
(float_literal) @number
(boolean_literal) @keyword
(primitive_type) @keyword
(self) @keyword

; Upstream's rule for constants ends in a stray quote, so it never matches and
; they're colored as constructors.
((identifier) @constant
 (#match? @constant "^_*[A-Z][A-Z\\d_]*$")
 (#not-has-parent? @constant
  function_item function_signature_item parameter
  macro_definition macro_invocation label lifetime))
(const_parameter name: (identifier) @type.parameter)
; Without a language server, a variant is only sure where its enum names it, and
; in the prelude. `Type::Name` in a type is an associated type, a different node.
(enum_variant name: (identifier) @constant)
((identifier) @constant
 (#match? @constant "^(Some|None|Ok|Err)$"))
([(scoped_identifier
    path: [(identifier) @type
           (scoped_identifier name: (identifier) @type)
           (generic_type type: (type_identifier) @type)]
    name: (identifier) @constant)
  (struct_expression name: (scoped_type_identifier
    path: [(identifier) @type (scoped_identifier name: (identifier) @type)]
    name: (type_identifier) @constant))
  (struct_pattern type: (scoped_type_identifier
    path: [(identifier) @type (scoped_identifier name: (identifier) @type)]
    name: (type_identifier) @constant))
  (scoped_use_list
    path: [(identifier) @type (scoped_identifier name: (identifier) @type)]
    list: (use_list (identifier) @constant))
  (token_tree (identifier) @type . "::" . (identifier) @constant)]
 (#match? @type "^_*[A-Z]")
 (#match? @constant "^_*[A-Z]"))
; A name before `::` is a type, even in capitals.
(_ [(identifier) @type (scoped_identifier name: (identifier) @type)] . "::"
 (#match? @type "^_*[A-Z]"))

; Traits are interfaces, and an associated function without `self` is static,
; as rust-analyzer's semantic tokens classify them.
(enum_item name: (type_identifier) @type.enum)
(trait_item name: (type_identifier) @type.interface)
(impl_item
  body: (declaration_list (function_item name: (identifier) @method.static)))
(trait_item
  body: (declaration_list
    [(function_item name: (identifier) @method.static)
     (function_signature_item name: (identifier) @method.static)]))
[(function_item
   name: (identifier) @function
   parameters: (parameters (self_parameter)))
 (function_signature_item
   name: (identifier) @function
   parameters: (parameters (self_parameter)))]

; Upstream only knows a field by its own node, which a shorthand and a macro's
; tokens don't have.
(shorthand_field_identifier) @property
(shorthand_field_initializer (identifier) @property)
(token_tree "." . (identifier) @property)
(token_tree "." . (identifier) @function . [(token_tree "(") "::"])
