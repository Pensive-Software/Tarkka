; Upstream's rule for constants ends in a stray quote, so it never matches and
; they're colored as types.
((identifier) @constant
 (#match? @constant "^[A-Z][A-Z\\d_]+$")
 (#not-has-parent? @constant
  attribute_item function_item parameter type_alias_item compound_type_item
  array_type_item))
(call_expression function: (identifier) @function)
([(global_item name: (symbol) @constant) (variable_item name: (symbol) @constant)]
 (#match? @constant "^[A-Z][A-Z\\d_]+$"))
; The type after a `:`, even in capitals.
([(global_item ":" . (identifier) @type) (variable_item ":" . (identifier) @type)]
 (#match? @type "^[A-Z]"))
