// No Valibot here. `v` is a local object that happens to share its name and a method name.
const v = { string: () => "not a schema", kind: "row" };

export const label = () => `${v.kind}:${v.string()}`;
export const words = ["a", "b"].map((v) => v.length);
