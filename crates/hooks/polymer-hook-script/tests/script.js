const main = Hook.module();
const add = Hook.symbol(main, "polymer_add");
Hook.intercept(add, ["i32", "i32"], "i32", ([a, b], original) => original(a, b) + 100);
const [counter] = Hook.vtables(main, "7Counter");
Hook.patch(counter.address, ["pointer", "i32"], "i32", () => 42);
