# Dialects

A dialect defines another way to write Santa. It inherits the language's
values, behaviour, standard library and Runner. Each dialect owns its
reader, grammar, style and conformance cases. Implementations supply
execution strategies through the [engine registry](../implementations/engines.json).

[Sleigh](sleigh/) uses Lisp syntax. Start with [its examples](sleigh/examples/)
or follow a form through the [reader](sleigh/compiler/sleigh.sleigh) into
the [interpreter](sleigh/compiler/sleigheval.sleigh) or the
[Santa exporter](sleigh/compiler/sleighback.sleigh).
