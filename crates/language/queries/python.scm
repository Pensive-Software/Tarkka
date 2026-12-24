; Upstream's rule for constants takes no digits, so `SHA256` is colored as a
; constructor. Its later rules win over it, so where they apply is left out here.
((identifier) @constant
 (#match? @constant "^[A-Z][A-Z\\d_]*$")
 (#not-has-parent? @constant attribute call decorator function_definition type))
(attribute object: (identifier) @constant
 (#match? @constant "^[A-Z][A-Z\\d_]*$"))
; A class is a class, even in capitals.
(class_definition name: (identifier) @constructor)
