// Runs a program built for wasm32-unknown-unknown that needs nothing from outside. A panic there is a trap, and fails here.
import { readFileSync } from "node:fs";

const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[2]), {});
const begin = performance.now();
instance.exports.main(0, 0);
console.log(`ran without a panic in ${Math.round(performance.now() - begin)} ms`);
