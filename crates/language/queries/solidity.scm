; Upstream's rule for constants takes no digits, so `MAX_UINT256` is colored as a
; variable. `ERC20` is a contract, so this looks only where a value can be.
([(constant_variable_declaration name: (identifier) @constant)
  (state_variable_declaration name: (identifier) @constant)]
 (#match? @constant "^[A-Z][A-Z\\d_]+$"))
((expression (identifier) @constant) @_value
 (#match? @constant "^[A-Z][A-Z\\d_]+$")
 (#not-has-parent? @_value
  call_expression emit_statement member_expression revert_statement struct_expression))
; Before a `.`, as in `ERC721.ownerOf`, only a `_` tells a constant from a contract.
(member_expression object: [(identifier) @constant (expression (identifier) @constant)]
 (#match? @constant "^[A-Z][A-Z\\d]*_[A-Z\\d_]*$"))
