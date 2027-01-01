// Compile the same script as the CLI and list the expression instructions
// before linking a library. Each operand after the arrow is a child PC.
#include <iostream>
#include "vixen.cpp"

int main() {
    using namespace vixen;
    Program p;
    p.files.push_back({"double.santa", {std::istreambuf_iterator<char>(std::cin), {}}});
    int root = Compiler(p, 0).compile();
    std::cout << "Entry = " << root << "\n";
    for (int pc = 1; pc < int(p.code.size()); ++pc) {
        const auto& row = p.code[pc];
        std::cout << pc << "  ";
        switch (row.op) {
        case Block:   std::cout << "Block"; break;
        case Declare: std::cout << "Declare"; break;
        case Lambda:  std::cout << "Lambda"; break;
        case Call:    std::cout << "Call"; break;
        case Lookup:  std::cout << "Lookup " << p.names.at(row.arg); break;
        case Literal: std::cout << "Literal " << p.names.at(row.arg); break;
        case Binary:  std::cout << "Binary " << p.names.at(row.arg); break;
        default: throw std::logic_error("update show_code.cpp for this instruction");
        }
        if (row.count) std::cout << " ->";
        for (int i = 0; i < row.count; ++i) std::cout << ' ' << p.child(pc, i);
        std::cout << '\n';
    }
}
