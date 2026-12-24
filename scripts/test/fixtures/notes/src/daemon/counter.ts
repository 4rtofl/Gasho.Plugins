// What a daemon part keeps while it runs, in a module of its own: each scene starts it anew.
let calls = 0;
export const count = (): number => ++calls;
